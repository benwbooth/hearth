//! Menus for windows that export none of their own, or added to what they
//! export: menu modules (menus/*.yaml), a media player's Playback (MPRIS),
//! the commands of a GTK app's shortcuts window, an Electron app's menu
//! template.

use super::X11Window;
use super::menus::{ActionGroup, GroupOwner, json_of, v_bool};
use super::rt::{self, Rule};
use crate::util::{ancestors, err, flatpak_proxies, gtk_accel_text, item, out, separator, set, submenu, truthy};
use indexmap::IndexMap;
use regex::Regex;
use serde_json::{Map, Value as J, json};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::sync::LazyLock;
use std::time::Duration;
use zbus::zvariant::OwnedValue;

/// `arbor msg action send-keys` to the window, after hearth's menu has
/// closed and given the keyboard back.
pub fn send_keys_later(window: i64, keys: String) {
    rt::later(120, move || {
        let _ = hearth_common::arbor::action("SendKeys", serde_json::json!({"id": window, "keys": keys}));
    });
}

// ---------------------------------------------------------------- modules

// Menu modules (menu-survey/MODULES.md): declarative menus for apps that
// export none, from hearth's catalog (share/hearth/menus) and the user's
// ~/.config/hearth/menus (which wins, file by file). Data only: the action
// kinds below are all a module can do, each aimed at the focused window.

const MODULE_SCHEMA: &str = "hearth-menu-module/1";
const ACTION_KINDS: &[&str] = &["keys", "gtk_action", "open_help"];
const ITEM_KEYS: &[&str] = &["id", "label", "shortcut", "do", "enabled", "checked", "items", "separator", "place", "safe", "names"];

/// hearth's own menus folder: share/hearth/menus next to the helpers
/// folder this was started from (the link's folder, not the binary's),
/// or the checkout's menus/ when run from helpers-rs/target.
pub fn catalog_dir() -> PathBuf {
    static DIR: LazyLock<PathBuf> = LazyLock::new(|| {
        let mut dirs: Vec<PathBuf> = Vec::new();
        let argv0 = std::env::args().next().unwrap_or_default();
        if argv0.contains('/') {
            if let Some(d) = Path::new(&argv0).parent() {
                dirs.push(d.to_owned());
            }
        } else if let Some(path) = std::env::var_os("PATH") {
            if let Some(d) = std::env::split_paths(&path).find(|d| d.join(&argv0).exists()) {
                dirs.push(d);
            }
        }
        if let Ok(exe) = std::env::current_exe() {
            if let Some(d) = exe.parent() {
                dirs.push(d.to_owned());
            }
        }
        // (And any helpers folder on PATH: a wrapper may have renamed argv[0].)
        if let Some(path) = std::env::var_os("PATH") {
            dirs.extend(std::env::split_paths(&path).filter(|d| d.join("hearth-appmenu").exists()));
        }
        let cands: Vec<PathBuf> = dirs.iter().flat_map(|d| [d.join("../menus"), d.join("../../../menus")]).collect();
        let pick = cands.iter().find(|c| c.is_dir()).cloned().or_else(|| cands.first().cloned()).unwrap_or_else(|| "menus".into());
        normpath(&pick)
    });
    DIR.clone()
}

fn normpath(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            std::path::Component::ParentDir => { out.pop(); }
            std::path::Component::CurDir => {}
            c => out.push(c),
        }
    }
    out
}

fn module_dirs() -> Vec<PathBuf> {
    vec![catalog_dir(), hearth_common::config_home().join("hearth").join("menus")]
}

fn module_files() -> IndexMap<String, PathBuf> {
    let mut files = IndexMap::new();
    for d in module_dirs() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        let mut names: Vec<String> = rd.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        names.sort();
        for f in names {
            if f.ends_with(".yaml") || f.ends_with(".yml") || f.ends_with(".json") {
                let stem = f.rsplit_once('.').map(|x| x.0).unwrap_or(&f).to_owned();
                files.insert(stem, d.join(&f)); // later dirs win
            }
        }
    }
    files
}

fn pyrepr(v: &J) -> String {
    let s = v.to_string();
    s.chars().take(200).collect()
}

fn check_items(items: &J, depth: u32) -> Result<(), String> {
    let Some(list) = items.as_array().filter(|_| depth <= 4) else {
        return Err("items must be a list (at most 4 levels)".into());
    };
    for it in list {
        if it == "separator" || (it.is_object() && truthy(it.get("separator"))) {
            continue;
        }
        let Some(label) = it.get("label").and_then(J::as_str).filter(|_| it.is_object()) else {
            return Err(format!("item without a label: {}", pyrepr(it)).chars().take(200).collect());
        };
        let mut bad: Vec<&String> = it.as_object().unwrap().keys().filter(|k| !ITEM_KEYS.contains(&k.as_str())).collect();
        if !bad.is_empty() {
            bad.sort();
            return Err(format!("unknown item keys {bad:?} in {label:?}"));
        }
        if let Some(sub) = it.get("items") {
            check_items(sub, depth + 1)?;
        } else {
            let d = it.get("do").and_then(J::as_object);
            let Some((kind, arg)) = d.filter(|d| d.len() == 1).and_then(|d| d.iter().next()).filter(|(k, _)| ACTION_KINDS.contains(&k.as_str())) else {
                return Err(format!("{label:?}: 'do' must be one of {ACTION_KINDS:?}"));
            };
            let Some(arg) = arg.as_str().filter(|a| a.chars().count() <= 200) else {
                return Err(format!("{label:?}: bad {kind} argument"));
            };
            if kind == "open_help" && !arg.starts_with("https://") {
                return Err(format!("{label:?}: open_help takes an https:// URL"));
            }
        }
    }
    Ok(())
}

