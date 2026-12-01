//! hearth-appmenu's main loop: everything lives on one thread, as it did
//! under GLib. D-Bus calls run on worker threads and their replies come
//! back here as events; signals arrive through one reader of the
//! connection and go to the subscriptions they match; timers are kept here.

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};
use zbus::blocking::Connection;
use zbus::message::Message;

pub enum Ev {
    /// A line from the shell; None: stdin closed.
    Stdin(Option<String>),
    Sig(Message),
    Done(u64, Box<dyn Any + Send>),
    /// RegisterWindow / UnregisterWindow on our registrar (an X11 id).
    Registered(u32),
    /// A line from hearth-atspi-menu.
    Worker(String),
}

/// What a subscription matches (a signal's sender, path, interface,
/// member, first argument).
#[derive(Clone, Default)]
pub struct Rule {
    pub sender: Option<String>,
    pub path: Option<String>,
    pub iface: String,
    pub member: String,
    pub arg0: Option<String>,
}

impl Rule {
    pub fn new(iface: &str, member: &str) -> Rule {
        Rule { iface: iface.into(), member: member.into(), ..Default::default() }
    }

    fn text(&self, bus_sender: Option<&str>) -> String {
        let mut s = format!("type='signal',interface='{}',member='{}'", self.iface, self.member);
        if let Some(x) = bus_sender {
            s += &format!(",sender='{x}'");
        }
        if let Some(p) = &self.path {
            s += &format!(",path='{p}'");
        }
        if let Some(a) = &self.arg0 {
            s += &format!(",arg0='{a}'");
        }
        s
    }
}

type Callback = Rc<dyn Fn(&Message)>;

struct Sub {
    rule: Rule,
    text: String,
    cb: Callback,
}

struct Rt {
    conn: Connection,
    tx: Sender<Ev>,
    next: u64,
    conts: HashMap<u64, Box<dyn FnOnce(Box<dyn Any + Send>)>>,
    timers: Vec<(Instant, u64, Box<dyn FnOnce()>)>,
    subs: Vec<(u64, Sub)>,
}

thread_local! {
    static RT: RefCell<Option<Rt>> = const { RefCell::new(None) };
    static QUIT: Cell<bool> = const { Cell::new(false) };
}

fn with<T>(f: impl FnOnce(&mut Rt) -> T) -> T {
    RT.with(|r| f(r.borrow_mut().as_mut().expect("main loop not set up")))
}

/// Set up the loop on this thread: a reader for the connection's
/// incoming signals. Returns where events arrive.
pub fn init(conn: Connection) -> Receiver<Ev> {
    let (tx, rx) = mpsc::channel();
    let it = zbus::blocking::MessageIterator::from(conn.clone());
    let stx = tx.clone();
    std::thread::spawn(move || {
        for m in it.flatten() {
            if m.header().message_type() == zbus::message::Type::Signal && stx.send(Ev::Sig(m)).is_err() {
                break;
            }
        }
    });
    RT.with(|r| *r.borrow_mut() = Some(Rt { conn, tx, next: 1, conts: HashMap::new(), timers: vec![], subs: vec![] }));
    rx
}

pub fn conn() -> Connection {
    with(|r| r.conn.clone())
}

pub fn sender() -> Sender<Ev> {
    with(|r| r.tx.clone())
}

pub fn quit() {
    QUIT.set(true);
}

/// Run `f` here after `ms` milliseconds.
pub fn later(ms: u64, f: impl FnOnce() + 'static) {
    with(|r| {
        let id = r.next;
        r.next += 1;
        r.timers.push((Instant::now() + Duration::from_millis(ms), id, Box::new(f)));
    });
}

/// `work` on a thread of its own, then `then` with its result here.
pub fn spawn<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static, then: impl FnOnce(T) + 'static) {
    let (id, tx) = with(|r| {
        let id = r.next;
        r.next += 1;
        r.conts.insert(id, Box::new(move |b: Box<dyn Any + Send>| {
            if let Ok(v) = b.downcast::<T>() {
                then(*v)
            }
        }));
        (id, r.tx.clone())
    });
    std::thread::spawn(move || {
        let v = work();
        let _ = tx.send(Ev::Done(id, Box::new(v)));
    });
}

/// An asynchronous method call: `then` gets the reply here.
pub fn call<B>(dest: &str, path: &str, iface: &str, method: &str, body: B,
               then: impl FnOnce(zbus::Result<Message>) + 'static)
where
    B: serde::Serialize + zbus::zvariant::DynamicType + Send + 'static,
{
    let conn = conn();
    let (dest, path, iface, method) = (dest.to_owned(), path.to_owned(), iface.to_owned(), method.to_owned());
    spawn(move || conn.call_method(Some(dest.as_str()), path.as_str(), Some(iface.as_str()), method.as_str(), &body), then);
}

/// A call whose reply is ignored except for an error, which is reported.
pub fn call_report<B>(dest: &str, path: &str, iface: &str, method: &str, body: B)
where
    B: serde::Serialize + zbus::zvariant::DynamicType + Send + 'static,
{
    call(dest, path, iface, method, body, |r| {
        if let Err(e) = r {
            crate::util::err(e);
        }
    });
}

/// A blocking call that gives up after `limit` (the call itself may
/// finish later on its thread).
pub fn call_sync<B>(dest: &str, path: &str, iface: &str, method: &str, body: B, limit: Duration) -> zbus::Result<Message>
where
    B: serde::Serialize + zbus::zvariant::DynamicType + Send + 'static,
{
    let conn = conn();
    let (dest, path, iface, method) = (dest.to_owned(), path.to_owned(), iface.to_owned(), method.to_owned());
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(conn.call_method(Some(dest.as_str()), path.as_str(), Some(iface.as_str()), method.as_str(), &body));
    });
    rx.recv_timeout(limit).unwrap_or_else(|_| Err(zbus::Error::InputOutput(
        std::io::Error::new(std::io::ErrorKind::TimedOut, "Did not receive a reply").into())))
}

