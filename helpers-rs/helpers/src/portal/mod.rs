//! hearth's desktop portal backend (org.freedesktop.impl.portal.desktop.hearth).
//!
//! xdg-desktop-portal asks a desktop's own backend for what only the desktop
//! knows; in the arbor session that is this one (share/xdg-desktop-portal/
//! portals/hearth.portal, routed in /etc/nixos's xdg.portal.config.arbor).
//! Apps reach it through xdg-desktop-portal, never directly: Flatpaks for
//! everything, browsers/Electron/Qt/GTK 4 for the colour scheme.
//!
//!   hearth-portal serve   the backend (D-Bus activated; runs without hearth)
//!   hearth-portal ui      hearth's relay for the dialogs (services/Portal.qml)
//!
//! Interfaces:
//! - Settings: org.freedesktop.appearance color-scheme / accent-color /
//!   contrast / reduced-motion, from hearth's light/dark and accent
//!   ($XDG_STATE_HOME/hearth/appearance.json, written by hearth-color-scheme),
//!   plus every org.gnome.* key set in dconf (fonts, cursor, button layout for
//!   GTK Flatpaks), and ~/.config/kdeglobals as org.kde.kdeglobals.<Group>
//!   (KDE's platform theme in Flatpak runtimes: colours, fonts, widget style).
//!   SettingChanged when any changes.
//! - Notification: handed to hearth's notification server
//!   (org.freedesktop.Notifications), buttons and default action included.
//! - Lockdown: the GNOME lockdown/privacy keys in dconf (all off by default).
//! - Account, Access, AppChooser, DynamicLauncher, Print: a hearth sheet
//!   (popups/PortalDialog.qml). With no hearth running they answer "cancelled".
//! - Email: opens a mailto: link in almanac (or the default mail app).
//!
//! The dialog relay: `hearth-portal ui` owns io.github.benwbooth.hearth.PortalUI;
//! the backend calls its Show(json) / Dismiss(id), and the relay prints those as
//! JSON lines for the shell. The shell answers on the relay's stdin
//! ({"id": N, "response": 0|1|2, ...}), which the relay passes back with the
//! backend's Answer(id, json).
//!
//! Options: --name NAME serves another bus name (tests).
//! Env: HEARTH_PORTAL_STATE overrides the appearance file (tests).

mod gio;
mod gvariant;
mod print;

use gvariant::GV;
use hearth_common::{Value, json, py};
use print::Job;
use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, Write};
use std::os::fd::OwnedFd;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use zbus::zvariant::{self, OwnedObjectPath, OwnedValue, StructureBuilder, Value as ZV};

const BUS_NAME: &str = "org.freedesktop.impl.portal.desktop.hearth";
const PATH: &str = "/org/freedesktop/portal/desktop";
const IMPL: &str = "org.freedesktop.impl.portal.";
const PROPS: &str = "org.freedesktop.DBus.Properties";
const UI_NAME: &str = "io.github.benwbooth.hearth.PortalUI";
const UI_PATH: &str = "/io/github/benwbooth/hearth/PortalUI";
const UI_IFACE: &str = UI_NAME;
const BACKEND_IFACE: &str = "io.github.benwbooth.hearth.PortalBackend";
const APPEARANCE: &str = "org.freedesktop.appearance";
const KDE_NS: &str = "org.kde.kdeglobals.";

const OK: u32 = 0;
const CANCELLED: u32 = 1;
const ENDED: u32 = 2;

const USAGE: &str = "hearth-portal: hearth's desktop portal backend
  hearth-portal serve   the backend (D-Bus activated; runs without hearth)
  hearth-portal ui      hearth's relay for the dialogs (services/Portal.qml)
Options: --name NAME serves another bus name (tests).
Env: HEARTH_PORTAL_STATE overrides the appearance file (tests).";

pub(crate) fn log(msg: &str) {
    eprintln!("hearth-portal: {msg}");
}

type Results = HashMap<String, OwnedValue>;
type Json = serde_json::Map<String, Value>;

fn ov(v: ZV<'_>) -> OwnedValue {
    OwnedValue::try_from(v).expect("no fds in portal values")
}

fn s(v: impl Into<String>) -> OwnedValue { ov(ZV::from(v.into())) }

/// An a{sv} option as plain JSON (the Python helper's plain()).
fn plain(opts: &HashMap<String, OwnedValue>) -> Json {
    opts.iter().map(|(k, v)| (k.clone(), hearth_common::bus::to_json(v))).collect()
}

/// `str(v)` of a D-Bus value.
fn zstr(v: &ZV<'_>) -> String {
    match v {
        ZV::Str(s) => s.to_string(),
        ZV::ObjectPath(p) => p.to_string(),
        ZV::Value(inner) => zstr(inner),
        other => py::str(&hearth_common::bus::to_json(other)),
    }
}

/// Python's int() of a JSON value.
fn py_int(v: &Value) -> Option<i64> {
    match v {
        Value::Bool(b) => Some(*b as i64),
        Value::Number(n) => n.as_i64().or_else(|| n.as_f64().filter(|f| f.is_finite()).map(|f| f.trunc() as i64)),
        Value::String(s) => print::py_int_str(s),
        _ => None,
    }
}

fn get_or(o: &Json, k: &str, d: Value) -> Value { o.get(k).cloned().unwrap_or(d) }

/// Run blocking work (files, subprocesses, other buses) off the bus
/// executor, so Settings reads at every app start never wait.
async fn off_thread<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    let (tx, rx) = async_channel::bounded(1);
    std::thread::spawn(move || { let _ = tx.send_blocking(f()); });
    rx.recv().await.expect("worker thread answered")
}

// --- dconf (org.gnome.* settings) -----------------------------------------------

type DconfValues = BTreeMap<String, BTreeMap<String, GV>>;

/// The org.gnome.* keys set in dconf, read with `dconf dump`. Unset keys
/// are left out: GTK uses its own defaults for them, as with GNOME's
/// backend minus schema defaults.
fn dconf_dump() -> DconfValues {
    let text = match hearth_common::proc::run(&["dconf", "dump", "/org/gnome/"], Duration::from_secs(5), None) {
        hearth_common::proc::Ran::Done { stdout, .. } => stdout,
        hearth_common::proc::Ran::NotFound => { log("dconf dump: [Errno 2] No such file or directory: 'dconf'"); return BTreeMap::new() }
        hearth_common::proc::Ran::TimedOut => { log("dconf dump: timed out"); return BTreeMap::new() }
    };
    parse_dconf_dump(&text)
}

fn parse_dconf_dump(text: &str) -> DconfValues {
    let mut out: DconfValues = BTreeMap::new();
    let mut ns: Option<String> = None;
    for line in py::splitlines(text) {
        if line.starts_with('[') && line.ends_with(']') && line.len() >= 2 {
            let sect = line[1..line.len() - 1].trim_matches('/');
            let n = if sect.is_empty() { "org.gnome".to_owned() } else { format!("org.gnome.{}", sect.replace('/', ".")) };
            out.entry(n.clone()).or_default();
            ns = Some(n);
        } else if let (Some(n), Some((k, val))) = (&ns, line.split_once('=')) {
            if let Some(v) = gvariant::parse(val) {
                out.get_mut(n).unwrap().insert(k.to_owned(), v);
            }
        }
    }
    out
}

// --- hearth's appearance --------------------------------------------------------------

fn state_file() -> PathBuf {
    hearth_common::env("HEARTH_PORTAL_STATE").map(PathBuf::from)
        .unwrap_or_else(|| hearth_common::state_home().join("hearth").join("appearance.json"))
}

fn kdeglobals_file() -> PathBuf { hearth_common::config_home().join("kdeglobals") }

fn hex_to_rgb(text: &str) -> Option<[f64; 3]> {
    let mut t = text.trim_start_matches('#');
    if t.chars().count() == 8 { t = &t[2..]; } // #AARRGGBB (Qt)
    if t.len() != 6 || !t.is_char_boundary(2) || !t.is_char_boundary(4) { return None; }
    let c = |i: usize| u8::from_str_radix(&t[i..i + 2], 16).ok().map(|n| n as f64 / 255.0);
    Some([c(0)?, c(2)?, c(4)?])
}

#[derive(Debug, Clone, PartialEq)]
enum AppVal { U(u32), Rgb([f64; 3]) }

impl AppVal {
    fn to_dbus(&self) -> ZV<'static> {
        match self {
            AppVal::U(n) => ZV::U32(*n),
            AppVal::Rgb(c) => ZV::Structure(StructureBuilder::new().add_field(c[0]).add_field(c[1]).add_field(c[2]).build().unwrap()),
        }
    }
}