pub fn load_module(path: &Path) -> Result<J, String> {
    let meta = std::fs::metadata(path).map_err(|e| e.to_string())?;
    if meta.len() > 256 * 1024 {
        return Err("module over 256 KB".into());
    }
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let m: J = if path.extension().is_some_and(|e| e == "json") {
        serde_json::from_str(&text).map_err(|e| e.to_string())?
    } else {
        serde_yaml::from_str(&text).map_err(|e| e.to_string())?
    };
    if m.get("schema").and_then(J::as_str) != Some(MODULE_SCHEMA) {
        return Err(format!("not a {MODULE_SCHEMA} file"));
    }
    let Some(menus) = m.get("menus").and_then(J::as_array) else { return Err("no menus".into()) };
    for menu in menus {
        if menu.get("title").and_then(J::as_str).is_none() {
            return Err("a menu needs a title".into());
        }
        check_items(menu.get("items").unwrap_or(&json!([])), 0)?;
    }
    Ok(m)
}

/// An app id as modules match it: case-insensitive, without .desktop,
/// and without Nix's wrapper renaming (Tk/X11 apps take their class from
/// the program name: ".xmaxima-wrapped").
pub fn module_key(s: &str) -> String {
    static VER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[-_ ]v?\d+(\.\d+)+$").unwrap());
    let mut s = s.to_lowercase();
    if let Some(x) = s.strip_suffix(".desktop") {
        s = x.to_owned();
    }
    if s.starts_with('.') && s.ends_with("-wrapped") {
        s = s[1..s.len() - "-wrapped".len()].to_owned();
    }
    // A version in the class (Ardour's "Ardour-9.7.0").
    VER.replace(&s, "").into_owned()
}

type Found = (Rc<J>, String);

thread_local! {
    static MODULES: RefCell<(Option<Vec<(String, PathBuf, u128)>>, HashMap<String, Found>)> = RefCell::new((None, HashMap::new()));
}

/// The module whose app.match names this app id (or desktop/flatpak
/// id), reloading the catalog when a file changed.
pub fn module_for(app_id: &str) -> Option<Found> {
    if app_id.is_empty() {
        return None;
    }
    let files = module_files();
    let mut stamp: Vec<(String, PathBuf, u128)> = files.iter().filter_map(|(k, v)| {
        let t = std::fs::metadata(v).and_then(|m| m.modified()).ok()?;
        Some((k.clone(), v.clone(), t.duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0)))
    }).collect();
    stamp.sort();
    MODULES.with(|m| {
        let mut m = m.borrow_mut();
        if m.0.as_ref() != Some(&stamp) {
            let mut by_key = HashMap::new();
            for (name, path) in &files {
                let module = match load_module(path) {
                    Ok(x) => Rc::new(x),
                    Err(e) => {
                        // a broken module must not take the menu bar down
                        err(format!("menu module {}: {e}", path.display()));
                        continue;
                    }
                };
                let mut keys = vec![name.clone()];
                if let Some(mt) = module.get("app").and_then(|a| a.get("match")).filter(|x| x.is_object()) {
                    for k in ["app_id", "desktop", "flatpak"] {
                        let v = mt.get(k).filter(|v| truthy(Some(v)));
                        match v {
                            Some(J::Array(a)) => keys.extend(a.iter().map(jstr)),
                            Some(v) => keys.push(jstr(v)),
                            None => {}
                        }
                    }
                }
                let p = path.to_string_lossy().into_owned();
                for k in keys {
                    by_key.insert(module_key(&k), (module.clone(), p.clone()));
                }
            }
            *m = (Some(stamp), by_key);
        }
        m.1.get(&module_key(app_id)).cloned()
    })
}

fn jstr(v: &J) -> String {
    match v { J::String(s) => s.clone(), v => v.to_string() }
}

/// The module named like the window's program, for windows that report
/// no usable id (FLTK's ZynAddSubFX sets no WM_CLASS).
pub fn module_for_pid(pid: i64) -> Option<Found> {
    let exe = std::fs::read_link(format!("/proc/{pid}/exe")).ok()?;
    module_for(&exe.file_name()?.to_string_lossy())
}

/// A window's menus from its module. Items act on that window only:
/// keys through arbor (SendKeys: the window is focused, the chord goes
/// straight to it), GTK actions over org.gtk.Actions on the window's own
/// bus name, help pages in the browser. Enabled/checked states follow the
/// app's GTK actions where the module names one (live: Changed signals).
pub struct ModuleMenu {
    pub key: String,
    module: Rc<J>,
    pub path: String,
    window: i64,
    alive: bool,
    groups: IndexMap<String, ActionGroup>,
    actions: HashMap<i64, (String, String)>,
}

const MOD_FIRST_ID: i64 = -5000;

impl GroupOwner for ModuleMenu {
    fn group(&mut self, key: &str) -> Option<&mut ActionGroup> {
        self.groups.get_mut(key)
    }
    fn rebuild(me: &Rc<RefCell<Self>>) {
        me.borrow_mut().rebuild()
    }
}

impl ModuleMenu {
    pub fn new(key: &str, module: Rc<J>, path: &str, window: i64, gtk: Option<(String, String, String)>) -> Rc<RefCell<ModuleMenu>> {
        let me = Rc::new(RefCell::new(ModuleMenu {
            key: key.into(), module, path: path.into(), window, alive: true, groups: IndexMap::new(), actions: HashMap::new(),
        }));
        let (gbus, gapp, gwin) = gtk.unwrap_or_default();
        for (prefix, p) in [("app", gapp), ("win", gwin)] {
            if !gbus.is_empty() && !p.is_empty() {
                match ActionGroup::new(&me, prefix, &gbus, &p) {
                    Ok(g) => { me.borrow_mut().groups.insert(prefix.into(), g); }
                    Err(e) => err(e),
                }
            }
        }
        me.borrow_mut().rebuild();
        me
    }

