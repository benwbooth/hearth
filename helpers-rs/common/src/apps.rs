//! Opening files and links with the desktop's apps, in process (CLAUDE.md:
//! no gio open/mime/launch, no xdg-open): the type from shared-mime-info
//! (the xdg-mime crate), the default and registered apps from mimeapps.list
//! and the desktop entries' MimeType (XDG MIME Applications spec), and the
//! entry's Exec line run in a systemd scope of its own. Entries already go
//! through hearth-launch (its sync), so launch rules apply as from the dock.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// $XDG_DATA_HOME and $XDG_DATA_DIRS, most important first.
pub fn data_dirs() -> Vec<PathBuf> {
    let mut v = vec![crate::data_home()];
    let sys = crate::env("XDG_DATA_DIRS").unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    v.extend(sys.split(':').filter(|s| !s.is_empty()).map(PathBuf::from));
    v
}

/// The file of desktop id `id` ("org.gnome.Foo.desktop"; "a-b.desktop" may
/// be applications/a/b.desktop).
pub fn desktop_file(id: &str) -> Option<PathBuf> {
    if id.contains('/') || id.is_empty() { return None; }
    for d in data_dirs() {
        let apps = d.join("applications");
        let direct = apps.join(id);
        if direct.is_file() { return Some(direct); }
        let nested = apps.join(id.replacen('-', "/", 1));
        if id.contains('-') && nested.is_file() { return Some(nested); }
    }
    None
}

/// The [Desktop Entry] group's keys (unlocalised).
pub fn entry(path: &Path) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let Ok(text) = std::fs::read_to_string(path) else { return out };
    let mut on = false;
    for l in text.lines() {
        let l = l.trim();
        if l.starts_with('[') { on = l == "[Desktop Entry]"; continue; }
        if !on || l.starts_with('#') { continue; }
        if let Some((k, v)) = l.split_once('=') { out.insert(k.trim().to_string(), v.trim().to_string()); }
    }
    out
}

/// A file's MIME type ("inode/directory" for a folder), by name and contents.
pub fn mime_of_file(path: &Path) -> String {
    if path.is_dir() { return "inode/directory".into(); }
    let db = xdg_mime::SharedMimeInfo::new();
    let mut data = vec![0u8; 0];
    if let Ok(mut f) = std::fs::File::open(path) {
        use std::io::Read;
        let _ = (&mut f).take(4096).read_to_end(&mut data);
    }
    db.guess_mime_type().file_name(&path.to_string_lossy()).data(&data).guess().mime_type().to_string()
}

/// What `target` is: (MIME type, the argument to hand the app: a path for
/// a local file, else the URI). URIs other than file:// are
/// x-scheme-handler/<scheme>.
pub fn classify(target: &str) -> (String, String) {
    if let Some(rest) = target.strip_prefix("file://") {
        let path = percent_decode(rest.split(['?', '#']).next().unwrap_or(rest));
        return (mime_of_file(Path::new(&path)), path);
    }
    if let Some((scheme, _)) = target.split_once(':') {
        let s = scheme.to_ascii_lowercase();
        if s.len() > 1 && s.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c)) {
            return (format!("x-scheme-handler/{s}"), target.to_string());
        }
    }
    let p = std::path::absolute(target).unwrap_or_else(|_| PathBuf::from(target));
    (mime_of_file(&p), p.to_string_lossy().into_owned())
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) { out.push(v); i += 3; continue; }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// mimeapps.list files, most important first ($XDG_CONFIG_HOME, its
/// desktop-specific one, $XDG_CONFIG_DIRS, then the data dirs').
fn mimeapps_lists() -> Vec<PathBuf> {
    let mut v = Vec::new();
    let desktops: Vec<String> = crate::env("XDG_CURRENT_DESKTOP").unwrap_or_default().split(':')
        .filter(|s| !s.is_empty()).map(str::to_lowercase).collect();
    let mut cfgs = vec![crate::config_home()];
    let sys = crate::env("XDG_CONFIG_DIRS").unwrap_or_else(|| "/etc/xdg".into());
    cfgs.extend(sys.split(':').filter(|s| !s.is_empty()).map(PathBuf::from));
    for c in cfgs {
        for d in &desktops { v.push(c.join(format!("{d}-mimeapps.list"))); }
        v.push(c.join("mimeapps.list"));
    }
    for d in data_dirs() {
        for de in &desktops { v.push(d.join("applications").join(format!("{de}-mimeapps.list"))); }
        v.push(d.join("applications/mimeapps.list"));
    }
    v
}