fn read_state() -> Json {
    std::fs::read_to_string(state_file()).ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| v.as_object().cloned()).unwrap_or_default()
}

/// ~/.config/kdeglobals as {group: {key: value}} (nested groups [A][B] as
/// KConfig names them: A\x1dB).
fn read_kdeglobals() -> BTreeMap<String, BTreeMap<String, String>> {
    let mut groups: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    let Ok(text) = py::read_text(kdeglobals_file()) else { return groups };
    let mut cur: Option<String> = None;
    for line in text.split_inclusive('\n') {
        let line = line.trim_end_matches('\n');
        if line.starts_with('[') && line.ends_with(']') && line.len() >= 2 {
            let g = line[1..line.len() - 1].split("][").collect::<Vec<_>>().join("\x1d");
            groups.entry(g.clone()).or_default();
            cur = Some(g);
        } else if let Some(g) = &cur {
            if line.starts_with('#') { continue; }
            if let Some((k, v)) = line.split_once('=') {
                groups.get_mut(g).unwrap().insert(k.trim().to_owned(), v.to_owned());
            }
        }
    }
    groups
}

// --- the shared state -------------------------------------------------------------------

enum Ev {
    /// the sheet's answer (None: no answer will come)
    Answer(Option<Json>),
    /// the app closed the request
    Closed,
    /// the slow part of the answer is done
    Finished((u32, Results)),
}

type Finish = Box<dyn FnOnce(&Json) -> anyhow::Result<(u32, Results)> + Send>;

#[derive(Default)]
struct DialogState { rid: Mutex<Option<i64>>, done: AtomicBool }

/// What a notification's action key leads to: (action, target).
type ActionKeys = HashMap<String, (String, Option<OwnedValue>)>;

struct Core {
    conn: OnceLock<zbus::blocking::Connection>,
    dconf: Mutex<DconfValues>,
    dconf_timer: AtomicBool,
    state: Mutex<Json>,
    kde: Mutex<BTreeMap<String, BTreeMap<String, String>>>,
    lockdown_last: Mutex<Vec<(&'static str, bool)>>,
    notes: Mutex<HashMap<(String, String), u32>>,
    notes_back: Mutex<HashMap<u32, (String, String, ActionKeys)>>,
    print_tokens: Mutex<HashMap<u32, Job>>,
    print_token_ids: AtomicU32,
    choosers: Mutex<HashMap<String, Arc<DialogState>>>,
    // the dialog relay (`hearth-portal ui`) when hearth runs one
    ui_ids: AtomicI64,
    ui_pending: Mutex<HashMap<i64, async_channel::Sender<Ev>>>,
    ui_owner: Mutex<Option<String>>,
}

impl Core {
    fn new() -> Arc<Core> {
        let dconf = dconf_dump();
        let core = Arc::new(Core {
            conn: OnceLock::new(),
            dconf: Mutex::new(dconf),
            dconf_timer: AtomicBool::new(false),
            state: Mutex::new(read_state()),
            kde: Mutex::new(read_kdeglobals()),
            lockdown_last: Mutex::new(Vec::new()),
            notes: Mutex::default(),
            notes_back: Mutex::default(),
            print_tokens: Mutex::default(),
            print_token_ids: AtomicU32::new(0),
            choosers: Mutex::default(),
            ui_ids: AtomicI64::new(0),
            ui_pending: Mutex::default(),
            ui_owner: Mutex::new(None),
        });
        *core.lockdown_last.lock().unwrap() = core.lockdown();
        core
    }

    fn conn(&self) -> &zbus::blocking::Connection { self.conn.get().expect("connected") }

    fn emit<B>(&self, iface: &str, member: &str, body: &B)
    where B: serde::Serialize + zvariant::DynamicType {
        if let Err(e) = self.conn().emit_signal(None::<zbus::names::BusName>, PATH, iface, member, body) {
            log(&format!("signal {member}: {e}"));
        }
    }

    fn dconf_get(&self, ns: &str, key: &str) -> Option<GV> {
        self.dconf.lock().unwrap().get(ns).and_then(|m| m.get(key)).cloned()
    }

    fn dconf_bool(&self, ns: &str, key: &str, default: bool) -> bool {
        self.dconf_get(ns, key).map_or(default, |v| v.truthy())
    }

    /// hearth's light/dark and accent, from the state file
    /// hearth-color-scheme writes on every change; dconf's color-scheme
    /// before hearth ever ran.
    fn appearance(&self) -> Vec<(&'static str, AppVal)> {
        let st = self.state.lock().unwrap().clone();
        let mut mode = st.get("mode").and_then(Value::as_str).filter(|m| *m == "dark" || *m == "light").map(str::to_owned);
        if mode.is_none() {
            let cs = self.dconf_get("org.gnome.desktop.interface", "color-scheme");
            mode = Some(match cs.as_ref().and_then(GV::as_str) {
                Some("prefer-dark") => "dark".into(), Some("prefer-light") => "light".into(), _ => String::new(),
            });
        }
        let mut out = vec![("color-scheme", AppVal::U(match mode.as_deref() { Some("dark") => 1, Some("light") => 2, _ => 0 }))];
        if let Some(rgb) = st.get("accent").and_then(Value::as_str).and_then(hex_to_rgb) {
            out.push(("accent-color", AppVal::Rgb(rgb)));
        }
        out.push(("contrast", AppVal::U(st.get("contrast").is_some_and(py::truthy) as u32)));
        let anim = self.dconf_bool("org.gnome.desktop.interface", "enable-animations", true);
        let reduced = st.get("reducedMotion").is_some_and(py::truthy) || !anim;
        out.push(("reduced-motion", AppVal::U(reduced as u32)));
        out
    }

    fn lockdown(&self) -> Vec<(&'static str, bool)> {
        let (lk, pv) = ("org.gnome.desktop.lockdown", "org.gnome.desktop.privacy");
        vec![
            ("disable-printing", self.dconf_bool(lk, "disable-printing", false)),
            ("disable-save-to-disk", self.dconf_bool(lk, "disable-save-to-disk", false)),
            ("disable-application-handlers", self.dconf_bool(lk, "disable-application-handlers", false)),
            ("disable-location", !self.dconf_bool("org.gnome.system.location", "enabled", true)),
            ("disable-camera", self.dconf_bool(pv, "disable-camera", false)),
            ("disable-microphone", self.dconf_bool(pv, "disable-microphone", false)),
            ("disable-sound-output", self.dconf_bool(pv, "disable-sound-output", false)),
        ]
    }

    fn namespaces(&self) -> HashMap<String, HashMap<String, OwnedValue>> {
        let mut out = HashMap::new();
        out.insert(APPEARANCE.to_owned(),
            self.appearance().into_iter().map(|(k, v)| (k.to_owned(), ov(v.to_dbus()))).collect());
        for (g, keys) in self.kde.lock().unwrap().iter() {
            out.insert(format!("{KDE_NS}{g}"), keys.iter().map(|(k, v)| (k.clone(), s(v.clone()))).collect());
        }
        for (ns, keys) in self.dconf.lock().unwrap().iter() {
            out.insert(ns.clone(), keys.iter().filter_map(|(k, v)| Some((k.clone(), ov(v.to_dbus_slot()?)))).collect());
        }
        out
    }

    fn setting_changed(&self, ns: &str, key: &str, value: ZV<'_>) {
        log(&format!("setting changed: {ns} {key}"));
        self.emit(&format!("{IMPL}Settings"), "SettingChanged", &(ns, key, value));
    }

    // -- watching dconf, the state file and kdeglobals --------------------------

    fn dconf_reload(&self) {
        self.dconf_timer.store(false, Ordering::SeqCst);
        let new = dconf_dump();
        let old = std::mem::replace(&mut *self.dconf.lock().unwrap(), new.clone());
        for (ns, keys) in &new {
            for (k, b) in keys {
                if old.get(ns).and_then(|m| m.get(k)) != Some(b) {
                    self.dconf_changed(ns, k, b);
                }
            }
        }
    }

