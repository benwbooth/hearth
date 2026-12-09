//! hearth-appmenu: the global menu relay. Reads apps' menus off the session
//! bus for hearth's menu bar.
//!
//! The compositor tells hearth where the focused window's menu lives. Quickshell
//! can't call arbitrary DBus, so hearth runs this and talks JSON lines. Three
//! kinds of menus, all turned into the same tree:
//!
//!   dbusmenu  com.canonical.dbusmenu (Qt/KDE apps, LibreOffice, Chromium and
//!             Electron on X11, Java with jayatana). arbor IPC `Window.app_menu`
//!             (KDE appmenu Wayland protocol), or the X11 window's
//!             _KDE_NET_WM_APPMENU_* properties / RegisterWindow on our registrar.
//!   gtk       GMenuModel: org.gtk.Menus + org.gtk.Actions (GtkApplication menu
//!             bars in GTK 3 and 4, and plain GtkMenuBars exported by
//!             appmenu-gtk-module). arbor IPC `Window.gtk_menu` (gtk_shell1
//!             set_dbus_properties) or the X11 window's _GTK_* properties.
//!   x11       an X11 window through xwayland-satellite: the helper finds the X
//!             window (_NET_ACTIVE_WINDOW, which the satellite sets on focus) and
//!             then one of the two above.
//!
//! stdin (one command per line):
//!   {"cmd": "watch", "key": K, "kind": "dbusmenu", "service": S, "path": P}
//!   {"cmd": "watch", "key": K, "kind": "gtk", "bus": B, "menubar": P,
//!    "appmenu": P, "app": P, "win": P}
//!   {"cmd": "watch", "key": K, "kind": "x11", "title": T, "pid": N, "window": ID,
//!    "gbus": B, "gapp": P, "gwin": P,   (g*: a GTK window's actions, no menus)
//!    "appid": A}   (a menu module for app id A replaces the lookup; see ModuleMenu)
//!       (any window without an address: "none" unless pid is the satellite)
//!   {"cmd": "unwatch"}
//!   {"cmd": "open", "id": N}     a (sub)menu is about to show
//!   {"cmd": "close", "id": N}    it closed
//!   {"cmd": "click", "id": N}    an item was activated
//!   {"cmd": "engaged", "on": B}  the user is in the global menu
//!
//! stdout:
//!   {"type": "registrar", "owned": bool}
//!   {"type": "menu", "key": K, "source": "dbusmenu"|"gtk"|..., "menu": ITEM}
//!       ITEM = {id, label, enabled, visible, type ("standard"|"separator"),
//!               toggleType (""|"checkmark"|"radio"), toggleState (-1|0|1),
//!               icon, shortcut ("Ctrl+S"), submenu (bool), children: [ITEM]}
//!       Labels have their mnemonic underscores removed. A GTK app menu (GNOME 3
//!       style) comes as a root child with id -2 and an empty label.
//!   {"type": "none", "key": K}   the window has no exported menu (x11)
//!   {"type": "extramenus", "key": K, "menus": [ITEM]}  top-level menus added to
//!       the window's own (MPRIS: Playback), clicks through the x11 watch
//!   {"type": "appactions", "key": K, "menu": ITEM|null}  a GTK window's app
//!       actions without menus (Settings…, Keyboard Shortcuts, Help), as an
//!       app menu (id -2); clicks go through the x11 watch
//!   {"type": "resolved", "key": K, "request": R}  the x11 window's menu, as a
//!       dbusmenu/gtk watch command (hearth keeps it for the app's other windows)
//!   {"type": "error", "message": str}
//!
//! Qt (plasma-integration), Chromium, Electron and appmenu-gtk-module only
//! export menus when the session bus has `com.canonical.AppMenu.Registrar`;
//! Plasma provides it (kded's appmenu module). Outside Plasma this registers a
//! minimal one, which records X11 window ids for apps that use RegisterWindow.

mod craft;
mod extras;
mod menus;
mod rt;

use craft::CraftMenu;
use extras::{ElectronMenus, ModuleMenu, Mpris, Shortcuts, module_for, module_for_pid, pid_of};
use menus::{AppActions, DbusMenu, GtkMenu, has_menu};
use crate::util::{ancestors, err, flatpak_proxies, out};
use indexmap::IndexMap;
use rt::{Ev, Rule};
use serde_json::{Map, Value as J, json};
use std::cell::RefCell;
use std::collections::HashSet;
use std::io::{BufRead, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::rc::{Rc, Weak};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const REGISTRAR: &str = "com.canonical.AppMenu.Registrar";
const REGISTRAR_PATH: &str = "/com/canonical/AppMenu/Registrar";

type Windows = Arc<Mutex<IndexMap<u32, (String, String)>>>;

/// The focused window's menu, whatever it turned out to be.
#[derive(Clone)]
pub enum Inner {
    Dbus(Rc<RefCell<DbusMenu>>),
    Gtk(Rc<RefCell<GtkMenu>>),
    Module(Rc<RefCell<ModuleMenu>>),
    Craft(Rc<RefCell<CraftMenu>>),
    Atspi(Rc<RefCell<AtspiMenu>>),
}

impl Inner {
    fn stop(&self) {
        match self {
            Inner::Dbus(m) => m.borrow_mut().stop(),
            Inner::Gtk(m) => m.borrow_mut().stop(),
            Inner::Module(m) => m.borrow_mut().stop(),
            Inner::Craft(m) => m.borrow_mut().stop(),
            Inner::Atspi(m) => AtspiMenu::stop(m),
        }
    }

    fn open(&self, nid: i64) {
        match self {
            Inner::Dbus(m) => DbusMenu::open(m, nid),
            Inner::Gtk(m) => m.borrow().open(nid),
            Inner::Module(_) => {}
            Inner::Craft(m) => CraftMenu::fetch(m), // states as they are now
            Inner::Atspi(m) => m.borrow().open(nid),
        }
    }

    fn close(&self, nid: i64) {
        match self {
            Inner::Dbus(m) => m.borrow().close(nid),
            Inner::Gtk(m) => m.borrow().close(nid),
            Inner::Atspi(m) => m.borrow().close(nid),
            _ => {}
        }
    }

    fn click(&self, nid: i64) {
        match self {
            Inner::Dbus(m) => m.borrow().click(nid),
            Inner::Gtk(m) => m.borrow().click(nid),
            Inner::Module(m) => m.borrow().click(nid),
            Inner::Craft(m) => CraftMenu::click(m, nid),
            Inner::Atspi(m) => m.borrow().click(nid),
        }
    }

    fn request(&self) -> Option<J> {
        match self {
            Inner::Dbus(m) => Some(m.borrow().request()),
            Inner::Gtk(m) => Some(m.borrow().request()),
            Inner::Module(m) => Some(m.borrow().request()),
            Inner::Craft(m) => Some(m.borrow().request()),
            Inner::Atspi(_) => None,
        }
    }

    /// Whether `other` is the same menu (then it isn't swapped in).
    fn same(&self, other: &Inner) -> bool {
        match (self, other) {
            (Inner::Dbus(a), Inner::Dbus(b)) => { let (a, b) = (a.borrow(), b.borrow()); a.service == b.service && a.path == b.path }
            (Inner::Gtk(a), Inner::Gtk(b)) => a.borrow().same(&b.borrow()),
            (Inner::Module(a), Inner::Module(b)) => { let (a, b) = (a.borrow(), b.borrow()); a.key == b.key && a.path == b.path }
            (Inner::Craft(a), Inner::Craft(b)) => { let (a, b) = (a.borrow(), b.borrow()); a.key == b.key && a.info == b.info }
            (Inner::Atspi(a), Inner::Atspi(b)) => a.borrow().key == b.borrow().key,
            _ => false,
        }
    }
}

/// The watched source.
#[derive(Clone)]
enum Source {
    Dbus(Rc<RefCell<DbusMenu>>),
    Gtk(Rc<RefCell<GtkMenu>>),
    X11(Rc<RefCell<X11Window>>),
}

impl Source {
    fn stop(&self) {
        match self {
            Source::Dbus(m) => m.borrow_mut().stop(),
            Source::Gtk(m) => m.borrow_mut().stop(),
            Source::X11(m) => X11Window::stop(m),
        }
    }
}

thread_local! {
    static CURRENT: RefCell<Option<Source>> = const { RefCell::new(None) };
    static WINDOWS: RefCell<Option<Windows>> = const { RefCell::new(None) };
    static WORKER: RefCell<Worker> = RefCell::new(Worker { child: None, stdin: None, owner: 0 });
    static SCREEN_READER: RefCell<(HashSet<i64>, bool)> = RefCell::new((HashSet::new(), false));
    static NEXT_SERIAL: std::cell::Cell<u64> = const { std::cell::Cell::new(1) };
}

fn current() -> Option<Source> {
    CURRENT.with(|c| c.borrow().clone())
}

fn current_x11() -> Option<Rc<RefCell<X11Window>>> {
    match current() { Some(Source::X11(x)) => Some(x), _ => None }
}

/// The registrar's windows (X11 id -> (service, menu path)), when we own it.
fn registrar() -> Option<Windows> {
    WINDOWS.with(|w| w.borrow().clone())
}

fn registrar_snapshot() -> Option<Vec<(u32, (String, String))>> {
    registrar().map(|w| w.lock().unwrap().iter().map(|(k, v)| (*k, v.clone())).collect())
}

// ---------------------------------------------------------------- X11

const X11_PROPS: &[&str] = &["_KDE_NET_WM_APPMENU_SERVICE_NAME", "_KDE_NET_WM_APPMENU_OBJECT_PATH",
    "_GTK_UNIQUE_BUS_NAME", "_GTK_MENUBAR_OBJECT_PATH", "_GTK_APP_MENU_OBJECT_PATH",
    "_GTK_APPLICATION_OBJECT_PATH", "_GTK_WINDOW_OBJECT_PATH", "_NET_WM_NAME"];

/// One X connection per helper run (DISPLAY: xwayland-satellite).
fn x11() -> Option<&'static (x11rb::rust_connection::RustConnection, usize)> {
    static X: std::sync::OnceLock<Option<(x11rb::rust_connection::RustConnection, usize)>> = std::sync::OnceLock::new();
    X.get_or_init(|| x11rb::connect(None).ok()).as_ref()
}

