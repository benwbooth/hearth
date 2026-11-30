//! hearth-bt-agent: BlueZ pairing agent for hearth (Quickshell has none;
//! services/BtAgent.qml runs it).
//!
//! Registers an org.bluez.Agent1 with capability "KeyboardDisplay" as the
//! default agent and relays its requests to the shell as JSON lines on stdout:
//!
//!   {"id": 3, "type": "RequestConfirmation", "device": "/org/bluez/hci0/dev_..",
//!    "name": "WH-1000XM6", "address": "..", "icon": "audio-headset",
//!    "passkey": "012345"}
//!
//! Types: RequestConfirmation, RequestPinCode, RequestPasskey, DisplayPasskey,
//! DisplayPinCode, RequestAuthorization, AuthorizeService, Cancel, Release.
//! Display* and Cancel/Release are informational (no reply needed).
//!
//! Replies come back on stdin, one JSON object per line:
//!
//!   {"id": 3, "accept": true}                 # confirm / authorize
//!   {"id": 4, "accept": true, "value": "1234"} # PIN code or passkey
//!   {"id": 5, "accept": false}                 # reject
//!
//! EOF on stdin (the shell went away) cancels what's pending, unregisters
//! and exits. Options: --no-default registers the agent without making it
//! the default (for testing next to another desktop's agent).
//! The bus is the system bus (DBUS_SYSTEM_BUS_ADDRESS points tests elsewhere).

use hearth_common::{bus, emit, json, Value};
use std::collections::HashMap;
use std::io::BufRead;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue};

const AGENT_PATH: &str = "/org/hearth/BtAgent";
const CAPABILITY: &str = "KeyboardDisplay";

#[derive(Debug, zbus::DBusError)]
#[zbus(prefix = "org.bluez.Error")]
pub enum BtError {
    #[zbus(error)]
    ZBus(zbus::Error),
    Rejected(String),
    Canceled(String),
}

/// What a request is answered with.
#[derive(Debug, PartialEq)]
enum Answer { Done, Pin(String), Passkey(u32) }

type Reply = Result<Answer, BtError>;

#[derive(Default)]
struct Shared {
    ids: AtomicU64,
    /// id -> (type, where its answer goes)
    pending: Mutex<HashMap<u64, (String, async_channel::Sender<Reply>)>>,
}

impl Shared {
    fn next_id(&self) -> u64 { self.ids.fetch_add(1, Ordering::SeqCst) + 1 }

    fn cancel_all(&self) {
        for (_, (_, tx)) in self.pending.lock().unwrap().drain() {
            let _ = tx.try_send(Err(BtError::Canceled("Canceled".into())));
        }
    }

    /// One reply line from the shell.
    fn handle_reply(&self, line: &str) {
        let Some(rid) = serde_json::from_str::<Value>(line).ok().and_then(|m| py_int(m.get("id")?)) else {
            eprintln!("hearth-bt-agent: bad reply {line:?}");
            return;
        };
        let msg: Value = serde_json::from_str(line).unwrap_or_default();
        let Some((kind, tx)) = u64::try_from(rid).ok().and_then(|r| self.pending.lock().unwrap().remove(&r)) else {
            return;
        };
        let _ = tx.try_send(answer(&kind, &msg));
    }
}

/// The answer a reply gives a request of type `kind`.
fn answer(kind: &str, msg: &Value) -> Reply {
    if !msg.get("accept").is_some_and(truthy) {
        return Err(BtError::Rejected("Rejected by user".into()));
    }
    let value = msg.get("value").cloned().unwrap_or(Value::Null);
    let invalid = || BtError::Rejected("Invalid value".into());
    match kind {
        "RequestPinCode" => {
            if !truthy(&value) { return Err(invalid()); }
            Ok(Answer::Pin(py_str(&value)))
        }
        "RequestPasskey" => py_int(&value).and_then(|n| u32::try_from(n).ok()).map(Answer::Passkey).ok_or_else(invalid),
        _ => Ok(Answer::Done),
    }
}

/// Python truthiness.
fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false, Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64() != Some(0.0),
        Value::String(s) => !s.is_empty(), Value::Array(a) => !a.is_empty(), Value::Object(o) => !o.is_empty(),
    }
}