    fn dconf_changed(&self, ns: &str, key: &str, gv: &GV) {
        if let Some(v) = gv.to_dbus_slot() { self.setting_changed(ns, key, v); }
        if ns == "org.gnome.desktop.interface" && (key == "color-scheme" || key == "enable-animations") {
            // appearance falls back to / derives from these
            for (k, v) in self.appearance() {
                if k == "color-scheme" || k == "reduced-motion" {
                    self.emit(&format!("{IMPL}Settings"), "SettingChanged", &(APPEARANCE, k, v.to_dbus()));
                }
            }
        }
        let now = self.lockdown();
        let diff: HashMap<&str, ZV> = {
            let mut last = self.lockdown_last.lock().unwrap();
            let d = now.iter().filter(|(k, v)| last.iter().find(|(lk, _)| lk == k).map(|(_, lv)| lv) != Some(v))
                .map(|(k, v)| (*k, ZV::Bool(*v))).collect();
            *last = now;
            d
        };
        if !diff.is_empty() {
            self.emit(PROPS, "PropertiesChanged", &(format!("{IMPL}Lockdown"), diff, Vec::<String>::new()));
        }
    }

    /// A `dconf watch` child; each change reloads the dump 200 ms later.
    fn watch_dconf(self: &Arc<Self>) {
        let core = self.clone();
        std::thread::spawn(move || loop {
            use std::os::unix::process::CommandExt;
            let mut cmd = std::process::Command::new("dconf");
            cmd.args(["watch", "/org/gnome/"]).stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null());
            // It goes when we go.
            unsafe { cmd.pre_exec(|| { libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM); Ok(()) }); }
            let mut child = match cmd.spawn() {
                Ok(c) => c,
                Err(e) => { log(&format!("no dconf watch: {e}")); return; }
            };
            let out = std::io::BufReader::new(child.stdout.take().unwrap());
            for line in out.split(b'\n') {
                if line.is_err() { break; }
                if !core.dconf_timer.swap(true, Ordering::SeqCst) {
                    let c = core.clone();
                    std::thread::spawn(move || { std::thread::sleep(Duration::from_millis(200)); c.dconf_reload(); });
                }
            }
            let _ = child.wait();
            std::thread::sleep(Duration::from_secs(5));
        });
    }

    fn appearance_changed(&self) {
        let before = self.appearance();
        *self.state.lock().unwrap() = read_state();
        for (k, v) in self.appearance() {
            if before.iter().find(|(b, _)| *b == k).map(|(_, bv)| bv) != Some(&v) {
                self.setting_changed(APPEARANCE, k, v.to_dbus());
            }
        }
    }

    fn kdeglobals_changed(&self) {
        let new = read_kdeglobals();
        let old = std::mem::replace(&mut *self.kde.lock().unwrap(), new.clone());
        for (g, keys) in &new {
            for (k, v) in keys {
                if old.get(g).and_then(|m| m.get(k)) != Some(v) {
                    self.setting_changed(&format!("{KDE_NS}{g}"), k, ZV::from(v.clone()));
                }
            }
        }
    }

    /// Watches the state file's and kdeglobals' directories (they are
    /// replaced by rename, so the files themselves can't be watched).
    fn watch_files(self: &Arc<Self>) {
        use inotify::{Inotify, WatchMask};
        let state = state_file();
        let kde = kdeglobals_file();
        let state_dir = state.parent().map(PathBuf::from).unwrap_or_else(|| ".".into());
        let _ = std::fs::create_dir_all(&state_dir);
        let Ok(ino) = Inotify::init() else { log("no inotify"); return };
        let mask = WatchMask::CLOSE_WRITE | WatchMask::MOVED_TO | WatchMask::MOVED_FROM | WatchMask::DELETE;
        let wd_state = ino.watches().add(&state_dir, mask).ok();
        let wd_kde = kde.parent().and_then(|d| ino.watches().add(d, mask).ok());
        let state_name = state.file_name().map(|s| s.to_owned());
        let kde_name = kde.file_name().map(|s| s.to_owned());
        let core = self.clone();
        std::thread::spawn(move || {
            let mut ino = ino;
            let mut buf = [0u8; 4096];
            loop {
                let Ok(events) = ino.read_events_blocking(&mut buf) else { return };
                let (mut st, mut kd) = (false, false);
                for e in events {
                    let name = e.name.map(|n| n.to_owned());
                    if Some(&e.wd) == wd_state.as_ref() && name == state_name { st = true; }
                    if Some(&e.wd) == wd_kde.as_ref() && name == kde_name { kd = true; }
                }
                if st { core.appearance_changed(); }
                if kd { core.kdeglobals_changed(); }
            }
        });
    }

    // -- the dialog relay ----------------------------------------------------------------

    fn watch_ui_owner(self: &Arc<Self>) {
        let core = self.clone();
        std::thread::spawn(move || {
            let run = || -> zbus::Result<()> {
                let dbus = zbus::blocking::fdo::DBusProxy::new(core.conn())?;
                let changes = dbus.receive_name_owner_changed_with_args(&[(0, UI_NAME)])?;
                if let Ok(o) = dbus.get_name_owner(zbus::names::BusName::try_from(UI_NAME)?) {
                    core.ui_owner_changed(o.to_string());
                }
                for sig in changes {
                    let a = sig.args()?;
                    core.ui_owner_changed(a.new_owner().as_ref().map(|o| o.to_string()).unwrap_or_default());
                }
                Ok(())
            };
            if let Err(e) = run() { log(&format!("watching {UI_NAME}: {e}")); }
        });
    }

    fn ui_owner_changed(&self, owner: String) {
        let gone = owner.is_empty();
        *self.ui_owner.lock().unwrap() = (!gone).then_some(owner);
        if gone {
            for (_, tx) in self.ui_pending.lock().unwrap().drain() { let _ = tx.try_send(Ev::Answer(None)); }
        }
    }

    fn ui_call<B>(self: &Arc<Self>, method: &'static str, body: B, on_error: Option<i64>)
    where B: serde::Serialize + zvariant::DynamicType + Send + 'static {
        let Some(owner) = self.ui_owner.lock().unwrap().clone() else { return };
        let core = self.clone();
        std::thread::spawn(move || {
            let r = core.conn().call_method(Some(owner.as_str()), UI_PATH, Some(UI_IFACE), method, &body);
            if r.is_err() { if let Some(rid) = on_error { core.ui_answer(rid, None); } }
        });
    }

    /// Show a dialog; its answer comes as an Ev later. The id, or None when
    /// no hearth is there to ask.
    fn ui_ask(self: &Arc<Self>, kind: &str, payload: Json, tx: async_channel::Sender<Ev>) -> Option<i64> {
        self.ui_owner.lock().unwrap().as_ref()?;
        let rid = self.ui_ids.fetch_add(1, Ordering::SeqCst) + 1;
        self.ui_pending.lock().unwrap().insert(rid, tx);
        let mut msg = payload;
        msg.insert("id".into(), json!(rid));
        msg.insert("type".into(), json!(kind));
        self.ui_call("Show", (py::dumps(&Value::Object(msg)),), Some(rid));
        Some(rid)
    }

    fn ui_update(self: &Arc<Self>, rid: i64, payload: Json) {
        if self.ui_owner.lock().unwrap().is_none() || !self.ui_pending.lock().unwrap().contains_key(&rid) { return; }
        let mut msg = payload;
        msg.insert("id".into(), json!(rid));
        msg.insert("type".into(), json!("update"));
        self.ui_call("Show", (py::dumps(&Value::Object(msg)),), None);
    }

    fn ui_dismiss(self: &Arc<Self>, rid: i64) {
        self.ui_pending.lock().unwrap().remove(&rid);
        self.ui_call("Dismiss", (rid as i32,), None);
    }

    fn ui_answer(&self, rid: i64, ans: Option<Json>) {
        if let Some(tx) = self.ui_pending.lock().unwrap().remove(&rid) { let _ = tx.try_send(Ev::Answer(ans)); }
    }
}

/// The Request object xdg-desktop-portal closes when the app gives up.
struct Request { tx: async_channel::Sender<Ev> }

#[zbus::interface(name = "org.freedesktop.impl.portal.Request")]
impl Request {
    async fn close(&self) {
        let _ = self.tx.try_send(Ev::Closed);
    }
}