fn atom(name: &str) -> Option<u32> {
    use x11rb::protocol::xproto::ConnectionExt as _;
    let (c, _) = x11()?;
    c.intern_atom(true, name.as_bytes()).ok()?.reply().ok().map(|r| r.atom).filter(|a| *a != 0)
}

/// A window property's 32-bit values (CARDINAL, WINDOW...).
fn prop32(win: u32, name: &str) -> Vec<u32> {
    use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _};
    let (Some((c, _)), Some(a)) = (x11(), atom(name)) else { return Vec::new() };
    c.get_property(false, win, a, AtomEnum::ANY, 0, 64).ok().and_then(|r| r.reply().ok())
        .and_then(|r| r.value32().map(|v| v.collect())).unwrap_or_default()
}

/// A text property (UTF8_STRING or STRING), as xprop printed it unquoted.
fn prop_text(win: u32, name: &str) -> Option<String> {
    use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _};
    let (c, _) = x11()?;
    let a = atom(name)?;
    let r = c.get_property(false, win, a, AtomEnum::ANY, 0, 4096).ok()?.reply().ok()?;
    if r.format != 8 || r.value.is_empty() { return None; }
    Some(String::from_utf8_lossy(r.value.split(|&b| b == 0).next().unwrap_or(&[])).into_owned())
}

fn x11_active_window() -> u32 {
    let Some((c, screen)) = x11() else { return 0 };
    use x11rb::connection::Connection as _;
    let root = c.setup().roots[*screen].root;
    prop32(root, "_NET_ACTIVE_WINDOW").first().copied().unwrap_or(0)
}

/// The menu-related properties of an X11 window (x11rb, no xprop).
fn x11_props(xid: u32) -> std::collections::HashMap<String, String> {
    X11_PROPS.iter().filter_map(|p| prop_text(xid, p).map(|v| (p.to_string(), v))).collect()
}

/// The pid of an X11 window's client: the X server's (XRes QueryClientIds,
/// from the connection's credentials: always this pid namespace's), else
/// _NET_WM_PID. _NET_WM_PID only second: an app in its own pid namespace
/// (AppImages under appimage-run, bwrap) sets its namespace's pid there, which
/// is another process or none out here; FLTK's ZynAddSubFX and AWT set none.
/// 0 if unknown.
fn x11_pid(xid: u32) -> i64 {
    use x11rb::protocol::res::{ClientIdMask, ClientIdSpec, ConnectionExt as _};
    let xres = x11().and_then(|(c, _)| {
        let spec = ClientIdSpec { client: xid, mask: ClientIdMask::LOCAL_CLIENT_PID };
        c.res_query_client_ids(&[spec]).ok().and_then(|r| r.reply().ok())
            .and_then(|r| r.ids.into_iter().find(|i| i.spec.mask.contains(ClientIdMask::LOCAL_CLIENT_PID))
                .and_then(|i| i.value.first().copied()))
    }).map(|p| p as i64).unwrap_or(0);
    if xres != 0 {
        return xres;
    }
    prop32(xid, "_NET_WM_PID").first().map(|p| *p as i64).unwrap_or(0)
}

/// Whether the Wayland client `pid` is xwayland-satellite (X11 windows).
pub(crate) fn is_satellite(pid: i64) -> bool {
    // NixOS wraps it: ".xwayland-satel" (comm is cut at 15 bytes).
    std::fs::read_to_string(format!("/proc/{pid}/comm")).is_ok_and(|c| c.contains("xwayland-sat"))
}

fn mine(pid: i64) -> Vec<i64> {
    let mut m = ancestors(pid);
    m.extend(flatpak_proxies(pid));
    m
}

/// (service, path) of the newest RegisterWindow from process `pid` (or
/// its parent or child), or None.
fn registered_for_pid(pid: i64) -> Option<(String, String)> {
    let windows = registrar_snapshot()?;
    if pid == 0 {
        return None;
    }
    let mine = mine(pid);
    let mut found: Vec<(u32, String, String)> = windows.into_iter().filter_map(|(wid, (s, p))| {
        let sp = pid_of(&s);
        (sp != 0 && (mine.contains(&sp) || ancestors(sp).contains(&pid))).then_some((wid, s, p))
    }).collect();
    // Newest first, and only one that has a menu: Electron registers every
    // window, also when the app set no menu (Claude Desktop: the objects
    // don't exist), and such a window goes on to AT-SPI (its ☰).
    found.sort();
    found.into_iter().rev().find(|(_, s, p)| has_menu(s, p)).map(|(_, s, p)| (s, p))
}

