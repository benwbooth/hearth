//! What hearth-appmenu and hearth-atspi-menu share: the menu item shape
//! the shell reads, label and shortcut text, process ancestry (an app's
//! menu may come from a parent, a child, or a Flatpak's D-Bus proxy) and
//! running the small tools with a time limit.

use serde_json::{Map, Value, json};
use std::collections::BTreeSet;
use std::io::Read;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// One JSON line on stdout (a closed stdout ends the helper).
pub fn out(v: &Value) {
    hearth_common::emit(v)
}

pub fn err(e: impl std::fmt::Display) {
    out(&json!({"type": "error", "message": e.to_string()}));
}

/// A menu item as the shell reads it (AppMenu.qml):
/// {id, label, enabled, visible, type, toggleType, toggleState, icon,
/// shortcut, submenu, children}.
pub fn item(id: i64, label: &str) -> Value {
    json!({"id": id, "label": label, "enabled": true, "visible": true, "type": "standard",
           "toggleType": "", "toggleState": -1, "icon": "", "shortcut": "",
           "submenu": false, "children": []})
}

/// A separator item.
pub fn separator(id: i64) -> Value {
    let mut it = item(id, "");
    set(&mut it, "type", "separator");
    it
}

/// A submenu item with these children.
pub fn submenu(id: i64, label: &str, children: Vec<Value>) -> Value {
    let mut it = item(id, label);
    set(&mut it, "submenu", true);
    set(&mut it, "children", children);
    it
}

/// Set (or add, at the end) one key of an item.
pub fn set(it: &mut Value, k: &str, v: impl Into<Value>) {
    if let Some(m) = it.as_object_mut() {
        m.insert(k.to_owned(), v.into());
    }
}

pub fn obj(it: &Value) -> &Map<String, Value> {
    static EMPTY: std::sync::OnceLock<Map<String, Value>> = std::sync::OnceLock::new();
    it.as_object().unwrap_or_else(|| EMPTY.get_or_init(Map::new))
}

/// Python's truthiness of a JSON value.
pub fn truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().map(|f| f != 0.0).unwrap_or(true),
        Some(Value::String(s)) => !s.is_empty(),
        Some(Value::Array(a)) => !a.is_empty(),
        Some(Value::Object(o)) => !o.is_empty(),
    }
}

/// Labels lose their mnemonic underscores ("_File" -> "File", "__" -> "_").
pub fn strip_mnemonic(s: &str) -> String {
    let c: Vec<char> = s.chars().collect();
    let mut res = String::with_capacity(s.len());
    let mut i = 0;
    while i < c.len() {
        if c[i] == '_' {
            if i + 1 < c.len() && c[i + 1] == '_' {
                res.push('_');
                i += 2;
                continue;
            }
            i += 1;
            continue;
        }
        res.push(c[i]);
        i += 1;
    }
    res
}

/// Python's str.upper() of a one-character key name, else the name.
pub fn upper_if_one(k: &str) -> String {
    if k.chars().count() == 1 { k.to_uppercase() } else { k.to_owned() }
}

/// The first character upper-cased (Python's `s[:1].upper() + s[1:]`).
pub fn cap_first(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

pub fn gtk_key(k: &str) -> Option<&'static str> {
    Some(match k {
        "plus" => "+", "minus" => "-", "equal" => "=", "comma" => ",", "period" => ".",
        "slash" => "/", "backslash" => "\\", "question" => "?", "semicolon" => ";",
        "apostrophe" => "'", "grave" => "`", "bracketleft" => "[", "bracketright" => "]",
        "Return" => "Return", "KP_Enter" => "Enter", "Delete" => "Del", "Insert" => "Ins",
        "Escape" => "Esc", "Page_Up" => "PgUp", "Page_Down" => "PgDown",
        "BackSpace" => "Backspace", "space" => "Space", "KP_Add" => "+",
        "KP_Subtract" => "-", "asterisk" => "*", "exclam" => "!",
        _ => return None,
    })
}

fn gtk_mod(m: &str) -> String {
    match m.to_lowercase().as_str() {
        "primary" | "control" | "ctrl" => "Ctrl".into(),
        "shift" => "Shift".into(),
        "alt" | "mod1" => "Alt".into(),
        "super" | "meta" => "Meta".into(),
        "hyper" => "Hyper".into(),
        _ => m.to_owned(),
    }
}

/// '<Primary><Shift>z' -> 'Ctrl+Shift+Z' (the dbusmenu style).
pub fn gtk_accel_text(accel: &str) -> String {
    let mut mods: Vec<String> = Vec::new();
    let mut rest = accel;
    while rest.starts_with('<') && rest.contains('>') {
        let (m, r) = rest[1..].split_once('>').unwrap();
        mods.push(gtk_mod(m));
        rest = r;
    }
    if rest.is_empty() {
        return String::new();
    }
    let key = gtk_key(rest).map(str::to_owned).unwrap_or_else(|| upper_if_one(rest));
    mods.push(key);
    mods.join("+")
}

/// The pid and its parents (at most 32, not init).
pub fn ancestors(pid: i64) -> Vec<i64> {
    let mut seen = Vec::new();
    let mut pid = pid;
    while pid > 1 && seen.len() < 32 {
        seen.push(pid);
        let Ok(s) = std::fs::read_to_string(format!("/proc/{pid}/stat")) else { break };
        let Some((_, after)) = s.rsplit_once(')') else { break };
        match after.split_whitespace().nth(1).and_then(|p| p.parse().ok()) {
            Some(p) => pid = p,
            None => break,
        }
    }
    seen
}