/// Run one portal request through a hearth dialog. `finish(answer)` gives
/// (response, results) for an answer from the sheet; with `threaded` it runs
/// on a worker thread (slow work: printing), so other portal calls never wait.
async fn dialog(core: &Arc<Core>, server: &zbus::ObjectServer, handle: &OwnedObjectPath, kind: &str,
                payload: Json, finish: Finish, threaded: bool, state: Arc<DialogState>) -> (u32, Results) {
    let (tx, rx) = async_channel::unbounded();
    let _ = server.at(handle.as_ref(), Request { tx: tx.clone() }).await;
    let rid = core.ui_ask(kind, payload, tx.clone());
    *state.rid.lock().unwrap() = rid;
    let mut finish = Some(finish);
    let run = |f: Finish, ans: &Json| match f(ans) {
        Ok(r) => r,
        Err(e) => { log(&format!("{kind} answer failed: {e:#}")); (ENDED, Results::new()) }
    };
    let result = match rid {
        None => {
            log(&format!("{kind} asked with no hearth running: cancelled"));
            (ENDED, Results::new())
        }
        Some(rid) => loop {
            match rx.recv().await {
                Err(_) | Ok(Ev::Answer(None)) => break (ENDED, Results::new()),
                Ok(Ev::Closed) => { core.ui_dismiss(rid); break (ENDED, Results::new()) }
                Ok(Ev::Finished(r)) => break r,
                Ok(Ev::Answer(Some(ans))) => {
                    if py_int(&get_or(&ans, "response", json!(ENDED))) != Some(OK as i64) {
                        break (CANCELLED, Results::new());
                    }
                    let Some(f) = finish.take() else { continue };
                    if threaded {
                        let tx = tx.clone();
                        let kind = kind.to_owned();
                        std::thread::spawn(move || {
                            let r = match f(&ans) {
                                Ok(r) => r,
                                Err(e) => { log(&format!("{kind} answer failed: {e:#}")); (ENDED, Results::new()) }
                            };
                            let _ = tx.send_blocking(Ev::Finished(r));
                        });
                    } else {
                        break run(f, &ans);
                    }
                }
            }
        },
    };
    state.done.store(true, Ordering::SeqCst);
    let _ = server.remove::<Request, _>(handle.as_ref()).await;
    result
}

// --- helpers for the interfaces ------------------------------------------------------

/// A serialized GIcon (('themed', ['name']), ('file', 'uri'), ('bytes', ay))
/// -> an icon name or a file path hearth can show, or "".
fn icon_from_serialized(v: &ZV<'_>, cache_dir: PathBuf) -> String {
    let v = match v { ZV::Value(inner) => &**inner, other => other };
    match v {
        ZV::Str(s) => s.to_string(),
        ZV::Structure(st) if st.fields().len() == 2 => {
            let kind = match &st.fields()[0] { ZV::Str(s) => s.to_string(), _ => return String::new() };
            let data = match &st.fields()[1] { ZV::Value(inner) => &**inner, other => other };
            match (kind.as_str(), data) {
                ("themed", ZV::Array(a)) => a.inner().first().map(zstr).unwrap_or_default(),
                ("themed", ZV::Str(s)) if !s.is_empty() => s.to_string(),
                ("file", ZV::Str(uri)) => gio::uri_path(uri).unwrap_or_default(),
                ("bytes", ZV::Array(a)) if !a.is_empty() && a.inner().iter().all(|x| matches!(x, ZV::U8(_))) => {
                    let data: Vec<u8> = a.inner().iter().map(|x| if let ZV::U8(b) = x { *b } else { 0 }).collect();
                    use sha1::Digest;
                    let hex: String = sha1::Sha1::digest(&data).iter().map(|b| format!("{b:02x}")).collect();
                    let path = cache_dir.join(&hex[..16]);
                    let r = std::fs::create_dir_all(&cache_dir).and_then(|_| {
                        if !path.exists() { std::fs::write(&path, &data)?; }
                        Ok(())
                    });
                    if let Err(e) = r { log(&format!("icon: {e}")); return String::new(); }
                    path.to_string_lossy().into_owned()
                }
                _ => String::new(),
            }
        }
        _ => String::new(),
    }
}

fn portal_runtime_dir(part: &str) -> PathBuf {
    let base = hearth_common::env("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join("hearth-portal").join(part)
}

fn type_name(ctype: &str) -> String {
    if ctype.is_empty() { return String::new(); }
    if let Some(rest) = ctype.strip_prefix("x-scheme-handler/") { return format!("{rest} link"); }
    gio::content_type_description(ctype)
}

/// What the sheet calls the thing being opened: a file's name, a link's host.
fn target_name(target: &str) -> String {
    if target.is_empty() { return String::new(); }
    let (scheme, netloc, path) = gio::urlsplit(target);
    if !scheme.is_empty() && scheme != "file" && !netloc.is_empty() { return netloc; }
    let p = gio::unquote(if scheme == "file" { &path } else { target });
    let p = p.trim_end_matches('/');
    p.rsplit('/').next().unwrap_or("").to_owned()
}

fn choice_list(choices: &[String]) -> Vec<Value> {
    let mut out: Vec<Json> = Vec::new();
    for c in choices {
        let Some(info) = gio::app_info(c) else { continue };
        let d = info.display_name();
        let mut m = Json::new();
        m.insert("id".into(), json!(c));
        m.insert("name".into(), json!(if d.is_empty() { info.name() } else { d }));
        m.insert("icon".into(), json!(info.icon()));
        m.insert("comment".into(), json!(info.description()));
        out.push(m);
    }
    // Two apps with one name (a Flatpak and a system copy): say which.
    let names: Vec<Value> = out.iter().map(|a| a["name"].clone()).collect();
    for a in &mut out {
        if names.iter().filter(|n| **n == a["name"]).count() > 1 {
            let c = a["comment"].as_str().unwrap_or("").to_owned();
            let id = a["id"].as_str().unwrap_or("").to_owned();
            a.insert("comment".into(), json!(if c.is_empty() { id } else { format!("{c} · {id}") }));
        }
    }
    out.into_iter().map(Value::Object).collect()
}

struct User { id: String, name: String, image: String }

fn user_info() -> User {
    let uid = hearth_common::passwd::uid();
    let pw = hearth_common::passwd::by_uid(uid);
    let pw_name = pw.as_ref().map(|p| p.name.clone()).unwrap_or_default();
    let mut name = pw.as_ref().map(|p| p.gecos.split(',').next().unwrap_or("").to_owned()).unwrap_or_default();
    let mut image = String::new();
    let r = (|| -> anyhow::Result<()> {
        let sys = hearth_common::bus::system_timeout(Duration::from_secs(3))?;
        let acc = hearth_common::proxy(&sys, "org.freedesktop.Accounts", "/org/freedesktop/Accounts", "org.freedesktop.Accounts")?;
        let path: OwnedObjectPath = acc.call("FindUserByName", &(pw_name.as_str(),))?;
        let props = hearth_common::proxy(&sys, "org.freedesktop.Accounts", path.as_str(), PROPS)?;
        let p: HashMap<String, OwnedValue> = props.call("GetAll", &("org.freedesktop.Accounts.User",))?;
        let get = |k: &str| p.get(k).map(|v| zstr(v)).unwrap_or_default();
        let real = get("RealName");
        if !real.is_empty() { name = real; }
        let icon = get("IconFile");
        if !icon.is_empty() && std::path::Path::new(&icon).is_file() { image = icon; }
        Ok(())
    })();
    if let Err(e) = r { log(&format!("AccountsService: {e}")); }
    if image.is_empty() {
        for f in [".face", ".face.icon"] {
            let p = hearth_common::home().join(f);
            if p.is_file() { image = p.to_string_lossy().into_owned(); break; }
        }
    }
    User { name: if name.is_empty() { pw_name.clone() } else { name }, id: pw_name, image }
}

fn str_list(v: Option<&Value>) -> Vec<String> {
    match v {
        Some(Value::Array(a)) => a.iter().map(py::str).collect(),
        _ => Vec::new(),
    }
}

fn mailto_uri(o: &Json) -> String {
    let mut to = str_list(o.get("addresses"));
    if let Some(a) = o.get("address").filter(|v| py::truthy(v)) { to.insert(0, py::str(a)); }
    let mut params: Vec<(&str, String)> = Vec::new();
    for k in ["cc", "bcc"] {
        if o.get(k).is_some_and(py::truthy) { params.push((k, str_list(o.get(k)).join(","))); }
    }
    for k in ["subject", "body"] {
        if let Some(v) = o.get(k).filter(|v| py::truthy(v)) { params.push((k, py::str(v))); }
    }
    for a in str_list(o.get("attachments")) { params.push(("attach", a)); }
    let mut uri = format!("mailto:{}", to.iter().map(|a| gio::quote(a, "@")).collect::<Vec<_>>().join(","));
    if !params.is_empty() {
        uri.push('?');
        uri.push_str(&params.iter().map(|(k, v)| format!("{k}={}", gio::quote(v, ""))).collect::<Vec<_>>().join("&"));
    }
    uri
}

/// `gio mime x-scheme-handler/mailto`: (default, registered apps).
fn parse_gio_mime(text: &str) -> (Option<String>, Vec<String>) {
    let mut default = None;
    let mut registered = Vec::new();
    let mut section = "";
    for line in text.lines() {
        if let Some(app) = line.strip_prefix('\t') {
            if section == "registered" { registered.push(app.trim().to_owned()); }
            continue;
        }
        if line.starts_with("Default application") {
            default = line.rsplit_once(": ").map(|(_, a)| a.trim().to_owned());
        } else if line.starts_with("Registered applications") {
            section = "registered";
        } else {
            section = "";
        }
    }
    (default, registered)
}

/// almanac when it handles mailto:, else the default mail app.
fn mail_app() -> Option<String> {
    let out = std::process::Command::new("gio").args(["mime", "x-scheme-handler/mailto"])
        .env("LC_ALL", "C").stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).output().ok()?;
    let (default, apps) = parse_gio_mime(&String::from_utf8_lossy(&out.stdout));
    apps.iter().find(|a| a.to_lowercase().contains("almanac")).cloned()
        .or(default).or_else(|| apps.first().cloned())
}