/// (service, menu path) of a tray icon (StatusNotifierItem) of process
/// `pid` (or a parent/child) whose menu has items, or None.
fn tray_menu_for_pid(pid: i64) -> Option<(String, String)> {
    if pid == 0 {
        return None;
    }
    let entries: Vec<String> = rt::call_sync("org.kde.StatusNotifierWatcher", "/StatusNotifierWatcher", "org.freedesktop.DBus.Properties", "Get",
        ("org.kde.StatusNotifierWatcher".to_owned(), "RegisteredStatusNotifierItems".to_owned()), Duration::from_secs(2))
        .ok().and_then(|m| m.body().deserialize::<zbus::zvariant::OwnedValue>().ok())
        .and_then(|v| <Vec<String>>::try_from(v).ok())?;
    let mine = mine(pid);
    for entry in entries {
        let (service, path) = match entry.split_once('/') { Some((s, p)) => (s.to_owned(), format!("/{p}")), None => (entry.clone(), "/StatusNotifierItem".into()) };
        let p = pid_of(&service);
        if p == 0 || !(mine.contains(&p) || ancestors(p).contains(&pid)) {
            continue;
        }
        let menu = rt::call_sync(&service, &path, "org.freedesktop.DBus.Properties", "Get",
            ("org.kde.StatusNotifierItem".to_owned(), "Menu".to_owned()), Duration::from_secs(2))
            .ok().and_then(|m| m.body().deserialize::<zbus::zvariant::OwnedValue>().ok()).map(|v| menus::v_str(&v));
        let Some(menu) = menu else { continue };
        if !menu.is_empty() && menu != "/NO_DBUSMENU" && has_menu(&service, &menu) {
            return Some((service, menu));
        }
    }
    None
}