    pub fn request(&self) -> J {
        json!({"cmd": "watch", "key": self.key, "kind": "module", "path": self.path})
    }

    fn state(&self, name: &str) -> Option<&super::menus::Action> {
        let (prefix, act) = name.split_once('.').unwrap_or((name, ""));
        self.groups.get(prefix)?.actions.get(act)
    }

    fn convert(&mut self, items: &[J], counter: &mut i64) -> Vec<J> {
        let mut res = Vec::new();
        for it in items {
            if it == "separator" || (it.is_object() && truthy(it.get("separator"))) {
                res.push(separator(*counter));
                *counter -= 1;
                continue;
            }
            let nid = *counter;
            *counter -= 1;
            let mut x = item(nid, it.get("label").and_then(J::as_str).unwrap_or(""));
            set(&mut x, "shortcut", it.get("shortcut").cloned().unwrap_or(json!("")));
            if let Some(sub) = it.get("items") {
                set(&mut x, "submenu", true);
                let kids = self.convert(sub.as_array().map(Vec::as_slice).unwrap_or(&[]), counter);
                set(&mut x, "children", kids);
            } else if let Some((kind, arg)) = it.get("do").and_then(J::as_object).and_then(|d| d.iter().next()) {
                let arg = arg.as_str().unwrap_or("").to_owned();
                self.actions.insert(nid, (kind.clone(), arg.clone()));
                if kind == "gtk_action" {
                    if let Some(st) = self.state(&arg) {
                        let (en, checked) = (st.enabled, st.state.first().map(|s| v_bool(s)));
                        set(&mut x, "enabled", en);
                        if let Some(c) = checked {
                            // a stateful action: a checkmark
                            set(&mut x, "toggleType", "checkmark");
                            set(&mut x, "toggleState", if c { 1 } else { 0 });
                        }
                    } else if !self.groups.is_empty() {
                        set(&mut x, "enabled", false); // the app doesn't have it (any more)
                    }
                }
            }
            res.push(x);
        }
        res
    }

    pub fn rebuild(&mut self) {
        if !self.alive {
            return;
        }
        self.actions = HashMap::new();
        let mut counter = MOD_FIRST_ID;
        let module = self.module.clone();
        let mut tops = Vec::new();
        for menu in module.get("menus").and_then(J::as_array).map(Vec::as_slice).unwrap_or(&[]) {
            let nid = counter;
            counter -= 1;
            let kids = self.convert(menu.get("items").and_then(J::as_array).map(Vec::as_slice).unwrap_or(&[]), &mut counter);
            tops.push(submenu(nid, menu.get("title").and_then(J::as_str).unwrap_or(""), kids));
        }
        let mut root = item(0, "");
        set(&mut root, "children", tops);
        out(&json!({"type": "menu", "key": self.key, "source": "module", "menu": root}));
    }

    pub fn click(&self, nid: i64) {
        let Some((kind, arg)) = self.actions.get(&nid) else { return };
        match kind.as_str() {
            "keys" if self.window != 0 => send_keys_later(self.window, arg.clone()),
            "gtk_action" => {
                let (prefix, act) = arg.split_once('.').unwrap_or((arg, ""));
                if let Some(g) = self.groups.get(prefix) {
                    g.activate(act, None);
                }
            }
            "open_help" => { let _ = hearth_common::apps::open(arg); }
            _ => {}
        }
    }

    pub fn stop(&mut self) {
        self.alive = false;
        for g in self.groups.values() {
            g.stop();
        }
    }
}

// ---------------------------------------------------------------- MPRIS

/// A name compared loosely: lower case, letters and digits only.
fn norm_name(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(|c| c.to_lowercase()).collect()
}

pub fn pid_of(service: &str) -> i64 {
    rt::call_sync("org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus", "GetConnectionUnixProcessID",
                  (service.to_owned(),), Duration::from_secs(2))
        .and_then(|m| m.body().deserialize::<u32>()).map(|p| p as i64).unwrap_or(0)
}

const MPRIS_ROOT: &str = "org.mpris.MediaPlayer2";
const MPRIS_PLAYER: &str = "org.mpris.MediaPlayer2.Player";
const MPRIS_PATH: &str = "/org/mpris/MediaPlayer2";
const MPRIS_FIRST_ID: i64 = -6000;

