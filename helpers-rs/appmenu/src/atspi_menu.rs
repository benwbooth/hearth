//! hearth-atspi-menu: menus of apps that export none, read from their
//! in-window menu bar over AT-SPI (the accessibility bus): Firefox,
//! Thunderbird, Electron on Wayland (Claude Desktop, VS Code, Cursor...).
//! Run by hearth-appmenu, whose JSON lines it speaks:
//!
//! stdin:  {"cmd": "watch", "key": K, "title": T, "pid": N, "window": W}
//!         {"cmd": "open", "id": N} / {"cmd": "click", "id": N} / {"cmd": "unwatch"}
//!         {"cmd": "engaged", "on": bool}
//! stdout: {"type": "menu", "key": K, "source": "atspi", "menu": ITEM}
//!         {"type": "none", "key": K}   no accessible menu bar
//!         {"type": "error", "message": str}
//!
//! Its own process: its calls block (an app can take a while to answer),
//! and hearth-appmenu's loop must never wait on them.
//!
//! Apps that export no menu still show their in-window menu bar to
//! accessibility tools. This reads it over AT-SPI (the accessibility bus,
//! which must be on: org.a11y.Status IsEnabled) and clicks its items through
//! their accessible actions. Two kinds:
//!   kept  Firefox/Thunderbird (XUL, also GTK): the top menus are "menu"
//!         objects whose items exist once the menu has been opened once and
//!         stay; items can be clicked while the menu is closed.
//!   live  Electron/Chromium: the top menus are buttons; the items exist only
//!         while the app's own popup is open.
//! Either way a menu with no items yet is opened in the app for a moment
//! (under hearth's own menu) to read it, then closed again.

use crate::atspi::{self, Acc, ShowingListener, role as R, state as S};
use crate::ocr;
use crate::util::{err, out, item, set, submenu, separator, truthy, upper_if_one};
#[cfg(test)]
use crate::util::cap_first;
use anyhow::{Result, anyhow};
use indexmap::IndexMap;
use regex::Regex;
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet, VecDeque};
use std::io::BufRead;
use std::sync::LazyLock;
use std::sync::mpsc;
use std::time::{Duration, Instant};

type Path = Vec<i64>;

fn sleep(s: f64) {
    std::thread::sleep(Duration::from_secs_f64(s));
}

/// An entry pressed by its accessible name later: shown without the
/// shortcut GTK 4 appends after a newline ("Zoom out\nCtrl + Minus"),
/// the name kept for the lookup.
fn named_item(nid: i64, name: &str) -> Value {
    static PLUS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s*\+\s*").unwrap());
    let (mut label, mut sc) = match name.split_once('\n') {
        Some((l, s)) => (l.to_owned(), s.to_owned()),
        None => (name.to_owned(), String::new()),
    };
    if sc.is_empty() {
        (label, sc) = split_shortcut(name);
    }
    let first = sc.split(',').next().unwrap_or("").trim();
    let sc = PLUS.replace_all(first, "+").into_owned();
    let mut it = item(nid, label.trim());
    set(&mut it, "shortcut", sc);
    set(&mut it, "name", name);
    it
}

/// '<Primary><Shift>z' -> 'Ctrl+Shift+Z'; GTK 4's 'Control+?' -> 'Ctrl+?'.
pub fn gtk_accel_text(accel: &str) -> String {
    let body: &str = accel.get(..accel.len().saturating_sub(accel.chars().last().map(char::len_utf8).unwrap_or(0))).unwrap_or("");
    if !accel.contains('<') && body.contains('+') {
        let (mods, key) = if accel.ends_with("++") {
            (&accel[..accel.len() - 2], "+")
        } else {
            accel.rsplit_once('+').unwrap()
        };
        let mut parts: Vec<String> = mods.split('+').filter(|m| !m.is_empty()).map(|m| {
            match m.to_lowercase().as_str() {
                "control" | "ctrl" | "primary" => "Ctrl".into(),
                "super" | "meta" => "Meta".into(),
                "shift" => "Shift".into(),
                "alt" => "Alt".into(),
                _ => m.to_owned(),
            }
        }).collect();
        parts.push(crate::util::gtk_key(key).map(str::to_owned).unwrap_or_else(|| upper_if_one(key)));
        return parts.join("+");
    }
    crate::util::gtk_accel_text(accel)
}

static SHORTCUT_RE: LazyLock<Regex> = LazyLock::new(|| {
    let md = r"(?:Ctrl|Shift|Alt|Super|Meta|Cmd|Command|Option|AltGr)\+";
    // Chromium spells some keys in two words ("Ctrl+Right Arrow",
    // "Page Up"); "Space" alone (Spotify's Play).
    let key = r"(?:(?:Left|Right|Up|Down) Arrow|Page (?:Up|Down)|\S+)";
    let single = r"F\d{1,2}|Del|Ins|Esc|PgUp|PgDn|Backspace|Space|(?:Left|Right|Up|Down) Arrow";
    Regex::new(&format!(r"^(.*?\S)\s+(\[[^\]]+\]|(?:{md})+{key}|{single})$")).unwrap()
});

/// Electron appends the shortcut to the label: 'Save As... Ctrl+Shift+S',
/// 'Open Folder... [Ctrl+K Ctrl+O]'.
pub fn split_shortcut(label: &str) -> (String, String) {
    static ARROW: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(Left|Right|Up|Down) Arrow").unwrap());
    let Some(m) = SHORTCUT_RE.captures(label) else { return (label.to_owned(), String::new()) };
    let mut sc = ARROW.replace_all(&m[2], "$1").replace("Page Up", "PgUp").replace("Page Down", "PgDn");
    if sc.starts_with('[') {
        sc = sc[1..sc.len() - 1].replace(' ', ", ");
    }
    (m[1].to_owned(), sc.replace("Super+", "Meta+"))
}

fn cache_file() -> std::path::PathBuf {
    hearth_common::cache_home().join("hearth").join("atspi-menus.json")
}

/// Buttons a ☰ can be: push and toggle buttons, and the "push button
/// menu" role newer AT-SPI gives a button that opens a menu (Qt Quick /
/// Kirigami overflow menus).
const BUTTON_ROLES: &[u32] = &[R::PUSH_BUTTON, R::TOGGLE_BUTTON, R::PUSH_BUTTON_MENU];

// A ☰ button: an app's whole menu behind one button (Claude Desktop, GNOME
// apps' "Main Menu", Slack...). Matched by name, in the top of the window.
const BURGER_NAMES: &[&str] = &["menu", "main menu", "application menu", "app menu", "open menu",
    "open application menu", "open main menu", "show menu", "menu button",
    "hamburger menu", "more options", "options menu", "more actions", "primary menu",
    "main menu button", "application menu button", "...", "…", "⋮", "☰",
    // Kirigami's global drawer: a side panel of the app's actions
    // (read as a "drawer", see learn_drawer).
    "open drawer", "show drawer"];
// Words a button names the app's menu with, counted only when the button
// says it opens a popup (HAS_POPUP, or the "push button menu" role): Qt's
// "Main menu (F10)" and "Menu" tool buttons, GTK 4's "Settings"/"Help &
// About" menu buttons. A content dropdown ("Sort by", "Save Profile") never
// counts.
const POPUP_MENU_NAMES: &[&str] = &["menu", "main menu", "options", "settings", "help", "help & about",
    "help and about", "more", "tools", "preferences", "app menu", "application menu"];

/// Python's str.title().
fn title_case(s: &str) -> String {
    let mut out = String::new();
    let mut prev_cased = false;
    for c in s.chars() {
        if c.is_alphabetic() {
            if prev_cased { out.extend(c.to_lowercase()) } else { out.extend(c.to_uppercase()) }
            prev_cased = true;
        } else {
            out.push(c);
            prev_cased = false;
        }
    }
    out
}

/// A ☰ button's name as a menu title: without its shortcut ("Main Menu
/// (F10)" -> "Main Menu", "Settings\nCtrl + G" -> "Settings").
fn menu_title(button: Option<&Acc>) -> String {
    let n = button.and_then(|b| b.name().ok()).map(|n| button_menu_name(&n)).unwrap_or_default();
    if n.is_empty() { "Menu".into() } else { title_case(&n) }
}

/// A button's name without its shortcut ("Settings\nCtrl + G",
/// "Main menu (F10)", "Menu Alt+M"), lowercased.
fn button_menu_name(name: &str) -> String {
    static PAREN: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)\s*\((?:F\d{1,2}|(?:Ctrl|Alt|Shift|Super)\s*\+[^)]*)\)$").unwrap()
    });
    let n = name.trim().split('\n').next().unwrap_or("").trim();
    let n = PAREN.replace(n, "");
    split_shortcut(&n).0.trim().to_lowercase()
}

fn load_cache() -> Map<String, Value> {
    std::fs::read(cache_file()).ok()
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        .and_then(|v| match v { Value::Object(m) => Some(m), _ => None })
        .unwrap_or_default()
}

fn save_cache(c: &Map<String, Value>) {
    let f = cache_file();
    let _ = (|| -> std::io::Result<()> {
        std::fs::create_dir_all(f.parent().unwrap())?;
        let tmp = f.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec(c)?)?;
        std::fs::rename(&tmp, &f)
    })();
}

/// An arbor action, written as `arbor msg action` takes it (ClickWindow,
/// ClosePopups, ProbeWindow, SendKeys), over arbor's socket in process.
fn arbor(args: &[&str]) -> bool {
    hearth_common::arbor::action_args(args).is_ok()
}

const SKIP_ROLES: &[u32] = &[R::DOCUMENT_WEB, R::DOCUMENT_FRAME, R::TERMINAL, R::TABLE, R::TREE_TABLE,
    R::TREE, R::LIST, R::LIST_BOX, R::TEXT, R::ENTRY, R::PAGE_TAB_LIST, R::SCROLL_PANE, R::EMBEDDED];

const STD_TITLES: &[&str] = &["file", "edit", "view", "help", "tools", "go", "bookmarks", "history", "window",
    "message", "insert", "format", "options", "settings"];

const NOT_ACTIONS: &[&str] = &["close", "minimize", "maximize", "restore", "back", "search", "clear", "menu",
    "open drawer", "close drawer", "show drawer"];

const ACTIVATE: &[&str] = &["press", "click", "activate", "toggle", "showmenu", "open", "jump"];

// Chromium/Electron build their tree on the first question, and VS Code
// turns accessibility on itself some seconds after its window appears:
// ask again for a while, between other commands (timers, not sleeps).
const RETRY: &[f64] = &[0.3, 0.6, 1.0, 1.5, 2.0, 3.0, 4.0, 4.0, 4.0];
const OCR_RETRY: &[f64] = &[3.0, 8.0]; // seconds after the first look

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Kept,
    Live,
    Web,
    Burger,
    OcrBar,
}

impl Kind {
    fn as_str(self) -> &'static str {
        match self {
            Kind::Kept => "kept",
            Kind::Live => "live",
            Kind::Web => "web",
            Kind::Burger => "burger",
            Kind::OcrBar => "ocrbar",
        }
    }
}

/// What `search` stops at: the test's answer for a node.
type Test<'a> = dyn FnMut(&Acc, u32) -> Result<bool> + 'a;

/// Breadth-first search under `root` for test(o, role); `web`: also
/// into web pages. Bounded in nodes and time: each call to a busy app
/// can take a while.
fn search(root: &Acc, test: &mut Test, web: bool, skip: Option<&[u32]>) -> Option<Acc> {
    let skip = skip.unwrap_or(SKIP_ROLES);
    let mut todo = VecDeque::from([(root.clone(), 0u32)]);
    let mut seen = 0;
    let until = Instant::now() + Duration::from_secs_f64(1.5);
    while let Some((o, d)) = todo.pop_front() {
        if seen >= 5000 || Instant::now() >= until {
            break;
        }
        seen += 1;
        let r = match o.role() {
            Ok(r) => r,
            Err(_) => continue,
        };
        match test(&o, r) {
            Ok(true) => return Some(o),
            Ok(false) => {}
            Err(_) => continue,
        }
        if d >= if web { 30 } else { 14 } {
            continue;
        }
        if skip.contains(&r) && !(web && matches!(r, R::DOCUMENT_WEB | R::DOCUMENT_FRAME | R::EMBEDDED | R::SCROLL_PANE)) {
            continue;
        }
        let Ok(kids) = o.children(200) else { continue };
        for c in kids.into_iter().flatten() {
            todo.push_back((c, d + 1));
        }
    }
    None
}

fn name_of(o: &Acc) -> String {
    o.name().unwrap_or_default()
}

fn showing(o: &Acc) -> bool {
    o.states().map(|s| s.contains(S::SHOWING)).unwrap_or(false)
}

/// Showing, with a size: Kirigami keeps a hidden "Open drawer"
/// button (0x0 at 0,0) beside the ☰ it really shows (Kalk).
fn on_screen(o: &Acc) -> bool {
    (|| -> Result<bool> {
        let e = o.extents()?;
        Ok(e.width > 0 && e.height > 0 && o.states()?.contains(S::SHOWING))
    })().unwrap_or(false)
}

/// A real menu title: GTK 3 parks its widgets' popup menus in an
/// invisible menu bar, named "Popup menu", "Menu Popup HeaderBar"...
/// (Remmina): never a title.
fn is_title(name: &str) -> bool {
    !name.is_empty() && !name.to_lowercase().contains("popup")
}