/// Normalized top-level menu titles from a converted menu tree (for comparing
/// a registered dbusmenu against a visible in-page web menu bar).
pub(crate) fn menu_titles(menu: &J) -> Vec<String> {
    menu.get("children")
        .and_then(J::as_array)
        .map(|kids| {
            kids.iter()
                .filter(|c| c.get("visible").and_then(J::as_bool).unwrap_or(true))
                .filter(|c| c.get("type").and_then(J::as_str).unwrap_or("standard") != "separator")
                .filter_map(|c| c.get("label").and_then(J::as_str))
                .map(|s| s.trim().to_lowercase())
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

/// The focused X11 window (xwayland-satellite): resolve, then delegate.
/// Also any Wayland window without an address for its menu.
pub struct X11Window {
    pub key: String,
    title: String,
    inner: Option<Inner>,
    web_probe: Option<Rc<RefCell<AtspiMenu>>>,
    prefer_web: bool,
    xid: u32,
    alive: bool,
    tries: u32,
    extras: IndexMap<String, Vec<J>>,
    actions: Option<Rc<RefCell<AppActions>>>,
    mpris: Option<Rc<RefCell<Mpris>>>,
    shortcuts: Option<Rc<RefCell<Shortcuts>>>,
    electron: Option<Rc<RefCell<ElectronMenus>>>,
    module: Option<Rc<RefCell<ModuleMenu>>>,
    pid: i64,
    window: i64,
    wayland: bool,
}

type Gtk = (String, String, String);

impl X11Window {
    fn new(key: &str, title: &str, pid: i64, window: i64, gtk: Gtk, appid: &str) -> Rc<RefCell<X11Window>> {
        let me = Rc::new_cyclic(|w: &Weak<RefCell<X11Window>>| {
            let (gbus, gapp, gwin) = gtk.clone();
            // A GTK window with actions but no menus (arbor's gtk_menu without
            // a menu bar): its app actions, besides whatever is found below.
            let actions = (!gbus.is_empty() && (!gapp.is_empty() || !gwin.is_empty()))
                .then(|| AppActions::new(key, &gbus, &gapp, &gwin, Some(w.clone())));
            // Menus added to whatever else is found: a media player's Playback
            // (MPRIS), the commands of a GTK app's shortcuts window.
            let mpris = (pid != 0).then(|| Mpris::new(pid, appid, title, w.clone()));
            let native = pid != 0 && !is_satellite(pid) && module_for(appid).is_none();
            let shortcuts = native.then(|| Shortcuts::new(pid, window, Some(gtk.clone()), w.clone()));
            let electron = native.then(|| ElectronMenus::new(pid, window, w.clone()));
            RefCell::new(X11Window {
                key: key.into(), title: title.into(), inner: None, web_probe: None, prefer_web: false,
                xid: 0, alive: true, tries: 0, extras: IndexMap::new(),
                actions, mpris, shortcuts, electron, module: None, pid, window, wayland: false,
            })
        });
        // A menu module for this app (no native menus to read): its menus.
        if let Some((module, path)) = module_for(appid) {
            let m = ModuleMenu::new(key, module, &path, window, Some(gtk));
            let mut b = me.borrow_mut();
            b.module = Some(m.clone());
            b.inner = Some(Inner::Module(m));
            return me.clone();
        }
        let wayland = pid != 0 && !is_satellite(pid);
        me.borrow_mut().wayland = wayland;
        if wayland {
            X11Window::resolve_wayland(&me);
        } else {
            X11Window::resolve(&me);
        }
        me
    }

    fn replace_inner(me: &Rc<RefCell<X11Window>>, new: Option<Inner>) {
        let (old, probe) = {
            let mut b = me.borrow_mut();
            (std::mem::replace(&mut b.inner, new), b.web_probe.take())
        };
        if let Some(o) = old {
            o.stop();
        }
        if let Some(p) = probe {
            AtspiMenu::stop(&p);
        }
    }

    /// A Wayland window without an address for its menu. Electron
    /// (43+, with the registrar and the appmenu protocol) still exports
    /// its menu and calls RegisterWindow, with its own window number in
    /// place of an X11 id: the registration from this window's process is
    /// its menu. Otherwise its in-window menu bar over AT-SPI (Firefox,
    /// Electron with a ☰ or a menu bar drawn in the page...).
    fn resolve_wayland(me: &Rc<RefCell<X11Window>>) {
        if let Some(m) = me.borrow().module.clone() {
            m.borrow_mut().rebuild();
            return;
        }
        let (pid, prefer_web) = { let b = me.borrow(); (b.pid, b.prefer_web) };
        if X11Window::craft_route(me, pid) {
            return;
        }
        if !prefer_web {
            if let Some((s, p)) = registered_for_pid(pid) {
                let inner = me.borrow().inner.clone();
                if let Some(Inner::Dbus(d)) = &inner {
                    if (d.borrow().service.clone(), d.borrow().path.clone()) == (s.clone(), p.clone()) {
                        DbusMenu::fetch(d);
                        return;
                    }
                }
                let (key, title, window) = { let b = me.borrow(); (b.key.clone(), b.title.clone(), b.window) };
                match DbusMenu::new(&key, &s, &p, false) {
                    Ok(d) => {
                        X11Window::replace_inner(me, Some(Inner::Dbus(d.clone())));
                        out(&json!({"type": "resolved", "key": key, "request": d.borrow().request()}));
                        // Custom-titlebar Electron apps (e.g. Antigravity) draw their real
                        // menu bar in the web page while leaving Electron's hidden native
                        // application menu registered on AppMenu.Registrar. Probe AT-SPI
                        // in the background; if a visible web menu bar has different titles,
                        // promote it over the stale dbusmenu.
                        if !crate::electron::app_path(pid).is_empty() {
                            let probe = AtspiMenu::new(&key, &title, pid, window, true);
                            me.borrow_mut().web_probe = Some(probe);
                        }
                        return;
                    }
                    Err(e) => err(e),
                }
            }
        }
        let inner = me.borrow().inner.clone();
        if let Some(Inner::Atspi(a)) = inner {
            a.borrow().emit();
            return;
        }
        let (key, title, pid, window) = { let b = me.borrow(); (b.key.clone(), b.title.clone(), b.pid, b.window) };
        let a = AtspiMenu::new(&key, &title, pid, window, false);
        X11Window::replace_inner(me, Some(Inner::Atspi(a)));
    }

    fn check_web_probe(me: &Rc<RefCell<X11Window>>, m: J, waited: bool) {
        let (alive, probe, inner) = {
            let b = me.borrow();
            (b.alive, b.web_probe.clone(), b.inner.clone())
        };
        if !alive {
            return;
        }
        let Some(probe) = probe.filter(|p| p.borrow().alive) else { return };
        let web_tops = m.get("menu").map(menu_titles).unwrap_or_default();
        let Some(Inner::Dbus(d)) = inner else {
            if let Some(p) = me.borrow_mut().web_probe.take() {
                AtspiMenu::stop(&p);
            }
            return;
        };
        let dbus_tops = d.borrow().tops.clone();
        if dbus_tops.is_empty() && !waited {
            let w = Rc::downgrade(me);
            rt::later(120, move || {
                if let Some(x) = w.upgrade() {
                    X11Window::check_web_probe(&x, m, true);
                }
            });
            return;
        }
        if web_tops.is_empty() || web_tops == dbus_tops {
            if let Some(p) = me.borrow_mut().web_probe.take() {
                AtspiMenu::stop(&p);
            }
            return;
        }
        let _ = me.borrow_mut().web_probe.take();
        let key = {
            let mut b = me.borrow_mut();
            b.prefer_web = true;
            b.key.clone()
        };
        X11Window::replace_inner(me, Some(Inner::Atspi(probe.clone())));
        out(&json!({"type": "resolved", "key": key, "request": null}));
        AtspiMenu::from_worker(&probe, m);
    }

    /// An ArtCraft app started by hearth's launcher: its Mac menu over
    /// its control server (CraftMenu).
    fn craft_route(me: &Rc<RefCell<X11Window>>, pid: i64) -> bool {
        let Some(info) = craft::control_for_pid(pid) else { return false };
        let inner = me.borrow().inner.clone();
        if let Some(Inner::Craft(c)) = &inner {
            if c.borrow().info == info {
                CraftMenu::fetch(c);
                return true;
            }
        }
        let (key, window) = { let b = me.borrow(); (b.key.clone(), b.window) };
        match CraftMenu::new(&key, info, window) {
            Ok(c) => {
                X11Window::replace_inner(me, Some(Inner::Craft(c)));
                true
            }
            Err(e) => {
                err(e);
                false
            }
        }
    }

    fn set_extra(me: &Rc<RefCell<X11Window>>, name: &str, menus: Vec<J>) {
        let mut b = me.borrow_mut();
        if !b.alive {
            return;
        }
        b.extras.insert(name.into(), menus);
        let mut names = vec!["electron", "shortcuts", "mpris"];
        if b.extras.get("shortcuts").is_none_or(Vec::is_empty) {
            names.insert(2, "gtkactions"); // the actions only where no shortcuts window says more
        }
        let merged: Vec<J> = names.iter().flat_map(|n| b.extras.get(*n).cloned().unwrap_or_default()).collect();
        out(&json!({"type": "extramenus", "key": b.key, "menus": merged}));
    }

    fn resolve(me: &Rc<RefCell<X11Window>>) {
        if let Some(m) = me.borrow().module.clone() {
            m.borrow_mut().rebuild();
            return;
        }
        let (alive, wayland, title, tries, key, window, pid) = {
            let b = me.borrow();
            (b.alive, b.wayland, b.title.clone(), b.tries, b.key.clone(), b.window, b.pid)
        };
        if !alive {
            return;
        }
        if wayland {
            return X11Window::resolve_wayland(me);
        }
        let xid = x11_active_window();
        let props = if xid != 0 { x11_props(xid) } else { Default::default() };
        // The satellite sets _NET_ACTIVE_WINDOW when the Wayland focus
        // arrives, which may be a moment after arbor reports it.
        if !title.is_empty() && props.get("_NET_WM_NAME").is_some_and(|n| *n != title) && tries < 5 {
            me.borrow_mut().tries += 1;
            let w = Rc::downgrade(me);
            rt::later(80 * (tries as u64 + 1), move || { if let Some(m) = w.upgrade() { X11Window::resolve(&m) } });
            return;
        }
        me.borrow_mut().xid = xid;
        let p = |k: &str| props.get(k).cloned().unwrap_or_default();
        let mut new: Option<Inner> = None;
        let windows = registrar_snapshot();
        let made: zbus::Result<()> = (|| {
            if !p("_KDE_NET_WM_APPMENU_SERVICE_NAME").is_empty() && !p("_KDE_NET_WM_APPMENU_OBJECT_PATH").is_empty() {
                new = Some(Inner::Dbus(DbusMenu::new(&key, &p("_KDE_NET_WM_APPMENU_SERVICE_NAME"), &p("_KDE_NET_WM_APPMENU_OBJECT_PATH"), false)?));
            } else if !p("_GTK_UNIQUE_BUS_NAME").is_empty() && (!p("_GTK_MENUBAR_OBJECT_PATH").is_empty() || !p("_GTK_APP_MENU_OBJECT_PATH").is_empty()) {
                new = Some(Inner::Gtk(GtkMenu::new(&key, &p("_GTK_UNIQUE_BUS_NAME"), &p("_GTK_MENUBAR_OBJECT_PATH"),
                    &p("_GTK_APP_MENU_OBJECT_PATH"), &p("_GTK_APPLICATION_OBJECT_PATH"), &p("_GTK_WINDOW_OBJECT_PATH"))?));
            } else if let Some((s, pth)) = windows.as_ref().and_then(|w| w.iter().find(|(id, _)| *id == xid).map(|x| x.1.clone()))
                .filter(|(s, pth)| has_menu(s, pth)) {
                // (An empty one is no menu: Avalonia registers every window
                // with a menu of nothing while its real bar is drawn in the
                // window: ILSpy, v2rayN. That falls through to the reader
                // below, screen reading included.)
                new = Some(Inner::Dbus(DbusMenu::new(&key, &s, &pth, false)?));
            } else if let (Some(w), true) = (&windows, xid != 0) {
                // Another window of the same X11 client registered (VLC
                // registers its main window; the active one can be another).
                let xpid = x11_pid(xid);
                let mut sorted = w.clone();
                sorted.sort();
                for (wid, (s, pth)) in sorted.into_iter().rev() {
                    if xpid != 0 && x11_pid(wid) == xpid && has_menu(&s, &pth) {
                        new = Some(Inner::Dbus(DbusMenu::new(&key, &s, &pth, false)?));
                        break;
                    }
                }
            }
            Ok(())
        })();
        if let Err(e) = made {
            err(e);
        }
        let inner = me.borrow().inner.clone();
        let mut xpid = 0;
        if new.is_none() && xid != 0 {
            // No module by its id: one by its program's name.
            xpid = x11_pid(xid);
            if let Some((module, path)) = (xpid != 0).then(|| module_for_pid(xpid)).flatten() {
                if matches!(inner, Some(Inner::Module(_))) {
                    return;
                }
                new = Some(Inner::Module(ModuleMenu::new(&key, module, &path, window, None)));
            }
        }
        if new.is_none() && xid != 0 && X11Window::craft_route(me, if xpid != 0 { xpid } else { pid }) {
            return;
        }
        if new.is_none() && xid != 0 {
            // Nothing exported: the window's own menu bar over AT-SPI, as for
            // Wayland windows (Java Swing through the ATK bridge, X11 Qt and
            // GTK apps without the appmenu module). The X client's pid when
            // it sets _NET_WM_PID; AWT doesn't, and then the reader matches
            // the app by this window's title.
            if matches!(inner, Some(Inner::Atspi(_))) {
                return;
            }
            new = Some(Inner::Atspi(AtspiMenu::new(&key, &title, if xpid != 0 { xpid } else { pid }, window, false)));
        }
        if let (Some(i), Some(n)) = (&inner, &new) {
            if i.same(n) {
                n.stop();
                return;
            }
        }
        X11Window::replace_inner(me, new.clone());
        match new {
            None => out(&json!({"type": "none", "key": key})),
            Some(Inner::Atspi(_)) => {}
            Some(n) => out(&json!({"type": "resolved", "key": key, "request": n.request()})),
        }
    }

    fn registered(me: &Rc<RefCell<X11Window>>, xid: u32) {
        let (alive, wayland, mine) = { let b = me.borrow(); (b.alive, b.wayland, b.xid) };
        if !alive {
            return;
        }
        if wayland {
            X11Window::resolve_wayland(me);
        } else if xid == mine {
            X11Window::resolve(me);
        }
    }

    fn stop(me: &Rc<RefCell<X11Window>>) {
        let (inner, probe, actions, mpris, shortcuts, electron) = {
            let mut b = me.borrow_mut();
            b.alive = false;
            (b.inner.clone(), b.web_probe.take(), b.actions.clone(), b.mpris.clone(), b.shortcuts.clone(), b.electron.clone())
        };
        if let Some(i) = inner { i.stop() }
        if let Some(p) = probe { AtspiMenu::stop(&p) }
        if let Some(a) = actions { a.borrow_mut().stop() }
        if let Some(m) = mpris { m.borrow_mut().stop() }
        if let Some(s) = shortcuts { s.borrow_mut().stop() }
        if let Some(e) = electron { e.borrow_mut().stop() }
    }

    fn click(me: &Rc<RefCell<X11Window>>, nid: i64) {
        let b = me.borrow();
        if let Some(m) = b.mpris.as_ref().filter(|m| m.borrow().ids.contains_key(&nid)) {
            m.borrow().click(nid);
        } else if let Some(s) = b.shortcuts.as_ref().filter(|s| s.borrow().ids.contains_key(&nid)) {
            s.borrow().click(nid);
        } else if let Some(e) = b.electron.as_ref().filter(|e| e.borrow().ids.contains_key(&nid)) {
            e.borrow().click(nid);
        } else if let Some(a) = b.actions.as_ref().filter(|a| a.borrow().ids.contains_key(&nid)) {
            a.borrow().click(nid);
        } else if let Some(i) = b.inner.clone() {
            drop(b);
            i.click(nid);
        }
    }
}

// ---------------------------------------------------------------- AT-SPI

// Apps that export no menu (Firefox, Thunderbird, Electron on Wayland) still
// show their in-window menu bar to accessibility tools: hearth-atspi-menu
// reads it, in its own process (see there), started on first use.

struct Worker {
    child: Option<Child>,
    stdin: Option<ChildStdin>,
    owner: u64, // the AtspiMenu whose window the worker watches
}

/// hearth-atspi-menu: this same program under that name (the multicall
/// binary picks the helper by argv[0]).
fn worker_command() -> Command {
    use std::os::unix::process::CommandExt;
    let exe = std::env::current_exe().unwrap_or_else(|_| "hearth-atspi-menu".into());
    let mut c = Command::new(exe);
    c.arg0("hearth-atspi-menu");
    c
}

fn worker_send(obj: &J) -> bool {
    WORKER.with(|w| {
        let mut w = w.borrow_mut();
        let dead = match w.child.as_mut() { None => true, Some(c) => !matches!(c.try_wait(), Ok(None)) };
        if dead {
            accessibility_on();
            let spawned = worker_command().stdin(Stdio::piped()).stdout(Stdio::piped()).spawn();
            let mut child = match spawned {
                Ok(c) => c,
                Err(e) => {
                    err(format!("hearth-atspi-menu: {e}"));
                    return false;
                }
            };
            let stdout = child.stdout.take().unwrap();
            w.stdin = child.stdin.take();
            w.child = Some(child);
            // A new worker starts not engaged: tell it where the user is
            // now (an "engaged" sent before it existed was dropped, and
            // its reads that wait for the user never ran).
            if ENGAGED_NOW.with(|e| e.get()) {
                if let Some(s) = w.stdin.as_mut() {
                    let _ = writeln!(s, "{}", json!({"cmd": "engaged", "on": true})).and_then(|_| s.flush());
                }
            }
            let tx = rt::sender();
            std::thread::spawn(move || {
                for line in std::io::BufReader::new(stdout).lines() {
                    let Ok(line) = line else { break };
                    if tx.send(Ev::Worker(line)).is_err() {
                        break;
                    }
                }
            });
        }
        let ok = w.stdin.as_mut().is_some_and(|s| writeln!(s, "{obj}").and_then(|_| s.flush()).is_ok());
        if !ok {
            w.child = None;
            w.stdin = None;
        }
        ok
    })
}

thread_local! {
    /// The shell's last "engaged" (a worker started later gets it).
    static ENGAGED_NOW: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn worker_alive() -> bool {
    WORKER.with(|w| w.borrow_mut().child.as_mut().is_some_and(|c| matches!(c.try_wait(), Ok(None))))
}

fn on_worker(line: &str) {
    let Ok(m) = serde_json::from_str::<J>(line) else { return };
    // Only for the window still watched.
    if m.get("type").and_then(J::as_str) == Some("error") {
        return out(&m);
    }
    let Some(x) = current_x11() else { return };
    let (inner, probe) = { let b = x.borrow(); (b.inner.clone(), b.web_probe.clone()) };
    if let Some(Inner::Atspi(a)) = inner {
        let ok = { let b = a.borrow(); b.alive && m.get("key").and_then(J::as_str) == Some(b.key.as_str()) };
        if ok {
            AtspiMenu::from_worker(&a, m);
        }
    } else if let Some(probe) = probe {
        let ok = { let b = probe.borrow(); b.alive && m.get("key").and_then(J::as_str) == Some(b.key.as_str()) };
        if ok {
            let t = m.get("type").and_then(J::as_str).unwrap_or("");
            let kind = m.get("kind").and_then(J::as_str).unwrap_or("");
            if t == "menu" && kind == "web" {
                X11Window::check_web_probe(&x, m, false);
            } else if t == "none" || t == "menu" {
                if let Some(p) = x.borrow_mut().web_probe.take() {
                    AtspiMenu::stop(&p);
                }
            }
        }
    }
}

/// The accessibility bus must say it's on (org.a11y.Status IsEnabled):
/// Chromium, Electron and CEF register on it only then, and hearth reads the
/// menus of apps that export none (Claude's ☰, Spotify's ⋯) through it.
/// The bus launcher takes it from GSettings' toolkit-accessibility, but it
/// can hold a stale `false` (2026-12-02: true in dconf, false on the bus
/// from login on; no Electron app registered, their menus showed only
/// Playback). So hearth sets it itself when it starts, when it starts its
/// reader, and when the launcher starts again. Never turned off here.
fn accessibility_on() {
    let get = rt::call_sync("org.a11y.Bus", "/org/a11y/bus", "org.freedesktop.DBus.Properties", "Get",
        ("org.a11y.Status".to_owned(), "IsEnabled".to_owned()), Duration::from_secs(5))
        .and_then(|m| m.body().deserialize::<zbus::zvariant::OwnedValue>());
    match get {
        Ok(v) if menus::v_bool(&v) => return,
        Ok(_) => {}
        Err(e) => {
            err(format!("accessibility bus: {e}"));
            return;
        }
    }
    if let Err(e) = rt::call_sync("org.a11y.Bus", "/org/a11y/bus", "org.freedesktop.DBus.Properties", "Set",
        ("org.a11y.Status".to_owned(), "IsEnabled".to_owned(), zbus::zvariant::Value::from(true)), Duration::from_secs(5)) {
        err(format!("accessibility bus: turning it on: {e}"));
    }
}

/// The a11y bus's ScreenReaderEnabled, on only while it's needed (Ben,
/// 2026-11-25: "turn it on as needed"). EFL apps (Terminology, Ephoto)
/// build their AT-SPI tree only with it (and ELM_ATSPI_MODE=1, set by the
/// session), and pick it up while running. Chromium, Electron and Firefox
/// keep full trees while it's on, so it goes off again once no EFL app
/// runs. Left alone when it was already on (a real screen reader).
fn screen_reader_needs(pid: i64) -> bool {
    let pat = b"/libelementary";
    std::fs::read(format!("/proc/{pid}/maps")).is_ok_and(|m| m.windows(pat.len()).any(|w| w == pat))
}

/// True when this just turned it on (the app registers a moment later).
fn screen_reader_need(pid: i64) -> bool {
    if pid == 0 || !screen_reader_needs(pid) {
        return false;
    }
    let ours = SCREEN_READER.with(|s| { let mut s = s.borrow_mut(); s.0.insert(pid); s.1 });
    if ours {
        return false;
    }
    let get = rt::call_sync("org.a11y.Bus", "/org/a11y/bus", "org.freedesktop.DBus.Properties", "Get",
        ("org.a11y.Status".to_owned(), "ScreenReaderEnabled".to_owned()), Duration::from_secs(25))
        .and_then(|m| m.body().deserialize::<zbus::zvariant::OwnedValue>());
    match get {
        Ok(v) if menus::v_bool(&v) => return false, // a real screen reader: not ours to switch
        Ok(_) => {}
        Err(e) => {
            err(e);
            return false;
        }
    }
    if let Err(e) = rt::call_sync("org.a11y.Bus", "/org/a11y/bus", "org.freedesktop.DBus.Properties", "Set",
        ("org.a11y.Status".to_owned(), "ScreenReaderEnabled".to_owned(), zbus::zvariant::Value::from(true)), Duration::from_secs(25)) {
        err(e);
        return false;
    }
    SCREEN_READER.with(|s| s.borrow_mut().1 = true);
    rt::later(15_000, screen_reader_check);
    true
}

fn screen_reader_check() {
    let left = SCREEN_READER.with(|s| {
        let mut s = s.borrow_mut();
        s.0.retain(|p| std::path::Path::new(&format!("/proc/{p}")).exists());
        !s.0.is_empty()
    });
    if left {
        rt::later(15_000, screen_reader_check);
        return;
    }
    if let Err(e) = rt::call_sync("org.a11y.Bus", "/org/a11y/bus", "org.freedesktop.DBus.Properties", "Set",
        ("org.a11y.Status".to_owned(), "ScreenReaderEnabled".to_owned(), zbus::zvariant::Value::from(false)), Duration::from_secs(25)) {
        err(e);
    }
    SCREEN_READER.with(|s| s.borrow_mut().1 = false);
}

/// The focused window's menu through hearth-atspi-menu.
pub struct AtspiMenu {
    serial: u64,
    key: String,
    title: String,
    pid: i64,
    window: i64,
    alive: bool,
    tray: Option<Rc<RefCell<DbusMenu>>>, // the app's tray icon menu, while AT-SPI has none
}

impl AtspiMenu {
    fn new(key: &str, title: &str, pid: i64, window: i64, probe: bool) -> Rc<RefCell<AtspiMenu>> {
        let serial = NEXT_SERIAL.get();
        NEXT_SERIAL.set(serial + 1);
        let me = Rc::new(RefCell::new(AtspiMenu { serial, key: key.into(), title: title.into(), pid, window, alive: true, tray: None }));
        if !probe && screen_reader_need(pid) {
            // EFL registers on the bus a moment after the switch: look again.
            let w = Rc::downgrade(&me);
            rt::later(2500, move || {
                if let Some(m) = w.upgrade() {
                    if m.borrow().alive {
                        worker_send(&m.borrow().watch_cmd());
                    }
                }
            });
        }
        if !worker_send(&me.borrow().watch_cmd()) && !probe {
            out(&json!({"type": "none", "key": key}));
        }
        me
    }

    fn watch_cmd(&self) -> J {
        WORKER.with(|w| w.borrow_mut().owner = self.serial);
        json!({"cmd": "watch", "key": self.key, "title": self.title, "pid": self.pid, "window": self.window})
    }

    /// A message from the worker for this window. With no menu over
    /// AT-SPI either, the app's tray icon menu (same process) stands in as
    /// its app menu (Teams, Insync...); a real menu found later (Electron
    /// builds its tree late) replaces it.
    fn from_worker(me: &Rc<RefCell<AtspiMenu>>, m: J) {
        let t = m.get("type").and_then(J::as_str).unwrap_or("");
        if t == "none" {
            let (has_tray, pid, key) = { let b = me.borrow(); (b.tray.is_some(), b.pid, b.key.clone()) };
            if !has_tray {
                if let Some((s, p)) = tray_menu_for_pid(pid) {
                    match DbusMenu::new(&key, &s, &p, true) {
                        Ok(d) => {
                            me.borrow_mut().tray = Some(d);
                            return;
                        }
                        Err(e) => err(e),
                    }
                }
            }
            if me.borrow().tray.is_some() {
                return;
            }
        } else if t == "menu" {
            if let Some(tr) = me.borrow_mut().tray.take() {
                tr.borrow_mut().stop();
            }
        }
        out(&m);
    }

    fn emit(&self) {
        worker_send(&self.watch_cmd());
    }

    fn stop(me: &Rc<RefCell<AtspiMenu>>) {
        let mut b = me.borrow_mut();
        b.alive = false;
        if let Some(t) = &b.tray {
            t.borrow_mut().stop();
        }
        let mine = WORKER.with(|w| w.borrow().owner == b.serial);
        if mine {
            // (not another window's watch)
            WORKER.with(|w| w.borrow_mut().owner = 0);
            worker_send(&json!({"cmd": "unwatch"}));
        }
    }

    fn open(&self, nid: i64) {
        match &self.tray {
            Some(t) => DbusMenu::open(t, nid),
            None => { worker_send(&json!({"cmd": "open", "id": nid})); }
        }
    }

    fn close(&self, nid: i64) {
        if let Some(t) = &self.tray {
            t.borrow().close(nid);
        }
    }

    fn click(&self, nid: i64) {
        match &self.tray {
            Some(t) => t.borrow().click(nid),
            None => { worker_send(&json!({"cmd": "click", "id": nid})); }
        }
    }
}

// ---------------------------------------------------------------- commands

fn unwatch() {
    if let Some(c) = CURRENT.with(|c| c.borrow_mut().take()) {
        c.stop();
    }
}

fn sget<'a>(c: &'a J, k: &str) -> &'a str {
    c.get(k).and_then(J::as_str).unwrap_or("")
}

fn need<'a>(c: &'a J, k: &str) -> Result<&'a str, String> {
    c.get(k).and_then(J::as_str).ok_or_else(|| format!("'{k}'"))
}