#[derive(Clone, Debug)]
pub enum MprisAct {
    Call(&'static str),
    Set(&'static str, J),
}

/// A Playback menu for any media player: the window's process (or a
/// parent/child, or its Flatpak sandbox's D-Bus proxy) owns an
/// org.mpris.MediaPlayer2.* name. Built from the player's own properties
/// (Can*, PlaybackStatus, Shuffle, LoopStatus), kept live through
/// PropertiesChanged, and found again when a player appears or leaves
/// (a browser starts playing). Sent as an extra top-level menu
/// ("extramenus"), next to whatever else the window has.
pub struct Mpris {
    pid: i64,
    // The window's app id and title: an X11 window whose pid is
    // xwayland-satellite's (its client set a _NET_WM_PID from another pid
    // namespace: AppImages under appimage-run) has its player found by name.
    names: Vec<String>,
    alive: bool,
    sink: Weak<RefCell<X11Window>>,
    name: Option<String>,
    props: Map<String, J>,
    matches: Vec<u64>,
    pub ids: HashMap<i64, MprisAct>,
    sent: Option<Vec<J>>,
    owner_match: u64,
}

impl Mpris {
    pub fn new(pid: i64, appid: &str, title: &str, sink: Weak<RefCell<X11Window>>) -> Rc<RefCell<Mpris>> {
        let words: Vec<&str> = title.split_whitespace().collect();
        let mut raw = vec![
            appid.to_owned(),
            appid.strip_suffix(".bin").unwrap_or(appid).to_owned(),
            appid.rsplit('.').next().unwrap_or("").to_owned(),
            title.to_owned(),
        ];
        if let Some(w0) = words.first() {
            raw.push((*w0).to_owned());
        }
        if words.len() >= 2 {
            raw.push(format!("{}{}", words[0], words[1]));
        }
        let mut names: Vec<String> = Vec::new();
        for s in raw {
            let n = norm_name(&s);
            if n.len() >= 3 && !names.contains(&n) {
                names.push(n);
            }
        }
        let me = Rc::new_cyclic(|w: &Weak<RefCell<Mpris>>| {
            let w = w.clone();
            let owner_match = rt::subscribe(Rule::new("org.freedesktop.DBus", "NameOwnerChanged"), move |m| {
                let Some(me) = w.upgrade() else { return };
                let body = m.body();
                let Ok((name, _, _)) = body.deserialize::<(String, String, String)>() else { return };
                if name.starts_with(&format!("{MPRIS_ROOT}.")) && me.borrow().alive {
                    let w = Rc::downgrade(&me);
                    rt::later(200, move || { if let Some(m) = w.upgrade() { Mpris::find(&m) } });
                }
            });
            RefCell::new(Mpris { pid, names, alive: true, sink, name: None, props: Map::new(), matches: vec![], ids: HashMap::new(), sent: None, owner_match })
        });
        let w = Rc::downgrade(&me);
        rt::later(0, move || { if let Some(m) = w.upgrade() { Mpris::find(&m) } });
        me
    }

    fn find(me: &Rc<RefCell<Mpris>>) {
        let pid = {
            let b = me.borrow();
            if !b.alive || b.pid == 0 {
                return;
            }
            b.pid
        };
        let mut mine: Vec<i64> = ancestors(pid);
        mine.extend(flatpak_proxies(pid));
        let by_name = super::is_satellite(pid);
        let want = me.borrow().names.clone();
        let names: Vec<String> = rt::call_sync("org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus", "ListNames", (), Duration::from_secs(2))
            .and_then(|m| m.body().deserialize::<Vec<String>>()).unwrap_or_default();
        let mut names: Vec<String> = names.into_iter().filter(|n| n.starts_with(&format!("{MPRIS_ROOT}."))).collect();
        names.sort();
        let mut found = None;
        for n in names {
            let p = pid_of(&n);
            if p != 0 && (mine.contains(&p) || ancestors(p).contains(&pid)) {
                found = Some(n);
                break;
            }
            // The window's pid is the X11 bridge's: a player named like the
            // app (org.mpris.MediaPlayer2.metrolist for "Metrolist",
            // auryo_player for "Auryo", pcmtransport for "PCM Transport", or
            // via the player's Identity / DesktopEntry property).
            if by_name && p != 0 {
                let tail = &n[MPRIS_ROOT.len() + 1..];
                let mut cands: Vec<String> = tail.split('.')
                    .filter(|s| !s.starts_with("instance"))
                    .map(norm_name)
                    .filter(|s| s.len() >= 3)
                    .collect();
                let matches = |c: &str| want.iter().any(|w| c == w || (w.len() >= 4 && c.starts_with(w.as_str())));
                if cands.iter().any(|c| matches(c)) {
                    found = Some(n);
                    break;
                }
                if let Ok(m) = rt::call_sync(&n, MPRIS_PATH, "org.freedesktop.DBus.Properties", "GetAll", (MPRIS_ROOT.to_owned(),), Duration::from_millis(300)) {
                    if let Ok(d) = m.body().deserialize::<HashMap<String, OwnedValue>>() {
                        for k in ["Identity", "DesktopEntry"] {
                            if let Some(v) = d.get(k).and_then(|v| json_of(v).as_str().map(str::to_owned)) {
                                let nv = norm_name(&v);
                                if nv.len() >= 3 {
                                    cands.push(nv);
                                }
                            }
                        }
                        if cands.iter().any(|c| matches(c)) {
                            found = Some(n);
                            break;
                        }
                    }
                }
            }
        }
        if found == me.borrow().name {
            return;
        }
        let old: Vec<u64> = {
            let mut b = me.borrow_mut();
            b.name = found.clone();
            b.props = Map::new();
            std::mem::take(&mut b.matches)
        };
        for m in old {
            rt::unsubscribe(m);
        }
        match found {
            Some(n) => {
                let w = Rc::downgrade(me);
                let rule = Rule { sender: Some(n), path: Some(MPRIS_PATH.into()), ..Rule::new("org.freedesktop.DBus.Properties", "PropertiesChanged") };
                let id = rt::subscribe(rule, move |m| {
                    let Some(me) = w.upgrade() else { return };
                    let body = m.body();
                    let Ok((_, changed, invalidated)) = body.deserialize::<(String, HashMap<String, OwnedValue>, Vec<String>)>() else { return };
                    {
                        let mut b = me.borrow_mut();
                        for (k, v) in changed {
                            b.props.insert(k, json_of(&v));
                        }
                    }
                    if invalidated.is_empty() { Mpris::emit(&me) } else { Mpris::read(&me) }
                });
                me.borrow_mut().matches.push(id);
                Mpris::read(me);
            }
            None => Mpris::emit(me),
        }
    }

    fn read(me: &Rc<RefCell<Mpris>>) {
        let Some(name) = me.borrow().name.clone() else { return };
        for iface in [MPRIS_ROOT, MPRIS_PLAYER] {
            let w = Rc::downgrade(me);
            rt::call(&name, MPRIS_PATH, "org.freedesktop.DBus.Properties", "GetAll", (iface.to_owned(),), move |r| {
                let Some(me) = w.upgrade() else { return };
                let Ok(d) = r.and_then(|m| m.body().deserialize::<HashMap<String, OwnedValue>>()) else { return };
                {
                    let mut b = me.borrow_mut();
                    for (k, v) in d {
                        b.props.insert(k, json_of(&v));
                    }
                }
                Mpris::emit(&me);
            });
        }
    }

    fn emit(me: &Rc<RefCell<Mpris>>) {
        let (menus, sink) = {
            let mut b = me.borrow_mut();
            if !b.alive {
                return;
            }
            let mut menus = vec![];
            if b.name.is_some() {
                let pr = b.props.clone();
                let mut ids: HashMap<i64, MprisAct> = HashMap::new();
                let mut items = Vec::new();
                let mut add = |items: &mut Vec<J>, label: &str, action: MprisAct, enabled: bool, extra: &[(&str, J)]| {
                    let nid = MPRIS_FIRST_ID - ids.len() as i64;
                    ids.insert(nid, action);
                    let mut it = item(nid, label);
                    set(&mut it, "enabled", enabled);
                    for (k, v) in extra {
                        set(&mut it, k, v.clone());
                    }
                    items.push(it);
                };
                let get = |k: &str| pr.get(k);
                let or_true = |k: &str| get(k).map(|v| truthy(Some(v))).unwrap_or(true);
                let playing = get("PlaybackStatus").and_then(J::as_str) == Some("Playing");
                add(&mut items, if playing { "Pause" } else { "Play" }, MprisAct::Call(if playing { "Pause" } else { "Play" }),
                    if playing { or_true("CanPause") } else { or_true("CanPlay") }, &[]);
                add(&mut items, "Stop", MprisAct::Call("Stop"),
                    or_true("CanControl") && get("PlaybackStatus").and_then(J::as_str) != Some("Stopped"), &[]);
                items.push(separator(MPRIS_FIRST_ID - 100));
                add(&mut items, "Next", MprisAct::Call("Next"), truthy(get("CanGoNext")), &[]);
                add(&mut items, "Previous", MprisAct::Call("Previous"), truthy(get("CanGoPrevious")), &[]);
                if pr.contains_key("Shuffle") || pr.contains_key("LoopStatus") {
                    items.push(separator(MPRIS_FIRST_ID - 101));
                }
                if let Some(sh) = get("Shuffle") {
                    let on = truthy(Some(sh));
                    add(&mut items, "Shuffle", MprisAct::Set("Shuffle", J::Bool(!on)), true,
                        &[("toggleType", json!("checkmark")), ("toggleState", json!(if on { 1 } else { 0 }))]);
                }
                if let Some(ls) = get("LoopStatus") {
                    for (status, label) in [("None", "Repeat Off"), ("Track", "Repeat One"), ("Playlist", "Repeat All")] {
                        add(&mut items, label, MprisAct::Set("LoopStatus", json!(status)), true,
                            &[("toggleType", json!("radio")), ("toggleState", json!(if ls == status { 1 } else { 0 }))]);
                    }
                }
                if truthy(get("CanRaise")) || truthy(get("CanQuit")) {
                    items.push(separator(MPRIS_FIRST_ID - 102));
                }
                if truthy(get("CanRaise")) {
                    add(&mut items, "Show Player", MprisAct::Call("Raise"), true, &[]);
                }
                b.ids = ids;
                menus = vec![submenu(MPRIS_FIRST_ID - 200, "Playback", items)];
            }
            if b.sent.as_ref() == Some(&menus) {
                return;
            }
            b.sent = Some(menus.clone());
            (menus, b.sink.clone())
        };
        if let Some(x) = sink.upgrade() {
            X11Window::set_extra(&x, "mpris", menus);
        }
    }

    pub fn click(&self, nid: i64) {
        let (Some(action), Some(name)) = (self.ids.get(&nid), &self.name) else { return };
        match action {
            MprisAct::Set(prop, value) => {
                // (Signature ssv: GDBus answers anything else as an unknown method.)
                let v = match value {
                    J::Bool(b) => zbus::zvariant::Value::from(*b),
                    v => zbus::zvariant::Value::from(v.as_str().unwrap_or("").to_owned()),
                };
                rt::call_report(name, MPRIS_PATH, "org.freedesktop.DBus.Properties", "Set",
                                (MPRIS_PLAYER.to_owned(), prop.to_string(), v));
            }
            MprisAct::Call(m) => {
                let iface = if *m == "Raise" { MPRIS_ROOT } else { MPRIS_PLAYER };
                rt::call_report(name, MPRIS_PATH, iface, m, ());
            }
        }
    }

    pub fn stop(&mut self) {
        self.alive = false;
        rt::unsubscribe(self.owner_match);
        for m in self.matches.drain(..) {
            rt::unsubscribe(m);
        }
    }
}

// ---------------------------------------------------------------- shortcuts

type Sections = Vec<(String, Vec<(String, String, String)>)>;

thread_local! {
    static SHORTCUTS: RefCell<HashMap<String, Sections>> = RefCell::new(HashMap::new()); // exe -> sections
    static ELECTRON: RefCell<HashMap<String, Vec<crate::electron::Menu>>> = RefCell::new(HashMap::new());
}

const SC_FIRST_ID: i64 = -7000;
const SC_FOLD: &[(&str, &[&str])] = &[
    ("File", &["window", "tab", "document", "file", "project", "session", "print", "open", "save"]),
    ("Edit", &["copy", "paste", "clipboard", "undo", "redo", "edit", "select", "delet", "find", "search", "replace", "text", "format"]),
    ("View", &["zoom", "view", "display", "panel", "sidebar", "fullscreen", "layout", "appearance"]),
    ("Go", &["navigat", "movement", "go", "history", "jump"])];
const NAV: &[&str] = &["Left", "Right", "Up", "Down", "Home", "End", "PgUp", "PgDown", "Tab", "Return", "Space"];

/// Menus from the shortcuts window a GTK app ships in its binary
/// (GtkShortcutsWindow help-overlay / AdwShortcutsDialog, in the GResource
/// of /proc/PID/exe): every documented command with its title, section and
/// accelerator. Sections fold into File / Edit / View / Go by their title
/// (the rest keep theirs, at most six menus); pure cursor movement is left
/// out. An item runs the action it names when the app exports it, else its
/// accelerator through arbor send-keys. Read on a thread (gresource), once
/// per binary.
pub struct Shortcuts {
    window: i64,
    sink: Weak<RefCell<X11Window>>,
    alive: bool,
    pub ids: HashMap<i64, (String, String)>,
    gtk: (String, String, String),
    exe: String,
}

impl Shortcuts {
    pub fn new(pid: i64, window: i64, gtk: Option<(String, String, String)>, sink: Weak<RefCell<X11Window>>) -> Rc<RefCell<Shortcuts>> {
        let mut exe = std::fs::canonicalize(format!("/proc/{pid}/exe")).map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|_| format!("/proc/{pid}/exe"));
        let read_path;
        if exe.starts_with("/app/") || Path::new(&format!("/proc/{pid}/root/.flatpak-info")).exists() {
            // A Flatpak's binary: its path is inside the sandbox; the host
            // reads it through the process (cached by its sandbox path).
            read_path = format!("/proc/{pid}/exe");
        } else if exe.starts_with("/nix/store/") || exe.starts_with("/usr/") || exe.starts_with("/opt/") {
            read_path = exe.clone();
        } else {
            exe = String::new();
            read_path = String::new();
        }
        let me = Rc::new(RefCell::new(Shortcuts { window, sink, alive: true, ids: HashMap::new(), gtk: gtk.unwrap_or_default(), exe: exe.clone() }));
        let w = Rc::downgrade(&me);
        if SHORTCUTS.with(|c| c.borrow().contains_key(&exe)) {
            rt::later(0, move || { if let Some(m) = w.upgrade() { Shortcuts::emit(&m) } });
        } else if !exe.is_empty() {
            rt::spawn(move || harvest(&read_path), move |(sections, e): (Sections, Option<String>)| {
                if let Some(e) = e {
                    err(format!("shortcuts of {exe}: {e}"));
                }
                SHORTCUTS.with(|c| c.borrow_mut().insert(exe, sections));
                if let Some(m) = w.upgrade() {
                    Shortcuts::emit(&m);
                }
            });
        }
        me
    }

    fn emit(me: &Rc<RefCell<Shortcuts>>) {
        let (tops, sink) = {
            let mut b = me.borrow_mut();
            if !b.alive {
                return;
            }
            let sections = SHORTCUTS.with(|c| c.borrow().get(&b.exe).cloned()).unwrap_or_default();
            let mut menus: HashMap<String, Vec<J>> = HashMap::new();
            let mut order: Vec<String> = Vec::new();
            b.ids = HashMap::new();
            let mut nid = SC_FIRST_ID;
            let mut new_id = || { nid -= 1; nid };
            for (title, items) in sections {
                let low = title.to_lowercase();
                let name = SC_FOLD.iter().find(|(_, ws)| ws.iter().any(|w| low.contains(w))).map(|f| f.0.to_owned())
                    .unwrap_or_else(|| if title.is_empty() { "Commands".into() } else { title.clone() });
                let mut entries = Vec::new();
                for (label, accel, action) in items {
                    let text = if accel.is_empty() { String::new() } else { gtk_accel_text(&accel) };
                    if !text.is_empty() && !text.trim_end_matches('+').contains('+') && NAV.contains(&text.as_str()) {
                        continue; // plain cursor keys are not commands
                    }
                    let parts: Vec<&str> = text.split('+').collect();
                    if NAV.contains(parts.last().unwrap()) && parts.len() == 2 && text.starts_with("Ctrl+") && label.contains("Move") {
                        continue;
                    }
                    let i = new_id();
                    b.ids.insert(i, (action, text.clone()));
                    let mut it = item(i, &crate::util::cap_first(&label));
                    set(&mut it, "shortcut", text);
                    entries.push(it);
                }
                if entries.is_empty() {
                    continue;
                }
                if !menus.contains_key(&name) {
                    menus.insert(name.clone(), vec![]);
                    order.push(name.clone());
                } else if !menus[&name].is_empty() {
                    let s = separator(new_id());
                    menus.get_mut(&name).unwrap().push(s);
                }
                menus.get_mut(&name).unwrap().extend(entries);
            }
            let known: Vec<&str> = SC_FOLD.iter().map(|f| f.0).collect();
            order.sort_by_key(|m| known.iter().position(|k| k == m).unwrap_or(known.len()));
            if order.len() > 6 {
                let rest = order.split_off(6);
                let more: Vec<J> = rest.iter().map(|m| submenu(new_id(), m, menus[m].clone())).collect();
                menus.insert("More".into(), more);
                order.push("More".into());
            }
            let tops: Vec<J> = order.iter().map(|m| submenu(new_id(), m, menus[m].clone())).collect();
            (tops, b.sink.clone())
        };
        if let Some(x) = sink.upgrade() {
            X11Window::set_extra(&x, "shortcuts", tops);
        }
    }

    pub fn click(&self, nid: i64) {
        let Some((action, keys)) = self.ids.get(&nid) else { return };
        let (gbus, gapp, gwin) = &self.gtk;
        let (prefix, name) = action.split_once('.').unwrap_or((action, ""));
        let path = match prefix { "app" => gapp.as_str(), "win" => gwin.as_str(), _ => "" };
        if !gbus.is_empty() && !path.is_empty() && !name.is_empty() {
            rt::call_report(gbus, path, super::menus::GTK_ACTIONS, "Activate",
                            (name.to_owned(), Vec::<OwnedValue>::new(), HashMap::<String, OwnedValue>::new()));
        } else if !keys.is_empty() && self.window != 0 {
            send_keys_later(self.window, keys.clone());
        }
    }

    pub fn stop(&mut self) {
        self.alive = false;
    }
}

fn harvest(read_path: &str) -> (Sections, Option<String>) {
    let r = (|| -> Result<Sections, String> {
        let bin = std::fs::read(read_path).map_err(|e| format!("{read_path}: {e}"))?;
        for (name, data) in gresources(&bin) {
            if ["shortcuts-dialog.ui", "help-overlay.ui", "shortcuts.ui", "shortcuts-window.ui"].iter().any(|e| name.ends_with(e)) {
                return parse_shortcuts(&String::from_utf8_lossy(&data));
            }
        }
        Ok(vec![])
    })();
    match r {
        Ok(s) => (s, None),
        Err(e) => (vec![], Some(e)),
    }
}

pub fn debug_gresources(path: &str) {
    let bin = std::fs::read(path).unwrap_or_default();
    for (name, data) in gresources(&bin) { println!("{name}\t{} bytes", data.len()); }
    let (sections, err) = harvest(path);
    println!("shortcut sections: {} {}", sections.len(), err.unwrap_or_default());
}

/// The files bundled in a program's GResources (`gresource list` +
/// `extract`, in process): its ELF `.gresource.*` sections, or the file
/// itself when it is a .gresource bundle. Compressed entries inflated.
fn gresources(bin: &[u8]) -> Vec<(String, Vec<u8>)> {
    let mut blobs: Vec<&[u8]> = Vec::new();
    if bin.starts_with(b"\x7fELF") && bin.get(4) == Some(&2) && bin.get(5) == Some(&1) {
        // ELF64 little-endian: the section headers and their names.
        let u16a = |o: usize| bin.get(o..o + 2).map(|b| u16::from_le_bytes([b[0], b[1]]) as usize);
        let u32a = |o: usize| bin.get(o..o + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()) as usize);
        let u64a = |o: usize| bin.get(o..o + 8).map(|b| u64::from_le_bytes(b.try_into().unwrap()) as usize);
        if let (Some(shoff), Some(shent), Some(shnum), Some(shstr)) = (u64a(0x28), u16a(0x3a), u16a(0x3c), u16a(0x3e)) {
            let sec = |i: usize| -> Option<(usize, usize, usize)> {
                let o = shoff + i * shent;
                Some((u32a(o)?, u64a(o + 0x18)?, u64a(o + 0x20)?))
            };
            if let Some((_, stroff, _)) = sec(shstr) {
                for i in 0..shnum {
                    let Some((name, off, size)) = sec(i) else { continue };
                    let n = bin.get(stroff + name..).and_then(|b| b.split(|&c| c == 0).next()).unwrap_or(&[]);
                    if n.starts_with(b".gresource.") { if let Some(b) = bin.get(off..off + size) { blobs.push(b); } }
                }
            }
        }
    } else {
        blobs.push(bin);
    }
    let mut out = Vec::new();
    for blob in blobs {
        let Some((swap, items)) = hearth_common::gvdb::values(blob) else { continue };
        for (name, v) in items {
            // A "(uuay)": uncompressed size, flags (1 = zlib), the bytes.
            let num = |o: usize| v.get(o..o + 4).map(|b| {
                let a: [u8; 4] = b.try_into().unwrap();
                (if swap { u32::from_be_bytes(a) } else { u32::from_le_bytes(a) }) as usize
            });
            let (Some(size), Some(flags)) = (num(0), num(4)) else { continue };
            let rest = &v[8.min(v.len())..];
            let data = if flags & 1 != 0 {
                match miniz_oxide::inflate::decompress_to_vec_zlib(rest) { Ok(d) => d, Err(_) => continue }
            } else {
                rest[..size.min(rest.len())].to_vec()
            };
            out.push((name, data));
        }
    }
    out
}