/// The unique name owning `name` (itself when already unique).
pub fn resolve(name: &str) -> zbus::Result<String> {
    if name.starts_with(':') || name == "org.freedesktop.DBus" {
        return Ok(name.to_owned());
    }
    let m = call_sync("org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus", "GetNameOwner",
                      (name.to_owned(),), Duration::from_secs(25))?;
    m.body().deserialize::<String>()
}

/// Watch for a signal. A well-known sender is matched by its owner now.
pub fn subscribe(mut rule: Rule, cb: impl Fn(&Message) + 'static) -> u64 {
    let bus_sender = rule.sender.clone();
    if let Some(s) = &rule.sender {
        if let Ok(u) = resolve(s) {
            rule.sender = Some(u);
        }
    }
    let text = rule.text(bus_sender.as_deref());
    let _ = call_sync("org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus", "AddMatch",
                      (text.clone(),), Duration::from_secs(25));
    with(|r| {
        let id = r.next;
        r.next += 1;
        r.subs.push((id, Sub { rule, text, cb: Rc::new(cb) }));
        id
    })
}

pub fn unsubscribe(id: u64) {
    let sub = with(|r| r.subs.iter().position(|s| s.0 == id).map(|i| r.subs.remove(i).1));
    if let Some(s) = sub {
        call("org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus", "RemoveMatch", (s.text,), |_| {});
    }
}

fn dispatch_signal(m: &Message) {
    let h = m.header();
    let (iface, member) = (h.interface().map(|x| x.to_string()), h.member().map(|x| x.to_string()));
    let (sender, path) = (h.sender().map(|x| x.to_string()), h.path().map(|x| x.to_string()));
    let arg0 = || -> Option<String> {
        let body = m.body();
        let s: zbus::zvariant::Structure = body.deserialize().ok()?;
        match s.fields().first()? { zbus::zvariant::Value::Str(x) => Some(x.to_string()), _ => None }
    };
    let cbs: Vec<Callback> = with(|r| r.subs.iter().filter(|(_, s)| {
        iface.as_deref() == Some(s.rule.iface.as_str()) && member.as_deref() == Some(s.rule.member.as_str())
            && s.rule.sender.as_ref().is_none_or(|x| sender.as_ref() == Some(x))
            && s.rule.path.as_ref().is_none_or(|x| path.as_ref() == Some(x))
    }).map(|(_, s)| (s.rule.arg0.clone(), s.cb.clone())).collect::<Vec<_>>())
        .into_iter().filter(|(a, _)| a.as_ref().is_none_or(|a| arg0().as_ref() == Some(a))).map(|(_, c)| c).collect();
    for cb in cbs {
        guarded(|| cb(m));
    }
}

/// One handler's failure is reported, not the end of the relay.
pub fn guarded(f: impl FnOnce()) {
    if let Err(p) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        let msg = p.downcast_ref::<String>().cloned()
            .or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_else(|| "panic".into());
        crate::util::err(msg);
    }
}

/// Serve events until quit(); `other` gets the ones that aren't the loop's.
pub fn run(rx: Receiver<Ev>, mut other: impl FnMut(Ev)) {
    while !QUIT.get() {
        let now = Instant::now();
        let due: Vec<Box<dyn FnOnce()>> = with(|r| {
            let mut due = vec![];
            let mut i = 0;
            r.timers.sort_by_key(|t| (t.0, t.1));
            while i < r.timers.len() {
                if r.timers[i].0 <= now {
                    due.push(r.timers.remove(i).2);
                } else {
                    i += 1;
                }
            }
            due
        });
        for f in due {
            guarded(f);
        }
        if QUIT.get() {
            break;
        }
        let next = with(|r| r.timers.iter().map(|t| t.0).min());
        let ev = match next {
            Some(t) => match rx.recv_timeout(t.saturating_duration_since(Instant::now())) {
                Ok(e) => e,
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(_) => break,
            },
            None => match rx.recv() {
                Ok(e) => e,
                Err(_) => break,
            },
        };
        match ev {
            Ev::Sig(m) => dispatch_signal(&m),
            Ev::Done(id, v) => {
                if let Some(f) = with(|r| r.conts.remove(&id)) {
                    guarded(|| f(v));
                }
            }
            e => guarded(|| other(e)),
        }
    }
}