fn watch(c: &J) -> Result<(), String> {
    let kind = c.get("kind").and_then(J::as_str).unwrap_or("dbusmenu");
    let key = match c.get("key").and_then(J::as_str).filter(|k| !k.is_empty()) {
        Some(k) => k.to_owned(),
        None => format!("{}\n{}", sget(c, "service"), sget(c, "path")),
    };
    let new = match kind {
        "dbusmenu" => Source::Dbus(DbusMenu::new(&key, need(c, "service")?, need(c, "path")?, false).map_err(|e| e.to_string())?),
        "gtk" => Source::Gtk(GtkMenu::new(&key, need(c, "bus")?, sget(c, "menubar"), sget(c, "appmenu"), sget(c, "app"), sget(c, "win"))
            .map_err(|e| e.to_string())?),
        "x11" => {
            // The same window again: look again, without a throwaway copy (its
            // AT-SPI proxy would unwatch the worker the current one uses).
            if let Some(x) = current_x11() {
                if x.borrow().key == key && x.borrow().alive {
                    X11Window::resolve(&x);
                    return Ok(());
                }
            }
            let int = |k: &str| crate::util::as_int(c.get(k)).unwrap_or(0);
            Source::X11(X11Window::new(&key, sget(c, "title"), int("pid"), int("window"),
                (sget(c, "gbus").into(), sget(c, "gapp").into(), sget(c, "gwin").into()), sget(c, "appid")))
        }
        _ => return Ok(()),
    };
    let same = match (current(), &new) {
        (Some(Source::Dbus(a)), Source::Dbus(b)) => { let (x, y) = (a.borrow(), b.borrow()); x.service == y.service && x.path == y.path && x.key == key }
        (Some(Source::Gtk(a)), Source::Gtk(b)) => a.borrow().same(&b.borrow()) && a.borrow().key == key,
        _ => false,
    };
    if same {
        new.stop();
        match current() {
            Some(Source::Dbus(d)) => DbusMenu::fetch(&d),
            Some(Source::Gtk(g)) => GtkMenu::rebuild(&g),
            Some(Source::X11(x)) => X11Window::resolve(&x),
            None => {}
        }
        return Ok(());
    }
    unwatch();
    CURRENT.with(|c| *c.borrow_mut() = Some(new));
    Ok(())
}