/// A Qt Widgets menu bar title: a menu item whose popup menu keeps
/// its items while closed (DoomRunner's Menu), read as it is.
fn holds_closed_popup(o: &Acc) -> bool {
    (|| -> Result<bool> {
        if o.role()? != R::MENU_ITEM {
            return Ok(false);
        }
        let n = o.child_count()?;
        for i in 0..n.min(3) {
            if let Some(c) = o.child(i)? {
                if matches!(c.role()?, R::POPUP_MENU | R::MENU) && c.child_count()? > 0 {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    })().unwrap_or(false)
}

/// A GTK 3 menu button keeps its menu's items as its own children,
/// built while closed (Remmina's "Actions").
fn holds_items(o: &Acc) -> bool {
    (|| -> Result<bool> {
        let n = o.child_count()?;
        if n < 2 {
            return Ok(false);
        }
        let mut k = 0;
        for i in 0..n.min(40) {
            let c = o.child(i)?.ok_or_else(|| anyhow!("no child"))?;
            if matches!(c.role()?, R::MENU_ITEM | R::CHECK_MENU_ITEM | R::RADIO_MENU_ITEM) {
                k += 1;
            }
        }
        Ok(k >= 2)
    })().unwrap_or(false)
}

/// The text of the label an item names as its own (GTK 4 menu items
/// have no name, only a labelled-by relation).
fn labelled_by(o: &Acc) -> String {
    let Ok(rels) = o.relations() else { return String::new() };
    for (t, targets) in rels {
        if t != atspi::RELATION_LABELLED_BY {
            continue;
        }
        for tg in targets {
            let mut n = tg.name().unwrap_or_default();
            if n.is_empty() {
                n = tg.text().unwrap_or_default();
            }
            if !n.is_empty() {
                return n;
            }
        }
    }
    String::new()
}

/// The ARIA-style keyshortcuts attribute (GTK 4: "Control+? Alt+k"):
/// the first one that isn't the Alt+letter mnemonic.
fn key_shortcut(o: &Acc) -> String {
    let Ok(attrs) = o.attributes() else { return String::new() };
    let ks = attrs.get("keyshortcuts").cloned().unwrap_or_default();
    for k in ks.split_whitespace() {
        let parts: Vec<&str> = k.split('+').collect();
        if parts.len() == 2 && parts[0] == "Alt" && parts[1].chars().count() == 1 {
            continue; // the mnemonic
        }
        return parts.iter().map(|x| match *x {
            "Control" => "Ctrl".to_owned(),
            "Super" | "Meta" => "Meta".to_owned(),
            x => upper_if_one(x),
        }).collect::<Vec<_>>().join("+");
    }
    String::new()
}

/// An item's own text, from its labels when it has no name (GTK 4:
/// the label, then the shortcut).
fn label_texts(o: &Acc) -> Vec<String> {
    let mut texts = Vec::new();
    let mut todo = VecDeque::from([(o.clone(), 0)]);
    while let Some((x, d)) = todo.pop_front() {
        if texts.len() >= 4 {
            break;
        }
        let r = (|| -> Result<()> {
            let n = if &x != o { x.name()? } else { String::new() };
            if !n.is_empty() && matches!(x.role()?, R::LABEL | R::STATIC | R::TEXT | R::ACCELERATOR_LABEL) {
                texts.push(n);
            }
            if d < 4 {
                for c in x.children(10)?.into_iter().flatten() {
                    todo.push_back((c, d + 1));
                }
            }
            Ok(())
        })();
        let _ = r;
    }
    texts
}

/// An unnamed row's text: its first label within two levels (GTK 3
/// popover rows: list item > filler > label "Preferences").
fn inner_label(o: &Acc) -> String {
    let mut todo = VecDeque::from([(o.clone(), 0)]);
    while let Some((x, d)) = todo.pop_front() {
        let Ok(kids) = x.children(8) else { continue };
        for c in kids.into_iter().flatten() {
            if c.role().ok() == Some(R::LABEL) {
                let n = name_of(&c);
                if !n.trim().is_empty() {
                    return n.trim().to_owned();
                }
            }
            if d < 2 {
                todo.push_back((c, d + 1));
            }
        }
    }
    String::new()
}

/// A drawn menu bar read off the screen.
struct OcrBar {
    titles: Vec<(String, (f64, f64))>, // in logical pixels
    title_enabled: Vec<bool>,          // each title's look (a greyed one: the app's disabled menu)
    items: HashMap<i64, Vec<ocr::Found>>, // title index -> items
    enabled: HashMap<i64, Vec<bool>>,     // title index -> each item's look
    /// Its titles ignore a synthetic click (Java on X11): menus open with
    /// F10 and Right, items are chosen with Down and Enter.
    keyboard: bool,
}

// Windows that showed no drawn menu bar (by window, not program: .NET
// apps all run the one dotnet binary, X11 apps without _NET_WM_PID
// answer with xwayland-satellite's pid; one dialog with no bar once
// switched off screen reading for every one of them: ILSpy).
thread_local! {
    static OCR_NONE: std::cell::RefCell<HashSet<String>> = std::cell::RefCell::new(HashSet::new());
    static ENGAGED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static WEB_CACHE: std::cell::RefCell<HashMap<(i64, Vec<String>), HashMap<Path, Vec<(Path, Value)>>>> =
        std::cell::RefCell::new(HashMap::new());
}

/// One window's menus over AT-SPI. Kinds:
///
/// kept    a menu bar of menus whose items stay once built (Gecko, GTK):
///         read directly, clicked through accessible actions.
/// live    Chromium/Electron's native menu bar: buttons whose menus exist
///         only while their popup is open (opened with the accessible
///         press, closed by pressing again).
/// web     a menu bar drawn in the page (VS Code/Cursor's custom title
///         bar): titles clicked through arbor (ClickWindow), the menus
///         appear in the page.
/// burger  no menu bar, a ☰ button (clicked through arbor, or pressed when
///         it is a native widget): its popup's submenus become the menus of
///         the menu bar; a flat popup becomes one menu. Its titles are kept
///         in ~/.cache/hearth/atspi-menus.json, so they show without
///         opening anything; the very first time, a "Menu" placeholder.
/// ocrbar  a menu bar the app draws itself, read off the screen.
pub struct AtspiMenu {
    serial: u64,
    key: String,
    title: String,
    pid: i64,
    window: i64, // arbor's id, for ClickWindow / ClosePopups
    refreshed: Option<Instant>, // when the ☰ was last read again (unseen, on open)
    alive: bool,
    busy: bool,
    lazy: bool,
    app: Option<Acc>,
    mb: Option<Acc>,
    frame: Option<Acc>,
    trigger: Option<Acc>,
    toolkit: String,
    gtk4: bool,
    kind: Option<Kind>,
    burger: Option<Map<String, Value>>, // {"flat": bool, "labels": [...]} once known
    reset_burger: bool,
    burger_open: bool,
    tree_read: bool, // burger: the whole ☰ is in self.cache
    learn_pending: bool,
    ids: HashMap<Path, i64>,
    paths: HashMap<i64, Path>,
    cache: IndexMap<Path, Vec<Value>>, // container path -> items from the last look
    ocrbar: Option<OcrBar>,
    listener: Option<ShowingListener>,
    shown: Vec<Acc>,
}

#[derive(Clone, Copy)]
enum Timer {
    Find(usize),
    TryOcr(usize, bool),
    Open(i64),
}

impl AtspiMenu {
    fn new(serial: u64, key: String, title: String, pid: i64, window: i64, timers: &mut Timers) -> Self {
        let mut me = AtspiMenu {
            serial, key, title, pid, window, refreshed: None, alive: true, busy: false, lazy: false,
            app: None, mb: None, frame: None, trigger: None, toolkit: String::new(), gtk4: false,
            kind: None, burger: None, reset_burger: false, burger_open: false, tree_read: false,
            learn_pending: false, ids: HashMap::new(), paths: HashMap::new(), cache: IndexMap::new(),
            ocrbar: None, listener: None, shown: vec![],
        };
        me.find(0, timers);
        me
    }

    fn burger(&self) -> Option<&Map<String, Value>> {
        self.burger.as_ref().filter(|b| !b.is_empty())
    }

    fn bflag(&self, k: &str) -> bool {
        truthy(self.burger().and_then(|b| b.get(k)))
    }

    fn since_refreshed(&self) -> f64 {
        self.refreshed.map(|t| t.elapsed().as_secs_f64()).unwrap_or(f64::INFINITY)
    }

    // -- finding the menus

    fn find(&mut self, attempt: usize, timers: &mut Timers) {
        if !self.alive {
            return;
        }
        let mut found = false;
        if atspi::available() {
            match self.locate() {
                Ok(f) => found = f,
                Err(e) => err(format!("AT-SPI: {e}")),
            }
        }
        if found {
            if self.kind == Some(Kind::Burger) && self.burger().is_none() && !self.tree_read {
                // A ☰ never read (no cache for this app yet): read it unseen
                // (arbor ProbeWindow freezes the window's picture), and show
                // its menus once read, never a "Menu" with only "…" first
                // (Spotify: Menu, then File… Help a moment later). Only
                // while the user is in the global menu (ENGAGED): then they
                // aren't using the app, so nothing they do lands in the menu
                // we opened. Otherwise when they next are (engaged()).
                if ENGAGED.get() {
                    self.learn_now();
                } else {
                    self.learn_pending = true;
                }
            }
            if self.kind == Some(Kind::Web) {
                if !self.restore_web_cache() {
                    if ENGAGED.get() {
                        self.learn_web();
                    } else {
                        self.learn_pending = true;
                    }
                }
            }
            self.emit();
            if self.kind == Some(Kind::Burger) && self.window != 0 && self.only_actions() {
                // All the tree shows is a toolbar or a page's buttons (an
                // "Actions" menu): a menu bar the app draws itself beats
                // that (DOSBox-X's SDL bar over its toolbar).
                timers.add(0.8, self.serial, Timer::TryOcr(0, true));
            }
            return;
        }
        if attempt == 0 {
            out(&json!({"type": "none", "key": self.key}));
        }
        // Only Chromium (lazy tree); Qt/GTK/Gecko answer the first time.
        if self.lazy && attempt < RETRY.len() {
            timers.add(RETRY[attempt], self.serial, Timer::Find(attempt + 1));
        } else if attempt == 0 && self.window != 0 {
            // Nothing on the bus: a menu bar the app draws itself, read off
            // the screen (DOSBox-X, Nestopia).
            timers.add(0.8, self.serial, Timer::TryOcr(0, false));
        }
    }

    /// The menu found is only a toolbar's or a page's buttons.
    fn only_actions(&self) -> bool {
        if self.bflag("toolbar") || (self.trigger.is_some() && self.trigger == self.frame) {
            return true;
        }
        self.trigger.as_ref().is_some_and(|t| t.role().ok() == Some(R::TOOL_BAR))
    }

    fn try_ocr_bar(&mut self, attempt: usize, upgrade: bool, timers: &mut Timers) {
        // Again a little later while nothing shows: Godot apps (Pixelorama,
        // Material Maker) draw their menu bar seconds after the window.
        // upgrade: an "Actions" menu shows already; only a real drawn bar
        // (three titles or more, not a lone ☰) replaces it.
        if !self.alive || (self.kind.is_some() && !(upgrade && self.kind == Some(Kind::Burger))) {
            return;
        }
        let last = attempt >= OCR_RETRY.len();
        match self.ocr_detect(last) {
            Ok(Some(bar)) if !upgrade || bar.titles.len() >= 3 => {
                self.ocrbar = Some(bar);
                self.kind = Some(Kind::OcrBar);
                self.emit();
                return;
            }
            Ok(_) => {}
            Err(e) => err(format!("ocr menu bar: {e}")),
        }
        if !last {
            let prev = if attempt > 0 { OCR_RETRY[attempt - 1] } else { 0.8 };
            timers.add(OCR_RETRY[attempt] - prev, self.serial, Timer::TryOcr(attempt + 1, upgrade));
        }
    }

    fn ocr_detect(&self, remember: bool) -> Result<Option<OcrBar>> {
        let exe = format!("{}\0{}", self.exe(), self.window);
        if OCR_NONE.with(|n| n.borrow().contains(&exe)) {
            return Ok(None);
        }
        let mut ses = ocr::Session::new(self.window)?;
        let (bar, k) = ses.bar();
        let title_enabled = std::mem::take(&mut ses.last_enabled);
        drop(ses);
        let titles: Vec<(String, (f64, f64))> = bar.into_iter().map(|(t, (x, y))| (t, (x / k, y / k))).collect();
        if titles.is_empty() {
            if remember {
                OCR_NONE.with(|n| n.borrow_mut().insert(exe));
            }
            return Ok(None);
        }
        Ok(Some(OcrBar { titles, title_enabled, items: HashMap::new(), enabled: HashMap::new(), keyboard: false }))
    }

    fn apps(&self) -> Result<Vec<Acc>> {
        let desk = atspi::desktop();
        // A Flatpak app's AT-SPI connection is its sandbox's D-Bus proxy.
        let mut chain = crate::util::ancestors(self.pid);
        chain.extend(crate::util::flatpak_proxies(self.pid));
        let kids = desk.children(usize::MAX)?;
        let mut apps: Vec<Acc> = Vec::new();
        for a in kids.iter().flatten() {
            let Ok(p) = a.process_id() else { continue };
            let p = p as i64;
            if p == self.pid {
                apps.insert(0, a.clone());
            } else if chain.contains(&p) {
                apps.push(a.clone());
            }
        }
        if apps.is_empty() && !self.title.is_empty() {
            // An X11 window whose client sets no _NET_WM_PID (Java's AWT):
            // the pid we were given is xwayland-satellite's. The one app
            // with a frame of exactly this window's title is it.
            let mut byname = Vec::new();
            for a in kids.iter().flatten() {
                let hit = (|| -> Result<bool> {
                    for f in a.children(20)?.into_iter().flatten() {
                        if f.name()? == self.title {
                            return Ok(true);
                        }
                    }
                    Ok(false)
                })();
                if hit.unwrap_or(false) {
                    byname.push(a.clone());
                }
            }
            if byname.len() == 1 {
                apps = byname;
            } else if byname.is_empty() {
                // The frame's name and the window's title can differ after
                // the first dash (IntelliJ: "IntelliJ IDEA Home - IntelliJ
                // IDEA" for "IntelliJ IDEA Home – Trial"): the same head,
                // when only one app has it.
                let head = |t: &str| -> String {
                    t.replace(['–', '—'], "-").split(" - ").next().unwrap_or("").trim().to_lowercase()
                };
                let want = head(&self.title);
                if want.len() >= 4 {
                    let mut byhead = Vec::new();
                    for a in kids.iter().flatten() {
                        let hit = a.children(20).map(|fs| fs.into_iter().flatten()
                            .any(|f| f.name().map(|n| head(&n) == want).unwrap_or(false))).unwrap_or(false);
                        if hit {
                            byhead.push(a.clone());
                        }
                    }
                    if byhead.len() == 1 {
                        apps = byhead;
                    }
                }
            }
        }
        Ok(apps)
    }

    fn frames(&self, app: &Acc) -> Result<Vec<Acc>> {
        let frames: Vec<Acc> = app.children(usize::MAX)?.into_iter().flatten().collect();
        let mut ranked: Vec<(u8, Acc)> = frames.into_iter().map(|f| {
            let rank = (|| -> Result<u8> {
                let n = f.name()?;
                let active = f.states()?.contains(S::ACTIVE);
                Ok(if n == self.title { 0 } else if active { 1 } else { 2 })
            })().unwrap_or(9);
            (rank, f)
        }).collect();
        ranked.sort_by_key(|(r, _)| *r);
        Ok(ranked.into_iter().map(|(_, f)| f).collect())
    }

    fn locate(&mut self) -> Result<bool> {
        let apps = self.apps()?;
        let toolkit = |a: &Acc| a.toolkit_name().unwrap_or_default();
        self.lazy = apps.iter().any(|a| toolkit(a) == "Chromium");
        for app in &apps {
            for f in self.frames(app)? {
                // 1. A native menu bar; 2. one in the page; 3. a ☰ button.
                let mut mb = search(&f, &mut |_, r| Ok(r == R::MENU_BAR), false, None);
                let mut kind = None;
                if mb.as_ref().is_some_and(has_titles) {
                    let first = mb.as_ref().unwrap().child(0)?.ok_or_else(|| anyhow!("no first menu"))?;
                    kind = Some(if first.role()? == R::MENU || holds_closed_popup(&first) { Kind::Kept } else { Kind::Live });
                } else {
                    mb = search(&f, &mut |o, r| Ok(r == R::MENU_BAR && has_titles(o)), true, None);
                    if mb.is_some() {
                        kind = Some(Kind::Web);
                    } else {
                        // A menu bar without the menu bar role: Thunderbird's
                        // and Zen's hidden XUL menu bar shows as a toolbar of
                        // menus. Kept like a real one.
                        mb = search(&f, &mut |o, r| Ok(is_menu_row(o, r)), false, None);
                        if mb.is_some() {
                            kind = Some(Kind::Kept);
                        } else {
                            // AccessKit (egui: the ArtCraft apps): a "menu"
                            // of title buttons; each opens a menu under its
                            // button, as a page's menu bar does.
                            mb = search(&f, &mut |o, r| Ok(is_button_menu_row(o, r)), false, None);
                            if mb.is_some() {
                                kind = Some(Kind::Web);
                            } else {
                                // A web app's custom HTML menu bar (Antigravity):
                                // a top row of button titles (direct or in
                                // single-child section wrappers) inside the page.
                                mb = search(&f, &mut |o, r| Ok(is_web_button_menu_row(o, r)), true, None);
                                if mb.is_some() {
                                    kind = Some(Kind::Web);
                                }
                            }
                        }
                    }
                }
                let mut trigger = None;
                let mut toolbar = None;
                if kind.is_none() {
                    trigger = search(&f, &mut |o, r| Ok(self.is_burger(o, r)), true, None)
                        .or_else(|| self.unnamed_burger(&f));
                    if trigger.is_none() {
                        // 4. No menus at all, but a toolbar of named buttons
                        // (ScreenGrab's New/Save/Copy/Options/About/Quit):
                        // its buttons, as an Actions menu.
                        toolbar = search(&f, &mut |o, r| Ok(r == R::TOOL_BAR && self.toolbar_buttons(o).len() >= 2), false, None);
                        if toolbar.is_none() && self.page_actions(&f).len() >= 2 {
                            // 5. Kirigami/Qt Quick pages: a sidebar of actions
                            // (loose menu items) and the page header's
                            // buttons (Arianna, KRecorder).
                            toolbar = Some(f.clone());
                        }
                        if toolbar.is_none() {
                            continue;
                        }
                        trigger = toolbar.clone();
                    }
                    kind = Some(Kind::Burger);
                }
                self.app = Some(app.clone());
                self.frame = Some(f.clone());
                self.mb = mb;
                self.trigger = trigger.clone();
                self.kind = kind;
                self.toolkit = toolkit(app);
                self.gtk4 = self.toolkit == "GTK" && app.toolkit_version().unwrap_or_default().starts_with('4');
                if toolbar.is_some() {
                    self.read_toolbar();
                } else if kind == Some(Kind::Burger) && holds_items(trigger.as_ref().unwrap()) {
                    // Readable while closed (GTK 3): read now, nothing cached.
                    let t = trigger.as_ref().unwrap();
                    let n = name_of(t);
                    let label = title_case(if n.is_empty() { "Menu" } else { &n }.trim());
                    self.burger = Some(json_map(json!({"flat": true, "labels": [label]})));
                    let t = t.clone();
                    self.read(&t, &[-1]);
                    self.tree_read = true;
                } else if kind == Some(Kind::Burger) {
                    self.burger = match load_cache().get(&self.burger_key()) {
                        Some(Value::Object(m)) => Some(m.clone()),
                        Some(Value::Null) | None => None,
                        Some(_) => Some(Map::new()),
                    };
                    self.load_tree();
                }
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// {label: accessible} of a page's commands outside any menu or
    /// toolbar: menu items not in a menu (a Kirigami sidebar drawer) and
    /// named buttons in the window's top 120 px (its page header).
    fn page_actions(&self, frame: &Acc) -> IndexMap<String, Acc> {
        let mut found: IndexMap<String, Acc> = IndexMap::new();
        let mut test = |o: &Acc, r: u32| -> Result<bool> {
            let _ = (|| -> Result<()> {
                if !BUTTON_ROLES.contains(&r) && r != R::MENU_ITEM {
                    return Ok(());
                }
                let name = o.name()?.trim().to_owned(); // raw: clicks look it up
                let short = split_shortcut(name.split('\n').next().unwrap_or("")).0.trim().to_lowercase();
                if name.is_empty() || NOT_ACTIONS.contains(&short.as_str()) || found.contains_key(&name)
                    || name.matches('\n').count() > 1 {
                    return Ok(());
                }
                if !o.states()?.contains(S::SHOWING) {
                    return Ok(());
                }
                if r == R::MENU_ITEM {
                    let par = o.parent()?;
                    match par {
                        None => return Ok(()),
                        Some(p) if matches!(p.role()?, R::MENU | R::MENU_BAR | R::POPUP_MENU) => return Ok(()),
                        _ => {}
                    }
                    found.insert(name, o.clone());
                    return Ok(());
                }
                let e = o.extents()?;
                if self.to_surface(o, e.x as f64, e.y as f64).1 < 120.0 {
                    found.insert(name, o.clone());
                }
                Ok(())
            })();
            Ok(false)
        };
        search(frame, &mut test, false, None);
        found
    }

    /// {label: button} of a toolbar's showing, named buttons (the page's
    /// actions when the "toolbar" is the window itself).
    fn toolbar_buttons(&self, tb: &Acc) -> IndexMap<String, Acc> {
        if Some(tb) == self.frame.as_ref() || tb.role().ok() == Some(R::FRAME) {
            return self.page_actions(tb);
        }
        let mut found = IndexMap::new();
        let _ = (|| -> Result<()> {
            for c in tb.children(60)? {
                let Some(c) = c else { continue };
                if !BUTTON_ROLES.contains(&c.role()?) {
                    continue;
                }
                let name = c.name()?.trim().to_owned(); // raw: clicks look it up
                if !name.is_empty() && !found.contains_key(&name) && c.states()?.contains(S::SHOWING) {
                    found.insert(name, c);
                }
            }
            Ok(())
        })();
        found
    }

    /// The toolbar's buttons as one flat menu, pressed by name like a
    /// drawer's entries (click_drawer); read again each time it opens.
    fn read_toolbar(&mut self) {
        self.cache = IndexMap::new();
        let labels: Vec<String> = match &self.trigger {
            Some(t) => self.toolbar_buttons(t).into_keys().take(40).collect(),
            None => vec![],
        };
        let items: Vec<Value> = labels.iter().enumerate().map(|(i, l)| named_item(self.nid(&[-1, i as i64]), l)).collect();
        self.cache.insert(vec![-1], items);
        self.tree_read = true;
        self.burger = Some(json_map(json!({"flat": true, "drawer": true, "toolbar": true, "labels": ["Actions"]})));
    }

    fn is_burger(&self, o: &Acc, r: u32) -> bool {
        if !BUTTON_ROLES.contains(&r) || !on_screen(o) {
            return false;
        }
        let name = name_of(o).trim().to_lowercase();
        let pops = || -> Option<bool> {
            Some(o.states().ok()?.contains(S::HAS_POPUP) || o.role_name().ok()? == "push button menu")
        };
        if !BURGER_NAMES.contains(&name.as_str()) && !holds_items(o) {
            if !POPUP_MENU_NAMES.contains(&button_menu_name(&name).as_str()) {
                return false;
            }
            // Named like the app's menu and opening one: anywhere in the
            // window (KFind's and Krename's Help in the bottom button row).
            return pops().unwrap_or(false);
        }
        if name == "..." || name == "…" {
            // Mostly a Browse… button (qt6ct's, a file field's): only one that
            // says it opens a menu counts.
            if !(pops().unwrap_or(false) || holds_items(o)) {
                return false;
            }
        }
        // In the top of the window: a title bar's button, not a list's.
        match o.extents() {
            Ok(e) => self.to_surface(o, e.x as f64, e.y as f64).1 < 120.0,
            Err(_) => true,
        }
    }

    /// A ☰ without a name: many GTK 4 apps give their icon-only menu
    /// button no accessible name (GNOME Sound Recorder, Tweaks, 2048, Lights
    /// Off, LACT). A button that opens a popup (HAS_POPUP) in the window's
    /// top 120 px with no name; of several, the rightmost (where a header
    /// bar keeps its ☰).
    fn unnamed_burger(&self, frame: &Acc) -> Option<Acc> {
        let mut found: Vec<(i32, Acc)> = Vec::new();
        let mut test = |o: &Acc, r: u32| -> Result<bool> {
            if !BUTTON_ROLES.contains(&r) || !o.name()?.trim().is_empty() || !on_screen(o) {
                return Ok(false);
            }
            if r != R::PUSH_BUTTON_MENU && !o.states()?.contains(S::HAS_POPUP) {
                return Ok(false);
            }
            if let Ok(e) = o.extents() {
                if self.to_surface(o, e.x as f64, e.y as f64).1 < 120.0 {
                    found.push((e.x, o.clone()));
                }
            }
            Ok(false) // keep looking: collect them all
        };
        search(frame, &mut test, true, None); // deep: libadwaita split views nest past 14
        // max(): the first of the rightmost.
        let mut best: Option<(i32, Acc)> = None;
        for (x, o) in found {
            if best.as_ref().is_none_or(|b| x > b.0) {
                best = Some((x, o));
            }
        }
        best.map(|b| b.1)
    }

    fn burger_key(&self) -> String {
        let r = (|| -> Result<String> {
            let a = self.app.as_ref().ok_or_else(|| anyhow!("no app"))?.name()?;
            let t = self.trigger.as_ref().ok_or_else(|| anyhow!("no trigger"))?.name()?;
            // AppImages and generic runners share the same AT-SPI app name
            // ("AppRun", "AppRun.wrapped", "", "python3", "electron"): include
            // the window title so unrelated apps never collide in the cache.
            let al = a.to_lowercase();
            let generic = al.is_empty() || matches!(al.as_str(),
                "apprun" | "apprun.wrapped" | "python" | "python3" | "java" | "electron" | "main");
            if generic && !self.title.is_empty() {
                Ok(format!("{a}:{}|{t}", self.title))
            } else {
                Ok(format!("{a}|{t}"))
            }
        })();
        r.unwrap_or_default()
    }

    // -- the tree

    fn nid(&mut self, path: &[i64]) -> i64 {
        if let Some(&id) = self.ids.get(path) {
            return id;
        }
        let id = self.ids.len() as i64 + 1;
        self.ids.insert(path.to_vec(), id);
        self.paths.insert(id, path.to_vec());
        id
    }

    fn node(&self, path: &[i64]) -> Option<Acc> {
        let mut o = self.mb.clone();
        for (depth, &i) in path.iter().enumerate() {
            o = o.and_then(|x| x.child(i as i32).ok().flatten());
            if depth == 0 && self.kind == Some(Kind::Web) {
                o = o.map(|x| unwrap_title_btn(&x).unwrap_or(x));
            }
        }
        o
    }

    /// A menu's items in order. Usually its children; GTK 4 puts them
    /// some ten levels down (boxes and stack pages), so there they're its
    /// item descendants (without going into an item).
    fn items_of(&self, menu: &Acc) -> Vec<Acc> {
        const ROLES: &[u32] = &[R::MENU_ITEM, R::CHECK_MENU_ITEM, R::RADIO_MENU_ITEM, R::MENU];
        let Ok(kids) = menu.children(300) else { return vec![] };
        let kids: Vec<Acc> = kids.into_iter().flatten().collect();
        let roles: Vec<Option<u32>> = kids.iter().map(|k| k.role().ok()).collect();
        if kids.is_empty() || roles.iter().any(|r| r.is_some_and(|r| ROLES.contains(&r) || r == R::SEPARATOR)) {
            return kids;
        }
        // AccessKit (egui) and custom web button dropdowns: their items are
        // buttons ("New… Ctrl+N"). (A search field may lead the menu.)
        let btn = |r: Option<u32>| matches!(r, Some(R::PUSH_BUTTON | R::TOGGLE_BUTTON | R::CHECK_BOX));
        if matches!(menu.role().ok(), Some(R::MENU | R::SECTION | R::PANEL))
            && roles.iter().all(|&r| btn(r) || r == Some(R::ENTRY) || r == Some(R::SEPARATOR))
            && roles.iter().any(|&r| btn(r)) {
            return kids.into_iter().zip(roles).filter(|(_, r)| *r != Some(R::ENTRY)).map(|(k, _)| k).collect();
        }
        let mut out = Vec::new();
        let mut todo: Vec<(Acc, u32)> = kids.into_iter().rev().map(|k| (k, 1)).collect();
        while let Some((o, d)) = todo.pop() {
            if out.len() >= 300 {
                break;
            }
            let Ok(r) = o.role() else { continue };
            if ROLES.contains(&r) || r == R::SEPARATOR {
                if r == R::SEPARATOR || showing(&o) {
                    out.push(o);
                }
                continue;
            }
            if d < 20 {
                if let Ok(cs) = o.children(100) {
                    for c in cs.into_iter().rev().flatten() {
                        todo.push((c, d + 1));
                    }
                }
            }
        }
        out
    }

    fn item_child(&self, menu: &Acc, idx: i64) -> Option<Acc> {
        let items = self.items_of(menu);
        (0 <= idx && (idx as usize) < items.len()).then(|| items[idx as usize].clone())
    }

    /// An item's label as convert() reads it.
    fn item_label(&self, o: &Acc) -> String {
        let Ok(n) = o.name() else { return String::new() };
        let label = split_shortcut(&n).0;
        if !label.is_empty() {
            return label;
        }
        let l = labelled_by(o);
        if !l.is_empty() {
            return l;
        }
        label_texts(o).into_iter().next().unwrap_or_default()
    }

    /// An accessible menu item as an item; `deep`: its submenu's items too
    /// (kept menus, whose items exist while closed); `closed`: it sits in a
    /// Qt popup that's closed (neither showing nor visible, still its
    /// menu's item).
    fn convert(&mut self, o: &Acc, path: &[i64], depth: u32, deep: bool, closed: bool) -> Option<Value> {
        let (role, name, st) = (|| -> Result<_> { Ok((o.role()?, o.name()?, o.states()?)) })().ok()?;
        if role == R::SEPARATOR {
            return Some(separator(self.nid(path)));
        }
        if !closed && !st.contains(S::SHOWING) && !st.contains(S::VISIBLE) {
            return None;
        }
        let (mut label, mut shortcut) = split_shortcut(&name);
        if label.is_empty() {
            label = labelled_by(o);
        }
        if label.is_empty() {
            let texts = label_texts(o);
            if let Some(first) = texts.first() {
                label = first.clone();
                if texts.len() > 1 && texts[texts.len() - 1] != label {
                    shortcut = texts[texts.len() - 1].clone();
                }
            }
        }
        if shortcut.is_empty() {
            shortcut = key_shortcut(o);
        }
        if let Ok(n) = o.n_actions() {
            let kb = if n > 0 { o.key_binding(0).unwrap_or_default() } else { String::new() };
            let parts: Vec<&str> = kb.split(';').collect();
            if parts.len() >= 3 && !parts[2].is_empty() {
                shortcut = gtk_accel_text(parts[2]);
            }
        }
        let qt_popup = deep && holds_closed_popup(o);
        let sub = role == R::MENU || st.contains(S::HAS_POPUP) || qt_popup;
        let mut kids = Vec::new();
        if sub && deep && depth < 5 {
            let cs = o.children(300).unwrap_or_default();
            for (i, c) in cs.into_iter().enumerate() {
                let Some(c) = c else { continue };
                if qt_popup && matches!(c.role().ok(), Some(R::POPUP_MENU | R::MENU)) {
                    // Qt Widgets: the items are the closed popup's children
                    // (path through the popup, so a click finds them).
                    for (j, cc) in c.children(300).unwrap_or_default().into_iter().enumerate() {
                        let Some(cc) = cc else { continue };
                        let mut p = path.to_vec();
                        p.extend([i as i64, j as i64]);
                        if let Some(k) = self.convert(&cc, &p, depth + 1, deep, true) {
                            kids.push(k);
                        }
                    }
                    continue;
                }
                let mut p = path.to_vec();
                p.push(i as i64);
                if let Some(k) = self.convert(&c, &p, depth + 1, deep, closed) {
                    kids.push(k);
                }
            }
        }
        let toggle = match role { R::CHECK_MENU_ITEM => "checkmark", R::RADIO_MENU_ITEM => "radio", _ => "" };
        if label.is_empty() && !sub {
            return None;
        }
        let mut it = item(self.nid(path), &label);
        set(&mut it, "enabled", st.contains(S::ENABLED) || st.contains(S::SENSITIVE));
        set(&mut it, "toggleType", toggle);
        set(&mut it, "toggleState", if toggle.is_empty() { -1 } else if st.contains(S::CHECKED) { 1 } else { 0 });
        set(&mut it, "shortcut", shortcut);
        set(&mut it, "submenu", sub);
        set(&mut it, "children", kids);
        Some(it)
    }

    /// The items of an open `menu`, the container at `path`.
    fn read(&mut self, menu: &Acc, path: &[i64]) -> Vec<Value> {
        let mut kids = Vec::new();
        for (i, c) in self.items_of(menu).into_iter().enumerate() {
            let mut p = path.to_vec();
            p.push(i as i64);
            if let Some(k) = self.convert(&c, &p, 0, false, false) {
                kids.push(k);
            }
        }
        self.cache.insert(path.to_vec(), kids.clone());
        kids
    }

    /// Items with the submenus read so far put in.
    fn filled(&self, items: &[Value]) -> Vec<Value> {
        items.iter().map(|it| {
            let mut it = it.clone();
            let p = it.get("id").and_then(Value::as_i64).and_then(|id| self.paths.get(&id));
            if let Some(kids) = p.and_then(|p| self.cache.get(p)) {
                set(&mut it, "children", self.filled(kids));
            }
            it
        }).collect()
    }

    fn placeholder(nid: i64) -> Vec<Value> {
        let mut it = item(-1000 - nid.abs(), "…");
        set(&mut it, "enabled", false);
        vec![it]
    }

    /// [(path, label, kept accessible or None)] of the menu bar's menus.
    fn tops(&self) -> Result<Vec<(Path, String, Option<Acc>)>> {
        if self.kind == Some(Kind::Burger) {
            let Some(b) = self.burger() else {
                return Ok(vec![(vec![-2], menu_title(self.trigger.as_ref()), None)]);
            };
            if truthy(b.get("toolbar")) {
                return Ok(vec![(vec![-1], "Actions".into(), None)]);
            }
            if truthy(b.get("flat")) {
                return Ok(vec![(vec![-1], menu_title(self.trigger.as_ref()), None)]);
            }
            let labels = b.get("labels").and_then(Value::as_array).cloned().unwrap_or_default();
            return Ok(labels.iter().enumerate().filter_map(|(i, l)| {
                let l = l.as_str().unwrap_or("");
                (!l.is_empty()).then(|| (vec![i as i64], l.to_owned(), None))
            }).collect());
        }
        let mb = self.mb.as_ref().ok_or_else(|| anyhow!("no menu bar"))?;
        let mut res = Vec::new();
        let n = mb.child_count()?;
        for i in 0..n {
            if let Some(c) = mb.child(i)? {
                let target = if self.kind == Some(Kind::Web) {
                    unwrap_title_btn(&c).unwrap_or(c)
                } else {
                    c
                };
                let name = target.name()?;
                if is_title(&name) {
                    let kept = (self.kind == Some(Kind::Kept)).then(|| target.clone());
                    res.push((vec![i as i64], split_shortcut(&name).0, kept));
                }
            }
        }
        Ok(res)
    }

    fn emit(&mut self) {
        if !self.alive || self.kind.is_none() {
            return;
        }
        if self.kind == Some(Kind::OcrBar) {
            let mut tops = Vec::new();
            let titles: Vec<String> = self.ocrbar.as_ref().map(|b| b.titles.iter().map(|t| t.0.clone()).collect()).unwrap_or_default();
            for (i, label) in titles.iter().enumerate() {
                let nid = self.nid(&[i as i64]);
                let mut kids = self.ocr_menu_items(i as i64);
                if kids.is_empty() {
                    kids = Self::placeholder(nid);
                }
                tops.push(submenu(nid, label, kids));
            }
            let mut root = item(0, "");
            set(&mut root, "children", tops);
            out(&json!({"type": "menu", "key": self.key, "source": "atspi", "kind": "ocrbar", "menu": root}));
            return;
        }
        let mut tops = Vec::new();
        let r = (|| -> Result<()> {
            for (path, label, kept) in self.tops()? {
                let nid = self.nid(&path);
                let mut t = if let Some(k) = kept {
                    let mut t = self.convert(&k, &path, 0, true, false).unwrap_or_else(|| item(nid, &label));
                    set(&mut t, "submenu", true);
                    // Closed again and back to a placeholder (IntelliJ): the
                    // items read when it was open.
                    let named = t.get("children").and_then(Value::as_array)
                        .is_some_and(|c| c.iter().any(|x| x.get("label").and_then(Value::as_str).is_some_and(|l| !l.is_empty())));
                    if !named {
                        if let Some(c) = self.cache.get(&path).filter(|c| !c.is_empty()).cloned() {
                            set(&mut t, "children", self.filled(&c));
                        }
                    }
                    t
                } else {
                    let kids = self.filled(self.cache.get(&path).map(Vec::as_slice).unwrap_or(&[]));
                    submenu(nid, &label, kids)
                };
                if t.get("children").and_then(Value::as_array).is_none_or(Vec::is_empty) {
                    set(&mut t, "children", Self::placeholder(nid)); // filled when it opens
                }
                tops.push(t);
            }
            Ok(())
        })();
        if let Err(e) = r {
            err(format!("AT-SPI: {e}"));
        }
        let mut root = item(0, "");
        set(&mut root, "children", tops);
        let kind = self.kind.map(Kind::as_str).unwrap_or("");
        out(&json!({"type": "menu", "key": self.key, "source": "atspi", "kind": kind, "menu": root}));
    }

    fn ocr_menu_items(&mut self, i: i64) -> Vec<Value> {
        let found: Vec<(String, String)> = self.ocrbar.as_ref()
            .and_then(|b| b.items.get(&i)).map(|v| v.iter().map(|f| (f.0.clone(), f.1.clone())).collect())
            .unwrap_or_default();
        let enabled: Vec<bool> = self.ocrbar.as_ref().and_then(|b| b.enabled.get(&i)).cloned().unwrap_or_default();
        found.into_iter().enumerate().map(|(j, (label, sc))| {
            let mut it = item(self.nid(&[i, j as i64]), &label);
            set(&mut it, "shortcut", sc);
            if enabled.get(j) == Some(&false) {
                set(&mut it, "enabled", false);
            }
            it
        }).collect()
    }

    // -- the app's own menus, opened for a moment

    /// The app's open popup menus (frames of their own), outermost first.
    fn popups(&mut self) -> Vec<Acc> {
        let mut found = Vec::new();
        let _ = (|| -> Result<()> {
            let app = self.app.as_ref().ok_or_else(|| anyhow!("no app"))?;
            let frame_name = self.frame.as_ref().map(name_of);
            for f in app.children(usize::MAX)? {
                let Some(f) = f else { continue };
                // Popups are frames of their own (Chromium wraps each menu
                // in a "menu bar" there); the window's frame is skipped.
                if Some(&f) == self.frame.as_ref() || Some(f.name()?) == frame_name.clone().map(|n| if n.is_empty() { "\0".into() } else { n }) {
                    continue;
                }
                let mut todo = VecDeque::from([(f, 0)]);
                while let Some((o, d)) = todo.pop_front() {
                    let r = o.role()?;
                    if r == R::MENU && o.child_count()? > 0 {
                        found.push(o);
                        continue;
                    }
                    if d < 12 && r != R::DOCUMENT_WEB && r != R::DOCUMENT_FRAME {
                        for c in o.children(50)?.into_iter().flatten() {
                            todo.push_back((c, d + 1));
                        }
                    }
                }
            }
            Ok(())
        })();
        if found.is_empty() {
            self.pump();
            found = self.shown_popups();
        }
        if found.is_empty() && self.frame.is_some() && (self.toolkit.starts_with("GTK") || self.toolkit.starts_with("Qt")) {
            // GTK 4 popovers are in the window's own tree, under the button
            // that opened them; so are Qt Quick menus (Kirigami's overflow
            // menu), drawn inside the window.
            let mut test = |o: &Acc, r: u32| -> Result<bool> {
                Ok(matches!(r, R::MENU | R::POPUP_MENU) && o.child_count()? > 0 && o.states()?.contains(S::SHOWING))
            };
            let mut m = None;
            if let Some(t) = &self.trigger {
                m = search(t, &mut test, true, None);
            }
            if m.is_none() {
                m = search(self.frame.as_ref().unwrap(), &mut test, true, None);
            }
            if let Some(m) = m {
                found.push(m);
            }
        }
        found
    }

    /// A menu shown in the page (web kind): first under `near` (VS Code
    /// puts it in the title's element), else anywhere in its document.
    fn page_menu(&self, near: &Acc) -> Option<Acc> {
        // Custom web button menu (Antigravity): clicking the title button adds
        // a sibling section/panel popup of button/menu-item children inside its
        // wrapper section.
        if let Ok(Some(p)) = near.parent() {
            if matches!(p.role().ok(), Some(R::SECTION | R::PANEL)) {
                if let Ok(kids) = p.children(8) {
                    for c in kids.into_iter().flatten() {
                        if c == *near {
                            continue;
                        }
                        if matches!(c.role().ok(), Some(R::SECTION | R::PANEL | R::MENU))
                            && c.states().ok().is_some_and(|s| s.contains(S::SHOWING))
                            && !self.items_of(&c).is_empty()
                        {
                            return Some(c);
                        }
                    }
                }
                // For HTML <button> menu titles in a wrapper section (Antigravity),
                // the popup is always a sibling in that wrapper — don't fall through
                // to a 1.5s full-document BFS just to confirm it closed.
                if near.role().ok() == Some(R::PUSH_BUTTON) {
                    return None;
                }
            }
        }
        let mut test = |o: &Acc, r: u32| -> Result<bool> {
            Ok(r == R::MENU && o.child_count()? > 0 && o.states()?.contains(S::SHOWING))
        };
        search(near, &mut test, true, None).or_else(|| {
            let doc = self.document(near)?;
            search(&doc, &mut test, true, None)
        })
    }

    /// The outermost web document `o` is in, or None (a native widget).
    fn document(&self, o: &Acc) -> Option<Acc> {
        let mut doc = None;
        let mut o = o.clone();
        for _ in 0..60 {
            let Ok(Some(p)) = o.parent() else { break };
            o = p;
            let Ok(r) = o.role() else { break };
            if r == R::DOCUMENT_WEB || r == R::DOCUMENT_FRAME {
                doc = Some(o.clone());
            } else if r == R::FRAME || r == R::APPLICATION {
                break;
            }
        }
        doc
    }

    /// AT-SPI window coordinates -> the window surface's logical pixels.
    /// Chromium reports its own widgets in logical pixels but web content in
    /// device pixels (a 960x600 page is 1280x800 at 4/3): divide by the
    /// page's size over its host's.
    fn to_surface(&self, o: &Acc, x: f64, y: f64) -> (f64, f64) {
        let is_doc = matches!(o.role().ok(), Some(R::DOCUMENT_WEB | R::DOCUMENT_FRAME));
        let doc = if is_doc { Some(o.clone()) } else { self.document(o) };
        let Some(doc) = doc else { return (x, y) };
        let k = (|| -> Result<f64> {
            let d = doc.extents()?;
            let p = doc.parent()?.ok_or_else(|| anyhow!("no parent"))?.extents()?;
            Ok(if p.width > 0 && d.width > 0 { d.width as f64 / p.width as f64 } else { 1.0 })
        })().unwrap_or(1.0);
        (x / k, y / k)
    }

    /// Open/activate `o`: a click through arbor for page elements (they
    /// ignore the accessible press: they open on pointer-down), the
    /// accessible action for native widgets.
    fn press(&self, o: &Acc) -> bool {
        let native = self.document(o).is_none();
        // GTK 4's buttons and menu items take the accessible action and do
        // nothing (it reports success): they always get a real click. So do
        // AccessKit's (egui: its click action opens no menu).
        if native && !self.gtk4 && self.toolkit != "AccessKit" && self.act(o) {
            return true;
        }
        // A page element, or a native one without an accessible action
        // (GTK 4's buttons have none): a click through arbor.
        self.real_click(o, Some(native))
    }

    /// A real left click on `o` through arbor (click-window).
    fn real_click(&self, o: &Acc, native: Option<bool>) -> bool {
        let native = native.unwrap_or_else(|| self.document(o).is_none());
        if self.window == 0 {
            return false;
        }
        let Ok((e, showing)) = (|| -> Result<_> { Ok((o.extents()?, o.states()?.contains(S::SHOWING))) })() else {
            return false;
        };
        // Never a click on something not on screen: it would land on what is
        // (Cursor's menu bar is in the tree behind its sign-in page).
        if e.width <= 0 || e.height <= 0 || !showing {
            return false;
        }
        let (x, y) = self.to_surface(o, e.x as f64 + e.width as f64 / 2.0, e.y as f64 + e.height as f64 / 2.0);
        // GTK measures from the window's frame (without its client-side
        // shadow), Chromium and Qt from its surface.
        let (w, xs, ys) = (self.window.to_string(), format!("{x:.2}"), format!("{y:.2}"));
        let mut args = vec!["click-window", "--id", &w, "--x", &xs, "--y", &ys];
        if native && self.toolkit.starts_with("GTK") {
            args.push("--geometry");
        }
        arbor(&args)
    }

    fn act(&self, o: &Acc) -> bool {
        let Ok(n) = o.n_actions() else { return false };
        if n <= 0 {
            return false;
        }
        let r = (|| -> Result<()> {
            // The activating action by name, not the first one: Qt
            // Quick's page tabs (Kirigami drawers) list SetFocus first.
            let mut idx = 0;
            for i in 0..n {
                let nm = o.action_name(i).unwrap_or_default().replace(' ', "").to_lowercase();
                if ACTIVATE.contains(&nm.as_str()) {
                    idx = i;
                    break;
                }
            }
            o.do_action(idx)?;
            Ok(())
        })();
        match r {
            Ok(()) => true,
            Err(e) => {
                err(format!("AT-SPI action: {e}"));
                false
            }
        }
    }

    /// Poll test() every 40 ms (the app answers asynchronously).
    fn wait<T>(&mut self, mut test: impl FnMut(&mut Self) -> Option<T>, tries: usize) -> Option<T> {
        for _ in 0..tries {
            self.pump();
            if let Some(r) = test(self) {
                return Some(r);
            }
            sleep(0.04);
        }
        None
    }

    // Qt Widgets leave their popup menus (a QToolButton's ☰, submenus) out of
    // the application's children: they're only announced, by a "showing"
    // event whose source is the popup. While a Qt ☰ is read, listen for that
    // (a second or two; events are only looked at here) and offer what
    // showed as the app's popups.
    fn listen_popups(&mut self, on: bool) {
        if on && self.listener.is_none() && self.toolkit.starts_with("Qt") {
            self.shown = vec![];
            match ShowingListener::start() {
                Ok(l) => self.listener = Some(l),
                Err(e) => err(format!("AT-SPI listener: {e}")),
            }
        } else if !on {
            if let Some(l) = self.listener.take() {
                l.stop();
            }
            self.shown = vec![];
        }
    }

    fn pump(&mut self) {
        let Some(l) = &self.listener else { return };
        let events = l.drain();
        if events.is_empty() {
            return;
        }
        let pid = self.app.as_ref().and_then(|a| a.process_id().ok()).map(|p| p as i64).unwrap_or(-1);
        for (o, detail1) in events {
            let ok = detail1 != 0 && o.process_id().map(|p| p as i64 == pid).unwrap_or(false)
                && matches!(o.role().ok(), Some(R::POPUP_MENU | R::MENU));
            if ok {
                self.shown.push(o);
            }
        }
    }

    /// Qt popups announced since listen_popups(true), still showing.
    fn shown_popups(&self) -> Vec<Acc> {
        let mut res: Vec<Acc> = Vec::new();
        for o in &self.shown {
            let ok = (|| -> Result<bool> { Ok(o.states()?.contains(S::SHOWING) && o.child_count()? > 0) })().unwrap_or(false);
            if ok && !res.contains(o) {
                res.push(o.clone());
            }
        }
        res
    }

    /// Read the whole ☰ now, unseen (see the focus-time read).
    fn learn_now(&mut self) {
        self.learn_pending = false;
        self.busy = true;
        self.probe(true);
        if let Err(e) = self.learn_burger() {
            err(format!("AT-SPI: reading the ☰: {e}"));
        }
        self.probe(false);
        self.busy = false;
        self.refreshed = Some(Instant::now());
    }

    /// Populate `self.cache` from `WEB_CACHE` if this process's web menu bar
    /// was already read. Returns true on a cache hit.
    fn restore_web_cache(&mut self) -> bool {
        let Ok(tops) = self.tops() else { return false };
        if tops.is_empty() {
            return false;
        }
        let titles: Vec<String> = tops.iter().map(|(_, l, _)| l.clone()).collect();
        let cache_key = (self.pid, titles);
        let Some(cached) = WEB_CACHE.with(|c| c.borrow().get(&cache_key).cloned()) else {
            return false;
        };
        for (parent, entries) in cached {
            let kids: Vec<Value> = entries.into_iter().map(|(p, mut it)| {
                let nid = self.nid(&p);
                set(&mut it, "id", nid);
                it
            }).collect();
            self.cache.insert(parent, kids);
        }
        true
    }

    /// Pre-read all top-level menus of an HTML <button> web menu bar
    /// (Antigravity) under one invisible ProbeWindow pass using AT-SPI press,
    /// and remember them for the process lifetime so "…" never appears.
    fn learn_web(&mut self) {
        if self.restore_web_cache() {
            return;
        }
        let Ok(tops) = self.tops() else { return };
        if tops.is_empty() {
            return;
        }
        let titles: Vec<String> = tops.iter().map(|(_, l, _)| l.clone()).collect();
        let cache_key = (self.pid, titles);
        let all_buttons = tops.iter().all(|(p, _, _)| {
            self.node(p).is_some_and(|n| n.role().ok() == Some(R::PUSH_BUTTON))
        });
        if !all_buttons {
            return;
        }
        self.busy = true;
        self.probe(true);
        let mut saved: HashMap<Path, Vec<(Path, Value)>> = HashMap::new();
        for (path, _, _) in &tops {
            // Refresh the 3s ProbeWindow deadline before each menu so arbor
            // never thaws mid-loop even if the app is slow to respond.
            self.probe(true);
            if let Some(top) = self.node(path) {
                if self.act(&top) {
                    if let Some(menu) = self.wait(|s| s.page_menu(&top), 8) {
                        let kids = self.read(&menu, path);
                        let entries: Vec<(Path, Value)> = kids.into_iter().filter_map(|it| {
                            let id = it.get("id").and_then(Value::as_i64)?;
                            let p = self.paths.get(&id)?.clone();
                            Some((p, it))
                        }).collect();
                        if !entries.is_empty() {
                            saved.insert(path.clone(), entries);
                        }
                    }
                    if self.page_menu(&top).is_some() {
                        self.act(&top);
                        self.wait(|s| s.page_menu(&top).is_none().then_some(()), 10);
                    }
                }
            }
        }
        self.probe(false);
        self.busy = false;
        if !saved.is_empty() {
            WEB_CACHE.with(|c| { c.borrow_mut().insert(cache_key, saved); });
        }
    }

    /// The user is in the global menu: a read that waited for it runs.
    fn engaged(&mut self) {
        if self.learn_pending && !self.busy && self.alive {
            if self.kind == Some(Kind::Web) {
                self.learn_pending = false;
                self.learn_web();
            } else {
                self.learn_now();
            }
            self.emit();
        }
    }

    /// Click the ☰ and wait for its popup. A button that keeps its own
    /// open/closed state (Claude Desktop's) still thinks it is open after
    /// its menu was closed from outside (ClosePopups): the first click
    /// then only "closes" it, so click again when nothing opened.
    fn open_burger(&mut self) -> Option<Vec<Acc>> {
        let trigger = self.trigger.clone()?;
        if self.reset_burger {
            // We closed its menu from outside last time: one click first to
            // put its state back (it opens nothing).
            self.reset_burger = false;
            self.press(&trigger);
            sleep(0.12);
        }
        for tries in [15, 25] {
            if !self.press(&trigger) {
                return None;
            }
            if let Some(menus) = self.wait(|s| Some(s.popups()).filter(|m| !m.is_empty()), tries) {
                self.burger_open = true;
                return Some(menus);
            }
        }
        None
    }

    /// Open the app's menus down to the container at `path` (a top menu,
    /// then submenus in it); returns its accessible, None on failure. Close
    /// with close_all().
    fn open_chain(&mut self, path: &[i64]) -> Option<Acc> {
        if path.is_empty() {
            return None;
        }
        let (mut menu, rest): (Option<Acc>, Vec<i64>);
        if self.kind == Some(Kind::Burger) {
            let menus = self.open_burger()?;
            menu = menus.into_iter().next();
            rest = if path[0] < 0 { path[1..].to_vec() } else { path.to_vec() };
        } else {
            let top = self.node(&path[..1])?;
            if self.kind == Some(Kind::Web) {
                // Real HTML <button> menu titles (Antigravity) respond to
                // AT-SPI press instantaneously inside Blink without touching
                // the Wayland pointer (never blocked by button-down grabs or
                // mouse motion). Fall back to click-window for mousedown-only
                // web menus (VS Code).
                menu = None;
                if top.role().ok() == Some(R::PUSH_BUTTON) && self.act(&top) {
                    menu = self.wait(|s| s.page_menu(&top), 8);
                }
                if menu.is_none() {
                    for tries in [8, 25] {
                        if !self.press(&top) {
                            return None;
                        }
                        if let Some(m) = self.wait(|s| s.page_menu(&top), tries) {
                            menu = Some(m);
                            break;
                        }
                    }
                }
            } else {
                if !self.press(&top) {
                    return None;
                }
                menu = self.wait(|s| Some(s.popups()).filter(|m| !m.is_empty()), 30).and_then(|m| m.into_iter().next());
            }
            rest = path[1..].to_vec();
        }
        for idx in rest {
            let m = menu.clone()?;
            let c = self.item_child(&m, idx)?;
            if self.kind == Some(Kind::Web) {
                if !self.press(&c) {
                    return None;
                }
                menu = self.wait(|s| s.page_menu(&c), 30);
            } else {
                let n = self.popups().len();
                let label = self.item_label(&c);
                let labels0: Vec<String> = self.items_of(&m).iter().take(4).map(|x| self.item_label(x)).collect();
                if !self.act(&c) {
                    return None;
                }
                let cur = m.clone();
                let menus = self.wait(|s| {
                    let p = s.popups();
                    if p.len() > n {
                        return Some(p);
                    }
                    (s.gtk4 && s.slid(&cur, &label, &labels0)).then(|| vec![cur.clone()])
                }, 30);
                menu = menus.and_then(|m| m.last().cloned());
            }
        }
        menu
    }

    fn close_all(&mut self, path: &[i64]) {
        match self.kind {
            Some(Kind::Web) => {
                if let Some(top) = self.node(&path[..1]) {
                    if self.page_menu(&top).is_some() {
                        if top.role().ok() != Some(R::PUSH_BUTTON) || !self.act(&top) {
                            self.press(&top); // its title again closes it
                        }
                        self.wait(|s| s.page_menu(&top).is_none().then_some(()), 10);
                    }
                }
            }
            Some(Kind::Live) => {
                let top = self.node(&path[..1]);
                if !self.popups().is_empty() {
                    if let Some(top) = top {
                        self.act(&top);
                    }
                }
            }
            _ => {
                if self.burger_open || !self.popups().is_empty() {
                    // Not by asking AT-SPI first: it may not show the popup yet.
                    self.burger_open = false;
                    arbor(&["close-popups", "--id", &self.window.to_string()]);
                    self.reset_burger = self.trigger.as_ref().is_some_and(|t| self.document(t).is_some());
                }
            }
        }
    }

    fn open(&mut self, nid: i64, timers: &mut Timers) {
        if hearth_common::env("HEARTH_OCR_DEBUG").is_some() {
            err(format!("open {nid}: path {:?}, kind {:?}, busy {}, alive {}", self.paths.get(&nid), self.kind, self.busy, self.alive));
        }
        let Some(path) = self.paths.get(&nid).cloned() else { return };
        if !self.alive || self.kind.is_none() {
            return;
        }
        if self.busy {
            // Another read is on: this one after it, never dropped (the
            // menu bar would show the "…" placeholder for good).
            timers.add(0.3, self.serial, Timer::Open(nid));
            return;
        }
        if self.kind == Some(Kind::OcrBar) {
            self.busy = true;
            self.probe(true);
            if path.len() == 1 && (path[0] as usize) < self.ocrbar.as_ref().map(|b| b.titles.len()).unwrap_or(0) {
                self.ocr_read(path[0]);
            }
            self.probe(false);
            self.busy = false;
            self.emit();
            return;
        }
        if self.kind == Some(Kind::Kept) {
            let Some(o) = self.node(&path) else { return };
            // Only a lone unnamed child: a placeholder until the menu first
            // opens (IntelliJ's Swing menus), not its items.
            let placeholder = |o: &Acc| o.child_count().unwrap_or(0) == 1
                && o.child(0).ok().flatten().is_some_and(|c| c.name().unwrap_or_default().is_empty()
                    && c.child_count().unwrap_or(0) <= 1);
            if o.child_count().unwrap_or(0) > 0 && !placeholder(&o) {
                self.emit(); // just read it again (states change)
                return;
            }
            // Never opened yet: open it in the app once (unseen), read, close.
            self.probe(true);
            if !self.act(&o) {
                self.probe(false);
                return;
            }
            self.wait(|_| (o.child_count().unwrap_or(0) > 0 && !placeholder(&o)).then_some(()), 30);
            // Kept: IntelliJ's menus drop their items again once closed.
            if !placeholder(&o) {
                self.read(&o, &path);
            }
            if o.states().map(|s| s.contains(S::EXPANDED)).unwrap_or(false) {
                self.act(&o);
            }
            self.probe(false);
            self.emit();
            return;
        }
        if self.kind == Some(Kind::Burger) && self.bflag("toolbar") {
            self.read_toolbar(); // it's on screen: read it as it is now
            self.emit();
            return;
        }
        if self.kind == Some(Kind::Burger) && self.trigger.as_ref().is_some_and(holds_items) {
            // Its items are there while closed: read them, open nothing.
            self.burger = Some(json_map(json!({"flat": true, "labels": [menu_title(self.trigger.as_ref())]})));
            self.tree_read = true;
            let t = self.trigger.clone().unwrap();
            self.read(&t, &[-1]);
            self.emit();
            return;
        }
        if self.kind == Some(Kind::Burger) {
            if self.cache.contains_key(&path) {
                self.emit(); // at once, from the cache
                // Then read again, unseen (arbor ProbeWindow), so items the
                // app changed (recent files, toggles) show while it's open;
                // at most every 10 s. (A drawer too: it opens in the window,
                // which the probe freezes on screen.)
                if self.since_refreshed() > 10.0 {
                    self.refreshed = Some(Instant::now());
                    self.busy = true;
                    self.probe(true);
                    let r = self.learn_burger();
                    self.probe(false);
                    self.busy = false;
                    if let Err(e) = r {
                        return err(e);
                    }
                    self.emit();
                }
                return;
            }
            if !self.tree_read {
                // The whole ☰ in one look (titles, every submenu), kept on
                // disk; later opens show the cache, then read it again.
                self.busy = true;
                self.probe(true);
                let r = self.learn_burger();
                self.probe(false);
                self.busy = false;
                if let Err(e) = r {
                    return err(e);
                }
                self.refreshed = Some(Instant::now());
                self.emit();
                return;
            }
        }
        if self.kind == Some(Kind::Web) && self.cache.get(&path).is_some_and(|c| !c.is_empty()) {
            self.emit();
            return;
        }
        self.busy = true;
        self.probe(true);
        let r = if path == [-2] {
            self.learn_burger()
        } else {
            if let Some(menu) = self.open_chain(&path) {
                self.read(&menu, &path);
            }
            self.close_all(&path);
            Ok(())
        };
        self.probe(false);
        self.busy = false;
        if let Err(e) = r {
            return err(e);
        }
        self.emit();
    }

    /// arbor ProbeWindow around a read that opens the app's menu: the
    /// screen shows the window frozen as it was, without its popups, and
    /// they don't take the keyboard, so the read is unseen. Kept short:
    /// only while the user is in the global menu, ended as soon as the read
    /// or the click is done. (An older arbor ignores it: the menu flashes.)
    fn probe(&self, on: bool) {
        if self.window != 0 {
            arbor(&["probe-window", "--id", &self.window.to_string(), "--seconds", if on { "3" } else { "0" }]);
        }
    }

    /// Named things the user can press that are showing in the window:
    /// {label: accessible}.
    fn visible_actions(&self) -> IndexMap<String, Acc> {
        const ROLES: &[u32] = &[R::PUSH_BUTTON, R::TOGGLE_BUTTON, R::LIST_ITEM, R::MENU_ITEM, R::PAGE_TAB, R::LINK,
            R::CHECK_BOX, R::RADIO_BUTTON, R::PUSH_BUTTON_MENU, R::SWITCH]; // (GTK 4's switches: settings popovers)
        let mut found: IndexMap<String, Acc> = IndexMap::new();
        let trigger = self.trigger.clone();
        let mut test = |o: &Acc, r: u32| -> Result<bool> {
            if ROLES.contains(&r) && Some(o) != trigger.as_ref() {
                let _ = (|| -> Result<()> {
                    let mut name = o.name()?.trim().to_owned();
                    if name.is_empty() && r == R::LIST_ITEM {
                        name = inner_label(o);
                    }
                    // A GTK 4 menu button is named after everything in its
                    // popover ("Zoom out\nCtrl + Minus 100% Zoom in..."):
                    // its entries are below it, not it.
                    if name.matches('\n').count() > 1 || name.chars().count() > 80 {
                        return Ok(());
                    }
                    if !name.is_empty() && !found.contains_key(&name) && o.states()?.contains(S::SHOWING) {
                        found.insert(name, o.clone());
                    }
                    Ok(())
                })();
            }
            Ok(false)
        };
        // Deep: a GTK 4 popover's entries sit under its menu button, past 14.
        // Into lists too: a GTK 3 popover's rows are a list box (Catfish's ☰).
        let skip: Vec<u32> = SKIP_ROLES.iter().copied().filter(|r| *r != R::LIST && *r != R::LIST_BOX).collect();
        if let Some(f) = &self.frame {
            search(f, &mut test, true, Some(&skip));
        }
        found
    }

    /// The ☰ opened no menu: a drawer or panel (Kirigami's global
    /// drawer). Its items are what became visible when it opened; they're
    /// read as one flat menu and pressed by name later (click_drawer).
    fn learn_drawer(&mut self, before: &IndexMap<String, Acc>) {
        // Already open beside the page: read it as it is (pressing would
        // only fold it away).
        let mut new = self.drawer_items();
        if new.is_empty() {
            new = self.drawer_open_and_read(before);
        }
        if new.is_empty() {
            return;
        }
        self.store_drawer(new.keys().cloned().collect());
    }

    fn drawer_open_and_read(&mut self, before: &IndexMap<String, Acc>) -> IndexMap<String, Acc> {
        let Some(trigger) = self.trigger.clone() else { return IndexMap::new() };
        let mut new = IndexMap::new();
        let mut clicked = false;
        for real in [false, true] {
            // GTK 3's menu buttons take the accessible press, report success
            // and open nothing (a GtkMenu/popover needs a real input event):
            // then a real click through arbor.
            let ok = if real { self.real_click(&trigger, None) } else { self.press(&trigger) };
            if !ok {
                continue;
            }
            clicked = real;
            for _ in 0..12 {
                sleep(0.1);
                new = self.visible_actions().into_iter().filter(|(k, _)| !before.contains_key(k)).collect();
                if !new.is_empty() {
                    sleep(0.25); // the panel's slide-in: let it finish
                    new = self.visible_actions().into_iter().filter(|(k, _)| !before.contains_key(k)).collect();
                    break;
                }
            }
            if !new.is_empty() {
                break;
            }
        }
        if !new.is_empty() {
            // Close it again the way it opened (a popover closes on Escape
            // or a second click; the accessible press may not reach it).
            if clicked { self.real_click(&trigger, None); } else { self.press(&trigger); }
        }
        new
    }

    /// The drawer's entries (KClock: Time, Timers, Stopwatch, Alarms,
    /// Settings; Discover: Home, Installed, Updates, the categories) as
    /// one flat menu, pressed by name later (click_drawer).
    fn store_drawer(&mut self, labels: Vec<String>) {
        self.cache = IndexMap::new();
        let items: Vec<Value> = labels.iter().take(40).enumerate().map(|(i, l)| named_item(self.nid(&[-1, i as i64]), l)).collect();
        let saved: Vec<Value> = items.iter().map(|it| self.saved(it)).collect();
        self.cache.insert(vec![-1], items);
        self.tree_read = true;
        self.burger = Some(json_map(json!({"flat": true, "drawer": true,
            "labels": [menu_title(self.trigger.as_ref())], "exe": self.exe(), "tree": {"-1": saved}})));
        let mut c = load_cache();
        c.insert(self.burger_key(), Value::Object(self.burger.clone().unwrap()));
        save_cache(&c);
    }

    /// Capture pixels per logical pixel (the output's scale).
    fn ocr_scale(&self, size: Option<(usize, usize)>) -> f64 {
        let fw = self.frame.as_ref().and_then(|f| f.extents().ok()).map(|e| e.width).unwrap_or(0);
        match size {
            Some((w, _)) if fw > 0 => w as f64 / fw as f64,
            _ => 1.0,
        }
    }

    /// Where real_click would click `o`: [x, y, geometry flag] or None.
    fn point_of(&self, o: &Acc) -> Option<(f64, f64, bool)> {
        let e = o.extents().ok()?;
        if e.width <= 0 || e.height <= 0 || !showing(o) {
            return None;
        }
        let (x, y) = self.to_surface(o, e.x as f64 + e.width as f64 / 2.0, e.y as f64 + e.height as f64 / 2.0);
        let native = self.document(o).is_none();
        Some((round1(x), round1(y), native && self.toolkit.starts_with("GTK")))
    }

    fn click_point(&self, pt: (f64, f64, bool)) -> bool {
        let (w, xs, ys) = (self.window.to_string(), format!("{:.1}", pt.0), format!("{:.1}", pt.1));
        let mut args = vec!["click-window", "--id", &w, "--x", &xs, "--y", &ys];
        if pt.2 {
            args.push("--geometry");
        }
        arbor(&args)
    }

    /// The ☰ and the other showing buttons with its name (Qt Quick apps
    /// can expose two "Show menu" buttons; one of them opens nothing).
    fn twins(&self) -> Vec<(f64, f64, bool)> {
        let Some(trigger) = self.trigger.clone() else { return vec![] };
        let want = button_menu_name(&name_of(&trigger));
        let mut found = vec![trigger.clone()];
        if !want.is_empty() {
            let mut test = |o: &Acc, r: u32| -> Result<bool> {
                if BUTTON_ROLES.contains(&r) && o != &trigger && button_menu_name(&name_of(o)) == want && showing(o) {
                    found.push(o.clone());
                }
                Ok(false)
            };
            if let Some(f) = &self.frame {
                search(f, &mut test, false, None);
            }
        }
        let mut pts: Vec<(f64, f64)> = Vec::new();
        let mut res = Vec::new();
        for o in &found {
            if let Some(pt) = self.point_of(o) {
                if !pts.contains(&(pt.0, pt.1)) {
                    pts.push((pt.0, pt.1));
                    res.push(pt);
                }
            }
        }
        res.truncate(4);
        res
    }

    fn burger_at(&self) -> Option<(f64, f64, bool)> {
        let at = self.burger().and_then(|b| b.get("at"))?.as_array()?;
        Some((at.first()?.as_f64()?, at.get(1)?.as_f64()?, at.get(2).and_then(Value::as_bool).unwrap_or(false)))
    }

    /// Open the ☰ with a real click and read the popup off a capture of
    /// the window (OCR): one flat menu, each item clicked at where it was
    /// read (click_ocr).
    fn learn_ocr(&mut self) -> bool {
        if self.window == 0 {
            return false;
        }
        let mut ses = match ocr::Session::new(self.window) {
            Ok(s) => s,
            Err(e) => {
                err(format!("ocr menus: {e}"));
                return false;
            }
        };
        let mut found = vec![];
        let mut size = None;
        let mut at = None;
        let Some((before, _)) = ses.rows(None) else { return false };
        let mut pts = self.twins();
        // Last, the ☰ as drawn: GTK 4 reports a header bar's buttons
        // relative to its padded box, (7, 6) px off (What IP, Trayscale),
        // and the click there opened nothing.
        if let Some((x, y)) = ses.drawn_burger() {
            let d = (round1(x), round1(y), true);
            if !pts.iter().any(|q| (q.0 - d.0).abs() < 3.0 && (q.1 - d.1).abs() < 3.0) {
                pts.push(d);
            }
        }
        if let Some(last) = self.burger_at() {
            if pts.iter().any(|q| (q.0, q.1) == (last.0, last.1)) {
                // the one that opened it last time first
                pts.sort_by_key(|q| (q.0, q.1) != (last.0, last.1));
            }
        }
        for pt in pts {
            if !self.click_point(pt) {
                continue;
            }
            sleep(0.6);
            let (f, s) = ses.read_popup(&before);
            found = f;
            size = s;
            if hearth_common::env("HEARTH_OCR_DEBUG").is_some() {
                err(format!("ocr: ☰ at {pt:?}: {found:?}"));
            }
            if !found.is_empty() {
                self.click_point(pt); // closes it again, as a second click would
                at = Some(pt);
                break;
            }
            arbor(&["close-popups", "--id", &self.window.to_string()]);
        }
        drop(ses);
        if found.is_empty() {
            return false;
        }
        let k = self.ocr_scale(size);
        self.cache = IndexMap::new();
        let mut items = Vec::new();
        for (i, (label, sc, (x, y))) in found.into_iter().take(40).enumerate() {
            let mut it = item(self.nid(&[-1, i as i64]), &label);
            set(&mut it, "shortcut", sc);
            set(&mut it, "pos", json!([round1(x / k), round1(y / k)]));
            items.push(it);
        }
        let saved: Vec<Value> = items.iter().map(|it| self.saved(it)).collect();
        self.cache.insert(vec![-1], items);
        self.tree_read = true;
        let at = at.map(|p| json!([p.0, p.1, p.2])).unwrap_or(Value::Null);
        self.burger = Some(json_map(json!({"flat": true, "ocr": true, "at": at,
            "labels": [menu_title(self.trigger.as_ref())], "exe": self.exe(), "tree": {"-1": saved}})));
        let mut c = load_cache();
        c.insert(self.burger_key(), Value::Object(self.burger.clone().unwrap()));
        save_cache(&c);
        true
    }

    /// Open the ☰, check the item is still where it was read (the same
    /// text on that line), click it there.
    fn click_ocr(&mut self, nid: i64) -> bool {
        let it = self.cache.get(&vec![-1]).and_then(|v| v.iter().find(|k| k.get("id").and_then(Value::as_i64) == Some(nid))).cloned();
        if hearth_common::env("HEARTH_OCR_DEBUG").is_some() {
            err(format!("ocr click {nid}: {it:?} window {} at {:?}", self.window, self.burger_at()));
        }
        let Some(it) = it else { return false };
        let Some(pos) = it.get("pos").and_then(Value::as_array).filter(|p| p.len() >= 2) else { return false };
        let (x, y) = (pos[0].as_f64().unwrap_or(0.0), pos[1].as_f64().unwrap_or(0.0));
        if self.window == 0 {
            return false;
        }
        let Ok(mut ses) = ocr::Session::new(self.window) else { return false };
        let at = self.burger_at();
        let trigger = self.trigger.clone();
        let open_it = |me: &Self| match at {
            Some(a) => me.click_point(a),
            None => trigger.as_ref().is_some_and(|t| me.real_click(t, None)),
        };
        if !open_it(self) {
            return false;
        }
        sleep(0.5);
        // Only the item's line is read again: is it there, the same?
        let mut ok = false;
        let label = it.get("label").and_then(Value::as_str).unwrap_or("").to_owned();
        if let Some(p) = ses.shot() {
            match ocr::read_png(&p) {
                Ok(g) => {
                    let k = self.ocr_scale(Some((g.w, g.h)));
                    let bx = (0f64.max((x - 260.0) * k) as usize, 0f64.max((y - 14.0) * k) as usize,
                              (g.w as f64).min((x + 260.0) * k) as usize, (g.h as f64).min((y + 14.0) * k) as usize);
                    match ocr::ocr_rows(&p, Some(bx)) {
                        Ok(rows) => {
                            ok = rows.iter().any(|r| ocr::same_text(&label, &r.text));
                            if hearth_common::env("HEARTH_OCR_DEBUG").is_some() {
                                err(format!("ocr click {label:?} at {x},{y} (x{k:.2}): {ok} {:?}",
                                    rows.iter().map(|r| r.text.clone()).collect::<Vec<_>>()));
                            }
                        }
                        Err(e) => err(format!("ocr menus: {e}")),
                    }
                }
                Err(e) => err(format!("ocr menus: {e}")),
            }
        }
        if !ok {
            open_it(self); // close it: the menu changed
            self.forget_tree();
            return false;
        }
        arbor(&["click-window", "--id", &self.window.to_string(), "--x", &format!("{x:.1}"), "--y", &format!("{y:.1}"), "--geometry"])
    }

    fn drawer_items(&self) -> IndexMap<String, Acc> {
        let mut found = IndexMap::new();
        let Some(frame) = &self.frame else { return found };
        let Ok(kids) = frame.children(30) else { return found };
        for d in kids.into_iter().flatten() {
            let is_dialog = (|| -> Result<bool> { Ok(d.role()? == R::DIALOG && d.states()?.contains(S::SHOWING)) })().unwrap_or(false);
            if !is_dialog {
                continue;
            }
            let mut todo = VecDeque::from([(d, 0)]);
            while let Some((o, depth)) = todo.pop_front() {
                if found.len() >= 40 {
                    break;
                }
                let _ = (|| -> Result<()> {
                    let r = o.role()?;
                    let name = o.name()?.trim().to_owned();
                    if matches!(r, R::PAGE_TAB | R::LIST_ITEM) && !name.is_empty() {
                        if !found.contains_key(&name) && o.states()?.contains(S::SHOWING) {
                            found.insert(name, o.clone());
                        }
                        return Ok(());
                    }
                    if depth < 6 {
                        for c in o.children(80)?.into_iter().flatten() {
                            todo.push_back((c, depth + 1));
                        }
                    }
                    Ok(())
                })();
            }
        }
        found
    }

    /// Open the drawer, press the item called `label`.
    fn click_drawer(&mut self, label: &str) -> bool {
        let before = self.visible_actions();
        if let Some(o) = before.get(label) {
            self.press(o);
            return true;
        }
        let Some(trigger) = self.trigger.clone() else { return false };
        if !self.press(&trigger) {
            return false;
        }
        for _ in 0..15 {
            sleep(0.1);
            let now = self.visible_actions();
            if let Some(o) = now.get(label) {
                sleep(0.2);
                let again = self.visible_actions();
                self.press(again.get(label).unwrap_or(o));
                return true;
            }
        }
        self.press(&trigger);
        false
    }

    fn learn_burger(&mut self) -> Result<()> {
        self.listen_popups(true);
        let r = self.learn_burger_inner();
        self.listen_popups(false);
        r?;
        if self.burger().is_none() && self.trigger.is_some() && self.trigger != self.frame {
            // The ☰ showed nothing readable (elementary Terminal's Settings
            // popover: unnamed zoom and theme buttons). The page's own
            // commands then (its header's New Tab, Find…), as Actions.
            let frame = self.frame.clone().ok_or_else(|| anyhow!("no frame"))?;
            let mut acts = self.page_actions(&frame);
            acts.shift_remove(name_of(self.trigger.as_ref().unwrap()).trim());
            if acts.len() >= 2 {
                self.trigger = self.frame.clone();
                self.read_toolbar();
            }
        }
        Ok(())
    }

    /// Read the whole ☰ in one look: are its items submenus (they
    /// become the menu bar's menus) or commands (one menu), and every
    /// submenu's items (three levels), kept in the cache file with the
    /// app's binary, so the menu bar shows them without opening the ☰ again
    /// (Claude Desktop: each look flashes its menu and takes a second).
    fn learn_burger_inner(&mut self) -> Result<()> {
        static DRAWER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\b(open|show) drawer\b").unwrap());
        let before = self.visible_actions();
        let trigger = self.trigger.clone().ok_or_else(|| anyhow!("no ☰"))?;
        // Kirigami's "Open drawer" opens a panel, never a menu: don't wait
        // for one (6 s).
        let drawer = DRAWER.is_match(&name_of(&trigger));
        let menus = if drawer { None } else { self.open_burger() };
        let Some(menus) = menus else {
            // A popup the toolkit never shows on the bus (Qt Quick's Menu in
            // its own popup window): read it off the screen.
            if !drawer && self.learn_ocr() {
                return Ok(());
            }
            self.learn_drawer(&before);
            return Ok(());
        };
        let root = menus[0].clone();
        let mut labels: Vec<String> = Vec::new();
        let mut subs = 0;
        for c in self.items_of(&root).into_iter().take(60) {
            let r = (|| -> Result<(String, bool)> {
                // (Kept in place, unnamed, when the app hides it: the same
                // rule as the items read below. Spotify keeps a hidden
                // Develop menu in its ☰; named here, it became a menu of the
                // menu bar that did nothing.)
                let st = c.states()?;
                if !st.contains(S::SHOWING) && !st.contains(S::VISIBLE) {
                    return Ok((String::new(), false));
                }
                let mut l = split_shortcut(&c.name()?).0;
                if l.is_empty() {
                    l = labelled_by(&c);
                }
                if l.is_empty() {
                    l = label_texts(&c).into_iter().next().unwrap_or_default();
                }
                let sub = c.role()? == R::MENU || c.states()?.contains(S::HAS_POPUP);
                Ok((l, sub))
            })();
            match r {
                Ok((l, sub)) => {
                    labels.push(l);
                    if sub {
                        subs += 1;
                    }
                }
                Err(_) => labels.push(String::new()),
            }
        }
        let named = labels.iter().filter(|l| !l.is_empty()).count();
        if named == 0 && !self.cache.is_empty() {
            // An empty look (the menu still drawing): keep the last one.
            self.close_all(&[-1]);
            return Ok(());
        }
        let flat = subs < 1.max(named / 2);
        // Read into a fresh cache, then keep what this look missed (a
        // submenu slow to open) from the last one: the menu bar never shows
        // a "…" for a menu it once knew.
        let old = std::mem::take(&mut self.cache);
        let start: Path = if flat { vec![-1] } else { vec![] };
        let mut seen = Vec::new();
        self.read_open(&root, &start, 0, &mut seen, None);
        self.close_all(&[-1]);
        let prev_flat = self.burger().and_then(|b| b.get("flat")).map(|f| truthy(Some(f))).unwrap_or(flat);
        if prev_flat == flat {
            for (p, items) in old {
                if !self.cache.contains_key(&p) && !items.is_empty() {
                    self.cache.insert(p, items);
                }
            }
        }
        self.tree_read = true;
        let labels_v: Value = if named > 0 {
            json!(labels)
        } else {
            self.burger().and_then(|b| b.get("labels")).cloned().unwrap_or_else(|| json!(labels))
        };
        let mut tree = Map::new();
        let entries: Vec<(Path, Vec<Value>)> = self.cache.iter().map(|(p, v)| (p.clone(), v.clone())).collect();
        for (p, items) in entries {
            let key = p.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",");
            tree.insert(key, Value::Array(items.iter().map(|it| self.saved(it)).collect()));
        }
        self.burger = Some(json_map(json!({"flat": flat, "labels": labels_v, "exe": self.exe(), "tree": tree})));
        let mut c = load_cache();
        c.insert(self.burger_key(), Value::Object(self.burger.clone().unwrap()));
        save_cache(&c);
        Ok(())
    }

    /// GTK 4's popover menus open a submenu in place: the same popover
    /// slides to a page whose first item is a header with the submenu's
    /// label (pressing it slides back).
    fn slid(&self, menu: &Acc, label: &str, before: &[String]) -> bool {
        let items = self.items_of(menu);
        !items.is_empty() && self.item_label(&items[0]) == label
            && items.iter().take(4).map(|c| self.item_label(c)).collect::<Vec<_>>() != before
    }

    fn sig(&self, m: &Acc) -> Vec<String> {
        self.items_of(m).iter().take(4).map(name_of).collect()
    }

    /// Read an open menu and, through it, its submenus (opened one after
    /// the other: opening a sibling closes the one before). A submenu counts
    /// as opened once a popup shows that wasn't read yet, by object and by
    /// its first items (Chromium may reuse one, and two submenus can have
    /// the same items: Claude's Go and View > Split View).
    fn read_open(&mut self, menu: &Acc, path: &[i64], level: u32, seen: &mut Vec<(Acc, Vec<String>)>, header: Option<&str>) {
        let s = self.sig(menu);
        seen.push((menu.clone(), s));
        let mut kids = self.read(menu, path);
        if let Some(h) = header {
            // A slid-in GTK 4 page: its first item is the way back, not a
            // command (item indices stay as the page has them).
            kids.retain(|k| {
                let last = k.get("id").and_then(Value::as_i64).and_then(|id| self.paths.get(&id)).and_then(|p| p.last().copied());
                !(last == Some(0) && k.get("label").and_then(Value::as_str) == Some(h))
            });
            self.cache.insert(path.to_vec(), kids.clone());
        }
        if level >= 2 {
            return;
        }
        for it in kids {
            if !truthy(it.get("submenu")) {
                continue;
            }
            let Some(cpath) = it.get("id").and_then(Value::as_i64).and_then(|id| self.paths.get(&id)).cloned() else { continue };
            let Some(c) = self.item_child(menu, *cpath.last().unwrap()) else { continue };
            let label = self.item_label(&c);
            let labels0: Vec<String> = self.items_of(menu).iter().take(4).map(|x| self.item_label(x)).collect();
            let before: Vec<(Acc, Vec<String>)> = self.popups().into_iter().map(|m| { let s = self.sig(&m); (m, s) }).collect();
            let menu_c = menu.clone();
            let test = |s: &mut Self| -> Option<Acc> {
                for m in s.popups().into_iter().rev() {
                    if m == menu_c {
                        if s.gtk4 && s.slid(&menu_c, &label, &labels0) {
                            return Some(menu_c.clone());
                        }
                        continue;
                    }
                    let sm = s.sig(&m);
                    if !before.iter().any(|(o, os)| &m == o && &sm == os) {
                        return Some(m);
                    }
                }
                None
            };
            let mut sub = None;
            for _ in 0..if self.gtk4 { 1 } else { 2 } {
                // once more: it can be slow to open
                if !self.act(&c) {
                    break;
                }
                sub = self.wait(&test, if self.gtk4 { 12 } else { 25 });
                if sub.is_some() {
                    break;
                }
            }
            match sub {
                Some(s) if &s == menu => {
                    self.read_open(menu, &cpath, level + 1, seen, Some(&label));
                    // Slide back to this page for the next submenu.
                    if let Some(back) = self.item_child(menu, 0) {
                        self.act(&back);
                        let m = menu.clone();
                        self.wait(|s| (s.items_of(&m).iter().take(4).map(|x| s.item_label(x)).collect::<Vec<_>>() == labels0).then_some(()), 12);
                    }
                }
                Some(s) => self.read_open(&s, &cpath, level + 1, seen, None),
                None => {}
            }
        }
    }

    fn saved(&self, it: &Value) -> Value {
        let mut it = it.clone();
        let path: Vec<i64> = it.get("id").and_then(Value::as_i64).and_then(|id| self.paths.get(&id)).cloned().unwrap_or_default();
        set(&mut it, "path", path);
        if let Some(m) = it.as_object_mut() {
            m.shift_remove("id");
        }
        set(&mut it, "children", json!([]));
        it
    }

    /// The cached ☰ tree, if it was read from this same app binary.
    fn load_tree(&mut self) {
        let Some(tree) = self.burger().and_then(|b| b.get("tree")).filter(|t| truthy(Some(t))).cloned() else { return };
        if let Value::Object(tree) = tree {
            for (key, items) in tree {
                let path: Path = if key.is_empty() { vec![] } else {
                    key.split(',').map(|x| x.trim().parse().unwrap_or(0)).collect()
                };
                let items: Vec<Value> = items.as_array().cloned().unwrap_or_default().into_iter().map(|mut it| {
                    let p: Path = it.get("path").and_then(Value::as_array)
                        .map(|a| a.iter().filter_map(Value::as_i64).collect()).unwrap_or_default();
                    let id = self.nid(&p);
                    set(&mut it, "id", id);
                    it
                }).collect();
                self.cache.insert(path, items);
            }
        }
        // From another build of the app (an update): shown anyway, read
        // again on the first open.
        self.tree_read = self.burger().and_then(|b| b.get("exe")).and_then(Value::as_str) == Some(self.exe().as_str());
        if !self.tree_read {
            self.refreshed = None;
        }
    }

    /// A click found the cache out of date: read again on the next
    /// open. What's known stays shown (and on disk) until then: never a
    /// "…" in its place.
    fn forget_tree(&mut self) {
        self.refreshed = None;
    }

    fn exe(&self) -> String {
        std::fs::read_link(format!("/proc/{}/exe", self.pid)).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()
    }

    fn click(&mut self, nid: i64) {
        let path = self.paths.get(&nid).cloned();
        if self.kind == Some(Kind::OcrBar) && path.is_some() && !self.busy {
            self.busy = true;
            self.probe(true);
            self.ocr_click(path.as_ref().unwrap());
            self.probe(false);
            self.busy = false;
            return;
        }
        if hearth_common::env("HEARTH_OCR_DEBUG").is_some() {
            err(format!("click {nid}: path {path:?}, kind {:?}, busy {}", self.kind, self.busy));
        }
        let Some(path) = path.filter(|p| !p.is_empty()) else { return };
        let Some(kind) = self.kind else { return };
        if path.len() < 2 && kind != Kind::Kept {
            return;
        }
        if kind == Kind::Kept {
            // (An unnamed item is a closed menu's placeholder, not the item.)
            if let Some(o) = self.node(&path).filter(|o| path.len() < 2 || !o.name().unwrap_or_default().is_empty()) {
                self.act(&o);
                return;
            }
            // Its menu dropped its items once closed (IntelliJ): open the
            // top menu, then the item is there to press.
            if path.len() >= 2 {
                if let Some(top) = self.node(&path[..1]) {
                    self.act(&top);
                    let p2 = path.clone();
                    if let Some(it) = self.wait(|me| me.node(&p2).filter(|o| !o.name().unwrap_or_default().is_empty()), 75) {
                        self.act(&it);
                    }
                }
            }
            return;
        }
        if kind == Kind::Burger && self.trigger.as_ref().is_some_and(holds_items) && path[..1] == [-1] {
            let t = self.trigger.clone().unwrap();
            if let Some(c) = self.item_child(&t, *path.last().unwrap()) {
                self.act(&c); // GTK 3's menu items take the accessible click
            }
            return;
        }
        if self.busy {
            return;
        }
        if kind == Kind::Burger && self.bflag("ocr") {
            self.busy = true;
            self.probe(true);
            self.click_ocr(nid);
            self.probe(false);
            self.busy = false;
            return;
        }
        let parent: Path = path[..path.len() - 1].to_vec();
        if kind == Kind::Burger && self.bflag("drawer") {
            let want = self.cache.get(&parent).and_then(|v| v.iter().find(|k| k.get("id").and_then(Value::as_i64) == Some(nid)))
                .map(|k| match k.get("name").and_then(Value::as_str).filter(|n| !n.is_empty()) {
                    Some(n) => n.to_owned(),
                    None => k.get("label").and_then(Value::as_str).unwrap_or("").to_owned(),
                });
            if let Some(want) = want.filter(|w| !w.is_empty()) {
                self.busy = true;
                self.probe(true);
                if !self.click_drawer(&want) {
                    self.forget_tree();
                }
                self.probe(false);
                self.busy = false;
            }
            return;
        }
        // (Opening the menus down to the item happens unseen; the probe ends
        // right after the press, so what the item does shows at once.)
        self.busy = true;
        self.probe(true);
        let mut want: Option<String> = None;
        for k in self.cache.get(&parent).map(Vec::as_slice).unwrap_or(&[]) {
            if k.get("id").and_then(Value::as_i64) == Some(nid) {
                want = k.get("label").and_then(Value::as_str).map(str::to_owned);
            }
        }
        let menu = self.open_chain(&parent);
        let c = menu.as_ref().and_then(|m| self.item_child(m, *path.last().unwrap()));
        let name = c.as_ref().map(|c| self.item_label(c)).unwrap_or_default();
        if hearth_common::env("HEARTH_OCR_DEBUG").is_some() {
            err(format!("click {nid} path {path:?}: menu {}, item {name:?}, want {want:?}", menu.is_some()));
        }
        match c {
            Some(c) if want.as_ref().is_none_or(|w| *w == name) => {
                if self.toolkit == "AccessKit" {
                    // egui acts on a click only after it has drawn the menu a
                    // frame or two (an immediate click is lost).
                    sleep(0.4);
                }
                if kind == Kind::Web && c.role().ok() == Some(R::PUSH_BUTTON) && self.act(&c) {
                    // Instant DOM click for HTML <button> menu items.
                } else {
                    self.press(&c);
                }
                self.burger_open = false; // choosing an item closes the menu
            }
            _ => {
                self.close_all(&path); // the menu changed since: don't guess
                if kind == Kind::Burger {
                    self.forget_tree();
                }
            }
        }
        self.probe(false);
        self.busy = false;
    }

    // -- a menu bar the app draws itself (DOSBox-X's SDL menu, Nestopia's
    // FLTK one), read off captures of the window: its titles from the top
    // strip; a title's menu read when it opens (a click on the title, the
    // new lines against the window before it); an item chosen by clicking
    // where it was read, after checking that line still says the same.

    fn ocr_click_at(&self, x: f64, y: f64) -> bool {
        arbor(&["click-window", "--id", &self.window.to_string(), "--x", &format!("{x:.1}"), "--y", &format!("{y:.1}"), "--geometry"])
    }

    /// Open title i, read its menu, close it again.
    fn ocr_keys(&self, keys: &str) -> bool {
        // F10 first, the rest once the menu is open: a slow app (Java under
        // load) dropped the Right presses that came before its menu, and
        // every title read as the first one (OmegaT's View as Project).
        let (first, rest) = match keys.split_once(' ') {
            Some((f, r)) if f == "F10" => (f, Some(r)),
            _ => (keys, None),
        };
        let w = self.window.to_string();
        if !arbor(&["send-keys", "--id", &w, "--keys", first]) {
            return false;
        }
        match rest {
            Some(r) => {
                sleep(0.5);
                // One key at a time, each given a moment.
                r.split(' ').all(|k| {
                    let ok = arbor(&["send-keys", "--id", &w, "--keys", k]);
                    sleep(0.12);
                    ok
                })
            }
            None => true,
        }
    }

    /// The keys that open title i's menu from the keyboard: F10 opens the
    /// first menu (Swing, WinForms, GTK, Qt), Right moves along the bar.
    fn ocr_menu_keys(&self, i: i64) -> String {
        // Right skips greyed titles (OmegaT's Edit and Go To with no project).
        let en = self.ocrbar.as_ref().map(|b| b.title_enabled.clone()).unwrap_or_default();
        let rights = (0..i as usize).filter(|&m| en.get(m) != Some(&false)).count();
        std::iter::once("F10".to_owned()).chain((0..rights).map(|_| "Right".to_owned())).collect::<Vec<_>>().join(" ")
    }

    /// Open title i, read its menu, close it again.
    fn ocr_read(&mut self, i: i64) {
        let debug = hearth_common::env("HEARTH_OCR_DEBUG").is_some();
        let Ok(mut ses) = ocr::Session::new(self.window) else { return };
        let Some((before, _)) = ses.rows(None) else { return };
        let Some((x, y)) = self.ocrbar.as_ref().map(|b| b.titles[i as usize].1) else { return };
        let keyboard = self.ocrbar.as_ref().is_some_and(|b| b.keyboard);
        let (mut found, mut size) = (Vec::new(), None);
        if !keyboard {
            if !self.ocr_click_at(x, y) {
                if debug {
                    err(format!("ocr: click on title {i} at ({x}, {y}) failed"));
                }
                return;
            }
            sleep(0.6);
            // Below the title (its row's lower half; the title's highlight
            // isn't part of the menu).
            (found, size) = ses.read_popup_below(&before, Some(y + 10.0), Some(x - 40.0));
            if found.is_empty() {
                // Not drawn yet (a slow app, a busy machine): once more.
                sleep(1.0);
                (found, size) = ses.read_popup_below(&before, Some(y + 10.0), Some(x - 40.0));
            }
        }
        let mut by_keys = false;
        if found.is_empty() {
            // The click opened nothing: Java on X11 ignores a synthetic
            // click on its menu bar (OmegaT's Flatpak) but takes F10.
            if !keyboard {
                self.ocr_keys("Escape");
                sleep(0.3);
            }
            let greyed = self.ocrbar.as_ref().is_some_and(|b| b.title_enabled.get(i as usize) == Some(&false));
            if !greyed && self.ocr_keys(&self.ocr_menu_keys(i)) {
                by_keys = true;
                sleep(0.8);
                (found, size) = ses.read_popup_below(&before, Some(y + 10.0), Some(x - 40.0));
                if found.is_empty() {
                    sleep(1.0);
                    (found, size) = ses.read_popup_below(&before, Some(y + 10.0), Some(x - 40.0));
                }
            }
        }
        let looks = std::mem::take(&mut ses.last_enabled);
        if debug {
            err(format!("ocr: title {i} at ({x}, {y}){}: {found:?} enabled {looks:?}", if by_keys { " by keys" } else { "" }));
        }
        let k = match (size, ocr::window_size(self.window)) {
            (Some((w, _)), Some((ww, _))) if ww != 0.0 => w as f64 / ww,
            _ => 1.0,
        };
        // The bar's own row (its highlighted title is in the changed
        // area) isn't the menu's.
        if let Some(bar) = self.ocrbar.as_mut() {
            let names: HashSet<String> = bar.titles.iter().map(|(t, _)| ocr::norm(t)).collect();
            let (items, enabled): (Vec<ocr::Found>, Vec<bool>) = found.into_iter().enumerate().filter(|(_, (l, _, _))| {
                !names.contains(&ocr::norm(l)) && l.split_whitespace().filter(|w| names.contains(&ocr::norm(w))).count() < 2
            }).map(|(n, (l, sc, (px, py)))| ((l, sc, (px / k, py / k)), looks.get(n).copied().unwrap_or(true))).unzip();
            if by_keys && !items.is_empty() {
                bar.keyboard = true;
            }
            bar.items.insert(i, items);
            bar.enabled.insert(i, enabled);
        }
        if by_keys {
            self.ocr_keys("Escape Escape"); // the menu, then the bar's selection
        } else {
            self.ocr_click_at(x, y); // a second click on the title closes it
        }
    }

    fn ocr_click(&mut self, path: &[i64]) {
        if path.len() != 2 {
            return;
        }
        let (i, j) = (path[0], path[1]);
        let Some(bar) = self.ocrbar.as_ref() else { return };
        if bar.keyboard {
            // Down moves over the enabled items only (Swing skips greyed
            // ones and separators), from none selected; Return chooses.
            let en = bar.enabled.get(&i).cloned().unwrap_or_default();
            let n = bar.items.get(&i).map(Vec::len).unwrap_or(0);
            if j as usize >= n || en.get(j as usize) == Some(&false) {
                return;
            }
            let downs = (0..=j as usize).filter(|&m| en.get(m) != Some(&false)).count();
            let keys = format!("{} {} Return", self.ocr_menu_keys(i), vec!["Down"; downs].join(" "));
            self.ocr_keys(&keys);
            return;
        }
        let Some((label, _, (ix, iy))) = bar.items.get(&i).and_then(|its| its.get(j as usize)).cloned() else { return };
        let Some((x, y)) = bar.titles.get(i as usize).map(|t| t.1) else { return };
        let Ok(mut ses) = ocr::Session::new(self.window) else { return };
        if !self.ocr_click_at(x, y) {
            return;
        }
        sleep(0.5);
        let mut ok = false;
        if let Some(p) = ses.shot() {
            if let Ok(g) = ocr::read_png(&p) {
                let k = match ocr::window_size(self.window) {
                    Some((ww, _)) if ww != 0.0 => g.w as f64 / ww,
                    _ => 1.0,
                };
                let bx = (0f64.max((ix - 260.0) * k) as usize, 0f64.max((iy - 14.0) * k) as usize,
                          (g.w as f64).min((ix + 260.0) * k) as usize, (g.h as f64).min((iy + 14.0) * k) as usize);
                ok = ocr::ocr_rows(&p, Some(bx)).unwrap_or_default().iter().any(|r| ocr::same_text(&label, &r.text));
            }
        }
        if !ok {
            self.ocr_click_at(x, y); // the menu changed: close it, read it again next time
            if let Some(b) = self.ocrbar.as_mut() {
                b.items.remove(&i);
            }
            return;
        }
        self.ocr_click_at(ix, iy);
    }
}

fn round1(x: f64) -> f64 {
    (x * 10.0).round() / 10.0
}

fn json_map(v: Value) -> Map<String, Value> {
    match v { Value::Object(m) => m, _ => Map::new() }
}

/// Titles that open something. Enpass keeps a hidden Qt menu bar of empty
/// shells (File… Help, each a childless "menu bar" with no action): shown,
/// every title opened onto the "…" placeholder.
fn has_titles(mb: &Acc) -> bool {
    (|| -> Result<bool> {
        let n = mb.child_count()?;
        for i in 0..n.min(30) {
            let Some(c) = mb.child(i)? else { continue };
            if is_title(&c.name()?) && openable(&c) {
                return Ok(true);
            }
        }
        Ok(false)
    })().unwrap_or(false)
}

/// A menu, a menu item, something with children or with an action.
/// Unknown (an error asking): openable, as before.
fn openable(o: &Acc) -> bool {
    (|| -> Result<bool> {
        let r = o.role()?;
        if r == R::MENU || r == R::MENU_ITEM || o.child_count()? > 0 {
            return Ok(true);
        }
        Ok(o.n_actions().unwrap_or(0) > 0)
    })().unwrap_or(true)
}

/// A container whose children are mostly titled menus, one of them a
/// standard title (File, Edit, View...): a menu bar in all but role.
fn is_menu_row(o: &Acc, r: u32) -> bool {
    if matches!(r, R::MENU | R::MENU_BAR | R::MENU_ITEM) {
        return false;
    }
    let menus = (|| -> Result<Option<(usize, Vec<String>)>> {
        let n = o.child_count()?;
        if !(3..=30).contains(&n) {
            return Ok(None);
        }
        let mut names = Vec::new();
        for c in o.children(n as usize)?.into_iter().flatten() {
            if c.role()? == R::MENU {
                let nm = c.name()?;
                if is_title(&nm) {
                    names.push(nm);
                }
            }
        }
        Ok(Some((n as usize, names)))
    })();
    let Ok(Some((n, names))) = menus else { return false };
    let std = names.iter().any(|x| STD_TITLES.contains(&x.trim().to_lowercase().replace('_', "").as_str()));
    names.len() >= 3 && names.len() * 2 >= n && std
}

/// A menu bar of buttons: a "menu" container (not inside another
/// menu) of mostly titled buttons, one a standard title (File, Edit,
/// View...). AccessKit's egui menu bar looks like this.
fn is_button_menu_row(o: &Acc, r: u32) -> bool {
    if r != R::MENU {
        return false;
    }
    let btns = (|| -> Result<Option<(usize, Vec<String>)>> {
        if let Some(p) = o.parent()? {
            if matches!(p.role()?, R::MENU | R::MENU_ITEM | R::PUSH_BUTTON) {
                return Ok(None);
            }
        }
        let n = o.child_count()?;
        if !(3..=30).contains(&n) {
            return Ok(None);
        }
        let mut names = Vec::new();
        for c in o.children(n as usize)?.into_iter().flatten() {
            if c.role()? == R::PUSH_BUTTON {
                let nm = c.name()?;
                if is_title(&nm) {
                    names.push(nm);
                }
            }
        }
        Ok(Some((n as usize, names)))
    })();
    let Ok(Some((n, names))) = btns else { return false };
    let std = names.iter().any(|x| STD_TITLES.contains(&x.trim().to_lowercase().as_str()));
    names.len() >= 3 && names.len() * 2 >= n && std
}

// ---------------------------------------------------------------- commands

/// Unwrap a title button directly or inside a single-button section/panel
/// wrapper (HTML custom menu bars where each menu button sits in its own <div>).
fn unwrap_title_btn(o: &Acc) -> Option<Acc> {
    let r = o.role().ok()?;
    if r == R::PUSH_BUTTON {
        return Some(o.clone());
    }
    if matches!(r, R::SECTION | R::PANEL) {
        let n = o.child_count().ok()?;
        if (1..=2).contains(&n) {
            if let Ok(Some(c)) = o.child(0) {
                if c.role().ok() == Some(R::PUSH_BUTTON) {
                    return Some(c);
                }
            }
        }
    }
    None
}

/// A custom HTML/React top menu bar inside a web document (Antigravity):
/// a section/panel container near the top of the window whose children are
/// titled buttons (or single-button section wrappers) on one horizontal row,
/// with at least one standard menu title (View, Window, File, Edit, Help...).
fn is_web_button_menu_row(o: &Acc, r: u32) -> bool {
    if !matches!(r, R::SECTION | R::PANEL) {
        return false;
    }
    let btns = (|| -> Result<Option<(usize, Vec<String>)>> {
        let n = o.child_count()?;
        if !(3..=12).contains(&n) {
            return Ok(None);
        }
        let mut names = Vec::new();
        let mut ys = Vec::new();
        for c in o.children(n as usize)?.into_iter().flatten() {
            if let Some(btn) = unwrap_title_btn(&c) {
                if !btn.states()?.contains(S::SHOWING) {
                    continue;
                }
                let nm = btn.name()?;
                if is_title(&nm) {
                    if let Ok(e) = btn.extents() {
                        if e.y >= 0 && e.y < 100 && e.height > 8 && e.height < 60 {
                            ys.push(e.y);
                            names.push(nm);
                        }
                    }
                }
            }
        }
        if ys.len() < 3 {
            return Ok(None);
        }
        let min_y = *ys.iter().min().unwrap();
        let max_y = *ys.iter().max().unwrap();
        if max_y - min_y > 12 {
            return Ok(None);
        }
        Ok(Some((n as usize, names)))
    })();
    let Ok(Some((n, names))) = btns else { return false };
    let std = names.iter().any(|x| STD_TITLES.contains(&x.trim().to_lowercase().replace('_', "").as_str()));
    names.len() >= 3 && names.len() * 2 >= n && std
}

struct Timers(Vec<(Instant, u64, Timer)>);

impl Timers {
    fn add(&mut self, delay: f64, serial: u64, t: Timer) {
        self.0.push((Instant::now() + Duration::from_secs_f64(delay.max(0.0)), serial, t));
    }
}

fn int_of(v: Option<&Value>) -> i64 {
    crate::util::as_int(v).unwrap_or(0)
}

struct State {
    current: Option<AtspiMenu>,
    timers: Timers,
    serial: u64,
}

fn handle(st: &mut State, line: &str) {
    let Ok(c) = serde_json::from_str::<Value>(line) else { return };
    let cmd = c.get("cmd").and_then(Value::as_str).unwrap_or("");
    let s = |k: &str| c.get(k).and_then(Value::as_str).unwrap_or("").to_owned();
    match cmd {
        "watch" => {
            if let Some(cur) = st.current.as_mut() {
                if cur.key == s("key") && cur.kind.is_some() {
                    cur.emit();
                    return;
                }
                cur.alive = false;
            }
            st.serial += 1;
            st.current = Some(AtspiMenu::new(st.serial, s("key"), s("title"), int_of(c.get("pid")), int_of(c.get("window")), &mut st.timers));
        }
        "unwatch" => {
            if let Some(cur) = st.current.as_mut() {
                cur.alive = false;
            }
            st.current = None;
        }
        "open" if st.current.is_some() => {
            if let Some(id) = crate::util::as_int(c.get("id")) {
                let State { current, timers, .. } = &mut *st;
                current.as_mut().unwrap().open(id, timers);
            } else {
                err("'id'");
            }
        }
        "click" if st.current.is_some() => {
            if let Some(id) = crate::util::as_int(c.get("id")) {
                st.current.as_mut().unwrap().click(id);
            } else {
                err("'id'");
            }
        }
        "engaged" => {
            ENGAGED.set(truthy(c.get("on")));
            if ENGAGED.get() {
                if let Some(cur) = st.current.as_mut() {
                    cur.engaged();
                }
            }
        }
        _ => {}
    }
}

pub fn main(_args: Vec<String>) -> anyhow::Result<i32> {
    // Go when hearth-appmenu goes, even if stuck in a call.
    unsafe {
        libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
    }
    // stdin on a thread of its own; commands and the retry timers are
    // served here, one at a time.
    let (tx, rx) = mpsc::channel::<Option<String>>();
    std::thread::spawn(move || {
        let stdin = std::io::stdin();
        let mut lock = stdin.lock();
        let mut buf = Vec::new();
        loop {
            buf.clear();
            match lock.read_until(b'\n', &mut buf) {
                Ok(0) | Err(_) => break,
                Ok(_) if buf.last() == Some(&b'\n') => {
                    if tx.send(Some(String::from_utf8_lossy(&buf[..buf.len() - 1]).into_owned())).is_err() {
                        return;
                    }
                }
                Ok(_) => break, // (a last line without its newline is never handled)
            }
        }
        let _ = tx.send(None);
    });
    let mut st = State { current: None, timers: Timers(vec![]), serial: 0 };
    loop {
        let now = Instant::now();
        let due: Vec<(u64, Timer)> = st.timers.0.iter().filter(|t| t.0 <= now).map(|t| (t.1, t.2)).collect();
        st.timers.0.retain(|t| t.0 > now);
        for (serial, t) in due {
            guarded(|| {
                let State { current, timers, .. } = &mut st;
                if let Some(cur) = current.as_mut().filter(|c| c.serial == serial) {
                    match t {
                        Timer::Find(a) => cur.find(a, timers),
                        Timer::TryOcr(a, u) => cur.try_ocr_bar(a, u, timers),
                        Timer::Open(nid) => cur.open(nid, timers),
                    }
                }
            });
        }
        let wait = st.timers.0.iter().map(|t| t.0).min().map(|t| t.saturating_duration_since(Instant::now()));
        let msg = match wait {
            Some(w) => match rx.recv_timeout(w) {
                Ok(m) => m,
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(mpsc::RecvTimeoutError::Disconnected) => None,
            },
            None => rx.recv().ok().flatten(),
        };
        let Some(line) = msg else { return Ok(0) };
        guarded(|| handle(&mut st, &line));
    }
}

/// A command or timer that fails is reported, not the end of the reader.
fn guarded(f: impl FnOnce()) {
    if let Err(p) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        let msg = p.downcast_ref::<String>().cloned()
            .or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_else(|| "panic".into());
        err(msg);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcuts_in_labels() {
        assert_eq!(split_shortcut("Save As... Ctrl+Shift+S"), ("Save As...".into(), "Ctrl+Shift+S".into()));
        assert_eq!(split_shortcut("Open Folder... [Ctrl+K Ctrl+O]"), ("Open Folder...".into(), "Ctrl+K, Ctrl+O".into()));
        assert_eq!(split_shortcut("Next Tab Ctrl+Right Arrow"), ("Next Tab".into(), "Ctrl+Right".into()));
        assert_eq!(split_shortcut("Scroll Page Down"), ("Scroll Page Down".into(), "".into()));
        assert_eq!(split_shortcut("Play Space"), ("Play".into(), "Space".into()));
        assert_eq!(split_shortcut("Lock Super+L"), ("Lock".into(), "Meta+L".into()));
        assert_eq!(split_shortcut("Quit"), ("Quit".into(), "".into()));
    }

    #[test]
    fn accel_texts() {
        assert_eq!(gtk_accel_text("Control+?"), "Ctrl+?");
        assert_eq!(gtk_accel_text("Control++"), "Ctrl++");
        assert_eq!(gtk_accel_text("<Primary>q"), "Ctrl+Q");
        assert_eq!(gtk_accel_text("Shift+Control+z"), "Shift+Ctrl+Z");
        assert_eq!(gtk_accel_text("+"), "+");
    }

    #[test]
    fn titles() {
        assert_eq!(button_menu_name("Main menu (F10)"), "main menu");
        assert_eq!(button_menu_name("Settings\nCtrl + G"), "settings");
        assert_eq!(button_menu_name("Menu Alt+M"), "menu");
        assert_eq!(title_case("main menu"), "Main Menu");
        assert_eq!(title_case("help & about"), "Help & About");
        assert_eq!(cap_first("x"), "X");
    }

    #[test]
    fn named_items() {
        let it = named_item(4, "Zoom out\nCtrl + Minus");
        assert_eq!(it["label"], "Zoom out");
        assert_eq!(it["shortcut"], "Ctrl+Minus");
        assert_eq!(it["name"], "Zoom out\nCtrl + Minus");
        let it = named_item(5, "Save Ctrl+S");
        assert_eq!((it["label"].as_str(), it["shortcut"].as_str()), (Some("Save"), Some("Ctrl+S")));
    }
}
