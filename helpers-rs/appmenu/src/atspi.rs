//! A small AT-SPI client over zbus: the accessibility bus (org.a11y.Bus
//! GetAddress), the desktop's applications and their accessibles, with the
//! calls hearth-atspi-menu makes. Nothing an app shows is cached (libatspi's
//! cache is what the Python reader turned off for the app it read: under a
//! main loop it never saw a popup appear); every question goes to the app.
//! Only what keeps apps from hanging is remembered: which ones just timed
//! out, and which objects sit in their app's own AtkPlug.

use anyhow::{Result, anyhow};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};
use zbus::blocking::Connection;
use zbus::zvariant::{OwnedObjectPath, OwnedValue};

pub mod role {
    pub const ACCELERATOR_LABEL: u32 = 1;
    pub const CHECK_BOX: u32 = 7;
    pub const CHECK_MENU_ITEM: u32 = 8;
    pub const DIALOG: u32 = 16;
    pub const FILLER: u32 = 20;
    pub const FRAME: u32 = 23;
    pub const LABEL: u32 = 29;
    pub const LIST: u32 = 31;
    pub const LIST_ITEM: u32 = 32;
    pub const MENU: u32 = 33;
    pub const MENU_BAR: u32 = 34;
    pub const MENU_ITEM: u32 = 35;
    pub const PAGE_TAB: u32 = 37;
    pub const PAGE_TAB_LIST: u32 = 38;
    pub const PANEL: u32 = 39;
    pub const POPUP_MENU: u32 = 41;
    pub const PUSH_BUTTON: u32 = 43;
    pub const RADIO_BUTTON: u32 = 44;
    pub const RADIO_MENU_ITEM: u32 = 45;
    pub const SCROLL_PANE: u32 = 49;
    pub const SEPARATOR: u32 = 50;
    pub const TABLE: u32 = 55;
    pub const TERMINAL: u32 = 60;
    pub const TEXT: u32 = 61;
    pub const TOGGLE_BUTTON: u32 = 62;
    pub const TOOL_BAR: u32 = 63;
    pub const TREE: u32 = 65;
    pub const TREE_TABLE: u32 = 66;
    pub const APPLICATION: u32 = 75;
    pub const EMBEDDED: u32 = 78;
    pub const ENTRY: u32 = 79;
    pub const DOCUMENT_FRAME: u32 = 82;
    pub const SECTION: u32 = 85;
    pub const LINK: u32 = 88;
    pub const DOCUMENT_WEB: u32 = 95;
    pub const LIST_BOX: u32 = 98;
    pub const STATIC: u32 = 116;
    pub const PUSH_BUTTON_MENU: u32 = 129;
    pub const SWITCH: u32 = 130;
}

pub mod state {
    pub const ACTIVE: u32 = 1;
    pub const CHECKED: u32 = 4;
    pub const ENABLED: u32 = 8;
    pub const EXPANDED: u32 = 10;
    pub const SENSITIVE: u32 = 24;
    pub const SHOWING: u32 = 25;
    pub const VISIBLE: u32 = 30;
    pub const HAS_POPUP: u32 = 42;
}

pub const RELATION_LABELLED_BY: u32 = 2;
const COORD_WINDOW: u32 = 1;
const NULL_PATH: &str = "/org/a11y/atspi/null";
const ROOT_PATH: &str = "/org/a11y/atspi/accessible/root";
const ACCESSIBLE: &str = "org.a11y.atspi.Accessible";

/// A set of AT-SPI states.
#[derive(Clone, Copy, Debug, Default)]
pub struct States(pub u64);

impl States {
    pub fn contains(&self, s: u32) -> bool {
        s < 64 && self.0 & (1 << s) != 0
    }
}

/// Extents: x, y, width, height.
#[derive(Clone, Copy, Debug, Default)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// An accessible: its app's bus name and object path. Two are the same
/// object when both are equal (libatspi hands out one object per pair).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Acc {
    pub bus: Arc<str>,
    pub path: Arc<str>,
}

struct Bus {
    conn: Connection,
    pids: RefCell<HashMap<Arc<str>, u32>>,
}

