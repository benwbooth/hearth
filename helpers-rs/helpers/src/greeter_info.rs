//! hearth-greeter-info: what the login screen (shell/greeter/) shows.
//!
//! Prints one JSON object:
//!   users:    [{ name, realName, icon }]  people who can log in (uid 1000..59999,
//!             a real shell, not hidden in AccountsService), real name and picture
//!             from AccountsService (over D-Bus: the greeter user can't read
//!             /var/lib/AccountsService/users), else GECOS and the icons dir.
//!             Without a picture: one of hearth's built-in pictures
//!             ($HEARTH_AVATAR_DIR, share/hearth/avatars), the same one every
//!             time for that name (like macOS's default picture); else none
//!             (the greeter shows initials).
//!   sessions: [{ id, name, comment, exec, desktopNames }] from the .desktop files
//!             in the directories of $HEARTH_GREETER_SESSIONS (colon separated;
//!             NixOS: services.displayManager.sessionData.desktops/share/wayland-sessions).
//!
//! Runs as the `greeter` user; reads nothing private. It runs on the login
//! screen, so nothing here may fail: a missing bus, file or directory just
//! leaves that part out, and the object is always printed.

use hearth_common::{bus, emit, env, json, passwd, Value};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

const NOLOGIN: &[&str] = &["nologin", "false", "shutdown", "halt", "sync"];
const ICON_DIR: &str = "/var/lib/AccountsService/icons";

pub fn main(_args: Vec<String>) -> anyhow::Result<i32> {
    let users = std::panic::catch_unwind(users).unwrap_or_default();
    let sessions = std::panic::catch_unwind(sessions).unwrap_or_default();
    emit(&json!({"users": users, "sessions": sessions}));
    Ok(0)
}

struct Account { real_name: String, icon: String, hidden: bool }

/// { name: account } from org.freedesktop.Accounts.
fn accounts_service(all: &[passwd::Entry]) -> HashMap<String, Account> {
    let mut out = HashMap::new();
    let Ok(conn) = bus::system_timeout(Duration::from_secs(3)) else { return out };
    let Ok(mgr) = hearth_common::proxy(&conn, "org.freedesktop.Accounts", "/org/freedesktop/Accounts",
                                        "org.freedesktop.Accounts") else { return out };
    for p in all.iter().filter(|p| usable(p)) {
        let found = (|| -> zbus::Result<Account> {
            let path: zbus::zvariant::OwnedObjectPath = mgr.call("FindUserByName", &(p.name.as_str()))?;
            let props = zbus::blocking::fdo::PropertiesProxy::builder(&conn)
                .destination("org.freedesktop.Accounts")?.path(path)?.build()?;
            let a = props.get_all(zbus::names::InterfaceName::from_static_str_unchecked(
                "org.freedesktop.Accounts.User"))?;
            let s = |k: &str| a.get(k).and_then(|v| String::try_from(v.clone()).ok()).unwrap_or_default();
            let b = |k: &str| a.get(k).and_then(|v| bool::try_from(v.clone()).ok()).unwrap_or(false);
            Ok(Account { real_name: s("RealName"), icon: s("IconFile"), hidden: b("SystemAccount") || b("Locked") })
        })();
        if let Ok(acc) = found {
            out.insert(p.name.clone(), acc);
        }
    }
    out
}

fn usable(p: &passwd::Entry) -> bool {
    if !(1000..60000).contains(&p.uid) { return false; }
    let shell = Path::new(&p.shell).file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    !shell.is_empty() && !NOLOGIN.contains(&shell.as_str())
}

fn readable_image(path: &Path) -> bool {
    !path.as_os_str().is_empty()
        && std::fs::metadata(path).map(|m| m.is_file() && m.len() > 0).unwrap_or(false)
        && hearth_common::access(path, libc::R_OK)
}