fn list_groups(path: &Path) -> HashMap<String, HashMap<String, Vec<String>>> {
    let mut out: HashMap<String, HashMap<String, Vec<String>>> = HashMap::new();
    let Ok(text) = std::fs::read_to_string(path) else { return out };
    let mut group = String::new();
    for l in text.lines() {
        let l = l.trim();
        if l.starts_with('[') { group = l.trim_matches(['[', ']']).to_string(); continue; }
        if let Some((k, v)) = l.split_once('=') {
            out.entry(group.clone()).or_default().insert(k.trim().to_string(),
                v.split(';').map(str::trim).filter(|s| !s.is_empty()).map(String::from).collect());
        }
    }
    out
}

/// Apps for `mime`: (the default, if any, then every registered one) by
/// desktop id, as `gio mime` lists them; removed associations left out.
pub fn apps_for(mime: &str) -> (Option<String>, Vec<String>) {
    let (mut default, all) = apps_for_one(mime);
    // As GIO: a parent type's explicit default (text/plain for text/x-nix)
    // comes before an app that only registers this type.
    if !has_explicit_default(mime) {
        let db = xdg_mime::SharedMimeInfo::new();
        let mut parents: Vec<String> = Vec::new();
        let mut queue = vec![mime.to_string()];
        while let Some(m) = queue.pop() {
            let Ok(parsed) = m.parse::<mime::Mime>() else { continue };
            for p in db.get_parents(&parsed).unwrap_or_default() {
                let p = p.to_string();
                if p != m && !parents.contains(&p) { parents.push(p.clone()); queue.insert(0, p); }
            }
        }
        // The spec's implicit ones: every text/* is a text/plain.
        if mime.starts_with("text/") && !parents.iter().any(|p| p == "text/plain") && mime != "text/plain" {
            parents.push("text/plain".into());
        }
        if let Some(d) = parents.iter().find(|p| has_explicit_default(p)).and_then(|p| apps_for_one(p).0) {
            default = Some(d);
        }
    }
    (default, all)
}

/// Whether a mimeapps.list names a default for exactly this type.
fn has_explicit_default(mime: &str) -> bool {
    mimeapps_lists().iter().any(|f| list_groups(f).get("Default Applications").and_then(|m| m.get(mime))
        .is_some_and(|ids| ids.iter().any(|id| desktop_file(id).is_some())))
}

fn apps_for_one(mime: &str) -> (Option<String>, Vec<String>) {
    let mut default = None;
    let mut added: Vec<String> = Vec::new();
    let mut removed: Vec<String> = Vec::new();
    for f in mimeapps_lists() {
        let g = list_groups(&f);
        if default.is_none() {
            if let Some(ids) = g.get("Default Applications").and_then(|m| m.get(mime)) {
                default = ids.iter().find(|id| desktop_file(id).is_some() && !removed.contains(id)).cloned();
            }
        }
        if let Some(ids) = g.get("Added Associations").and_then(|m| m.get(mime)) {
            for id in ids { if !added.contains(id) && !removed.contains(id) { added.push(id.clone()); } }
        }
        if let Some(ids) = g.get("Removed Associations").and_then(|m| m.get(mime)) {
            removed.extend(ids.iter().cloned());
        }
    }
    // Every installed entry whose MimeType lists it (mimeinfo.cache, else the entries).
    let mut registered: Vec<String> = Vec::new();
    for d in data_dirs() {
        let apps = d.join("applications");
        let cache = list_groups(&apps.join("mimeinfo.cache"));
        if let Some(ids) = cache.get("MIME Cache").and_then(|m| m.get(mime)) {
            for id in ids { if !registered.contains(id) { registered.push(id.clone()); } }
        }
    }
    let mut all: Vec<String> = added;
    for id in registered { if !all.contains(&id) { all.push(id); } }
    all.retain(|id| !removed.contains(id) && desktop_file(id).is_some_and(|p| {
        let e = entry(&p);
        e.get("Hidden").map(String::as_str) != Some("true") && e.contains_key("Exec")
    }));
    if default.is_none() { default = all.first().cloned(); }
    (default, all)
}