thread_local! {
    static BUS: RefCell<Option<Rc<Bus>>> = const { RefCell::new(None) };
    /// Apps whose last call timed out, and when (see `call`).
    static HUNG: RefCell<HashMap<Arc<str>, Instant>> = RefCell::new(HashMap::new());
    /// Whether an object sits in its own process's AtkPlug (see `in_own_plug`).
    static IN_PLUG: RefCell<HashMap<Acc, bool>> = RefCell::new(HashMap::new());
}
use std::rc::Rc;

/// How long an app that timed out is left alone. A GTK app blocked in a
/// synchronous D-Bus call to itself (see `in_own_plug`) stays blocked for
/// D-Bus's default timeout, 25 s; every call sent meanwhile only queues up
/// more work for it.
const HUNG_FOR: Duration = Duration::from_secs(25);

/// The accessibility bus's address if something answers there, else
/// None. Asked without auto-start: on a test's private session bus, an
/// auto-started at-spi-bus-launcher's socket can replace the live session's
/// ($XDG_RUNTIME_DIR/at-spi/bus_0) and dies with the test. The socket is
/// checked before use.
fn a11y_bus() -> Option<String> {
    let mut addr = hearth_common::env("AT_SPI_BUS_ADDRESS").unwrap_or_default();
    if addr.is_empty() {
        let r = (|| -> Result<String> {
            let conn = hearth_common::bus::session_timeout(Duration::from_secs(2))?;
            let p = hearth_common::proxy(&conn, "org.a11y.Bus", "/org/a11y/bus", "org.a11y.Bus")?;
            let a: Option<String> = p.call_with_flags("GetAddress", zbus::proxy::MethodFlags::NoAutoStart.into(), &())?;
            a.ok_or_else(|| anyhow!("no reply"))
        })();
        match r {
            Ok(a) => addr = a,
            Err(e) => {
                crate::util::err(format!("no accessibility bus: {e}"));
                return None;
            }
        }
    }
    for part in addr.split(';') {
        let (kind, rest) = part.split_once(':').unwrap_or((part, ""));
        if kind != "unix" {
            continue;
        }
        let kv: HashMap<&str, &str> = rest.split(',').filter_map(|x| x.split_once('=')).collect();
        let res = if let Some(p) = kv.get("path") {
            std::os::unix::net::UnixStream::connect(p).map(drop)
        } else if let Some(a) = kv.get("abstract") {
            use std::os::linux::net::SocketAddrExt;
            std::os::unix::net::SocketAddr::from_abstract_name(a.as_bytes())
                .and_then(|sa| std::os::unix::net::UnixStream::connect_addr(&sa)).map(drop)
        } else {
            continue;
        };
        match res {
            Ok(()) => return Some(addr),
            Err(e) => crate::util::err(format!("accessibility bus {addr} unreachable: {e}")),
        }
    }
    None
}

fn bus() -> Result<Rc<Bus>> {
    if let Some(b) = BUS.with(|b| b.borrow().clone()) {
        return Ok(b);
    }
    // A missing bus isn't remembered: it may come back (at-spi-dbus-bus
    // restarted), and the next request tries again.
    let addr = a11y_bus().ok_or_else(|| anyhow!("no accessibility bus"))?;
    // (libatspi's timeout for a call: 800 ms.)
    let conn = zbus::blocking::connection::Builder::address(addr.as_str())?
        .method_timeout(Duration::from_millis(800)).build()
        .map_err(|e| { crate::util::err(format!("AT-SPI unavailable: {e}")); e })?;
    let b = Rc::new(Bus { conn, pids: RefCell::new(HashMap::new()) });
    BUS.with(|x| *x.borrow_mut() = Some(b.clone()));
    Ok(b)
}

/// Whether the accessibility bus can be reached (connects on first use).
pub fn available() -> bool {
    bus().is_ok()
}

/// The desktop (the registry's root): its children are the applications.
pub fn desktop() -> Acc {
    Acc { bus: "org.a11y.atspi.Registry".into(), path: ROOT_PATH.into() }
}