fn users() -> Vec<Value> {
    let mut all = passwd::all();
    let acc = accounts_service(&all);
    let pics = avatars();
    all.sort_by_key(|p| p.uid);
    let mut res = Vec::new();
    for p in all.iter().filter(|p| usable(p)) {
        let a = acc.get(&p.name);
        if a.is_some_and(|a| a.hidden) { continue; }
        let real = match a.map(|a| a.real_name.as_str()) {
            Some(r) if !r.is_empty() => r.to_owned(),
            _ => p.gecos.split(',').next().unwrap_or("").to_owned(),
        };
        let mut icon = a.map(|a| a.icon.clone()).unwrap_or_default();
        if !readable_image(Path::new(&icon)) {
            icon = format!("{ICON_DIR}/{}", p.name);
            if !readable_image(Path::new(&icon)) {
                icon = if pics.is_empty() { String::new() }
                       else { pics[crc32(p.name.as_bytes()) as usize % pics.len()].clone() };
            }
        }
        res.push(json!({"name": p.name, "realName": real, "icon": icon}));
    }
    res
}

/// zlib's crc32 (the built-in picture for a name must stay the one the
/// Python helper picked).
fn crc32(data: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

/// Files in `dir` matching `*<suffix>` (no hidden ones, like glob), sorted.
fn glob_sorted(dir: &Path, suffix: &str) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = std::fs::read_dir(dir).map(|d| d.flatten()
        .filter(|e| { let n = e.file_name().to_string_lossy().into_owned();
                      !n.starts_with('.') && n.ends_with(suffix) })
        .map(|e| dir.join(e.file_name())).collect()).unwrap_or_default();
    out.sort();
    out
}

fn sessions() -> Vec<Value> {
    let mut res = Vec::new();
    let mut seen = HashSet::new();
    let mut dirs: Vec<String> = env("HEARTH_GREETER_SESSIONS").unwrap_or_default()
        .split(':').filter(|d| !d.is_empty()).map(str::to_owned).collect();
    if dirs.is_empty() {
        dirs = vec!["/run/current-system/sw/share/wayland-sessions".into(), "/usr/share/wayland-sessions".into()];
    }
    for d in dirs {
        for f in glob_sorted(Path::new(&d), ".desktop") {
            let file = f.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let sid = file[..file.len() - ".desktop".len()].to_owned();
            if seen.contains(&sid) { continue; }
            let Ok(text) = std::fs::read_to_string(&f) else { continue };
            let Some(e) = desktop_entry(&text) else { continue };
            let get = |k: &str| e.get(k).cloned();
            let is_true = |k: &str| get(k).unwrap_or_default().to_lowercase() == "true";
            if is_true("Hidden") || is_true("NoDisplay") { continue; }
            let ex = get("Exec").unwrap_or_default().trim().to_owned();
            if ex.is_empty() { continue; }
            seen.insert(sid.clone());
            let names: Vec<String> = get("DesktopNames").unwrap_or_default()
                .split(';').filter(|x| !x.is_empty()).map(str::to_owned).collect();
            res.push(json!({
                "id": sid,
                "name": get("Name").unwrap_or_else(|| sid.clone()),
                "comment": get("Comment").unwrap_or_default(),
                "exec": ex,
                "desktopNames": names,
            }));
        }
    }
    res
}