/// Start a program in its own systemd scope, so it outlives this service.
fn spawn_detached(argv: &[String]) -> bool {
    use std::os::unix::process::CommandExt;
    let start = |argv: &[String]| {
        let mut c = std::process::Command::new(&argv[0]);
        c.args(&argv[1..]).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null());
        unsafe { c.pre_exec(|| { libc::setsid(); Ok(()) }); }
        c.spawn().map(|mut ch| { std::thread::spawn(move || { let _ = ch.wait(); }); })
    };
    let mut scoped: Vec<String> = ["systemd-run", "--user", "--scope", "--quiet", "--collect", "--"].map(String::from).to_vec();
    scoped.extend_from_slice(argv);
    if start(&scoped).is_ok() { return true; }
    match start(argv) {
        Ok(()) => true,
        Err(e) => { log(&format!("launch: {e}")); false }
    }
}

fn open_mailto(uri: &str) -> bool {
    let Some(app) = mail_app() else { log(&format!("no mail app for {uri}")); return false };
    match gio::app_info_for_desktop_id(&app) {
        Some(info) => spawn_detached(&["gio".into(), "launch".into(), info.path.to_string_lossy().into_owned(), uri.into()]),
        None => spawn_detached(&["xdg-open".into(), uri.into()]),
    }
}

// --- the backend's interfaces ---------------------------------------------------------

#[derive(Debug, zbus::DBusError)]
#[zbus(prefix = "org.freedesktop.portal.Error")]
enum PortalError {
    #[zbus(error)]
    ZBus(zbus::Error),
    NotFound(String),
}

struct Settings(Arc<Core>);

fn wanted(ns: &str, patterns: &[String]) -> bool {
    patterns.is_empty() || patterns.iter().any(|p| {
        p.is_empty() || p == ns || p.strip_suffix('*').is_some_and(|pre| ns.starts_with(pre))
    })
}

#[zbus::interface(name = "org.freedesktop.impl.portal.Settings")]
impl Settings {
    #[zbus(property, name = "version")]
    fn version(&self) -> u32 { 1 }

    async fn read_all(&self, patterns: Vec<String>) -> HashMap<String, HashMap<String, OwnedValue>> {
        self.0.namespaces().into_iter().filter(|(ns, _)| wanted(ns, &patterns)).collect()
    }

    async fn read(&self, ns: String, key: String) -> Result<OwnedValue, PortalError> {
        self.0.namespaces().remove(&ns).and_then(|mut m| m.remove(&key))
            .ok_or_else(|| PortalError::NotFound("Requested setting not found".into()))
    }

    #[zbus(signal)]
    async fn setting_changed(e: &zbus::object_server::SignalEmitter<'_>, ns: &str, key: &str, value: ZV<'_>) -> zbus::Result<()>;
}

struct Lockdown(Arc<Core>);

impl Lockdown {
    fn get(&self, key: &str) -> bool {
        self.0.lockdown().into_iter().find(|(k, _)| *k == key).map(|(_, v)| v).unwrap_or(false)
    }
}

#[zbus::interface(name = "org.freedesktop.impl.portal.Lockdown")]
impl Lockdown {
    #[zbus(property, name = "version")]
    fn version(&self) -> u32 { 1 }
    #[zbus(property, name = "disable-printing")]
    fn disable_printing(&self) -> bool { self.get("disable-printing") }
    #[zbus(property, name = "disable-save-to-disk")]
    fn disable_save_to_disk(&self) -> bool { self.get("disable-save-to-disk") }
    #[zbus(property, name = "disable-application-handlers")]
    fn disable_application_handlers(&self) -> bool { self.get("disable-application-handlers") }
    #[zbus(property, name = "disable-location")]
    fn disable_location(&self) -> bool { self.get("disable-location") }
    #[zbus(property, name = "disable-camera")]
    fn disable_camera(&self) -> bool { self.get("disable-camera") }
    #[zbus(property, name = "disable-microphone")]
    fn disable_microphone(&self) -> bool { self.get("disable-microphone") }
    #[zbus(property, name = "disable-sound-output")]
    fn disable_sound_output(&self) -> bool { self.get("disable-sound-output") }
}

struct Notification(Arc<Core>);

impl Notification {
    /// A notification server's action: back to the app.
    fn fdo_action(core: &Arc<Core>, fid: u32, key: &str) {
        let Some((app_id, nid, keys)) = core.notes_back.lock().unwrap().get(&fid).cloned() else { return };
        let Some((action, target)) = keys.get(key).cloned() else { return };
        let params: Vec<OwnedValue> = target.into_iter().collect();
        let core = core.clone();
        std::thread::spawn(move || {
            let info = gio::app_info(&app_id);
            let emit = |params: &Vec<OwnedValue>| core.emit(&format!("{IMPL}Notification"), "ActionInvoked",
                &(app_id.as_str(), nid.as_str(), action.as_str(), params));
            // A D-Bus activatable app gets "app.*" actions straight through
            // org.freedesktop.Application (started if needed), as GNOME does.
            if info.is_some_and(|i| i.boolean("DBusActivatable")) && action.starts_with("app.") {
                let path = format!("/{}", app_id.replace('.', "/").replace('-', "_"));
                let r = core.conn().call_method(Some(app_id.as_str()), path.as_str(), Some("org.freedesktop.Application"),
                    "ActivateAction", &(&action[4..], &params, HashMap::<String, OwnedValue>::new()));
                if let Err(e) = r { log(&format!("ActivateAction: {e}")); emit(&params); }
            } else {
                emit(&params);
            }
        });
    }

    fn fdo_closed(core: &Core, fid: u32) {
        if let Some((app_id, nid, _)) = core.notes_back.lock().unwrap().remove(&fid) {
            core.notes.lock().unwrap().remove(&(app_id, nid));
        }
    }

    fn watch_fdo(core: &Arc<Core>) {
        let core = core.clone();
        std::thread::spawn(move || {
            let run = || -> zbus::Result<()> {
                let rule = zbus::MatchRule::builder().msg_type(zbus::message::Type::Signal)
                    .interface("org.freedesktop.Notifications")?.path("/org/freedesktop/Notifications")?.build();
                let it = zbus::blocking::MessageIterator::for_match_rule(rule, core.conn(), None)?;
                for msg in it {
                    let Ok(msg) = msg else { continue };
                    let h = msg.header();
                    match h.member().map(|m| m.as_str()) {
                        Some("ActionInvoked") => if let Ok((fid, key)) = msg.body().deserialize::<(u32, String)>() {
                            Notification::fdo_action(&core, fid, &key);
                        },
                        Some("NotificationClosed") => if let Ok((fid, _)) = msg.body().deserialize::<(u32, u32)>() {
                            Notification::fdo_closed(&core, fid);
                        },
                        _ => {}
                    }
                }
                Ok(())
            };
            if let Err(e) = run() { log(&format!("notification signals: {e}")); }
        });
    }
}

#[zbus::interface(name = "org.freedesktop.impl.portal.Notification")]
impl Notification {
    #[zbus(property, name = "version")]
    fn version(&self) -> u32 { 1 }