pub fn parse_shortcuts(xml: &str) -> Result<Sections, String> {
    let doc = roxmltree::Document::parse(xml).map_err(|e| e.to_string())?;
    let prop = |o: roxmltree::Node, name: &str| -> String {
        o.children().find(|p| p.has_tag_name("property") && p.attribute("name") == Some(name))
            .map(|p| p.text().unwrap_or("").trim().to_owned()).unwrap_or_default()
    };
    let mut sections = Vec::new();
    for sec in doc.root_element().descendants().filter(|n| n.has_tag_name("object")) {
        if !matches!(sec.attribute("class"), Some("AdwShortcutsSection" | "GtkShortcutsGroup")) {
            continue;
        }
        let mut items = Vec::new();
        for o in sec.descendants().filter(|n| n.has_tag_name("object")) {
            if !matches!(o.attribute("class"), Some("AdwShortcutsItem" | "GtkShortcutsShortcut")) {
                continue;
            }
            let title = prop(o, "title");
            let accel = prop(o, "accelerator").split(' ').next().unwrap_or("").to_owned();
            let action = prop(o, "action-name");
            if !title.is_empty() && (!accel.is_empty() || !action.is_empty()) {
                items.push((title, accel, action));
            }
        }
        if !items.is_empty() {
            sections.push((prop(sec, "title"), items));
        }
    }
    Ok(sections)
}

