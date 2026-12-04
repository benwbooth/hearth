//! systemd and logind over D-Bus, in process (CLAUDE.md: no `systemctl`,
//! `loginctl`, `timedatectl`, `notify-send`, `busctl`). Start/stop wait for
//! the job like `systemctl` does, and fail with a sentence when it fails.

use std::time::Duration;

use futures_lite::StreamExt;
use serde_json::{Map, Value};
use zbus::proxy::MethodFlags;
use zbus::zvariant::{OwnedObjectPath, OwnedValue};

const DEST: &str = "org.freedesktop.systemd1";
const PATH: &str = "/org/freedesktop/systemd1";
const MGR: &str = "org.freedesktop.systemd1.Manager";

fn e(err: impl std::fmt::Display) -> String {
    // "org.freedesktop.systemd1.NoSuchUnit: Unit x.service not found." -> the sentence.
    let s = err.to_string();
    match s.split_once(": ") {
        Some((name, rest)) if name.contains('.') && !name.contains(' ') => rest.to_string(),
        _ => s,
    }
}

/// The user (`--user`) or system manager.
pub struct Systemd {
    conn: zbus::blocking::Connection,
}

impl Systemd {
    pub fn user() -> Result<Self, String> { Ok(Self { conn: crate::bus::session().map_err(e)? }) }
    pub fn system() -> Result<Self, String> { Ok(Self { conn: crate::bus::system().map_err(e)? }) }
    pub fn new(user: bool) -> Result<Self, String> { if user { Self::user() } else { Self::system() } }