fn handle(line: &str) {
    let Ok(c) = serde_json::from_str::<J>(line) else { return };
    let cmd = c.get("cmd").and_then(J::as_str).unwrap_or("");
    let id = || crate::util::as_int(c.get("id")).ok_or_else(|| "'id'".to_owned());
    let r: Result<(), String> = (|| {
        match cmd {
            "watch" => watch(&c)?,
            "unwatch" => unwatch(),
            "open" | "close" | "click" => {
                let Some(cur) = current() else { return Ok(()) };
                let nid = id()?;
                match (cmd, cur) {
                    ("open", Source::Dbus(d)) => DbusMenu::open(&d, nid),
                    ("open", Source::Gtk(g)) => g.borrow().open(nid),
                    ("open", Source::X11(x)) => { let i = x.borrow().inner.clone(); if let Some(i) = i { i.open(nid) } }
                    ("close", Source::Dbus(d)) => d.borrow().close(nid),
                    ("close", Source::Gtk(g)) => g.borrow().close(nid),
                    ("close", Source::X11(x)) => { let i = x.borrow().inner.clone(); if let Some(i) = i { i.close(nid) } }
                    (_, Source::Dbus(d)) => d.borrow().click(nid),
                    (_, Source::Gtk(g)) => g.borrow().click(nid),
                    (_, Source::X11(x)) => X11Window::click(&x, nid),
                }
            }
            "engaged" => {
                // The user is in the global menu (shell AppMenu.engaged): the
                // accessibility reader may open the app's menus to read them now.
                ENGAGED_NOW.with(|e| e.set(crate::util::truthy(c.get("on"))));
                if worker_alive() {
                    worker_send(&json!({"cmd": "engaged", "on": crate::util::truthy(c.get("on"))}));
                }
            }
            _ => {}
        }
        Ok(())
    })();
    if let Err(e) = r {
        err(e);
    }
}