// ---------------------------------------------------------------- Electron

const EL_FIRST_ID: i64 = -8000;

/// An Electron app's menu bar from its own code (crate::electron: the Menu
/// template in its app.asar, labels through its translations), for an
/// Electron app that exports none. Items run their accelerator (or their
/// role's default key) through arbor send-keys. Read on a thread, once per
/// app archive.
pub struct ElectronMenus {
    window: i64,
    sink: Weak<RefCell<X11Window>>,
    alive: bool,
    pub ids: HashMap<i64, String>,
    path: String,
}

impl ElectronMenus {
    pub fn new(pid: i64, window: i64, sink: Weak<RefCell<X11Window>>) -> Rc<RefCell<ElectronMenus>> {
        let path = crate::electron::app_path(pid);
        let me = Rc::new(RefCell::new(ElectronMenus { window, sink, alive: true, ids: HashMap::new(), path: path.clone() }));
        if path.is_empty() {
            return me;
        }
        let w = Rc::downgrade(&me);
        if ELECTRON.with(|c| c.borrow().contains_key(&path)) {
            rt::later(0, move || { if let Some(m) = w.upgrade() { ElectronMenus::emit(&m) } });
        } else {
            let p2 = path.clone();
            rt::spawn(move || crate::electron::menus_for(&p2), move |menus| {
                ELECTRON.with(|c| c.borrow_mut().insert(path, menus));
                if let Some(m) = w.upgrade() {
                    ElectronMenus::emit(&m);
                }
            });
        }
        me
    }