/// The Exec line with its field codes filled in for `args` (paths or URIs),
/// split into argv (Desktop Entry spec: %f %F %u %U %i %c %k, %% a percent).
pub fn exec_argv(entry: &HashMap<String, String>, file: &Path, args: &[String]) -> Option<Vec<String>> {
    let exec = entry.get("Exec")?;
    let words = shlex::split(&exec.replace("\\\\", "\\"))?;
    let mut out = Vec::new();
    let mut used = false;
    for w in words {
        match w.as_str() {
            "%f" | "%u" => { if let Some(a) = args.first() { out.push(a.clone()); } used = true; }
            "%F" | "%U" => { out.extend(args.iter().cloned()); used = true; }
            "%i" => if let Some(i) = entry.get("Icon") { out.push("--icon".into()); out.push(i.clone()); },
            "%c" => out.push(entry.get("Name").cloned().unwrap_or_default()),
            "%k" => out.push(file.to_string_lossy().into_owned()),
            "%d" | "%D" | "%n" | "%N" | "%v" | "%m" => {}
            _ => out.push(w.replace("%%", "%")),
        }
    }
    // An Exec without a field code still gets the file (as GIO does).
    if !used { out.extend(args.iter().cloned()); }
    (!out.is_empty()).then_some(out)
}

/// Starts desktop entry `id` with `args`, detached, in its own systemd
/// scope (app-<id>-<pid>.scope, as launchers name them). Err says why not.
pub fn launch(id: &str, args: &[String]) -> Result<(), String> {
    use std::os::unix::process::CommandExt;
    let file = desktop_file(id).ok_or_else(|| format!("{id} isn't installed"))?;
    let e = entry(&file);
    let argv = exec_argv(&e, &file, args).ok_or_else(|| format!("{id} has no Exec line"))?;
    let mut cmd = std::process::Command::new(&argv[0]);
    cmd.args(&argv[1..]).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    if let Some(dir) = e.get("Path").filter(|p| !p.is_empty()) { cmd.current_dir(dir); }
    unsafe { cmd.pre_exec(|| { libc::setsid(); Ok(()) }); }
    let child = cmd.spawn().map_err(|err| format!("{}: {err}", argv[0]))?;
    let pid = child.id();
    // Reap it in the background; the scope holds it for the desktop.
    std::thread::spawn(move || { let mut c = child; let _ = c.wait(); });
    let base = id.trim_end_matches(".desktop").replace(|c: char| !c.is_ascii_alphanumeric() && c != '.' && c != '-', "_");
    let unit = format!("app-{base}-{pid}.scope");
    if let Ok(conn) = crate::bus::session() {
        use zbus::zvariant::Value;
        let props: Vec<(&str, Value)> = vec![("PIDs", Value::from(vec![pid])), ("Slice", Value::from("app.slice")),
            ("CollectMode", Value::from("inactive-or-failed"))];
        let aux: Vec<(String, Vec<(String, Value)>)> = Vec::new();
        let _ = conn.call_method(Some("org.freedesktop.systemd1"), "/org/freedesktop/systemd1",
            Some("org.freedesktop.systemd1.Manager"), "StartTransientUnit", &(unit.as_str(), "fail", props, aux));
    }
    Ok(())
}

/// Opens `target` (a path, file:// URI or other URI) with its default app
/// (`xdg-open`, `gio open`). Err says why not.
pub fn open(target: &str) -> Result<(), String> {
    let (mime, arg) = classify(target);
    let (default, all) = apps_for(&mime);
    // A text/* file with no app of its own: whatever opens text/plain.
    let id = default.or_else(|| all.first().cloned()).or_else(|| {
        mime.starts_with("text/").then(|| apps_for("text/plain").0).flatten()
    }).ok_or_else(|| format!("no app opens {mime}"))?;
    launch(&id, &[arg])
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exec_field_codes() {
        let e: HashMap<String, String> = [("Exec".to_string(), "brave --new %U".to_string()), ("Name".into(), "Brave".into())].into();
        let f = Path::new("/x/b.desktop");
        assert_eq!(exec_argv(&e, f, &["https://a".into(), "https://b".into()]).unwrap(), ["brave", "--new", "https://a", "https://b"]);
        let e: HashMap<String, String> = [("Exec".to_string(), "ed %f --title=%c 100%%".to_string()), ("Name".into(), "Ed".into())].into();
        assert_eq!(exec_argv(&e, f, &["/t".into()]).unwrap(), ["ed", "/t", "--title=%c", "100%"]);
        let e: HashMap<String, String> = [("Exec".to_string(), "\"/opt/my app/run\" --x".to_string())].into();
        assert_eq!(exec_argv(&e, f, &["/t".into()]).unwrap(), ["/opt/my app/run", "--x", "/t"]);
        assert_eq!(classify("mailto:a@b").0, "x-scheme-handler/mailto");
        assert_eq!(classify("file:///etc/hosts").1, "/etc/hosts");
    }
}