fn call<B, R>(a: &Acc, iface: &str, method: &str, body: &B) -> Result<R>
where
    B: serde::Serialize + zbus::zvariant::DynamicType,
    R: for<'d> zbus::zvariant::DynamicDeserialize<'d>,
{
    let b = bus()?;
    let hung = HUNG.with(|h| {
        let mut h = h.borrow_mut();
        match h.get(&a.bus) {
            Some(t) if t.elapsed() < HUNG_FOR => true,
            Some(_) => {
                h.remove(&a.bus);
                false
            }
            None => false,
        }
    });
    if hung {
        return Err(anyhow!("{} not answering (timed out lately)", a.bus));
    }
    match b.conn.call_method(Some(&*a.bus), &*a.path, Some(iface), method, body) {
        Ok(m) => Ok(m.body().deserialize()?),
        Err(e) => {
            if is_timeout(&e) {
                HUNG.with(|h| h.borrow_mut().insert(a.bus.clone(), Instant::now()));
            }
            Err(e.into())
        }
    }
}

fn is_timeout(e: &zbus::Error) -> bool {
    matches!(e, zbus::Error::InputOutput(io) if io.kind() == std::io::ErrorKind::TimedOut)
}

fn prop<T>(a: &Acc, iface: &str, name: &str) -> Result<T>
where
    T: TryFrom<OwnedValue>,
    <T as TryFrom<OwnedValue>>::Error: Into<zbus::zvariant::Error>,
{
    let v: OwnedValue = call(a, "org.freedesktop.DBus.Properties", "Get", &(iface, name))?;
    T::try_from(v).map_err(|e| anyhow!(Into::<zbus::zvariant::Error>::into(e)))
}

fn acc_of(r: (String, OwnedObjectPath)) -> Option<Acc> {
    if r.1.as_str() == NULL_PATH || r.0.is_empty() {
        return None;
    }
    Some(Acc { bus: r.0.into(), path: r.1.as_str().into() })
}

impl Acc {
    pub fn role(&self) -> Result<u32> {
        call(self, ACCESSIBLE, "GetRole", &())
    }

    pub fn role_name(&self) -> Result<String> {
        call(self, ACCESSIBLE, "GetRoleName", &())
    }

    pub fn name(&self) -> Result<String> {
        prop(self, ACCESSIBLE, "Name")
    }

    pub fn child_count(&self) -> Result<i32> {
        prop(self, ACCESSIBLE, "ChildCount")
    }

    pub fn child(&self, i: i32) -> Result<Option<Acc>> {
        let r: (String, OwnedObjectPath) = call(self, ACCESSIBLE, "GetChildAtIndex", &(i,))?;
        Ok(acc_of(r))
    }

    /// The first `limit` children (one call; child by child when the app
    /// doesn't answer GetChildren).
    pub fn children(&self, limit: usize) -> Result<Vec<Option<Acc>>> {
        match call::<_, Vec<(String, OwnedObjectPath)>>(self, ACCESSIBLE, "GetChildren", &()) {
            Ok(v) => Ok(v.into_iter().take(limit).map(acc_of).collect()),
            Err(_) => {
                let n = self.child_count()?.max(0) as usize;
                (0..n.min(limit)).map(|i| self.child(i as i32)).collect()
            }
        }
    }

    pub fn parent(&self) -> Result<Option<Acc>> {
        let v: OwnedValue = call(self, "org.freedesktop.DBus.Properties", "Get", &(ACCESSIBLE, "Parent"))?;
        let s = zbus::zvariant::Structure::try_from(v)?;
        let f = s.fields();
        if f.len() != 2 {
            return Ok(None);
        }
        let busname = match &f[0] { zbus::zvariant::Value::Str(s) => s.to_string(), _ => return Ok(None) };
        let path = match &f[1] { zbus::zvariant::Value::ObjectPath(p) => p.to_string(), _ => return Ok(None) };
        Ok(acc_of((busname, OwnedObjectPath::try_from(path)?)))
    }

    pub fn states(&self) -> Result<States> {
        let v: Vec<u32> = call(self, ACCESSIBLE, "GetState", &())?;
        Ok(States(v.first().copied().unwrap_or(0) as u64 | (v.get(1).copied().unwrap_or(0) as u64) << 32))
    }

    pub fn attributes(&self) -> Result<HashMap<String, String>> {
        call(self, ACCESSIBLE, "GetAttributes", &())
    }