    fn emit(me: &Rc<RefCell<ElectronMenus>>) {
        use crate::electron::Entry;
        let (tops, sink) = {
            let mut b = me.borrow_mut();
            if !b.alive {
                return;
            }
            let mut nid = EL_FIRST_ID;
            let mut ids = HashMap::new();
            fn conv(items: &[Entry], nid: &mut i64, ids: &mut HashMap<i64, String>) -> Vec<J> {
                let mut out = Vec::new();
                for it in items {
                    *nid -= 1;
                    let id = *nid;
                    match it {
                        Entry::Separator => out.push(separator(id)),
                        Entry::Sub { label, items } => {
                            let kids = conv(items, nid, ids);
                            out.push(submenu(id, label, kids));
                        }
                        Entry::Item { label, keys } => {
                            ids.insert(id, keys.clone());
                            let mut x = item(id, label);
                            set(&mut x, "shortcut", keys.clone());
                            out.push(x);
                        }
                    }
                }
                out
            }
            let menus = ELECTRON.with(|c| c.borrow().get(&b.path).cloned()).unwrap_or_default();
            let mut tops = Vec::new();
            for m in &menus {
                nid -= 1;
                let id = nid;
                let kids = conv(&m.items, &mut nid, &mut ids);
                let mut top = submenu(id, &m.title, kids);
                set(&mut top, "fallback", true);
                tops.push(top);
            }
            b.ids = ids;
            (tops, b.sink.clone())
        };
        if let Some(x) = sink.upgrade() {
            X11Window::set_extra(&x, "electron", tops);
        }
    }

