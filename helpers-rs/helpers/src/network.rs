//! hearth-network: NetworkManager over D-Bus for the Network menu
//! (bar/indicators/Network.qml), instead of nmcli. Quickshell.Networking
//! covers devices and Wi-Fi; VPN profiles aren't in it.
//!
//!   hearth-network vpns          {"vpns": [{name, type, uuid, active}]} now and after
//!                                each NetworkManager change (debounced), until stdout closes
//!   hearth-network up UUID|NAME  activate a VPN; a sentence on stderr if it can't
//!   hearth-network down UUID|NAME

use std::collections::HashMap;
use std::time::{Duration, Instant};

use anyhow::Result;
use hearth_common::{emit, json};
use zbus::blocking::Connection;
use zbus::zvariant::{OwnedObjectPath, OwnedValue};

const NM: &str = "org.freedesktop.NetworkManager";
const NM_PATH: &str = "/org/freedesktop/NetworkManager";

#[derive(Clone, PartialEq)]
struct Vpn { name: String, kind: String, uuid: String, path: OwnedObjectPath, active: Option<OwnedObjectPath> }

fn e(err: impl std::fmt::Display) -> String {
    let s = err.to_string();
    match s.split_once(": ") {
        Some((name, rest)) if name.contains('.') && !name.contains(' ') => rest.to_string(),
        _ => s,
    }
}

fn vpns(conn: &Connection) -> Result<Vec<Vpn>, String> {
    let settings = hearth_common::proxy(conn, NM, "/org/freedesktop/NetworkManager/Settings",
        "org.freedesktop.NetworkManager.Settings").map_err(e)?;
    let paths: Vec<OwnedObjectPath> = settings.call("ListConnections", &()).map_err(e)?;
    // uuid -> active connection path
    let mgr = hearth_common::proxy(conn, NM, NM_PATH, NM).map_err(e)?;
    let active: Vec<OwnedObjectPath> = mgr.get_property("ActiveConnections").unwrap_or_default();
    let mut by_uuid = HashMap::new();
    for a in active {
        if let Ok(p) = hearth_common::proxy(conn, NM, a.as_str(), "org.freedesktop.NetworkManager.Connection.Active") {
            if let Ok(u) = p.get_property::<String>("Uuid") { by_uuid.insert(u, a.clone()); }
        }
    }
    let mut out = Vec::new();
    for path in paths {
        let Ok(c) = hearth_common::proxy(conn, NM, path.as_str(), "org.freedesktop.NetworkManager.Settings.Connection") else { continue };
        let Ok(s) = c.call::<_, _, HashMap<String, HashMap<String, OwnedValue>>>("GetSettings", &()) else { continue };
        let Some(sec) = s.get("connection") else { continue };
        let text = |k: &str| sec.get(k).and_then(|v| String::try_from(v.try_clone().ok()?).ok()).unwrap_or_default();
        let kind = text("type");
        if kind != "vpn" && kind != "wireguard" { continue; }
        let uuid = text("uuid");
        out.push(Vpn { name: text("id"), kind, active: by_uuid.get(&uuid).cloned(), uuid, path: path.clone() });
    }
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    Ok(out)
}

fn emit_vpns(list: &[Vpn]) {
    emit(&json!({"vpns": list.iter().map(|v| json!({
        "name": v.name, "type": v.kind, "uuid": v.uuid, "active": v.active.is_some(),
    })).collect::<Vec<_>>()}));
}

fn watch() -> Result<i32> {
    let conn = hearth_common::bus::system()?;
    let rule = zbus::MatchRule::builder().msg_type(zbus::message::Type::Signal).sender(NM)?.build();
    let mut it = zbus::blocking::MessageIterator::for_match_rule(rule, &conn, None)?;
    let mut last = vpns(&conn).unwrap_or_default();
    emit_vpns(&last);
    // Signals come in bursts: collect them on a thread, reread after a quiet 400 ms.
    let (tx, rx) = std::sync::mpsc::channel::<()>();
    std::thread::spawn(move || { while it.next().is_some() { if tx.send(()).is_err() { return; } } });
    loop {
        if rx.recv().is_err() { return Ok(0); }
        let mut until = Instant::now() + Duration::from_millis(400);
        loop {
            match rx.recv_timeout(until.saturating_duration_since(Instant::now())) {
                Ok(()) => until = Instant::now() + Duration::from_millis(400),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => break,
                Err(_) => return Ok(0),
            }
        }
        let now = vpns(&conn).unwrap_or_default();
        if now != last { emit_vpns(&now); last = now; }
    }
}

fn toggle(up: bool, which: &str) -> Result<i32> {
    let conn = hearth_common::bus::system()?;
    let list = vpns(&conn).map_err(anyhow::Error::msg)?;
    let Some(v) = list.iter().find(|v| v.uuid == which).or_else(|| list.iter().find(|v| v.name == which)) else {
        eprintln!("No VPN called {which}.");
        return Ok(1);
    };
    // Activation waits for secrets and the tunnel: give it time.
    let conn = hearth_common::bus::system_timeout(Duration::from_secs(90))?;
    let mgr = hearth_common::proxy(&conn, NM, NM_PATH, NM)?;
    let r = if up {
        let root = OwnedObjectPath::try_from("/").unwrap();
        mgr.call::<_, _, OwnedObjectPath>("ActivateConnection", &(&v.path, &root, &root)).map(|_| ())
    } else if let Some(a) = &v.active {
        mgr.call_method("DeactivateConnection", &(a,)).map(|_| ())
    } else {
        Ok(())
    };
    match r {
        Ok(()) => Ok(0),
        Err(err) => { eprintln!("{}", e(err)); Ok(1) }
    }
}

pub fn main(args: Vec<String>) -> Result<i32> {
    match (args.get(1).map(String::as_str), args.get(2)) {
        (Some("vpns"), _) => watch(),
        (Some("up"), Some(w)) => toggle(true, w),
        (Some("down"), Some(w)) => toggle(false, w),
        _ => { eprintln!("usage: hearth-network vpns | up NAME | down NAME"); Ok(2) }
    }
}
