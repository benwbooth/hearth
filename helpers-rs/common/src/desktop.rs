//! Desktop services over D-Bus, in process (CLAUDE.md: no playerctl,
//! busctl, gio): MPRIS media players, the file manager, the trash.

use std::collections::HashMap;

use zbus::blocking::Connection;
use zbus::zvariant::OwnedValue;

fn e(err: impl std::fmt::Display) -> String { err.to_string() }

/// org.freedesktop.FileManager1.ShowItems: show `paths` selected in the
/// file manager (grove).
pub fn show_items(paths: &[&str]) -> Result<(), String> {
    let conn = crate::bus::session().map_err(e)?;
    let uris: Vec<String> = paths.iter().map(|p| if p.contains("://") { p.to_string() } else { format!("file://{p}") }).collect();
    crate::proxy(&conn, "org.freedesktop.FileManager1", "/org/freedesktop/FileManager1", "org.freedesktop.FileManager1")
        .map_err(e)?.call_method("ShowItems", &(uris, "")).map_err(e)?;
    Ok(())
}

/// Moves `path` to the trash (the freedesktop trash spec: the home trash,
/// or the volume's own .Trash-UID), never deleting it outright.
pub fn trash(path: &str) -> Result<(), String> {
    trash::delete(path).map_err(|err| format!("couldn't move {path} to the trash: {err}"))
}

/// MPRIS media players (`playerctl`).
pub mod mpris {
    use super::*;
    const PREFIX: &str = "org.mpris.MediaPlayer2.";
    const PATH: &str = "/org/mpris/MediaPlayer2";

    pub struct Player {
        /// The bus name.
        pub bus: String,
        /// "spotify", "firefox.instance123": the bus name after the prefix.
        pub name: String,
    }

    pub fn players(conn: &Connection) -> Vec<Player> {
        let Ok(dbus) = zbus::blocking::fdo::DBusProxy::new(conn) else { return Vec::new() };
        let mut v: Vec<Player> = dbus.list_names().unwrap_or_default().into_iter()
            .filter_map(|n| n.as_str().strip_prefix(PREFIX).map(|s| Player { bus: n.to_string(), name: s.to_string() }))
            .collect();
        v.sort_by(|a, b| a.name.cmp(&b.name));
        v
    }

    /// The player called `name` ("spotify" matches "spotify" and
    /// "spotify.instance1"), or with no name the one playing, else the first.
    pub fn find(conn: &Connection, name: &str) -> Option<Player> {
        let all = players(conn);
        if !name.is_empty() {
            let n = name.to_lowercase();
            return all.into_iter().find(|p| p.name.split('.').next().unwrap_or("").to_lowercase() == n);
        }
        let playing = all.iter().position(|p| status(conn, p) == "Playing");
        let mut all = all;
        match playing { Some(i) => Some(all.swap_remove(i)), None => all.into_iter().next() }
    }

    fn proxy<'a>(conn: &'a Connection, p: &'a Player, iface: &'a str) -> zbus::Result<zbus::blocking::Proxy<'a>> {
        crate::proxy(conn, &p.bus, PATH, iface)
    }

    /// Play, Pause, PlayPause, Next, Previous, Stop.
    pub fn command(conn: &Connection, p: &Player, method: &str) -> Result<(), String> {
        proxy(conn, p, "org.mpris.MediaPlayer2.Player").map_err(e)?.call_method(method, &()).map_err(e)?;
        Ok(())
    }

    /// "Playing", "Paused", "Stopped" ("" if it won't say).
    pub fn status(conn: &Connection, p: &Player) -> String {
        proxy(conn, p, "org.mpris.MediaPlayer2.Player").ok()
            .and_then(|x| x.get_property::<String>("PlaybackStatus").ok()).unwrap_or_default()
    }

    /// (artist, title) of what it has loaded.
    pub fn now(conn: &Connection, p: &Player) -> (String, String) {
        let Some(meta) = proxy(conn, p, "org.mpris.MediaPlayer2.Player").ok()
            .and_then(|x| x.get_property::<HashMap<String, OwnedValue>>("Metadata").ok()) else { return Default::default() };
        let text = |k: &str| -> String {
            match meta.get(k).map(|v| crate::bus::to_json(v)) {
                Some(serde_json::Value::String(s)) => s,
                Some(serde_json::Value::Array(a)) => a.iter().filter_map(|x| x.as_str()).collect::<Vec<_>>().join(", "),
                _ => String::new(),
            }
        };
        (text("xesam:artist"), text("xesam:title"))
    }
}