    pub fn click(&self, nid: i64) {
        if let Some(keys) = self.ids.get(&nid) {
            if self.window != 0 {
                send_keys_later(self.window, keys.clone());
            }
        }
    }

    pub fn stop(&mut self) {
        self.alive = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys() {
        assert_eq!(module_key(".xmaxima-wrapped"), "xmaxima");
        assert_eq!(module_key("Ardour-9.7.0"), "ardour");
        assert_eq!(module_key("org.foo.Bar.desktop"), "org.foo.bar");
    }

    #[test]
    fn modules_validate() {
        let dir = std::env::temp_dir().join(format!("hearth-mod-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let good = dir.join("good.yaml");
        std::fs::write(&good, "schema: hearth-menu-module/1\napp: {match: {app_id: [Foo]}}\nmenus:\n  - title: File\n    items:\n      - {label: New, shortcut: Ctrl+N, do: {keys: ctrl+n}}\n      - separator\n      - label: Sub\n        items: [{label: Help, do: {open_help: 'https://x'}}]\n").unwrap();
        assert!(load_module(&good).is_ok());
        let bad = dir.join("bad.yaml");
        std::fs::write(&bad, "schema: hearth-menu-module/1\nmenus:\n  - title: File\n    items:\n      - {label: New, do: {run: rm}}\n").unwrap();
        assert!(load_module(&bad).unwrap_err().contains("'do' must be one of"));
        std::fs::write(&bad, "schema: hearth-menu-module/1\nmenus:\n  - title: File\n    items:\n      - {label: New, bogus: 1, do: {keys: x}}\n").unwrap();
        assert!(load_module(&bad).unwrap_err().contains("unknown item keys"));
        std::fs::write(&bad, "schema: hearth-menu-module/1\nmenus:\n  - title: H\n    items:\n      - {label: New, do: {open_help: 'http://x'}}\n").unwrap();
        assert!(load_module(&bad).unwrap_err().contains("https://"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn catalog_modules_load() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../menus");
        let mut n = 0;
        for e in std::fs::read_dir(&dir).unwrap().flatten() {
            let p = e.path();
            if p.extension().is_some_and(|x| x == "yaml") {
                load_module(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
                n += 1;
            }
        }
        assert!(n > 10);
    }

    #[test]
    fn shortcuts_xml() {
        let xml = r#"<?xml version="1.0"?><interface><object class="GtkShortcutsWindow" id="help_overlay">
          <child><object class="GtkShortcutsSection"><child><object class="GtkShortcutsGroup">
            <property name="title" translatable="yes">Tabs</property>
            <child><object class="GtkShortcutsShortcut"><property name="title">New tab</property><property name="accelerator">&lt;ctrl&gt;t &lt;ctrl&gt;n</property></object></child>
            <child><object class="GtkShortcutsShortcut"><property name="title">Nothing</property></object></child>
          </object></child></object></child></object></interface>"#;
        let s = parse_shortcuts(xml).unwrap();
        assert_eq!(s, vec![("Tabs".to_owned(), vec![("New tab".to_owned(), "<ctrl>t".to_owned(), "".to_owned())])]);
    }
}