/// Python's int(): numbers (floats truncated), booleans, numeric strings.
fn py_int(v: &Value) -> Option<i64> {
    match v {
        Value::Bool(b) => Some(*b as i64),
        Value::Number(n) => n.as_i64().or_else(|| n.as_f64().filter(|f| f.is_finite()).map(|f| f.trunc() as i64)),
        Value::String(s) => s.trim().replace('_', "").parse().ok(),
        _ => None,
    }
}

/// Python's str() of a JSON value.
fn py_str(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Bool(b) => if *b { "True".into() } else { "False".into() },
        Value::Number(n) if n.is_f64() => {
            let f = n.as_f64().unwrap_or(0.0);
            if f.fract() == 0.0 && f.abs() < 1e16 { format!("{f:.1}") } else { f.to_string() }
        }
        other => other.to_string(),
    }
}

/// The device's name, address and icon from BlueZ.
async fn device_info(conn: &zbus::Connection, path: &ObjectPath<'_>) -> serde_json::Map<String, Value> {
    let mut name = String::new();
    let mut address = String::new();
    let mut icon = String::new();
    let props = async {
        let p = zbus::fdo::PropertiesProxy::builder(conn).destination("org.bluez")?.path(path.clone())?
            .cache_properties(zbus::proxy::CacheProperties::No).build().await?;
        p.get_all(zbus::names::InterfaceName::from_static_str_unchecked("org.bluez.Device1")).await
            .map_err(zbus::Error::from)
    }.await;
    if let Ok(all) = props {
        let s = |k: &str| all.get(k).and_then(|v: &OwnedValue| String::try_from(v.clone()).ok());
        name = s("Alias").or_else(|| s("Name")).unwrap_or_default();
        address = s("Address").unwrap_or_default();
        icon = s("Icon").unwrap_or_default();
    }
    if name.is_empty() {
        name = if !address.is_empty() { address.clone() }
               else { path.as_str().rsplit('/').next().unwrap_or("").to_owned() };
    }
    let v = json!({"device": path.as_str(), "name": name, "address": address, "icon": icon});
    v.as_object().cloned().unwrap_or_default()
}

struct Agent { shared: Arc<Shared> }

impl Agent {
    /// Tell the shell; when `wait`, keep the request pending until its reply.
    async fn request(&self, conn: &zbus::Connection, kind: &str, device: Option<&ObjectPath<'_>>,
                     extra: Value, wait: bool) -> Reply {
        let rid = self.shared.next_id();
        let mut msg = serde_json::Map::new();
        msg.insert("id".into(), Value::from(rid));
        msg.insert("type".into(), Value::from(kind));
        if let Some(d) = device {
            msg.extend(device_info(conn, d).await);
        }
        if let Value::Object(e) = extra { msg.extend(e); }
        let rx = wait.then(|| {
            let (tx, rx) = async_channel::bounded(1);
            self.shared.pending.lock().unwrap().insert(rid, (kind.to_owned(), tx));
            rx
        });
        emit(&Value::Object(msg));
        match rx {
            Some(rx) => rx.recv().await.unwrap_or_else(|_| Err(BtError::Canceled("Canceled".into()))),
            None => Ok(Answer::Done),
        }
    }
}

fn done(r: Reply) -> Result<(), BtError> { r.map(|_| ()) }

#[zbus::interface(name = "org.bluez.Agent1")]
impl Agent {
    #[zbus(name = "Release")]
    async fn release(&self) {
        self.shared.cancel_all();
        emit(&json!({"id": self.shared.next_id(), "type": "Release"}));
    }

    #[zbus(name = "AuthorizeService")]
    async fn authorize_service(&self, #[zbus(connection)] conn: &zbus::Connection,
                               device: OwnedObjectPath, uuid: String) -> Result<(), BtError> {
        done(self.request(conn, "AuthorizeService", Some(&device), json!({"uuid": uuid}), true).await)
    }

    #[zbus(name = "RequestPinCode")]
    async fn request_pin_code(&self, #[zbus(connection)] conn: &zbus::Connection,
                              device: OwnedObjectPath) -> Result<String, BtError> {
        match self.request(conn, "RequestPinCode", Some(&device), json!({}), true).await? {
            Answer::Pin(p) => Ok(p),
            _ => Err(BtError::Rejected("Invalid value".into())),
        }
    }