/// The [Desktop Entry] group the way Python's configparser (strict=False,
/// no interpolation, keys case-kept) reads it: `key=value` or `key: value`,
/// `#`/`;` comment lines, indented lines continue the previous value, the
/// last of a repeated key wins. None when configparser would refuse the file
/// (a key before any group, a line that is no key) or the group is missing.
fn desktop_entry(text: &str) -> Option<HashMap<String, String>> {
    let mut groups: HashMap<String, HashMap<String, Vec<String>>> = HashMap::new();
    let mut cur: Option<String> = None;
    let mut last_key: Option<String> = None;
    let mut key_indent = 0usize;
    let mut error = false;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    for raw in text.lines() {
        let stripped = raw.trim();
        if stripped.starts_with('#') || stripped.starts_with(';') {
            continue;
        }
        let indent = raw.len() - raw.trim_start().len();
        if stripped.is_empty() {
            // Empty lines belong to a value (trailing ones are trimmed below).
            if let (Some(g), Some(k)) = (&cur, &last_key) {
                groups.get_mut(g)?.get_mut(k)?.push(String::new());
            }
            continue;
        }
        if let (Some(g), Some(k)) = (&cur, &last_key) {
            if indent > key_indent {
                groups.get_mut(g)?.get_mut(k)?.push(stripped.to_owned());
                continue;
            }
        }
        key_indent = indent;
        if stripped.starts_with('[') {
            if let Some(end) = stripped.rfind(']').filter(|e| *e > 1) {
                let name = stripped[1..end].to_owned();
                groups.entry(name.clone()).or_default();
                cur = Some(name);
                last_key = None;
                continue;
            }
        }
        let Some(g) = &cur else { return None };
        match stripped.find(['=', ':']) {
            Some(0) => { error = true; last_key = None; }
            Some(i) => {
                let key = stripped[..i].trim_end().to_owned();
                let val = stripped[i + 1..].trim().to_owned();
                groups.get_mut(g)?.insert(key.clone(), vec![val]);
                last_key = Some(key);
            }
            None => { error = true; last_key = None; }
        }
    }
    if error { return None; }
    let g = groups.remove("Desktop Entry")?;
    Some(g.into_iter().map(|(k, v)| (k, v.join("\n").trim_end().to_owned())).collect())
}

/// The built-in pictures, in index.json order (else every image there).
fn avatars() -> Vec<String> {
    let Some(d) = env("HEARTH_AVATAR_DIR") else { return vec![] };
    let d = PathBuf::from(d);
    if !d.is_dir() { return vec![]; }
    let from_index = || -> Option<Vec<PathBuf>> {
        let v: Value = serde_json::from_str(&std::fs::read_to_string(d.join("index.json")).ok()?).ok()?;
        v.as_array()?.iter().map(|e| e.get("file")?.as_str().map(|f| d.join(f))).collect()
    };
    let files = from_index().unwrap_or_else(|| {
        let mut all: Vec<PathBuf> = std::fs::read_dir(&d).map(|r| r.flatten()
            .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
            .map(|e| d.join(e.file_name())).collect()).unwrap_or_default();
        all.sort();
        all
    });
    files.into_iter()
        .filter(|f| {
            let l = f.to_string_lossy().to_lowercase();
            [".png", ".jpg", ".jpeg", ".webp"].iter().any(|x| l.ends_with(x)) && readable_image(f)
        })
        .map(|f| f.to_string_lossy().into_owned())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc_matches_zlib() {
        assert_eq!(crc32(b"123456789"), 0xCBF43926);
        assert_eq!(crc32(b"ben"), 0x069215e1);
    }

    #[test]
    fn desktop_files() {
        let e = desktop_entry("# c\n[Desktop Entry]\nName=arbor\nExec = arbor-session --x\nDesktopNames=arbor;hearth;\n\
            Comment: A WM\n  continued\n[Desktop Action x]\nName=other\n").unwrap();
        assert_eq!(e["Name"], "arbor");
        assert_eq!(e["Exec"], "arbor-session --x");
        assert_eq!(e["Comment"], "A WM\ncontinued");
        assert_eq!(e["DesktopNames"], "arbor;hearth;");
        assert!(desktop_entry("Name=x\n[Desktop Entry]\nExec=y\n").is_none());
        assert!(desktop_entry("[Desktop Entry]\nExec=y\njunk line\n").is_none());
        assert!(desktop_entry("[Other]\nExec=y\n").is_none());
        assert_eq!(desktop_entry("[Desktop Entry]\nExec=a\nExec=b\n").unwrap()["Exec"], "b");
    }

    #[test]
    fn login_shells() {
        let e = |uid, shell: &str| passwd::Entry { name: "x".into(), uid, gecos: String::new(),
                                                   dir: String::new(), shell: shell.into() };
        assert!(usable(&e(1000, "/run/current-system/sw/bin/bash")));
        assert!(!usable(&e(999, "/bin/bash")));
        assert!(!usable(&e(1000, "/sbin/nologin")));
        assert!(!usable(&e(1000, "")));
        assert!(!usable(&e(65534, "/bin/sh")));
    }
}