// ---------------------------------------------------------------- registrar

/// Minimal com.canonical.AppMenu.Registrar (X11 window id -> menu).
struct Registrar {
    windows: Windows,
    tx: std::sync::mpsc::Sender<Ev>,
}

/// Kept across restarts of this helper (every hearth restart, every
/// deploy): apps call RegisterWindow once, when their window opens, and
/// would lose their global menu until reopened.
fn state_file() -> std::path::PathBuf {
    hearth_common::env("XDG_RUNTIME_DIR").map(std::path::PathBuf::from).unwrap_or_else(|| "/tmp".into())
        .join("hearth-appmenu-registrar.json")
}

fn save(windows: &IndexMap<u32, (String, String)>) {
    let f = state_file();
    let tmp = f.with_extension("json.tmp");
    let m: Map<String, J> = windows.iter().map(|(k, (s, p))| (k.to_string(), json!([s, p]))).collect();
    if std::fs::write(&tmp, J::Object(m).to_string()).is_ok() {
        let _ = std::fs::rename(&tmp, &f);
    }
}

#[zbus::interface(name = "com.canonical.AppMenu.Registrar")]
impl Registrar {
    async fn register_window(&self, window_id: u32, menu_path: zbus::zvariant::ObjectPath<'_>,
                             #[zbus(header)] hdr: zbus::message::Header<'_>,
                             #[zbus(signal_emitter)] em: zbus::object_server::SignalEmitter<'_>) {
        let sender = hdr.sender().map(|s| s.to_string()).unwrap_or_default();
        {
            let mut w = self.windows.lock().unwrap();
            w.insert(window_id, (sender.clone(), menu_path.to_string()));
            save(&w);
        }
        let _ = em.emit(REGISTRAR, "WindowRegistered", &(window_id, sender, menu_path)).await;
        let _ = self.tx.send(Ev::Registered(window_id));
    }

    async fn unregister_window(&self, window_id: u32, #[zbus(signal_emitter)] em: zbus::object_server::SignalEmitter<'_>) {
        let removed = {
            let mut w = self.windows.lock().unwrap();
            let r = w.shift_remove(&window_id).is_some();
            if r {
                save(&w);
            }
            r
        };
        if removed {
            let _ = em.emit(REGISTRAR, "WindowUnregistered", &(window_id,)).await;
            let _ = self.tx.send(Ev::Registered(window_id));
        }
    }