    #[zbus(name = "RequestPasskey")]
    async fn request_passkey(&self, #[zbus(connection)] conn: &zbus::Connection,
                             device: OwnedObjectPath) -> Result<u32, BtError> {
        match self.request(conn, "RequestPasskey", Some(&device), json!({}), true).await? {
            Answer::Passkey(p) => Ok(p),
            _ => Err(BtError::Rejected("Invalid value".into())),
        }
    }

    #[zbus(name = "DisplayPasskey")]
    async fn display_passkey(&self, #[zbus(connection)] conn: &zbus::Connection,
                             device: OwnedObjectPath, passkey: u32, entered: u16) {
        let _ = self.request(conn, "DisplayPasskey", Some(&device),
            json!({"passkey": format!("{passkey:06}"), "entered": entered}), false).await;
    }

    #[zbus(name = "DisplayPinCode")]
    async fn display_pin_code(&self, #[zbus(connection)] conn: &zbus::Connection,
                              device: OwnedObjectPath, pincode: String) {
        let _ = self.request(conn, "DisplayPinCode", Some(&device), json!({"pincode": pincode}), false).await;
    }

    #[zbus(name = "RequestConfirmation")]
    async fn request_confirmation(&self, #[zbus(connection)] conn: &zbus::Connection,
                                  device: OwnedObjectPath, passkey: u32) -> Result<(), BtError> {
        done(self.request(conn, "RequestConfirmation", Some(&device),
            json!({"passkey": format!("{passkey:06}")}), true).await)
    }

    #[zbus(name = "RequestAuthorization")]
    async fn request_authorization(&self, #[zbus(connection)] conn: &zbus::Connection,
                                   device: OwnedObjectPath) -> Result<(), BtError> {
        done(self.request(conn, "RequestAuthorization", Some(&device), json!({}), true).await)
    }

    #[zbus(name = "Cancel")]
    async fn cancel(&self) {
        self.shared.cancel_all();
        emit(&json!({"id": self.shared.next_id(), "type": "Cancel"}));
    }
}

fn manager(conn: &zbus::blocking::Connection) -> zbus::Result<zbus::blocking::Proxy<'static>> {
    hearth_common::proxy(conn, "org.bluez", "/org/bluez", "org.bluez.AgentManager1")
}

fn register(conn: &zbus::blocking::Connection, make_default: bool) {
    let r = (|| -> zbus::Result<()> {
        let mgr = manager(conn)?;
        let path = ObjectPath::from_static_str_unchecked(AGENT_PATH);
        match mgr.call::<_, _, ()>("RegisterAgent", &(&path, CAPABILITY)) {
            Err(zbus::Error::MethodError(name, _, _)) if name.as_str() == "org.bluez.Error.AlreadyExists" => {}
            other => other?,
        }
        if make_default {
            mgr.call::<_, _, ()>("RequestDefaultAgent", &(&path))?;
        }
        Ok(())
    })();
    match r {
        Ok(()) => eprintln!("hearth-bt-agent: registered as {}{}",
            conn.unique_name().map(|n| n.to_string()).unwrap_or_default(),
            if make_default { " (default)" } else { "" }),
        Err(e) => eprintln!("hearth-bt-agent: register failed: {e}"),
    }
}

fn unregister(conn: &zbus::blocking::Connection) {
    if let Ok(mgr) = manager(conn) {
        let _ = mgr.call::<_, _, ()>("UnregisterAgent", &(ObjectPath::from_static_str_unchecked(AGENT_PATH)));
    }
}

/// (Re)register whenever bluetoothd (re)appears; cancel what's pending when
/// it goes.
fn watch_bluez(conn: zbus::blocking::Connection, shared: Arc<Shared>, make_default: bool) -> zbus::Result<()> {
    let dbus = zbus::blocking::fdo::DBusProxy::new(&conn)?;
    let changes = dbus.receive_name_owner_changed_with_args(&[(0, "org.bluez")])?;
    let name = zbus::names::BusName::from_static_str("org.bluez")?;
    if dbus.name_has_owner(name).unwrap_or(false) {
        register(&conn, make_default);
    }
    for sig in changes {
        let Ok(args) = sig.args() else { continue };
        if args.new_owner().is_some() {
            register(&conn, make_default);
        } else {
            shared.cancel_all();
        }
    }
    Ok(())
}