    async fn add_notification(&self, #[zbus(connection)] conn: &zbus::Connection,
                              app_id: String, id: String, n: HashMap<String, OwnedValue>) -> Result<(), PortalError> {
        let mut actions: Vec<String> = Vec::new();
        let mut keys: ActionKeys = HashMap::new();
        if let Some(a) = n.get("default-action") {
            keys.insert("default".into(), (zstr(a), n.get("default-action-target").cloned()));
            actions.extend(["default".into(), String::new()]);
        }
        if let Some(ZV::Array(buttons)) = n.get("buttons").map(|v| &**v) {
            for (i, b) in buttons.inner().iter().enumerate() {
                let ZV::Dict(d) = b else { continue };
                let mut bm: HashMap<String, OwnedValue> = HashMap::new();
                for (k, v) in d.iter() {
                    let v = match v { ZV::Value(inner) => &**inner, o => o };
                    if let Ok(o) = OwnedValue::try_from(v.try_clone().map_err(zbus::Error::from)?) { bm.insert(zstr(k), o); }
                }
                let Some(action) = bm.get("action").map(|v| zstr(v)) else { continue };
                let k = format!("button-{i}");
                keys.insert(k.clone(), (action.clone(), bm.get("target").cloned()));
                actions.push(k);
                actions.push(bm.get("label").map(|v| zstr(v)).unwrap_or(action));
            }
        }
        let icon_v = n.get("icon").cloned();
        let aid = app_id.clone();
        let (icon, info, label) = off_thread(move || {
            let icon = icon_v.map(|v| icon_from_serialized(&v, portal_runtime_dir("icons"))).unwrap_or_default();
            let label = if aid.is_empty() { "An app".to_owned() } else { gio::app_label(&aid) };
            (icon, gio::app_info(&aid), label)
        }).await;
        let mut hints: HashMap<&str, ZV> = HashMap::new();
        if !app_id.is_empty() { hints.insert("desktop-entry", ZV::from(app_id.clone())); }
        let prio = n.get("priority").map(|v| zstr(v)).unwrap_or_else(|| "normal".into());
        let urgency: u8 = match prio.as_str() { "low" => 0, "urgent" => 2, _ => 1 };
        hints.insert("urgency", ZV::U8(urgency));
        if icon.starts_with('/') { hints.insert("image-path", ZV::from(icon.clone())); }
        if let Some(c) = n.get("category") { hints.insert("category", ZV::from(zstr(c))); }
        let body = match n.get("markup-body") {
            Some(b) => zstr(b),
            None => gio::markup_escape(&n.get("body").map(|v| zstr(v)).unwrap_or_default()),
        };
        let replaces = self.0.notes.lock().unwrap().get(&(app_id.clone(), id.clone())).copied().unwrap_or(0);
        let app_icon = if !icon.is_empty() && !icon.starts_with('/') { icon } else { gio::app_icon(info.as_ref()) };
        let title = n.get("title").map(|v| zstr(v)).unwrap_or_default();
        let reply = conn.call_method(Some("org.freedesktop.Notifications"), "/org/freedesktop/Notifications",
            Some("org.freedesktop.Notifications"), "Notify",
            &(label, replaces, app_icon, title, body, actions, hints, -1i32)).await;
        let fid: u32 = match reply.and_then(|m| m.body().deserialize::<u32>().map_err(zbus::Error::from)) {
            Ok(f) => f,
            Err(e) => { log(&format!("Notify failed: {e}")); return Err(PortalError::ZBus(e)); }
        };
        self.0.notes.lock().unwrap().insert((app_id.clone(), id.clone()), fid);
        self.0.notes_back.lock().unwrap().insert(fid, (app_id, id, keys));
        Ok(())
    }

    async fn remove_notification(&self, app_id: String, id: String) {
        let Some(fid) = self.0.notes.lock().unwrap().remove(&(app_id, id)) else { return };
        self.0.notes_back.lock().unwrap().remove(&fid);
        let core = self.0.clone();
        std::thread::spawn(move || {
            let _ = core.conn().call_method(Some("org.freedesktop.Notifications"), "/org/freedesktop/Notifications",
                Some("org.freedesktop.Notifications"), "CloseNotification", &(fid,));
        });
    }

    #[zbus(signal)]
    async fn action_invoked(e: &zbus::object_server::SignalEmitter<'_>, app_id: &str, id: &str, action: &str,
                            parameter: Vec<OwnedValue>) -> zbus::Result<()>;
}

struct Account(Arc<Core>);

#[zbus::interface(name = "org.freedesktop.impl.portal.Account")]
impl Account {
    #[zbus(property, name = "version")]
    fn version(&self) -> u32 { 1 }

    async fn get_user_information(&self, #[zbus(object_server)] server: &zbus::ObjectServer,
                                  handle: OwnedObjectPath, app_id: String, _window: String,
                                  options: HashMap<String, OwnedValue>) -> (u32, Results) {
        let o = plain(&options);
        let aid = app_id.clone();
        let (user, label, icon) = off_thread(move || {
            (user_info(), gio::app_label(&aid), gio::app_icon(gio::app_info(&aid).as_ref()))
        }).await;
        let payload = json!({"app": label, "appIcon": icon, "reason": get_or(&o, "reason", json!("")),
                             "user": user.id, "name": user.name, "image": user.image});
        let finish: Finish = Box::new(move |ans| {
            let share = ans.get("shareImage").map_or(true, py::truthy);
            let image = if share { user.image.clone() } else { String::new() };
            let mut r = Results::new();
            r.insert("id".into(), s(user.id.clone()));
            r.insert("name".into(), s(user.name.clone()));
            r.insert("image".into(), s(if image.is_empty() { String::new() } else { gio::filename_to_uri(&image) }));
            Ok((OK, r))
        });
        dialog(&self.0, server, &handle, "account", obj(payload), finish, false, Arc::default()).await
    }
}

fn obj(v: Value) -> Json { match v { Value::Object(m) => m, _ => Json::new() } }

struct Access(Arc<Core>);

#[zbus::interface(name = "org.freedesktop.impl.portal.Access")]
impl Access {
    #[zbus(property, name = "version")]
    fn version(&self) -> u32 { 1 }

    #[allow(clippy::too_many_arguments)]
    async fn access_dialog(&self, #[zbus(object_server)] server: &zbus::ObjectServer,
                           handle: OwnedObjectPath, app_id: String, _window: String, title: String,
                           subtitle: String, body: String, options: HashMap<String, OwnedValue>) -> (u32, Results) {
        let o = plain(&options);
        let mut choices: Vec<Value> = Vec::new();
        for c in o.get("choices").and_then(Value::as_array).cloned().unwrap_or_default() {
            let (Some(id), Some(label), Some(opts), Some(initial)) = (c.get(0), c.get(1), c.get(2).and_then(Value::as_array), c.get(3))
                else { continue };
            let opts: Vec<Value> = opts.iter().map(|x| json!({"value": x.get(0).cloned().unwrap_or(Value::Null),
                                                             "label": x.get(1).cloned().unwrap_or(Value::Null)})).collect();
            choices.push(json!({"id": id, "label": label, "options": opts, "initial": initial}));
        }
        let aid = app_id.clone();
        let (label, icon) = off_thread(move || {
            (if aid.is_empty() { String::new() } else { gio::app_label(&aid) }, gio::app_icon(gio::app_info(&aid).as_ref()))
        }).await;
        let payload = json!({"app": label, "appIcon": icon, "title": title, "subtitle": subtitle, "body": body,
                             "icon": get_or(&o, "icon", json!("")), "denyLabel": get_or(&o, "deny_label", json!("")),
                             "grantLabel": get_or(&o, "grant_label", json!("")), "choices": choices.clone()});
        let finish: Finish = Box::new(move |ans| {
            let picked = ans.get("choices").filter(|v| py::truthy(v)).cloned().unwrap_or(json!({}));
            let Some(picked) = picked.as_object() else { anyhow::bail!("'choices' is not a dict") };
            let mut res = zvariant::Array::new(&zvariant::Signature::try_from("(ss)").unwrap());
            for c in &choices {
                let id = py::str(&c["id"]);
                let v = py::str(picked.get(&id).unwrap_or(&c["initial"]));
                res.append(ZV::Structure(StructureBuilder::new().add_field(id).add_field(v).build()?))?;
            }
            let mut out = Results::new();
            if !res.is_empty() { out.insert("choices".into(), ov(ZV::Array(res))); }
            Ok((OK, out))
        });
        dialog(&self.0, server, &handle, "access", obj(payload), finish, false, Arc::default()).await
    }
}

struct AppChooser(Arc<Core>);

#[zbus::interface(name = "org.freedesktop.impl.portal.AppChooser")]
impl AppChooser {
    #[zbus(property, name = "version")]
    fn version(&self) -> u32 { 2 }