    fn get_menu_for_window(&self, window_id: u32) -> (String, zbus::zvariant::OwnedObjectPath) {
        let w = self.windows.lock().unwrap();
        let (s, p) = w.get(&window_id).cloned().unwrap_or(("".into(), "/".into()));
        (s, zbus::zvariant::OwnedObjectPath::try_from(p).unwrap_or_else(|_| zbus::zvariant::OwnedObjectPath::try_from("/").unwrap()))
    }

    fn get_menus(&self) -> Vec<(u32, String, zbus::zvariant::OwnedObjectPath)> {
        let w = self.windows.lock().unwrap();
        w.iter().filter_map(|(k, (s, p))| Some((*k, s.clone(), zbus::zvariant::OwnedObjectPath::try_from(p.clone()).ok()?))).collect()
    }
}

/// Forget windows whose app left the bus.
fn owner_changed(windows: &Windows, old: &str, new: &str) {
    if old.is_empty() || !new.is_empty() {
        return;
    }
    let gone: Vec<u32> = windows.lock().unwrap().iter().filter(|(_, (s, _))| s == old).map(|(k, _)| *k).collect();
    for w in gone {
        let removed = {
            let mut ws = windows.lock().unwrap();
            let r = ws.shift_remove(&w).is_some();
            if r {
                save(&ws);
            }
            r
        };
        if removed {
            let _ = rt::conn().emit_signal(None::<&str>, REGISTRAR_PATH, REGISTRAR, "WindowUnregistered", &(w,));
            if let Some(x) = current_x11() {
                X11Window::registered(&x, w);
            }
        }
    }
}

fn load_registrations() -> IndexMap<u32, (String, String)> {
    let mut windows = IndexMap::new();
    let Ok(text) = std::fs::read_to_string(state_file()) else { return windows };
    let Ok(J::Object(saved)) = serde_json::from_str::<J>(&text) else { return windows };
    for (wid, v) in saved {
        let (Ok(wid), Some(s), Some(p)) = (wid.parse::<u32>(), v.get(0).and_then(J::as_str), v.get(1).and_then(J::as_str)) else { continue };
        // Unique names are never reused: one still on the bus is the
        // same app.
        let has = rt::call_sync("org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus", "NameHasOwner",
            (s.to_owned(),), Duration::from_secs(25)).and_then(|m| m.body().deserialize::<bool>()).unwrap_or(false);
        if has {
            windows.insert(wid, (s.to_owned(), p.to_owned()));
        }
    }
    windows
}

pub fn main(args: Vec<String>) -> anyhow::Result<i32> {
    // `hearth-appmenu --registrar-only`: just the registrar, started by arbor
    // first thing in a session. Qt (and Electron) look for a registrar once,
    // when an app starts, and never export a menu if there is none: apps
    // started before hearth was up (tessera at a login on 2026-11-25) had no
    // global menu until restarted. This one holds the name (replaceable)
    // and records registrations in the state file; hearth's own instance
    // takes the name over, loads them, and this one exits.
    // Debug aid: `hearth-appmenu --gresources FILE` lists a program's
    // bundled resources and the shortcut sections found in it.
    if args.get(1).map(String::as_str) == Some("--gresources") {
        extras::debug_gresources(args.get(2).map(String::as_str).unwrap_or(""));
        return Ok(0);
    }
    let early = args.iter().skip(1).any(|a| a == "--registrar-only");
    let conn = hearth_common::bus::session()?;
    let rx = rt::init(conn.clone());

    let mut owned = false;
    // Plasma's kded owns the registrar there. An arbor session says
    // "arbor:KDE" (for KDE apps' sake) but has no kded appmenu module.
    let desktops: Vec<String> = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default().split(':').map(str::to_owned).collect();
    let in_kde = desktops.iter().any(|d| d == "KDE") && !desktops.iter().any(|d| d == "arbor");
    if !in_kde && std::env::var("HEARTH_APPMENU_REGISTRAR").as_deref().unwrap_or("1") != "0" {
        use zbus::fdo::{RequestNameFlags, RequestNameReply};
        let flags = RequestNameFlags::DoNotQueue | if early { RequestNameFlags::AllowReplacement } else { RequestNameFlags::ReplaceExisting };
        match conn.request_name_with_flags(REGISTRAR, flags) {
            Ok(RequestNameReply::PrimaryOwner | RequestNameReply::AlreadyOwner) => {
                let windows: Windows = Arc::new(Mutex::new(load_registrations()));
                conn.object_server().at(REGISTRAR_PATH, Registrar { windows: windows.clone(), tx: rt::sender() })?;
                let w = windows.clone();
                rt::subscribe(Rule::new("org.freedesktop.DBus", "NameOwnerChanged"), move |m| {
                    let body = m.body();
                    if let Ok((_, old, new)) = body.deserialize::<(String, String, String)>() {
                        owner_changed(&w, &old, &new);
                    }
                });
                WINDOWS.with(|x| *x.borrow_mut() = Some(windows));
                owned = true;
            }
            Ok(_) | Err(zbus::Error::NameTaken) => {}
            Err(e) => err(e),
        }
    }
    if early {
        if !owned {
            return Ok(0);
        }
        // Handed over to hearth's instance (or the bus went away): done.
        rt::subscribe(Rule::new("org.freedesktop.DBus", "NameLost"), |m| {
            let body = m.body();
            if body.deserialize::<String>().is_ok_and(|n| n == REGISTRAR) {
                rt::quit();
            }
        });
        rt::run(rx, |_| {});
        return Ok(0);
    }
    out(&json!({"type": "registrar", "owned": owned}));
    accessibility_on();
    // The bus launcher started again (its own restart, a re-login): say it
    // again, its new instance starts from GSettings.
    rt::subscribe(Rule::new("org.freedesktop.DBus", "NameOwnerChanged"), |m| {
        let body = m.body();
        if let Ok((name, _, new)) = body.deserialize::<(String, String, String)>() {
            if name == "org.a11y.Bus" && !new.is_empty() {
                accessibility_on();
            }
        }
    });

    let tx = rt::sender();
    std::thread::spawn(move || {
        // Every complete line is a command (several often arrive in one
        // chunk: close + open when switching menus).
        let stdin = std::io::stdin();
        let mut lock = stdin.lock();
        let mut buf = Vec::new();
        loop {
            buf.clear();
            match lock.read_until(b'\n', &mut buf) {
                Ok(n) if n > 0 && buf.last() == Some(&b'\n') => {
                    if tx.send(Ev::Stdin(Some(String::from_utf8_lossy(&buf[..buf.len() - 1]).into_owned()))).is_err() {
                        return;
                    }
                }
                _ => break,
            }
        }
        let _ = tx.send(Ev::Stdin(None));
    });
    rt::run(rx, |ev| match ev {
        Ev::Stdin(Some(line)) => handle(&line),
        Ev::Stdin(None) => rt::quit(),
        Ev::Registered(xid) => {
            if let Some(x) = current_x11() {
                X11Window::registered(&x, xid);
            }
        }
        Ev::Worker(line) => on_worker(&line),
        _ => {}
    });
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_titles_extracts_visible_non_separator_labels() {
        let m = json!({
            "children": [
                {"label": " Antigravity ", "visible": true, "type": "standard"},
                {"label": "Hidden", "visible": false, "type": "standard"},
                {"label": "---", "visible": true, "type": "separator"},
                {"label": "Workspace", "visible": true, "type": "standard"},
                {"label": "View"},
                {"label": "Window"}
            ]
        });
        assert_eq!(menu_titles(&m), vec!["antigravity", "workspace", "view", "window"]);
    }
}