    pub fn relations(&self) -> Result<Vec<(u32, Vec<Acc>)>> {
        let v: Vec<(u32, Vec<(String, OwnedObjectPath)>)> = call(self, ACCESSIBLE, "GetRelationSet", &())?;
        Ok(v.into_iter().map(|(t, targets)| (t, targets.into_iter().filter_map(acc_of).collect())).collect())
    }

    /// The pid of the app's connection to the accessibility bus.
    pub fn process_id(&self) -> Result<u32> {
        let b = bus()?;
        if let Some(p) = b.pids.borrow().get(&self.bus) {
            return Ok(*p);
        }
        let m = b.conn.call_method(Some("org.freedesktop.DBus"), "/org/freedesktop/DBus",
            Some("org.freedesktop.DBus"), "GetConnectionUnixProcessID", &(&*self.bus,))?;
        let p: u32 = m.body().deserialize()?;
        b.pids.borrow_mut().insert(self.bus.clone(), p);
        Ok(p)
    }

    fn app_root(&self) -> Acc {
        Acc { bus: self.bus.clone(), path: ROOT_PATH.into() }
    }

    pub fn toolkit_name(&self) -> Result<String> {
        prop(&self.app_root(), "org.a11y.atspi.Application", "ToolkitName")
    }

    pub fn toolkit_version(&self) -> Result<String> {
        prop(&self.app_root(), "org.a11y.atspi.Application", "Version")
    }

    /// Extents in window coordinates. Not asked inside an app's own
    /// AtkPlug (see `in_own_plug`): that hangs the app.
    pub fn extents(&self) -> Result<Rect> {
        if self.in_own_plug() {
            return Err(anyhow!("{} {} is in its app's own AtkPlug: no extents", self.bus, self.path));
        }
        let (x, y, width, height): (i32, i32, i32, i32) =
            call(self, "org.a11y.atspi.Component", "GetExtents", &(COORD_WINDOW,))?;
        Ok(Rect { x, y, width, height })
    }

    /// Whether this object is inside an AtkPlug embedded in an AtkSocket of
    /// the same process (Flutter's Linux embedder: its semantics tree is a
    /// plug in the window's socket). at-spi2-atk answers such an object's
    /// GetExtents by asking the socket over D-Bus, i.e. the app calls itself
    /// synchronously from its main loop and hangs until D-Bus's 25 s timeout
    /// (BlueBubbles froze after every focus change). The tell: going up the
    /// parents never reaches the app's root; the top is the socket, a filler
    /// with no parent. Ordinary widgets reach the root. Known answers are
    /// kept for every object on the way.
    fn in_own_plug(&self) -> bool {
        let known = |a: &Acc| IN_PLUG.with(|m| m.borrow().get(a).copied());
        if let Some(v) = known(self) {
            return v;
        }
        let mut chain = vec![];
        let mut cur = self.clone();
        let verdict = loop {
            if &*cur.path == ROOT_PATH {
                break false;
            }
            if let Some(v) = known(&cur) {
                break v;
            }
            chain.push(cur.clone());
            if chain.len() > 64 {
                break false;
            }
            match cur.parent() {
                // Another process's socket forwards elsewhere: no hang.
                Ok(Some(p)) if p.bus != cur.bus => break false,
                Ok(Some(p)) => cur = p,
                Ok(None) => break chain.len() > 1 && cur.role().is_ok_and(|r| r == role::FILLER),
                Err(_) => break false,
            }
        };
        IN_PLUG.with(|m| {
            let mut m = m.borrow_mut();
            if m.len() > 20_000 {
                m.clear();
            }
            for a in chain {
                m.insert(a, verdict);
            }
        });
        verdict
    }

    pub fn n_actions(&self) -> Result<i32> {
        prop(self, "org.a11y.atspi.Action", "NActions")
    }

    pub fn action_name(&self, i: i32) -> Result<String> {
        call(self, "org.a11y.atspi.Action", "GetName", &(i,))
    }

    pub fn key_binding(&self, i: i32) -> Result<String> {
        call(self, "org.a11y.atspi.Action", "GetKeyBinding", &(i,))
    }

    pub fn do_action(&self, i: i32) -> Result<bool> {
        call(self, "org.a11y.atspi.Action", "DoAction", &(i,))
    }

    pub fn text(&self) -> Result<String> {
        call(self, "org.a11y.atspi.Text", "GetText", &(0i32, -1i32))
    }
}