fn basename(p: &str) -> &str {
    p.rsplit('/').next().unwrap_or(p)
}

/// Pids of the xdg-dbus-proxy serving the Flatpak sandbox that process
/// `pid` runs in. A sandboxed app reaches the session and accessibility
/// buses through that proxy, so the buses report the proxy's pid for its
/// connections (not the app's, and the two share no ancestor). The proxy
/// listens on $XDG_RUNTIME_DIR/.dbus-proxy/*-bus-proxy-XXXXXX, and the
/// sandbox bind-mounts exactly those sockets: match the window's mounts
/// against each proxy's listening sockets. Empty outside Flatpak.
pub fn flatpak_proxies(pid: i64) -> BTreeSet<i64> {
    let mut found = BTreeSet::new();
    let Ok(mi) = std::fs::read_to_string(format!("/proc/{pid}/mountinfo")) else { return found };
    let names: BTreeSet<String> = mi.lines().filter_map(|l| {
        let f: Vec<&str> = l.split_whitespace().collect();
        (f.len() > 4 && f[3].contains("/.dbus-proxy/")).then(|| basename(f[3]).to_owned())
    }).collect();
    if names.is_empty() {
        return found;
    }
    let Ok(unix) = std::fs::read_to_string("/proc/net/unix") else { return found };
    let inodes: BTreeSet<String> = unix.lines().skip(1).filter_map(|l| {
        let p: Vec<&str> = l.split_whitespace().collect();
        (p.len() >= 8 && p[7].contains("/.dbus-proxy/") && names.contains(basename(p[7])))
            .then(|| p[6].to_owned())
    }).collect();
    let Ok(dir) = std::fs::read_dir("/proc") else { return found };
    for e in dir.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if name.is_empty() || !name.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        match std::fs::read_to_string(format!("/proc/{name}/comm")) {
            Ok(c) if c.trim() == "xdg-dbus-proxy" => {}
            _ => continue,
        }
        let Ok(fds) = std::fs::read_dir(format!("/proc/{name}/fd")) else { continue };
        for fd in fds.flatten() {
            if let Ok(link) = std::fs::read_link(fd.path()) {
                let l = link.to_string_lossy();
                if let Some(ino) = l.strip_prefix("socket:[").and_then(|s| s.strip_suffix(']')) {
                    if inodes.contains(ino) {
                        found.insert(name.parse().unwrap_or(0));
                        break;
                    }
                }
            }
        }
    }
    found
}

/// Run a tool, its stdout as text, or None when it couldn't start or took
/// longer than `limit` (then it is killed). stderr is dropped.
pub fn run_out(cmd: &mut Command, limit: Duration) -> Option<(bool, String)> {
    let mut child = cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let mut stdout = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stdout.read_to_end(&mut buf);
        buf
    });
    let until = Instant::now() + limit;
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break Some(s),
            Ok(None) if Instant::now() < until => std::thread::sleep(Duration::from_millis(5)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };
    let buf = reader.join().unwrap_or_default();
    let status = status?;
    Some((status.success(), String::from_utf8_lossy(&buf).into_owned()))
}

/// Start a tool and forget it (xdg-open, arbor send-keys): its output
/// goes nowhere, it is reaped in the background.
pub fn spawn_quiet(args: &[&str]) {
    let mut c = Command::new(args[0]);
    c.args(&args[1..]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    if let Ok(mut child) = c.spawn() {
        std::thread::spawn(move || { let _ = child.wait(); });
    }
}

/// A JSON number or numeric string as an integer (Python's int()).
pub fn as_int(v: Option<&Value>) -> Option<i64> {
    match v? {
        Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)),
        Value::String(s) => s.trim().parse().ok(),
        Value::Bool(b) => Some(*b as i64),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mnemonics() {
        assert_eq!(strip_mnemonic("_File"), "File");
        assert_eq!(strip_mnemonic("Save__As_"), "Save_As");
        assert_eq!(strip_mnemonic("a_"), "a");
    }

    #[test]
    fn accels() {
        assert_eq!(gtk_accel_text("<Primary><Shift>z"), "Ctrl+Shift+Z");
        assert_eq!(gtk_accel_text("<Control>plus"), "Ctrl++");
        assert_eq!(gtk_accel_text("F11"), "F11");
        assert_eq!(gtk_accel_text("<Alt>"), "");
        assert_eq!(gtk_accel_text("<Mod4>q"), "Mod4+Q");
    }

    #[test]
    fn item_shape() {
        let mut it = item(3, "Open");
        set(&mut it, "name", "Open\nCtrl+O");
        let keys: Vec<&String> = it.as_object().unwrap().keys().collect();
        assert_eq!(keys, ["id", "label", "enabled", "visible", "type", "toggleType", "toggleState",
                          "icon", "shortcut", "submenu", "children", "name"]);
    }

    #[test]
    fn own_ancestry() {
        let me = std::process::id() as i64;
        let a = ancestors(me);
        assert_eq!(a[0], me);
        assert!(a.len() >= 2);
    }
}