    fn mgr(&self) -> Result<zbus::blocking::Proxy<'_>, String> {
        crate::proxy(&self.conn, DEST, PATH, MGR).map_err(e)
    }

    /// start / stop / restart / try-restart / reload / reload-or-restart:
    /// queues the job and waits (up to `wait`) for it to end. Err holds
    /// what went wrong, as a sentence.
    pub fn job(&self, verb: &str, unit: &str, wait: Duration) -> Result<(), String> {
        let method = match verb {
            "start" => "StartUnit",
            "stop" => "StopUnit",
            "restart" => "RestartUnit",
            "try-restart" => "TryRestartUnit",
            "reload" => "ReloadUnit",
            "reload-or-restart" => "ReloadOrRestartUnit",
            _ => return Err(format!("unknown unit action {verb:?}")),
        };
        let conn = self.conn.inner().clone();
        let unit = unit.to_string();
        zbus::block_on(async move {
            let mgr = zbus::proxy::Builder::<zbus::Proxy>::new(&conn)
                .destination(DEST).map_err(e)?.path(PATH).map_err(e)?.interface(MGR).map_err(e)?
                .cache_properties(zbus::proxy::CacheProperties::No)
                .build().await.map_err(e)?;
            // JobRemoved only reaches subscribed clients; subscribe before
            // queueing so a fast job can't finish unseen.
            let _ = mgr.call_method("Subscribe", &()).await;
            let mut removed = mgr.receive_signal("JobRemoved").await.map_err(e)?;
            let job: OwnedObjectPath = mgr.call(method, &(unit.as_str(), "replace")).await.map_err(e)?;
            let waiting = async {
                while let Some(msg) = removed.next().await {
                    let Ok((_id, path, _unit, result)) =
                        msg.body().deserialize::<(u32, OwnedObjectPath, String, String)>() else { continue };
                    if path == job { return Ok(result); }
                }
                Err("lost the bus while waiting".to_string())
            };
            let timeout = async {
                async_io::Timer::after(wait).await;
                Err(format!("{unit} is taking long; it carries on in the background"))
            };
            let result = futures_lite::future::or(waiting, timeout).await?;
            match result.as_str() {
                "done" | "skipped" => Ok(()),
                "canceled" => Err(format!("{verb} of {unit} was cancelled")),
                "timeout" => Err(format!("{unit} timed out")),
                "dependency" => Err(format!("{unit} couldn't {verb}: something it needs failed")),
                _ => Err(format!("{unit} couldn't {verb} ({result}); `journalctl --user -u {unit}` says why")),
            }
        })
    }

    /// enable / disable unit files (then reload, as systemctl does).
    pub fn enable(&self, unit: &str, on: bool) -> Result<(), String> {
        let mgr = self.mgr()?;
        if on {
            let _: (bool, Vec<(String, String, String)>) =
                mgr.call("EnableUnitFiles", &(vec![unit], false, true)).map_err(e)?;
        } else {
            let _: Vec<(String, String, String)> =
                mgr.call("DisableUnitFiles", &(vec![unit], false)).map_err(e)?;
        }
        mgr.call_method("Reload", &()).map_err(e)?;
        Ok(())
    }

    /// freeze / thaw (cgroup freezer).
    pub fn freeze(&self, unit: &str, on: bool) -> Result<(), String> {
        self.mgr()?.call_method(if on { "FreezeUnit" } else { "ThawUnit" }, &(unit,)).map_err(e)?;
        Ok(())
    }

    /// `systemctl is-active`: active, inactive, activating, failed, ...
    pub fn active_state(&self, unit: &str) -> String {
        self.props(unit, &["ActiveState"]).get("ActiveState")
            .and_then(|v| v.as_str()).unwrap_or("unknown").to_string()
    }

    /// Does a unit file by this name exist (`systemctl cat` succeeds)?
    pub fn has_unit_file(&self, unit: &str) -> bool {
        self.mgr().and_then(|m| m.call::<_, _, String>("GetUnitFileState", &(unit,)).map_err(e)).is_ok()
    }

    /// Unit (and Service, ...) properties as JSON, `props` empty = all.
    /// A unit that doesn't exist reads LoadState "not-found".
    pub fn props(&self, unit: &str, props: &[&str]) -> Map<String, Value> {
        let mut out = Map::new();
        let Ok(mgr) = self.mgr() else { return out };
        let Ok(path) = mgr.call::<_, _, OwnedObjectPath>("LoadUnit", &(unit,)) else { return out };
        let Ok(p) = crate::proxy(&self.conn, DEST, path.as_str(), "org.freedesktop.DBus.Properties") else { return out };
        let ty = unit.rsplit('.').next().unwrap_or("service");
        let typed = format!("org.freedesktop.systemd1.{}{}", ty[..1].to_uppercase(), &ty[1..]);
        for iface in ["org.freedesktop.systemd1.Unit", typed.as_str()] {
            let Ok(all) = p.call::<_, _, std::collections::HashMap<String, OwnedValue>>("GetAll", &(iface,)) else { continue };
            for (k, v) in all {
                if props.is_empty() || props.contains(&k.as_str()) { out.insert(k, crate::bus::to_json(&v)); }
            }
        }
        out
    }

    /// Like `systemctl show -p ...`: each property as text (numbers and
    /// booleans as systemctl prints them; ExecStart as its first command line).
    pub fn props_text(&self, unit: &str, props: &[&str]) -> Map<String, Value> {
        self.props(unit, props).into_iter().map(|(k, v)| {
            let t = match &v {
                Value::String(s) => s.clone(),
                Value::Bool(b) => if *b { "yes".into() } else { "no".into() },
                Value::Number(n) => n.to_string(),
                Value::Array(a) if k.starts_with("Exec") => a.first().and_then(|c| c.get(1))
                    .and_then(|argv| argv.as_array())
                    .map(|argv| argv.iter().filter_map(|s| s.as_str()).collect::<Vec<_>>().join(" "))
                    .unwrap_or_default(),
                Value::Array(a) => a.iter().filter_map(|s| s.as_str()).collect::<Vec<_>>().join(" "),
                other => other.to_string(),
            };
            (k, Value::String(t))
        }).collect()
    }

    /// Loaded units matching glob `patterns` (any state): (name, active state).
    pub fn list_units(&self, patterns: &[&str]) -> Vec<(String, String)> {
        type Row = (String, String, String, String, String, String, OwnedObjectPath, u32, String, OwnedObjectPath);
        let Ok(mgr) = self.mgr() else { return Vec::new() };
        mgr.call::<_, _, Vec<Row>>("ListUnitsByPatterns", &(Vec::<&str>::new(), patterns.to_vec()))
            .map(|rows| rows.into_iter().map(|r| (r.0, r.3)).collect()).unwrap_or_default()
    }

    /// `systemd-run --user --unit NAME --collect -p Description=... -- argv`:
    /// a transient service running `argv`, with extra `(name, value)` properties.
    pub fn run_transient(&self, unit: &str, argv: &[String], props: Vec<(&str, zbus::zvariant::Value<'_>)>) -> Result<(), String> {
        use zbus::zvariant::Value as V;
        let exec: Vec<(String, Vec<String>, bool)> = vec![(argv[0].clone(), argv.to_vec(), false)];
        let mut all: Vec<(&str, V<'_>)> = vec![
            ("ExecStart", V::from(exec)),
            ("CollectMode", V::from("inactive-or-failed")),
        ];
        all.extend(props);
        let aux: Vec<(String, Vec<(String, V<'_>)>)> = Vec::new();
        self.mgr()?.call_method("StartTransientUnit", &(unit, "fail", all, aux)).map_err(e)?;
        Ok(())
    }
}

/// logind: poweroff, reboot, suspend, hibernate, or `can-*` questions.
pub mod login {
    use super::e;
    const DEST: &str = "org.freedesktop.login1";
    const PATH: &str = "/org/freedesktop/login1";
    const MGR: &str = "org.freedesktop.login1.Manager";

    /// "poweroff" | "reboot" | "suspend" | "hibernate". Never asks for a
    /// password: refused (someone else logged in, an inhibitor) is an Err.
    pub fn power(what: &str) -> Result<(), String> {
        let method = match what {
            "poweroff" => "PowerOff",
            "reboot" => "Reboot",
            "suspend" => "Suspend",
            "hibernate" => "Hibernate",
            "hybrid-sleep" => "HybridSleep",
            _ => return Err(format!("unknown power action {what:?}")),
        };
        let conn = crate::bus::system().map_err(e)?;
        crate::proxy(&conn, DEST, PATH, MGR).map_err(e)?.call_method(method, &(false,)).map_err(e)?;
        Ok(())
    }

    /// CanPowerOff, CanHibernate, ...: "yes", "no", "challenge", "na".
    pub fn can(method: &str) -> String {
        crate::bus::system().ok()
            .and_then(|c| crate::proxy(&c, DEST, PATH, MGR).ok()?.call::<_, _, String>(method, &()).ok())
            .unwrap_or_else(|| "na".into())
    }
}

/// timedated: the system time zone.
pub mod timedate {
    use super::*;
    const DEST: &str = "org.freedesktop.timedate1";
    const PATH: &str = "/org/freedesktop/timedate1";
    const IFACE: &str = "org.freedesktop.timedate1";

    fn proxy(conn: &zbus::blocking::Connection) -> Result<zbus::blocking::Proxy<'_>, String> {
        crate::proxy(conn, DEST, PATH, IFACE).map_err(e)
    }

    pub fn zone() -> String {
        crate::bus::system().ok()
            .and_then(|c| proxy(&c).ok()?.get_property::<String>("Timezone").ok())
            .unwrap_or_default()
    }

    pub fn zones() -> Vec<String> {
        crate::bus::system().ok()
            .and_then(|c| proxy(&c).ok()?.call::<_, _, Vec<String>>("ListTimezones", &()).ok())
            .unwrap_or_default()
    }

    /// Asks polkit (hearth is the agent) like `timedatectl set-timezone`.
    pub fn set_zone(zone: &str) -> Result<(), String> {
        // Waiting on a password dialog takes as long as the person does.
        let conn = crate::bus::system_timeout(Duration::from_secs(600)).map_err(e)?;
        proxy(&conn)?.call_with_flags::<_, _, ()>("SetTimezone", MethodFlags::AllowInteractiveAuth.into(), &(zone, true))
            .map_err(e)?;
        Ok(())
    }
}

/// org.freedesktop.Notifications (hearth is the server; helpers are clients).
pub mod notify {
    use super::*;
    use std::collections::HashMap;
    use zbus::zvariant::Value as V;

    #[derive(Default)]
    pub struct Note<'a> {
        pub app: &'a str,
        pub icon: &'a str,
        pub summary: &'a str,
        pub body: &'a str,
        /// (key, label) pairs.
        pub actions: Vec<(String, String)>,
        /// -1 = server default, 0 = stays.
        pub expire_ms: i32,
        /// 0 low, 1 normal, 2 critical.
        pub urgency: Option<u8>,
        pub transient: bool,
        pub replaces: u32,
    }

    fn proxy(conn: &zbus::blocking::Connection) -> zbus::Result<zbus::blocking::Proxy<'_>> {
        crate::proxy(conn, "org.freedesktop.Notifications", "/org/freedesktop/Notifications",
                      "org.freedesktop.Notifications")
    }

    /// Shows `n`; returns its id.
    pub fn send(conn: &zbus::blocking::Connection, n: &Note) -> Result<u32, String> {
        let actions: Vec<&str> = n.actions.iter().flat_map(|(k, l)| [k.as_str(), l.as_str()]).collect();
        let mut hints: HashMap<&str, V<'_>> = HashMap::new();
        if let Some(u) = n.urgency { hints.insert("urgency", V::from(u)); }
        if n.transient { hints.insert("transient", V::from(true)); }
        proxy(conn).map_err(e)?
            .call("Notify", &(n.app, n.replaces, n.icon, n.summary, n.body, actions, hints, n.expire_ms))
            .map_err(e)
    }

    /// Fire and forget on a fresh session connection.
    pub fn show(app: &str, icon: &str, summary: &str, body: &str) -> Result<u32, String> {
        let conn = crate::bus::session().map_err(e)?;
        send(&conn, &Note { app, icon, summary, body, expire_ms: -1, ..Default::default() })
    }

    /// Shows `n`, then calls `on_action` with each action key clicked until
    /// the notification closes (`notify-send -w`). Blocks.
    pub fn send_and_wait(n: &Note, mut on_id: impl FnMut(u32), mut on_action: impl FnMut(&str)) -> Result<(), String> {
        let conn = crate::bus::session().map_err(e)?;
        let p = proxy(&conn).map_err(e)?;
        let mut invoked = p.receive_signal("ActionInvoked").map_err(e)?;
        let closed = p.receive_signal("NotificationClosed").map_err(e)?;
        let id = send(&conn, n)?;
        on_id(id);
        // Both signals on one thread: a small forwarder for the closed one.
        let (tx, rx) = std::sync::mpsc::channel::<Option<String>>();
        let tx2 = tx.clone();
        // A timed notification may stay in the server's list after its
        // time is up (hearth keeps it in Notification Center); stop waiting
        // then, as notify-send does.
        if n.expire_ms > 0 {
            let (tx3, ms) = (tx.clone(), n.expire_ms as u64);
            std::thread::spawn(move || { std::thread::sleep(Duration::from_millis(ms)); let _ = tx3.send(None); });
        }
        std::thread::spawn(move || {
            for m in closed {
                if let Ok((nid, _)) = m.body().deserialize::<(u32, u32)>() {
                    if nid == id { let _ = tx2.send(None); return; }
                }
            }
        });
        std::thread::spawn(move || {
            for m in invoked.by_ref() {
                if let Ok((nid, key)) = m.body().deserialize::<(u32, String)>() {
                    if nid == id && tx.send(Some(key)).is_err() { return; }
                }
            }
        });
        while let Ok(Some(key)) = rx.recv() { on_action(&key); }
        Ok(())
    }
}
