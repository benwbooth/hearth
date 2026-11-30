//! hearth-tray-pids: which process owns each tray icon,
//! `{"<StatusNotifierItem Id>": pid}`, one JSON line, then exits.
//!
//! The tray (bar/Tray.qml) uses it to find a tray app's windows (same pid),
//! so a click can bring them to the front or, when they already are,
//! minimize them. Quickshell's tray items don't carry their D-Bus address, so
//! this asks the StatusNotifierWatcher for the items and the bus for each
//! owner's pid.

use hearth_common::{bus, emit, Value};
use std::time::Duration;
use hearth_common::proxy;
use zbus::blocking::fdo::DBusProxy;
use zbus::names::BusName;

pub fn main(_args: Vec<String>) -> anyhow::Result<i32> {
    let mut out = serde_json::Map::new();
    let _ = collect(&mut out);
    emit(&Value::Object(out));
    Ok(0)
}

fn collect(out: &mut serde_json::Map<String, Value>) -> zbus::Result<()> {
    let conn = bus::session_timeout(Duration::from_secs(2))?;
    let watcher = proxy(&conn, "org.kde.StatusNotifierWatcher", "/StatusNotifierWatcher",
                             "org.kde.StatusNotifierWatcher")?;
    let items: Vec<String> = watcher.get_property("RegisteredStatusNotifierItems")?;
    let dbus = DBusProxy::new(&conn)?;
    for entry in items {
        // "service/path" or just "service" (then the path is the default).
        let (service, path) = match entry.split_once('/') {
            Some((s, p)) => (s.to_owned(), format!("/{p}")),
            None => (entry.clone(), "/StatusNotifierItem".to_owned()),
        };
        let found = (|| -> zbus::Result<(String, u32)> {
            let item = proxy(&conn, service.as_str(), path.as_str(), "org.kde.StatusNotifierItem")?;
            let id: String = item.get_property("Id")?;
            let name = BusName::try_from(service.as_str())?;
            let pid = dbus.get_connection_unix_process_id(name)?;
            Ok((id, pid))
        })();
        if let Ok((id, pid)) = found {
            out.entry(id).or_insert(Value::from(pid));
        }
    }
    Ok(())
}