    async fn choose_application(&self, #[zbus(object_server)] server: &zbus::ObjectServer,
                                handle: OwnedObjectPath, app_id: String, _window: String, choices: Vec<String>,
                                options: HashMap<String, OwnedValue>) -> (u32, Results) {
        let o = plain(&options);
        let ctype = o.get("content_type").map(py::str).unwrap_or_default();
        let target = o.get("filename").filter(|v| py::truthy(v)).or(o.get("uri")).map(py::str).unwrap_or_default();
        let aid = app_id.clone();
        let ct = ctype.clone();
        let (label, list, tname) = off_thread(move || {
            (if aid.is_empty() { String::new() } else { gio::app_label(&aid) }, choice_list(&choices), type_name(&ct))
        }).await;
        let payload = json!({"app": label, "choices": list, "lastChoice": get_or(&o, "last_choice", json!("")),
                             "contentType": ctype, "typeName": tname, "target": target_name(&target)});
        let finish: Finish = Box::new(|ans| {
            let choice = py::str(&get_or(ans, "choice", json!("")));
            if choice.is_empty() { return Ok((CANCELLED, Results::new())); }
            let mut r = Results::new();
            r.insert("choice".into(), s(choice));
            Ok((OK, r))
        });
        let state = Arc::new(DialogState::default());
        self.0.choosers.lock().unwrap().insert(handle.to_string(), state.clone());
        let r = dialog(&self.0, server, &handle, "appchooser", obj(payload), finish, false, state).await;
        r
    }

    async fn update_choices(&self, handle: OwnedObjectPath, choices: Vec<String>) {
        let st = self.0.choosers.lock().unwrap().get(handle.as_str()).cloned();
        let Some(st) = st else { return };
        let rid = *st.rid.lock().unwrap();
        if st.done.load(Ordering::SeqCst) {
            self.0.choosers.lock().unwrap().remove(handle.as_str());
        } else if let Some(rid) = rid {
            let list = off_thread(move || choice_list(&choices)).await;
            self.0.ui_update(rid, obj(json!({"choices": list})));
        }
    }
}

struct DynamicLauncher(Arc<Core>);

#[zbus::interface(name = "org.freedesktop.impl.portal.DynamicLauncher")]
impl DynamicLauncher {
    #[zbus(property, name = "version")]
    fn version(&self) -> u32 { 1 }
    #[zbus(property, name = "SupportedLauncherTypes")]
    fn supported_launcher_types(&self) -> u32 { 3 }

    #[allow(clippy::too_many_arguments)]
    async fn prepare_install(&self, #[zbus(object_server)] server: &zbus::ObjectServer,
                             handle: OwnedObjectPath, app_id: String, _window: String, name: String,
                             icon_v: OwnedValue, options: HashMap<String, OwnedValue>) -> (u32, Results) {
        let o = plain(&options);
        let iv = icon_v.try_clone().ok();
        let aid = app_id.clone();
        let (icon, label) = off_thread(move || {
            (iv.map(|v| icon_from_serialized(&v, portal_runtime_dir("launcher-icons"))).unwrap_or_default(),
             if aid.is_empty() { String::new() } else { gio::app_label(&aid) })
        }).await;
        let editable = o.get("editable_name").map_or(true, py::truthy);
        let payload = json!({"app": label, "name": name, "icon": icon,
                             "webapp": o.get("launcher_type").map_or(Some(1), py_int) == Some(2),
                             "target": get_or(&o, "target", json!("")), "editableName": editable});
        let finish: Finish = Box::new(move |ans| {
            let given = ans.get("name").filter(|v| py::truthy(v)).map(py::str).unwrap_or_else(|| name.clone());
            let mut new = given.trim().to_owned();
            if new.is_empty() { new = name.clone(); }
            if !editable { new = name.clone(); }
            let mut r = Results::new();
            r.insert("name".into(), s(new));
            r.insert("icon".into(), icon_v.try_clone()?);
            Ok((OK, r))
        });
        dialog(&self.0, server, &handle, "launcher", obj(payload), finish, false, Arc::default()).await
    }

    async fn request_install_token(&self, _app_id: String, _options: HashMap<String, OwnedValue>) -> u32 {
        // Installing without asking is for software stores; there are none
        // here, so every app goes through PrepareInstall's sheet.
        ENDED
    }
}

struct Email;

#[zbus::interface(name = "org.freedesktop.impl.portal.Email")]
impl Email {
    #[zbus(property, name = "version")]
    fn version(&self) -> u32 { 3 }

    async fn compose_email(&self, _handle: OwnedObjectPath, _app_id: String, _window: String,
                           options: HashMap<String, OwnedValue>) -> (u32, Results) {
        let uri = mailto_uri(&plain(&options));
        let ok = off_thread(move || open_mailto(&uri)).await;
        (if ok { OK } else { ENDED }, Results::new())
    }
}

struct Print(Arc<Core>);

impl Print {
    #[allow(clippy::too_many_arguments)]
    async fn print_dialog(&self, server: &zbus::ObjectServer, handle: OwnedObjectPath, app_id: String,
                          title: String, settings: Json, options: Json, fd: Option<OwnedFd>) -> (u32, Results) {
        // Asking CUPS takes a second or two (network printers): off the loop.
        let aid = app_id.clone();
        let (printers, label) = off_thread(move || {
            (print::list_printers(), if aid.is_empty() { String::new() } else { gio::app_label(&aid) })
        }).await;
        let list = printers["printers"].as_array().cloned().unwrap_or_default();
        let media: HashMap<String, String> = list.iter()
            .map(|p| (py::str(&p["value"]), py::str(&p["media"]))).collect();
        let printer = settings.get("printer").filter(|v| py::truthy(v)).cloned().unwrap_or(printers["default"].clone());
        let ncopies = settings.get("n-copies").filter(|v| py::truthy(v)).cloned().unwrap_or(json!("1"));
        let copies = py_int(&ncopies).unwrap_or(1);
        let payload = json!({"app": label, "title": title, "printers": list, "printer": printer,
                             "copies": copies, "acceptLabel": get_or(&options, "accept_label", json!("")),
                             "preparing": fd.is_none()});
        let core = self.0.clone();
        let fd = fd.map(Arc::new);
        let finish: Finish = Box::new(move |ans| {
            let copies = py_int(&get_or(ans, "copies", json!(1))).ok_or_else(|| anyhow::anyhow!("bad copies"))?;
            let printer = py::str(&get_or(ans, "printer", json!("")));
            let job = Job {
                media: media.get(&printer).cloned().unwrap_or_default(),
                printer,
                copies: copies.max(1),
                pages: py::str(&get_or(ans, "pages", json!(""))).replace(' ', ""),
                duplex: py::str(&get_or(ans, "duplex", json!(""))),
                orientation: py::str(&get_or(ans, "orientation", json!("portrait"))),
                color: ans.get("color").cloned().unwrap_or(Value::Null),
            };
            if job.printer.is_empty() { return Ok((ENDED, Results::new())); }
            if let Some(fd) = &fd {
                return Ok((if print::run_print(fd, &title, &job) { OK } else { ENDED }, Results::new()));
            }
            let token = core.print_token_ids.fetch_add(1, Ordering::SeqCst) + 1;
            let settings: HashMap<String, OwnedValue> = print::gtk_print_settings(&job).into_iter()
                .map(|(k, v)| (k.to_owned(), s(v))).collect();
            let setup: HashMap<String, OwnedValue> = print::gtk_page_setup(&job).into_iter()
                .map(|(k, v)| (k.to_owned(), match v { print::Setup::S(t) => s(t), print::Setup::D(d) => ov(ZV::F64(d)) })).collect();
            core.print_tokens.lock().unwrap().insert(token, job);
            let mut r = Results::new();
            r.insert("settings".into(), ov(ZV::from(settings)));
            r.insert("page-setup".into(), ov(ZV::from(setup)));
            r.insert("token".into(), ov(ZV::U32(token)));
            Ok((OK, r))
        });
        // The document is printed (or not) by the time it answers; the fd
        // goes with the finish closure.
        dialog(&self.0, server, &handle, "print", obj(payload), finish, true, Arc::default()).await
    }
}

#[zbus::interface(name = "org.freedesktop.impl.portal.Print")]
impl Print {
    #[zbus(property, name = "version")]
    fn version(&self) -> u32 { 1 }

    #[allow(clippy::too_many_arguments)]
    async fn prepare_print(&self, #[zbus(object_server)] server: &zbus::ObjectServer,
                           handle: OwnedObjectPath, app_id: String, _window: String, title: String,
                           settings: HashMap<String, OwnedValue>, _page_setup: HashMap<String, OwnedValue>,
                           options: HashMap<String, OwnedValue>) -> (u32, Results) {
        self.print_dialog(server, handle, app_id, title, plain(&settings), plain(&options), None).await
    }