pub fn main(args: Vec<String>) -> anyhow::Result<i32> {
    let make_default = !args.iter().any(|a| a == "--no-default");
    let shared = Arc::new(Shared::default());
    let conn = zbus::blocking::connection::Builder::system()?
        .method_timeout(bus::DEFAULT_TIMEOUT)
        .serve_at(AGENT_PATH, Agent { shared: shared.clone() })?
        .build()?;
    {
        let (conn, shared) = (conn.clone(), shared.clone());
        std::thread::spawn(move || {
            if let Err(e) = watch_bluez(conn, shared, make_default) {
                eprintln!("hearth-bt-agent: can't watch org.bluez: {e}");
            }
        });
    }
    // EOF: the shell went away.
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        if !line.trim().is_empty() {
            shared.handle_reply(&line);
        }
    }
    shared.cancel_all();
    unregister(&conn);
    // Let the cancelled requests' error replies go out.
    std::thread::sleep(std::time::Duration::from_millis(100));
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rx_of(s: &Shared, kind: &str) -> (u64, async_channel::Receiver<Reply>) {
        let id = s.next_id();
        let (tx, rx) = async_channel::bounded(1);
        s.pending.lock().unwrap().insert(id, (kind.into(), tx));
        (id, rx)
    }

    fn got(rx: &async_channel::Receiver<Reply>) -> String {
        match rx.try_recv().expect("an answer") {
            Ok(a) => format!("{a:?}"),
            Err(BtError::Rejected(m)) => format!("Rejected({m})"),
            Err(BtError::Canceled(m)) => format!("Canceled({m})"),
            Err(e) => format!("{e:?}"),
        }
    }

    #[test]
    fn replies() {
        let s = Shared::default();
        let (a, ra) = rx_of(&s, "RequestConfirmation");
        let (b, rb) = rx_of(&s, "RequestPinCode");
        let (c, rc) = rx_of(&s, "RequestPasskey");
        let (d, rd) = rx_of(&s, "RequestPasskey");
        let (e, re) = rx_of(&s, "RequestAuthorization");
        s.handle_reply(&format!(r#"{{"id": {a}, "accept": true}}"#));
        s.handle_reply(&format!(r#"{{"id": "{b}", "accept": 1, "value": 1234}}"#));
        s.handle_reply(&format!(r#"{{"id": {c}, "accept": true, "value": " 012345 "}}"#));
        s.handle_reply(&format!(r#"{{"id": {d}, "accept": true, "value": "abc"}}"#));
        s.handle_reply(&format!(r#"{{"id": {e}, "accept": false}}"#));
        assert_eq!(got(&ra), "Done");
        assert_eq!(got(&rb), r#"Pin("1234")"#);
        assert_eq!(got(&rc), "Passkey(12345)");
        assert_eq!(got(&rd), "Rejected(Invalid value)");
        assert_eq!(got(&re), "Rejected(Rejected by user)");
        assert!(s.pending.lock().unwrap().is_empty());
    }

    #[test]
    fn bad_and_unknown_replies() {
        let s = Shared::default();
        let (_a, ra) = rx_of(&s, "RequestPinCode");
        s.handle_reply("not json");
        s.handle_reply(r#"{"accept": true}"#);
        s.handle_reply(r#"{"id": 99, "accept": true}"#);
        assert!(ra.try_recv().is_err());
        s.handle_reply(r#"{"id": 1, "accept": true, "value": ""}"#);
        assert_eq!(got(&ra), "Rejected(Invalid value)");
    }

    #[test]
    fn cancel_all() {
        let s = Shared::default();
        let (_a, ra) = rx_of(&s, "RequestConfirmation");
        s.cancel_all();
        assert_eq!(got(&ra), "Canceled(Canceled)");
        assert_eq!(s.next_id(), 2);
    }

    #[test]
    fn python_values() {
        assert_eq!(answer("RequestPasskey", &json!({"accept": true, "value": 4294967296u64})).is_err(), true);
        assert_eq!(answer("RequestPasskey", &json!({"accept": true, "value": 12.9})).unwrap(), Answer::Passkey(12));
        assert_eq!(answer("RequestPinCode", &json!({"accept": true, "value": 0})).is_err(), true);
        assert_eq!(answer("RequestPinCode", &json!({"accept": true, "value": 12.0})).unwrap(), Answer::Pin("12.0".into()));
        assert_eq!(answer("AuthorizeService", &json!({"accept": "yes"})).unwrap(), Answer::Done);
    }
}