// ---------------------------------------------------------------- events

/// object:state-changed:showing events, while listened for: (source,
/// detail1). Read by `drain`, without a main loop.
pub struct ShowingListener {
    rx: mpsc::Receiver<(Acc, i32)>,
    on: Arc<AtomicBool>,
}

const SHOWING_RULE: &str =
    "type='signal',interface='org.a11y.atspi.Event.Object',member='StateChanged',arg0='showing'";

thread_local! {
    static LISTENER: RefCell<Option<(mpsc::Receiver<(Acc, i32)>, Arc<AtomicBool>)>> = const { RefCell::new(None) };
}

impl ShowingListener {
    /// Register for "object:state-changed:showing" (the registry tells the
    /// apps to send it) and start collecting.
    pub fn start() -> Result<ShowingListener> {
        let b = bus()?;
        let (rx, on) = match LISTENER.with(|l| l.borrow_mut().take()) {
            Some(x) => x,
            None => {
                // One reader for the connection's incoming signals, for the
                // life of the process; it forwards only while `on`.
                let (tx, rx) = mpsc::channel();
                let on = Arc::new(AtomicBool::new(false));
                let flag = on.clone();
                let it = zbus::blocking::MessageIterator::from(b.conn.clone());
                std::thread::spawn(move || {
                    for m in it.flatten() {
                        if !flag.load(Ordering::Relaxed) {
                            continue;
                        }
                        let h = m.header();
                        if h.message_type() != zbus::message::Type::Signal
                            || h.member().map(|x| x.as_str()) != Some("StateChanged") {
                            continue;
                        }
                        let (Some(s), Some(p)) = (h.sender(), h.path()) else { continue };
                        let body = m.body();
                        let Ok(st) = body.deserialize::<zbus::zvariant::Structure>() else { continue };
                        let f = st.fields();
                        let kind = match f.first() { Some(zbus::zvariant::Value::Str(k)) => k.as_str() == "showing", _ => false };
                        let d1 = match f.get(1) { Some(zbus::zvariant::Value::I32(d)) => *d, _ => 0 };
                        if kind && tx.send((Acc { bus: s.as_str().into(), path: p.as_str().into() }, d1)).is_err() {
                            break;
                        }
                    }
                });
                (rx, on)
            }
        };
        while rx.try_recv().is_ok() {}
        on.store(true, Ordering::Relaxed);
        let dbus = zbus::blocking::fdo::DBusProxy::new(&b.conn)?;
        dbus.add_match_rule(SHOWING_RULE.try_into()?)?;
        let reg = hearth_common::proxy(&b.conn, "org.a11y.atspi.Registry", "/org/a11y/atspi/registry", "org.a11y.atspi.Registry")?;
        let r: zbus::Result<()> = reg.call("RegisterEvent", &("object:state-changed:showing", Vec::<String>::new(), ""));
        if let Err(e) = r {
            on.store(false, Ordering::Relaxed);
            let _ = dbus.remove_match_rule(SHOWING_RULE.try_into()?);
            LISTENER.with(|l| *l.borrow_mut() = Some((rx, on)));
            return Err(e.into());
        }
        Ok(ShowingListener { rx, on })
    }

    /// The events that came since the last look.
    pub fn drain(&self) -> Vec<(Acc, i32)> {
        let mut v = Vec::new();
        while let Ok(e) = self.rx.try_recv() {
            v.push(e);
        }
        v
    }

    pub fn stop(self) {
        self.on.store(false, Ordering::Relaxed);
        if let Ok(b) = bus() {
            if let Ok(reg) = hearth_common::proxy(&b.conn, "org.a11y.atspi.Registry", "/org/a11y/atspi/registry", "org.a11y.atspi.Registry") {
                let _: zbus::Result<()> = reg.call("DeregisterEvent", &("object:state-changed:showing", ""));
            }
            if let (Ok(dbus), Ok(rule)) = (zbus::blocking::fdo::DBusProxy::new(&b.conn), SHOWING_RULE.try_into()) {
                let _ = dbus.remove_match_rule(rule);
            }
        }
        LISTENER.with(|l| *l.borrow_mut() = Some((self.rx, self.on)));
    }
}