    #[allow(clippy::too_many_arguments)]
    async fn print(&self, #[zbus(object_server)] server: &zbus::ObjectServer,
                   handle: OwnedObjectPath, app_id: String, _window: String, title: String,
                   fd: zvariant::OwnedFd, options: HashMap<String, OwnedValue>) -> (u32, Results) {
        let o = plain(&options);
        let fd: OwnedFd = fd.into();
        let token = o.get("token").and_then(py_int).unwrap_or(0);
        let prepared = u32::try_from(token).ok().and_then(|t| self.0.print_tokens.lock().unwrap().remove(&t));
        if let Some(job) = prepared {
            let ok = off_thread(move || print::run_print(&fd, &title, &job)).await;
            return (if ok { OK } else { ENDED }, Results::new());
        }
        self.print_dialog(server, handle, app_id, title, Json::new(), o, Some(fd)).await
    }
}

struct Backend(Arc<Core>);

#[zbus::interface(name = "io.github.benwbooth.hearth.PortalBackend")]
impl Backend {
    /// An answer from the relay.
    async fn answer(&self, rid: i32, text: String) {
        let ans = serde_json::from_str::<Value>(&text).ok().and_then(|v| v.as_object().cloned());
        self.0.ui_answer(rid as i64, ans);
    }
}

fn serve(name: &str) -> anyhow::Result<i32> {
    let conn = hearth_common::bus::session()?;
    let core = Core::new();
    let _ = core.conn.set(conn.clone());
    core.watch_ui_owner();
    core.watch_dconf();
    core.watch_files();
    Notification::watch_fdo(&core);
    let srv = conn.object_server();
    srv.at(PATH, Settings(core.clone()))?;
    srv.at(PATH, Notification(core.clone()))?;
    srv.at(PATH, Lockdown(core.clone()))?;
    srv.at(PATH, Account(core.clone()))?;
    srv.at(PATH, Access(core.clone()))?;
    srv.at(PATH, AppChooser(core.clone()))?;
    srv.at(PATH, Email)?;
    srv.at(PATH, DynamicLauncher(core.clone()))?;
    srv.at(PATH, Print(core.clone()))?;
    srv.at(PATH, Backend(core.clone()))?;
    request_name(&conn, name)?;
    log(&format!("serving {name}"));
    loop { std::thread::park(); }
}

/// Own `name` without queueing (dbus-python's BusName(do_not_queue=True)).
fn request_name(conn: &zbus::blocking::Connection, name: &str) -> anyhow::Result<()> {
    use zbus::fdo::{RequestNameFlags, RequestNameReply};
    let dbus = zbus::blocking::fdo::DBusProxy::new(conn)?;
    match dbus.request_name(zbus::names::WellKnownName::try_from(name)?, RequestNameFlags::DoNotQueue.into())? {
        RequestNameReply::PrimaryOwner | RequestNameReply::AlreadyOwner => Ok(()),
        _ => anyhow::bail!("name {name} is taken"),
    }
}

// --- the relay hearth runs -------------------------------------------------------------

fn emit_line(text: &str) {
    let mut out = std::io::stdout().lock();
    if writeln!(out, "{text}").and_then(|_| out.flush()).is_err() { std::process::exit(0); }
}

struct Relay;

#[zbus::interface(name = "io.github.benwbooth.hearth.PortalUI")]
impl Relay {
    async fn show(&self, text: String) { emit_line(&text); }
    async fn dismiss(&self, rid: i32) { emit_line(&py::dumps(&json!({"id": rid, "type": "close"}))); }
}

fn run_relay(backend: &str) -> anyhow::Result<i32> {
    let conn = hearth_common::bus::session()?;
    conn.object_server().at(UI_PATH, Relay)?;
    request_name(&conn, UI_NAME)?;
    log(&format!("dialog relay up as {}", conn.unique_name().map(|n| n.to_string()).unwrap_or_default()));
    let stdin = std::io::stdin();
    for line in stdin.lock().split(b'\n') {
        let Ok(line) = line else { break };
        let line = String::from_utf8_lossy(&line).into_owned();
        if line.trim().is_empty() { continue; }
        let parsed = serde_json::from_str::<Value>(&line).ok().and_then(|v| v.as_object().cloned())
            .and_then(|mut m| { let id = m.shift_remove("id")?; Some((py_int(&id)?, m)) });
        let Some((rid, msg)) = parsed else { log("bad answer line"); continue };
        let text = py::dumps(&Value::Object(msg));
        let conn = conn.clone();
        let backend = backend.to_owned();
        std::thread::spawn(move || {
            if let Err(e) = conn.call_method(Some(backend.as_str()), PATH, Some(BACKEND_IFACE), "Answer", &(rid as i32, text)) {
                log(&format!("Answer: {e}"));
            }
        });
    }
    Ok(0)
}

pub fn main(args: Vec<String>) -> anyhow::Result<i32> {
    let mode = args.get(1).cloned().unwrap_or_else(|| "serve".into());
    let name = match args.iter().position(|a| a == "--name") {
        Some(i) => args.get(i + 1).cloned().ok_or_else(|| anyhow::anyhow!("--name needs a name"))?,
        None => BUS_NAME.to_owned(),
    };
    match mode.as_str() {
        "ui" => run_relay(&name),
        "serve" => serve(&name),
        _ => { eprintln!("{USAGE}"); Ok(1) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dump() {
        let d = parse_dconf_dump("[desktop/interface]\ncolor-scheme='prefer-dark'\nfont-name='Noto Sans 10'\nbad=[\n\n[/]\nx=1\n");
        assert_eq!(d["org.gnome.desktop.interface"]["color-scheme"], GV::S("prefer-dark".into()));
        assert!(!d["org.gnome.desktop.interface"].contains_key("bad"));
        assert_eq!(d["org.gnome"]["x"], GV::I(1));
    }

    #[test]
    fn colours() {
        assert_eq!(hex_to_rgb("#ff8000"), Some([1.0, 128.0 / 255.0, 0.0]));
        assert_eq!(hex_to_rgb("#80ff8000"), Some([1.0, 128.0 / 255.0, 0.0]));
        assert_eq!(hex_to_rgb("#fff"), None);
        assert_eq!(hex_to_rgb("#gg0000"), None);
    }

    #[test]
    fn patterns() {
        assert!(wanted("org.gnome.x", &[]));
        assert!(wanted("org.gnome.x", &["org.gnome.*".into()]));
        assert!(!wanted("org.kde.x", &["org.gnome.*".into()]));
        assert!(wanted("org.kde.x", &["".into()]));
    }

    #[test]
    fn targets() {
        assert_eq!(target_name("https://example.com/a/b"), "example.com");
        assert_eq!(target_name("file:///home/x/a%20b.pdf"), "a b.pdf");
        assert_eq!(target_name("/home/x/dir/"), "dir");
        assert_eq!(target_name(""), "");
    }

    #[test]
    fn mailto() {
        let o = obj(json!({"address": "a@b.c", "addresses": ["d e@f"], "cc": ["x@y", "z@w"], "subject": "Hi & bye",
                           "body": "", "attachments": ["/tmp/a b.pdf"]}));
        assert_eq!(mailto_uri(&o), "mailto:a@b.c,d%20e@f?cc=x%40y%2Cz%40w&subject=Hi%20%26%20bye&attach=%2Ftmp%2Fa%20b.pdf");
    }

    #[test]
    fn gio_mime() {
        let t = "Default application for “x-scheme-handler/mailto”: almanac.desktop\nRegistered applications:\n\tbrave.desktop\n\talmanac.desktop\nRecommended applications:\n\tother.desktop\n";
        assert_eq!(parse_gio_mime(t), (Some("almanac.desktop".into()), vec!["brave.desktop".into(), "almanac.desktop".into()]));
        assert_eq!(parse_gio_mime("No default applications for “x”\n"), (None, vec![]));
    }

    #[test]
    fn kde_groups() {
        let tmp = std::env::temp_dir().join(format!("hearth-portal-test-{}", std::process::id()));
        std::fs::create_dir_all(&tmp).unwrap();
        std::fs::write(tmp.join("kdeglobals"), "[General]\nColorScheme=Hearth\n#c=1\n[Colors:View][Inactive]\n k = v=w \n").unwrap();
        // SAFETY: tests in this module that read env run single-threaded here.
        unsafe { std::env::set_var("XDG_CONFIG_HOME", &tmp); }
        let g = read_kdeglobals();
        assert_eq!(g["General"]["ColorScheme"], "Hearth");
        assert_eq!(g["Colors:View\x1dInactive"]["k"], " v=w ");
        std::fs::remove_dir_all(&tmp).unwrap();
    }
}
