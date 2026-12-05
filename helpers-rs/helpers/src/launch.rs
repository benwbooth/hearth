//! hearth-launch: start apps with what they need on the Hearth desktop,
//! however they were installed (Nix, Flatpak, AppImage). The full story is
//! in DOC below (printed as the usage text, as the Python helper did).
//!
//! The rules dir is `launch/` beside the helpers' folder (share/hearth/launch):
//! found through the link this binary was started as (`self_link`), as the
//! Python found it from its own file.
//!
//! Differences from the Python helper: the rules are read as YAML 1.2
//! (serde_yaml), so `off: true` works as documented (PyYAML read the key
//! `off` as the boolean False, so the rule never matched it) and yes/no/on/off
//! values stay words.

use hearth_common::py;
use regex::Regex;
use serde_json::{Map, Value};
use sha2::Digest;
use std::ffi::{OsStr, OsString};
use std::os::unix::fs::MetadataExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::LazyLock;

const DOC: &str = include_str!("launch_doc.txt");

const MARK: &str = "X-Hearth-Launch-Source";
const HASH: &str = "X-Hearth-Launch-Hash";
const STABLE_BIN: &str = "/run/current-system/sw/bin/hearth-launch";
const IN_PLACE: &str = "in-place";
/// Rules a system configuration adds (between hearth's and the user's).
const SYSTEM_RULES: &str = "/etc/xdg/hearth/launch";
/// Bumped whenever detection changes: older results are dropped.
const DETECT_VERSION: i64 = 3;

macro_rules! re {
    ($name:ident, $pat:expr) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($pat).unwrap());
    };
}

fn log(msg: impl AsRef<str>) { eprintln!("hearth-launch: {}", msg.as_ref()); }

struct Paths {
    rule_dirs: Vec<PathBuf>,
    data_home: PathBuf,
    out_dir: PathBuf,
    cache: PathBuf,
    /// The user's own entries (~/.local/share/applications: their own, Brave's
    /// web apps, AppImage integrators') are rewritten in place, their originals
    /// kept here, put back when no rule applies any more.
    originals: PathBuf,
    /// Commands for terminal launches (`code .`, `brave`): one per covered app,
    /// starting the real program through `hearth-launch run`; the session puts
    /// this folder first on PATH (nix/session.nix). Ours entirely: sync rewrites it.
    shim_dir: PathBuf,
}

impl Paths {
    fn new() -> Paths {
        let here = hearth_common::helpers_dir().unwrap_or_else(|| PathBuf::from("."));
        let data_home = hearth_common::data_home();
        let state = hearth_common::state_home();
        Paths {
            // hearth's, the system's (NixOS modules: hearth.inputMethod's
            // Chromium IME flags), the user's.
            rule_dirs: vec![
                normpath(&here.join("../launch")),
                PathBuf::from(SYSTEM_RULES),
                hearth_common::config_home().join("hearth/launch"),
            ],
            out_dir: data_home.join("applications"),
            data_home,
            cache: hearth_common::cache_home().join("hearth/launch-detect.json"),
            originals: state.join("hearth/launch/originals"),
            shim_dir: state.join("hearth/launch/bin"),
        }
    }
}

/// os.path.normpath for an absolute path (no links resolved).
fn normpath(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            std::path::Component::ParentDir => { out.pop(); }
            std::path::Component::CurDir => {}
            c => out.push(c),
        }
    }
    out
}

/// os.path.realpath: links resolved as far as the path exists.
pub(crate) fn realpath(p: &Path) -> PathBuf {
    if let Ok(c) = p.canonicalize() { return c; }
    let abs = if p.is_absolute() { p.to_path_buf() } else { std::env::current_dir().unwrap_or_default().join(p) };
    match (abs.parent(), abs.file_name()) {
        (Some(d), Some(n)) if d != abs => realpath(d).join(n),
        _ => normpath(&abs),
    }
}

fn basename(s: &str) -> &str { s.rsplit('/').next().unwrap_or(s) }
fn dirname(s: &str) -> &str { match s.rfind('/') { Some(0) => "/", Some(i) => &s[..i], None => "" } }

fn is_exec_file(p: &Path) -> bool { p.is_file() && hearth_common::access(p, libc::X_OK) }

fn user() -> String {
    hearth_common::env("USER").unwrap_or_else(|| {
        hearth_common::home().file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
    })
}

/// The session's program folders, after whatever PATH says: a user
/// service (the sync) runs with a minimal PATH, and entries name programs
/// by bare name (Exec=code).
fn std_path(paths: &Paths) -> Vec<String> {
    let home = hearth_common::home();
    let h = |s: &str| home.join(s).to_string_lossy().into_owned();
    let extra = vec![h(".local/bin"), h(".nix-profile/bin"), format!("/etc/profiles/per-user/{}/bin", user()),
        "/run/current-system/sw/bin".into(), paths.data_home.join("flatpak/exports/bin").to_string_lossy().into_owned(),
        "/var/lib/flatpak/exports/bin".into(), "/usr/local/bin".into(), "/usr/bin".into(), "/bin".into()];
    let shim = realpath(&paths.shim_dir);
    let mut have: Vec<String> = std::env::var("PATH").unwrap_or_default().split(':')
        .filter(|p| !p.is_empty() && realpath(Path::new(p)) != shim).map(String::from).collect();
    let add: Vec<String> = extra.into_iter().filter(|p| !have.contains(p)).collect();
    have.extend(add);
    have
}

fn which(paths: &Paths, name: &str) -> Option<String> {
    if name.contains('/') {
        return is_exec_file(Path::new(name)).then(|| name.to_string());
    }
    std_path(paths).iter().map(|d| format!("{}/{}", d.trim_end_matches('/'), name))
        .find(|p| is_exec_file(Path::new(p)))
}

// ------------------------------------------------------------------ rules

/// A YAML value as the JSON value the rest works with (keys as Python's
/// str() of them).
fn yaml_to_json(v: serde_yaml::Value) -> Value {
    use serde_yaml::Value as Y;
    match v {
        Y::Null => Value::Null,
        Y::Bool(b) => Value::Bool(b),
        Y::Number(n) => {
            if let Some(i) = n.as_i64() { Value::from(i) }
            else if let Some(u) = n.as_u64() { Value::from(u) }
            else { n.as_f64().and_then(serde_json::Number::from_f64).map(Value::Number).unwrap_or(Value::Null) }
        }
        Y::String(s) => Value::String(s),
        Y::Sequence(s) => Value::Array(s.into_iter().map(yaml_to_json).collect()),
        Y::Mapping(m) => {
            let mut out = Map::new();
            for (k, v) in m { out.insert(py::str(&yaml_to_json(k)), yaml_to_json(v)); }
            Value::Object(out)
        }
        Y::Tagged(t) => yaml_to_json(t.value),
    }
}

fn load_rules(paths: &Paths) -> Vec<Value> {
    let mut by_id: Map<String, Value> = Map::new();
    for d in &paths.rule_dirs {
        let mut files: Vec<PathBuf> = std::fs::read_dir(d).into_iter().flatten().flatten()
            .map(|e| e.path())
            .filter(|p| {
                let n = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                n.ends_with(".yaml") && !n.starts_with('.')
            })
            .collect();
        files.sort();
        for f in files {
            let doc: serde_yaml::Value = match std::fs::read_to_string(&f).map_err(|e| e.to_string())
                .and_then(|t| serde_yaml::from_str(&t).map_err(|e| e.to_string()))
            {
                Ok(d) => d,
                Err(e) => { log(format!("{}: {e}", f.display())); continue; }
            };
            let doc = yaml_to_json(doc);
            if doc.get("schema").and_then(Value::as_str) != Some("hearth-launch/1") {
                log(format!("{}: not a hearth-launch/1 file", f.display()));
                continue;
            }
            for r in doc.get("rules").and_then(Value::as_array).cloned().unwrap_or_default() {
                let Some(id) = r.get("id").filter(|i| py::truthy(i)) else { continue };
                if !r.is_object() { continue; }
                // A later rule of the same id replaces it in its place.
                by_id.insert(py::str(id), r.clone());
            }
        }
    }
    by_id.into_iter().map(|(_, r)| r).collect()
}

/// Python's iteration of a value: a list's items, a string's characters.
fn items(v: Option<&Value>) -> Vec<String> {
    match v {
        Some(Value::Array(a)) => a.iter().map(py::str).collect(),
        Some(Value::String(s)) => s.chars().map(String::from).collect(),
        _ => Vec::new(),
    }
}

/// A rule's VAR: value map, in its order.
fn pairs(r: &Value, key: &str) -> Vec<(String, String)> {
    match r.get(key) {
        Some(Value::Object(m)) => m.iter().map(|(k, v)| (k.clone(), placeholders(&py::str(v)))).collect(),
        _ => Vec::new(),
    }
}

fn norm(s: &str) -> String {
    let mut s = basename(s);
    s = s.strip_suffix(".desktop").unwrap_or(s);
    if s.starts_with('.') && s.ends_with("-wrapped") && s.len() >= 9 {
        s = &s[1..s.len() - "-wrapped".len()];
    }
    s.to_lowercase()
}

fn matching(rules: &[Value], app_ids: &[Option<String>], exe: Option<&str>, toolkit: Option<&str>) -> Vec<Value> {
    let ids: Vec<String> = app_ids.iter().flatten().filter(|a| !a.is_empty()).map(|a| norm(a)).collect();
    let mut out = Vec::new();
    for r in rules {
        let m = r.get("match").filter(|m| py::truthy(m)).cloned().unwrap_or(Value::Object(Map::new()));
        let tk_hit = match (toolkit, m.get("toolkit")) {
            (Some(t), Some(Value::String(s))) if !t.is_empty() => s.contains(t),
            (Some(t), v) if !t.is_empty() => items(v).iter().any(|x| x == t),
            _ => false,
        };
        let app_hit = items(m.get("app")).iter().any(|a| ids.contains(&norm(a)));
        let exe_hit = exe.filter(|e| !e.is_empty())
            .is_some_and(|e| items(m.get("exe")).iter().any(|x| norm(x) == norm(e)));
        if tk_hit || app_hit || exe_hit { out.push(r.clone()); }
    }
    if out.iter().any(|r| r.get("off").is_some_and(py::truthy)) { return Vec::new(); }
    out
}

fn placeholders(v: &str) -> String {
    v.replace("{libdbusmenu}", &std::env::var("HEARTH_LIBDBUSMENU").unwrap_or_default())
}

/// The rules' flags in order; a later --switch=value replaces an earlier
/// one of the same switch.
fn merge_args(rules: &[Value]) -> Vec<String> {
    let mut args: Vec<String> = Vec::new();
    let mut pos: Vec<(String, usize)> = Vec::new();
    for r in rules {
        for a in items(r.get("args")) {
            let a = placeholders(&a);
            let key = if a.starts_with("--") { a.split('=').next().unwrap_or("").to_string() } else { a.clone() };
            if let Some((_, i)) = pos.iter().find(|(k, _)| *k == key) {
                args[*i] = a;
            } else {
                pos.push((key, args.len()));
                args.push(a);
            }
        }
    }
    args
}

// ------------------------------------------------------------- detection

fn cache_load(paths: &Paths) -> Map<String, Value> {
    if let Ok(b) = std::fs::read(&paths.cache) {
        if let Ok(Value::Object(c)) = serde_json::from_slice::<Value>(&b) {
            if c.get("_version").and_then(Value::as_f64) == Some(DETECT_VERSION as f64) { return c; }
        }
    }
    let mut c = Map::new();
    c.insert("_version".into(), DETECT_VERSION.into());
    c
}

fn cache_save(paths: &Paths, c: &Map<String, Value>) {
    let Some(dir) = paths.cache.parent() else { return };
    let _ = std::fs::create_dir_all(dir);
    let tmp = PathBuf::from(format!("{}.{}", paths.cache.display(), std::process::id()));
    if std::fs::write(&tmp, py::dumps(&Value::Object(c.clone()))).is_ok() {
        let _ = std::fs::rename(&tmp, &paths.cache);
    }
}

fn stamp(path: &Path) -> String {
    match std::fs::metadata(path) {
        Ok(m) => format!("{}:{}", m.mtime() as i128 * 1_000_000_000 + m.mtime_nsec() as i128, m.size()),
        Err(_) => String::new(),
    }
}

/// Electron / Chromium by the files an app ships beside its binary.
fn toolkit_of_dir(d: &Path) -> Option<&'static str> {
    let names: Vec<String> = std::fs::read_dir(d).ok()?.flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    let res = d.join("resources");
    if res.join("app.asar").is_file() || res.join("default_app.asar").is_file() || res.join("app.asar.unpacked").is_dir() {
        return Some("electron");
    }
    let has = |n: &str| names.iter().any(|x| x == n);
    if has("chrome_100_percent.pak") || (has("resources.pak") && has("icudtl.dat")) {
        return Some("chromium");
    }
    None
}

/// os.walk (top-down, links to folders listed but not followed): `f` sees
/// each folder, may empty its subfolders, and stops the walk with Some.
pub(crate) fn walk<T>(top: &Path, f: &mut dyn FnMut(&Path, &mut Vec<String>, &[String]) -> Option<T>) -> Option<T> {
    let Ok(rd) = std::fs::read_dir(top) else { return None };
    let (mut dirs, mut files) = (Vec::new(), Vec::new());
    for e in rd.flatten() {
        let n = e.file_name().to_string_lossy().into_owned();
        let is_dir = e.file_type().map(|t| t.is_dir() || (t.is_symlink() && e.path().is_dir())).unwrap_or(false);
        if is_dir { dirs.push(n) } else { files.push(n) }
    }
    if let Some(r) = f(top, &mut dirs, &files) { return Some(r); }
    for d in dirs {
        let p = top.join(&d);
        if std::fs::symlink_metadata(&p).map(|m| m.file_type().is_symlink()).unwrap_or(true) { continue; }
        if let Some(r) = walk(&p, f) { return Some(r); }
    }
    None
}

fn read_head(path: &Path, n: usize) -> Option<Vec<u8>> {
    use std::io::Read;
    let mut f = std::fs::File::open(path).ok()?;
    let mut buf = Vec::new();
    f.by_ref().take(n as u64).read_to_end(&mut buf).ok()?;
    Some(buf)
}

re!(EXEC_WORD, r"\bexec\b");
re!(ABS_PATH, r#"(/[^\s'"]+)"#);
re!(REL_TARGET, r#"[)}"\w]/([A-Za-z0-9._+-]+)"?\s+"?\$[@*]"#);
re!(STORE_ROOT, r#"/nix/store/[a-z0-9]{32}-[^/\s'"]+"#);
re!(STORE_PATH, r#"/nix/store/[a-z0-9]{32}-[^\s'"]+"#);
re!(NON_WORD, r"[^a-z0-9]+");
re!(ELECTRON_PKG, r"-electron(-unwrapped)?(-bin)?-\d");
re!(FIELD_CODE, r"^%[a-zA-Z]$");

/// Programs a wrapper script runs: absolute paths after exec (makeWrapper's
/// `exec -a "$0" "/nix/store/..."`, nixpkgs' Electron app wrappers).
fn script_targets(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    for line in py::splitlines(text) {
        if !EXEC_WORD.is_match(line) { continue; }
        for m in ABS_PATH.find_iter(line) {
            if is_exec_file(Path::new(m.as_str())) { found.push(m.as_str().to_string()); }
        }
    }
    found
}

/// Programs a script runs by a name relative to its own folder
/// (`"$HERE/brave"`, `"$(dirname "$(readlink -f "$0")")/ChatGPT"`).
fn relative_targets(path: &str, text: &str) -> Vec<String> {
    let here = dirname(path);
    REL_TARGET.captures_iter(text).filter_map(|c| {
        let p = format!("{here}/{}", &c[1]);
        (is_exec_file(Path::new(&p)) && p != path).then_some(p)
    }).collect()
}

fn words_of(s: &str) -> std::collections::HashSet<String> {
    NON_WORD.split(&s.to_lowercase()).map(String::from).collect()
}

/// Last resort for a launcher whose binary can't be followed (an FHS or
/// bubblewrap script, a shell launcher computing its path): the Nix
/// packages it names, those sharing a word with the program first, searched
/// a few levels deep for Electron's or Chromium's files.
fn toolkit_of_packages(path: &str, text: &str, name: &str) -> Option<&'static str> {
    let mut found: Vec<String> = Vec::new();
    if let Some(m) = STORE_ROOT.find(path).filter(|m| m.start() == 0) { found.push(m.as_str().into()); }
    found.extend(STORE_ROOT.find_iter(text).map(|m| m.as_str().to_string()));
    // And one level on: scripts it names (an FHS env's init script names the
    // app's package).
    for m in STORE_PATH.find_iter(text).take(200) {
        let p = Path::new(m.as_str());
        let small = std::fs::metadata(p).map(|md| md.is_file() && md.len() < 512 * 1024).unwrap_or(false);
        if !small { continue; }
        if let Ok(b) = std::fs::read(p) {
            if b.starts_with(b"#!") {
                let rest = String::from_utf8_lossy(&b[2..]);
                found.extend(STORE_ROOT.find_iter(&rest).map(|m| m.as_str().to_string()));
            }
        }
    }
    let mut roots: Vec<String> = Vec::new();
    for r in found {
        if !roots.contains(&r) && Path::new(&r).is_dir() { roots.push(r); }
    }
    let words: std::collections::HashSet<String> = words_of(name).into_iter().filter(|w| w.chars().count() > 2).collect();
    let shares = |s: &str| !words.is_disjoint(&words_of(s));
    roots.sort_by_key(|r| !shares(r.get(44..).unwrap_or("")));
    for r in roots.iter().take(40) {
        let rlen = r.len();
        let hit = walk(Path::new(r), &mut |dir, dirs, files| {
            let ds = dir.to_string_lossy();
            let sub = ds.get(rlen..).unwrap_or("");
            if sub.matches('/').count() >= 5 { dirs.clear(); return None; }
            let has = |n: &str| files.iter().any(|f| f == n);
            if has("chrome_100_percent.pak") || has("resources.pak") || dirs.iter().any(|d| d == "resources") {
                let tk = toolkit_of_dir(dir)?;
                // Only the program's own: an Electron app's files in a folder
                // named like it (Heroic's opt/heroic, run by a shared
                // Electron), Chromium's beside an executable named like it
                // (VS Code's lib/vscode/code), never a Chromium a Qt app
                // embeds in a subfolder (Zoom's cef/).
                if tk == "electron" && shares(sub) { return Some(tk); }
                if files.iter().any(|f| shares(f) && is_exec_file(&dir.join(f))) { return Some(tk); }
            }
            None
        });
        if hit.is_some() { return hit; }
    }
    None
}

/// Follow a program through wrapper scripts to its binary.
fn toolkit_of_program(path: &str, depth: u32, name: Option<&str>) -> Option<&'static str> {
    if path.is_empty() || depth > 6 { return None; }
    let real = realpath(Path::new(path));
    let path = real.to_string_lossy().into_owned();
    let name = name.map(String::from).unwrap_or_else(|| basename(&path).to_string());
    let head = read_head(Path::new(&path), 4)?;
    if head == b"\x7fELF" {
        if path.to_lowercase().ends_with(".appimage") { return toolkit_of_appimage(&path); }
        if matches!(basename(&path), "electron" | ".electron-wrapped") { return Some("electron"); }
        if let Some(tk) = toolkit_of_dir(Path::new(dirname(&path))) { return Some(tk); }
        // nixpkgs' makeBinaryWrapper: a small compiled wrapper with its
        // program's store path inside (Mailspring's bin/mailspring).
        static BIN: LazyLock<regex::bytes::Regex> =
            LazyLock::new(|| regex::bytes::Regex::new(r"/nix/store/[a-z0-9]{32}-[\x21-\x7e]+").unwrap());
        if std::fs::metadata(&path).map(|m| m.len() < 2 * 1024 * 1024).unwrap_or(false) {
            if let Ok(blob) = std::fs::read(&path) {
                for m in BIN.find_iter(&blob) {
                    let t = String::from_utf8_lossy(m.as_bytes()).into_owned();
                    if t != path && is_exec_file(Path::new(&t)) {
                        if let Some(tk) = toolkit_of_program(&t, depth + 1, Some(&name)) { return Some(tk); }
                    }
                }
            }
        }
        return None;
    }
    if head.starts_with(b"#!") {
        let text = read_head(Path::new(&path), 256 * 1024).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
        let mut targets = script_targets(&text);
        targets.extend(relative_targets(&path, &text));
        for t in &targets {
            // nixpkgs' Electron apps: exec /nix/store/...-electron-35.2.0/bin/electron
            // (or -electron-unwrapped-...) with the app's asar.
            let pkg = basename(dirname(dirname(t)));
            if matches!(basename(t), "electron" | ".electron-wrapped") || ELECTRON_PKG.is_match(pkg) {
                return Some("electron");
            }
        }
        for t in &targets {
            if let Some(tk) = toolkit_of_program(t, depth + 1, Some(&name)) { return Some(tk); }
        }
        if depth == 0 { return toolkit_of_packages(&path, &text, &name); }
    }
    None
}

/// Where an AppImage's squashfs starts: the end of its ELF part.
fn elf_end(path: &str) -> Option<u64> {
    let h = read_head(Path::new(path), 64)?;
    if h.len() < 64 || &h[..4] != b"\x7fELF" || h[4] != 2 { return None; }
    let le = h[5] == 1;
    let u64_at = |o: usize| { let b: [u8; 8] = h[o..o + 8].try_into().unwrap(); if le { u64::from_le_bytes(b) } else { u64::from_be_bytes(b) } };
    let u16_at = |o: usize| { let b: [u8; 2] = h[o..o + 2].try_into().unwrap(); if le { u16::from_le_bytes(b) } else { u16::from_be_bytes(b) } };
    Some(u64_at(0x28) + u16_at(0x3A) as u64 * u16_at(0x3C) as u64)
}

/// An AppImage's toolkit from its squashfs listing (never by running it:
/// binfmt would launch it).
fn toolkit_of_appimage(path: &str) -> Option<&'static str> {
    // The squashfs after the ELF runtime, listed in process (backhand).
    let off = elf_end(path)?;
    let f = std::io::BufReader::new(std::fs::File::open(path).ok()?);
    let fs = backhand::FilesystemReader::from_reader_with_offset(f, off).ok()?;
    let names: String = fs.files().map(|n| format!("{}\n", n.fullpath.display())).collect();
    re!(ASAR, r"(?m)/resources/(app|default_app)\.asar$");
    re!(PAK, r"(?m)/chrome_100_percent\.pak$");
    if ASAR.is_match(&names) { return Some("electron"); }
    if PAK.is_match(&names) { return Some("chromium"); }
    None
}

fn flatpak_files(paths: &Paths, app_id: &str) -> Option<PathBuf> {
    [paths.data_home.join("flatpak/app"), PathBuf::from("/var/lib/flatpak/app")].into_iter()
        .map(|root| root.join(app_id).join("current/active/files"))
        .find(|d| d.is_dir())
}

/// A Flatpak allowed only X11 (sockets=x11, neither wayland nor
/// fallback-x11): told Wayland (our rules, or Electron's ozone "auto"
/// reading XDG_SESSION_TYPE) it finds no socket in its sandbox and quits
/// (Inky, GitFiend, Apifox in the menu survey, 2026-12-01).
fn flatpak_x11_only(paths: &Paths, app_id: &str) -> bool {
    let Some(d) = flatpak_files(paths, app_id) else { return false };
    let Ok(meta) = std::fs::read_to_string(d.parent().map(|p| p.join("metadata")).unwrap_or_default()) else { return false };
    re!(SOCK, r"(?m)^sockets=(.*)$");
    let Some(c) = SOCK.captures(&meta) else { return false };
    let s: Vec<&str> = c[1].split(';').map(str::trim).collect();
    s.contains(&"x11") && !s.contains(&"wayland") && !s.contains(&"fallback-x11")
}

fn toolkit_of_flatpak(paths: &Paths, app_id: &str) -> Option<&'static str> {
    let d = flatpak_files(paths, app_id)?;
    // Its metadata names a base app first (org.electronjs.Electron2.BaseApp,
    // org.chromium.Chromium.BaseApp).
    if let Ok(meta) = std::fs::read_to_string(d.parent()?.join("metadata")) {
        re!(EL, r"(?m)^base=org\.electronjs\.Electron2\.BaseApp");
        re!(CR, r"(?m)^base=org\.chromium\.Chromium\.BaseApp");
        if EL.is_match(&meta) { return Some("electron"); }
        if CR.is_match(&meta) { return Some("chromium"); }
    }
    // Else what it ships: an Electron app bundling its own copy.
    let dlen = d.to_string_lossy().len();
    walk(&d, &mut |dir, dirs, files| {
        if dir.to_string_lossy().get(dlen..).unwrap_or("").matches('/').count() > 4 { dirs.clear(); return None; }
        let has = |n: &str| files.iter().any(|f| f == n);
        if has("resources.pak") || has("chrome_100_percent.pak") || dirs.iter().any(|x| x == "resources") {
            return toolkit_of_dir(dir);
        }
        None
    })
}

/// (kind, app id or program path, index where the app's own arguments
/// start). kind: flatpak | appimage | native.
fn parse_command(paths: &Paths, argv: &[String]) -> (&'static str, Option<String>, usize) {
    if argv.is_empty() { return ("native", None, 1); }
    let prog = basename(&argv[0]);
    if prog == "flatpak" {
        if let Some(r) = argv.iter().position(|a| a == "run") {
            let mut i = r + 1;
            while i < argv.len() && argv[i].starts_with('-') {
                if matches!(argv[i].as_str(), "--branch" | "--arch" | "--command" | "--runtime" | "--runtime-version" | "--cwd") {
                    i += 1; // its value as the next word
                }
                i += 1;
            }
            return ("flatpak", argv.get(i).cloned(), i + 1);
        }
    }
    if prog == "appimage-run" && argv.len() > 1 { return ("appimage", Some(argv[1].clone()), 2); }
    let path = if argv[0].contains('/') { Some(argv[0].clone()) } else { which(paths, &argv[0]) };
    if let Some(p) = &path {
        if p.to_lowercase().ends_with(".appimage") { return ("appimage", path, 1); }
    }
    ("native", path, 1)
}

type Detected = (&'static str, Option<String>, Option<&'static str>);

fn tk_name(v: &Value) -> Option<&'static str> {
    match v.as_str() { Some("electron") => Some("electron"), Some("chromium") => Some("chromium"), _ => None }
}

/// (kind, target, toolkit) for a command, cached by target and its mtime.
fn detect(paths: &Paths, argv: &[String], cache: &mut Map<String, Value>) -> Detected {
    let (kind, target, _) = parse_command(paths, argv);
    let Some(t) = target.clone() else { return (kind, target, None) };
    let (key, st) = if kind == "flatpak" {
        let d = flatpak_files(paths, &t);
        (format!("flatpak:{t}"), d.and_then(|d| d.parent().map(stamp)).unwrap_or_default())
    } else {
        (format!("{kind}:{t}"), stamp(Path::new(&t)))
    };
    if let Some(hit) = cache.get(&key).filter(|h| py::truthy(h)) {
        if hit.get("stamp").and_then(Value::as_str) == Some(st.as_str()) {
            return (kind, target, hit.get("toolkit").and_then(tk_name));
        }
    }
    let tk = match kind {
        "flatpak" => toolkit_of_flatpak(paths, &t),
        "appimage" => toolkit_of_appimage(&t),
        _ => toolkit_of_program(&t, 0, None),
    };
    let mut e = Map::new();
    e.insert("stamp".into(), st.into());
    e.insert("toolkit".into(), tk.map(Value::from).unwrap_or(Value::Null));
    cache.insert(key, Value::Object(e));
    (kind, target, tk)
}

// -------------------------------------------------------------------- run

/// The environment, in its order, as Python's dict(os.environ) keeps it.
#[derive(Clone)]
struct Env(Vec<(OsString, OsString)>);

impl Env {
    fn current() -> Env { Env(std::env::vars_os().collect()) }
    fn get(&self, k: &str) -> Option<&OsString> { self.0.iter().find(|(x, _)| x == k).map(|(_, v)| v) }
    fn set(&mut self, k: &str, v: OsString) {
        match self.0.iter_mut().find(|(x, _)| x == k) { Some(e) => e.1 = v, None => self.0.push((k.into(), v)) }
    }
    fn remove(&mut self, k: &str) { self.0.retain(|(x, _)| x != k); }
}

struct Plan { cmd: Vec<String>, env: Env, hit: Vec<Value>, detected: Detected }

/// The command and environment the rules make of `argv`.
fn plan(paths: &Paths, argv: &[String], app: Option<&str>, rules: &[Value], cache: &mut Map<String, Value>) -> Plan {
    let detected = detect(paths, argv, cache);
    let (kind, target, toolkit) = detected.clone();
    let exe = target.as_deref().filter(|_| kind != "flatpak").map(basename);
    let ids = [app.map(String::from), if kind == "flatpak" { target.clone() } else { None }];
    let hit = matching(rules, &ids, exe, toolkit);
    let mut env = Env::current();
    let mut cmd = argv.to_vec();
    if hit.is_empty() { return Plan { cmd, env, hit, detected }; }
    let args = merge_args(&hit);
    let (_, _, start) = parse_command(paths, argv);
    let start = start.min(cmd.len());
    if kind == "flatpak" {
        // flatpak run [--env=...] ID [flags] [args]: the environment as
        // flatpak's own options (the sandbox gets them), flags after the id.
        let mut opts = Vec::new();
        for r in &hit {
            for (k, v) in pairs(r, "env") { opts.push(format!("--env={k}={v}")); }
            for (k, v) in pairs(r, "force") { opts.push(format!("--env={k}={v}")); }
            for k in items(r.get("unset")) { opts.push(format!("--unset-env={k}")); }
        }
        let mut args = args;
        if target.as_deref().is_some_and(|t| flatpak_x11_only(paths, t)) {
            // X11 it is, whatever the rules say about Wayland (the last
            // --env of a name wins).
            for a in args.iter_mut() {
                if a.starts_with("--ozone-platform=") { *a = "--ozone-platform=x11".into(); }
            }
            opts.push("--env=ELECTRON_OZONE_PLATFORM_HINT=x11".into());
            opts.push("--env=XDG_SESSION_TYPE=x11".into());
        }
        let run_at = cmd.iter().position(|a| a == "run").map(|i| i + 1).unwrap_or(0);
        let mut out = cmd[..run_at].to_vec();
        out.extend(opts);
        out.extend_from_slice(&cmd[run_at..start.max(run_at)]);
        out.extend(args);
        out.extend_from_slice(&cmd[start.max(run_at)..]);
        return Plan { cmd: out, env, hit, detected };
    }
    for r in &hit {
        for (k, v) in pairs(r, "env") { if env.get(&k).is_none() { env.set(&k, v.into()); } }
        for (k, v) in pairs(r, "force") { env.set(&k, v.into()); }
        for k in items(r.get("unset")) { env.remove(&k); }
        for (k, v) in pairs(r, "prefix") {
            if v.is_empty() { continue; }
            let mut nv = OsString::from(v);
            if let Some(old) = env.get(&k).filter(|o| !o.is_empty()) { nv.push(":"); nv.push(old); }
            env.set(&k, nv);
        }
    }
    let mut out = cmd[..start].to_vec();
    out.extend(args);
    out.extend_from_slice(&cmd[start..]);
    cmd = out;
    Plan { cmd, env, hit, detected }
}

fn cmd_run(paths: &Paths, mut argv: Vec<String>) -> i32 {
    let mut app = None;
    if argv.first().map(String::as_str) == Some("--app") && argv.len() > 1 {
        app = Some(argv[1].clone());
        argv.drain(..2);
    }
    if argv.first().map(String::as_str) == Some("--") { argv.remove(0); }
    if argv.is_empty() { log("run: no command"); return 2; }
    // The real program, never our own command for it (SHIM_DIR is first on
    // PATH): the rules would apply twice.
    if !argv[0].contains('/') {
        if let Some(real) = which(paths, &argv[0]) { argv[0] = real; }
    }
    let planned = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let rules = load_rules(paths);
        let mut cache = cache_load(paths);
        let p = plan(paths, &argv, app.as_deref(), &rules, &mut cache);
        cache_save(paths, &cache);
        (p.cmd, p.env)
    }));
    let (cmd, mut env) = match planned {
        Ok(x) => x,
        Err(_) => {
            // never keep an app from starting
            log(format!("run {}: planning failed; starting it unchanged", app.as_deref().unwrap_or("None")));
            (argv.clone(), Env::current())
        }
    };
    env.remove("HEARTH_LAUNCH_HANDED_OVER"); // (not for the app's own launches)
    let e = Command::new(&cmd[0]).args(&cmd[1..]).env_clear().envs(env.0.iter().map(|(k, v)| (k, v))).exec();
    if cmd != argv {
        let _ = Command::new(&argv[0]).args(&argv[1..]).exec();
    }
    log(format!("{}: {e}", argv[0]));
    127
}

// ------------------------------------------------------------------- sync

/// The application folders after the user's, in precedence order: the
/// session's XDG_DATA_DIRS, then NixOS's and Flatpak's standard ones (a
/// user service may not have the session's whole list).
fn app_dirs(paths: &Paths) -> Vec<PathBuf> {
    let home = hearth_common::home();
    let mut list: Vec<String> = std::env::var("XDG_DATA_DIRS").unwrap_or_default().split(':').map(String::from).collect();
    list.extend([paths.data_home.join("flatpak/exports/share").to_string_lossy().into_owned(),
        "/var/lib/flatpak/exports/share".into(), home.join(".nix-profile/share").to_string_lossy().into_owned(),
        format!("/etc/profiles/per-user/{}/share", user()), "/run/current-system/sw/share".into(),
        "/usr/local/share".into(), "/usr/share".into()]);
    let ours = realpath(&paths.out_dir);
    let mut out: Vec<PathBuf> = Vec::new();
    for d in list {
        if d.is_empty() { continue; }
        let p = Path::new(&d).join("applications");
        if p.is_dir() && realpath(&p) != ours && !out.contains(&p) { out.push(p); }
    }
    out
}

/// glob(DIR/**/*.desktop, recursive=True): relative paths, folders before
/// their subfolders, each in directory order; hidden names skipped.
fn glob_desktop(dir: &Path) -> Vec<String> {
    fn go(dir: &Path, rel: &str, depth: u32, out: &mut Vec<String>) {
        if depth > 40 { return; }
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        let mut subs = Vec::new();
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            if n.starts_with('.') { continue; }
            let r = if rel.is_empty() { n.clone() } else { format!("{rel}/{n}") };
            if e.path().is_dir() { subs.push((e.path(), r.clone())); }
            if n.ends_with(".desktop") && e.path().exists() { out.push(r); }
        }
        for (p, r) in subs { go(&p, &r, depth + 1, out); }
    }
    let mut out = Vec::new();
    go(dir, "", 0, &mut out);
    out
}

/// desktop id -> file, the first folder's winning (the spec's order).
fn desktop_files(paths: &Paths) -> Vec<(String, PathBuf)> {
    let mut found: Vec<(String, PathBuf)> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for d in app_dirs(paths) {
        for rel in glob_desktop(&d) {
            if seen.insert(rel.clone()) { let f = d.join(&rel); found.push((rel, f)); }
        }
    }
    found
}

fn exec_lines(text: &str) -> Vec<String> {
    re!(EXEC, r"(?m)^Exec=(.*)$");
    EXEC.captures_iter(text).map(|c| c[1].to_string()).collect()
}

/// Python's shlex.split (POSIX mode, no comments).
fn shlex_split(s: &str) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    let mut tok = String::new();
    let mut in_tok = false; // a word (maybe empty, quoted) is open
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            ' ' | '\t' | '\r' | '\n' => {
                if in_tok { out.push(std::mem::take(&mut tok)); in_tok = false; }
            }
            '\\' => {
                let n = chars.next().ok_or("No escaped character")?;
                tok.push(n);
                in_tok = true;
            }
            '\'' => {
                in_tok = true;
                loop {
                    match chars.next() { Some('\'') => break, Some(x) => tok.push(x), None => return Err("No closing quotation".into()) }
                }
            }
            '"' => {
                in_tok = true;
                loop {
                    match chars.next() {
                        Some('"') => break,
                        Some('\\') => {
                            let n = chars.next().ok_or("No escaped character")?;
                            if n != '"' && n != '\\' { tok.push('\\'); }
                            tok.push(n);
                        }
                        Some(x) => tok.push(x),
                        None => return Err("No closing quotation".into()),
                    }
                }
            }
            c => { tok.push(c); in_tok = true; }
        }
    }
    if in_tok { out.push(tok); }
    Ok(out)
}

/// Python's shlex.quote.
fn shlex_quote(s: &str) -> String {
    if s.is_empty() { return "''".into(); }
    if s.chars().all(|c| c.is_ascii_alphanumeric() || "_@%+=:,./-".contains(c)) { return s.into(); }
    format!("'{}'", s.replace('\'', "'\"'\"'"))
}

/// An Exec value as words (the spec's quoting is shell-like; field codes
/// like %U are left as they are).
fn unescape_exec(value: &str) -> Vec<String> {
    shlex_split(&value.replace("\\\\", "\\")).unwrap_or_else(|_| value.split_whitespace().map(String::from).collect())
}

/// A word for an Exec= value: as is, or in double quotes with the
/// spec's escapes (it allows no single quotes).
fn exec_quote(word: &str) -> String {
    re!(PLAIN, r"^[A-Za-z0-9_./:@+=,-]+$");
    re!(SPECIAL, r#"(["`$\\])"#);
    if PLAIN.is_match(word) { return word.into(); }
    let quoted = format!("\"{}\"", SPECIAL.replace_all(word, "\\$1"));
    // (The string escapes come first: each backslash written twice.)
    quoted.replace('\\', "\\\\")
}

/// The entry with each Exec= started through hearth-launch.
fn rewrite(text: &str, app: &str, source: &str, launcher: &str) -> String {
    re!(EXEC_LINE, r"(?m)^Exec=(.*)$");
    re!(HEADER, r"(?m)^\[Desktop Entry\]\s*$");
    let out = EXEC_LINE.replace_all(text, |c: &regex::Captures| {
        format!("Exec={} run --app {} -- {}", exec_quote(launcher), exec_quote(app), &c[1])
    });
    let digest = hex(&sha2::Sha256::digest(text.as_bytes()))[..16].to_string();
    let marks = format!("{MARK}={source}\n{HASH}={digest}");
    // In the [Desktop Entry] group, right after its header.
    HEADER.replacen(&out, 1, |c: &regex::Captures| format!("{}\n{marks}", &c[0])).into_owned()
}

fn hex(b: &[u8]) -> String { b.iter().map(|x| format!("{x:02x}")).collect() }

/// X-Hearth-Launch-Source of an entry in our folder, or None.
fn entry_mark(path: &Path) -> Option<String> {
    let text = py::read_text(path).ok()?;
    re!(MARK_LINE, r"(?m)^X-Hearth-Launch-Source=(.*)$");
    MARK_LINE.captures(&text).map(|c| c[1].to_string())
}

/// shutil.copy2: the content, mode and times.
fn copy2(src: &Path, dst: &Path) -> std::io::Result<()> {
    std::fs::copy(src, dst)?;
    let m = std::fs::metadata(src)?;
    let times = std::fs::FileTimes::new().set_accessed(m.accessed()?).set_modified(m.modified()?);
    std::fs::File::options().write(true).open(dst)?.set_times(times)
}

/// The path that starts hearth-launch, for entries and commands.
fn launcher() -> String {
    if Path::new(STABLE_BIN).exists() { return STABLE_BIN.into(); }
    hearth_common::helpers_dir().map(|d| d.join("hearth-launch"))
        .or_else(|| std::env::current_exe().ok())
        .map(|p| p.to_string_lossy().into_owned()).unwrap_or_else(|| "hearth-launch".into())
}

struct Wanted { src: PathBuf, text: String, app: String, ids: Vec<String>, in_place: bool }

fn cmd_sync(paths: &Paths, argv: &[String]) -> i32 {
    let dry = argv.iter().any(|a| a == "--dry-run");
    let rules = load_rules(paths);
    let mut cache = cache_load(paths);
    let launcher = launcher();
    let mut wanted: Vec<(String, Wanted)> = Vec::new();
    // Candidates: the user's own entries (their text, or for one already
    // rewritten in place its kept original), then the application folders'
    // entries no user entry hides.
    let mut candidates: std::collections::BTreeMap<String, (PathBuf, bool)> = Default::default();
    for rel in glob_desktop(&paths.out_dir) {
        let f = paths.out_dir.join(&rel);
        match entry_mark(&f) {
            None => { candidates.insert(rel, (f, true)); }
            Some(m) if m == IN_PLACE && paths.originals.join(&rel).exists() => {
                candidates.insert(rel.clone(), (paths.originals.join(&rel), true));
            }
            _ => {}
        }
    }
    for (rel, f) in desktop_files(paths) {
        candidates.entry(rel).or_insert((f, false));
    }
    for (rel, (f, in_place)) in candidates {
        let Ok(text) = py::read_text(&f) else { continue };
        if text.contains(MARK) || !text.contains("[Desktop Entry]") { continue; }
        let execs = exec_lines(&text);
        if execs.is_empty() { continue; }
        let app = rel[..rel.len() - ".desktop".len()].replace('/', "-");
        let words: Vec<String> = unescape_exec(&execs[0]).into_iter().filter(|a| !FIELD_CODE.is_match(a)).collect();
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| plan(paths, &words, Some(&app), &rules, &mut cache).hit));
        let hit = match r { Ok(h) => h, Err(_) => { log(format!("{rel}: planning failed")); continue; } };
        if !hit.is_empty() {
            let ids = hit.iter().map(|r| r.get("id").map(py::str).unwrap_or_default()).collect();
            wanted.push((rel, Wanted { src: f, text, app, ids, in_place }));
        }
    }
    cache_save(paths, &cache);

    let (mut changed, mut removed) = (0, 0);
    for (rel, w) in &wanted {
        let dst = paths.out_dir.join(rel);
        let source = if w.in_place { IN_PLACE.to_string() } else { w.src.to_string_lossy().into_owned() };
        let new = rewrite(&w.text, &w.app, &source, &launcher);
        if py::read_text(&dst).map(|t| t == new).unwrap_or(false) { continue; }
        changed += 1;
        println!("{} {rel} ({}{})", if dry { "would write" } else { "write" }, w.ids.join(", "),
            if w.in_place { ", in place" } else { "" });
        if dry { continue; }
        if let Some(d) = dst.parent() { let _ = std::fs::create_dir_all(d); }
        if w.in_place && entry_mark(&dst).is_none() {
            // Keep the original (the user's file, or the app's new version
            // of it) before rewriting it.
            let keep = paths.originals.join(rel);
            if let Some(d) = keep.parent() { let _ = std::fs::create_dir_all(d); }
            let _ = copy2(&dst, &keep);
        }
        let tmp = PathBuf::from(format!("{}.hearth-tmp", dst.display()));
        if std::fs::write(&tmp, &new).is_err() { continue; }
        if let Ok(m) = std::fs::metadata(&dst) { let _ = std::fs::set_permissions(&tmp, m.permissions()); }
        let _ = std::fs::rename(&tmp, &dst);
    }
    // Terminal commands: one per program a covered entry starts by name or
    // path (not Flatpaks: their commands are flatpak's).
    let mut shims: Vec<(String, (String, String))> = Vec::new();
    // (The app's main entry first: code before code-url-handler.)
    let mut order: Vec<&(String, Wanted)> = wanted.iter().collect();
    order.sort_by(|a, b| (a.1.app.chars().count(), &a.0).cmp(&(b.1.app.chars().count(), &b.0)));
    for (_, w) in order {
        let words = unescape_exec(&exec_lines(&w.text)[0]);
        let Some(first) = words.first() else { continue };
        if matches!(basename(first), "flatpak" | "appimage-run" | "env") { continue; }
        let name = basename(first).to_string();
        let real = if first.contains('/') { Some(first.clone()) } else { which(paths, first) };
        if let Some(real) = real {
            if !shims.iter().any(|(n, _)| *n == name) { shims.push((name, (real, w.app.clone()))); }
        }
    }
    if !dry { let _ = std::fs::create_dir_all(&paths.shim_dir); }
    for (name, (real, app)) in &shims {
        let body = format!("#!/bin/sh\n# hearth-launch sync: {name} with its launch rules (desktop entry {app}).\n\
            exec {} run --app {} -- {} \"$@\"\n", shlex_quote(&launcher), shlex_quote(app), shlex_quote(real));
        let path = paths.shim_dir.join(name);
        if std::fs::read_to_string(&path).map(|t| t == body).unwrap_or(false) { continue; }
        if !dry {
            use std::os::unix::fs::PermissionsExt;
            let tmp = PathBuf::from(format!("{}.tmp", path.display()));
            if std::fs::write(&tmp, &body).is_ok() {
                let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755));
                let _ = std::fs::rename(&tmp, &path);
            }
        }
    }
    if let Ok(rd) = std::fs::read_dir(&paths.shim_dir) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            if n.starts_with('.') || shims.iter().any(|(s, _)| *s == n) || dry { continue; }
            let _ = std::fs::remove_file(e.path());
        }
    }
    println!("{} commands in {}", shims.len(), paths.shim_dir.display());

    // Ours no longer wanted (the app went away, no rule applies any more):
    // removed, or for one rewritten in place, its original put back.
    for rel in glob_desktop(&paths.out_dir) {
        let f = paths.out_dir.join(&rel);
        let Some(mark) = entry_mark(&f) else { continue };
        if wanted.iter().any(|(r, _)| *r == rel) { continue; }
        removed += 1;
        let keep = paths.originals.join(&rel);
        if mark == IN_PLACE && keep.exists() {
            println!("{} {rel}", if dry { "would restore" } else { "restore" });
            if !dry { let _ = copy2(&keep, &f); let _ = std::fs::remove_file(&keep); }
        } else {
            println!("{} {rel}", if dry { "would remove" } else { "remove" });
            if !dry { let _ = std::fs::remove_file(&f); }
        }
    }
    println!("{} apps through hearth-launch; {changed} written, {removed} removed", wanted.len());
    0
}

fn cmd_detect(paths: &Paths, argv: &[String]) -> anyhow::Result<i32> {
    let rules = load_rules(paths);
    let before = Env::current();
    for a in argv {
        let files = desktop_files(paths);
        let rel = if a.ends_with(".desktop") { a.clone() } else { format!("{a}.desktop") };
        let (words, app) = match files.iter().find(|(r, _)| *r == rel) {
            Some((_, f)) => {
                let ex = exec_lines(&py::read_text(f).unwrap_or_default());
                let words = ex.first().map(|e| unescape_exec(e).into_iter().filter(|w| !FIELD_CODE.is_match(w)).collect())
                    .unwrap_or_default();
                (words, Some(rel[..rel.len() - 8].to_string()))
            }
            None => (shlex_split(a).map_err(|e| anyhow::anyhow!(e))?, None),
        };
        let mut cache = cache_load(paths);
        let p = plan(paths, &words, app.as_deref(), &rules, &mut cache);
        cache_save(paths, &cache);
        let s = |o: &OsStr| o.to_string_lossy().into_owned();
        let mut changed = Map::new();
        for (k, v) in &p.env.0 {
            if before.get(&s(k)) != Some(v) { changed.insert(s(k), s(v).into()); }
        }
        let gone: Vec<Value> = before.0.iter().filter(|(k, _)| p.env.get(&s(k)).is_none()).map(|(k, _)| s(k).into()).collect();
        let (kind, target, tk) = p.detected;
        let mut o = Map::new();
        o.insert("app".into(), app.map(Value::from).unwrap_or(Value::Null));
        o.insert("kind".into(), kind.into());
        o.insert("target".into(), target.map(Value::from).unwrap_or(Value::Null));
        o.insert("toolkit".into(), tk.map(Value::from).unwrap_or(Value::Null));
        o.insert("rules".into(), p.hit.iter().map(|r| r.get("id").cloned().unwrap_or(Value::Null)).collect());
        o.insert("command".into(), p.cmd.iter().map(|c| Value::from(c.as_str())).collect());
        o.insert("env".into(), Value::Object(changed));
        o.insert("unset".into(), Value::Array(gone));
        println!("{}", py::dumps_indent(&Value::Object(o), 1));
    }
    Ok(0)
}

pub fn main(args: Vec<String>) -> anyhow::Result<i32> {
    // A newer hearth than the system's: the one hearth's dev loop builds from
    // the checkout (devloop's result link), which runs the shell too. The
    // system's copy, which desktop entries and terminal commands call by a
    // stable path, hands over to it, so script and rule changes apply without
    // a rebuild.
    crate::open::hand_over("hearth-launch", "HEARTH_LAUNCH_HANDED_OVER", &args);
    let paths = Paths::new();
    let rest = args.get(2..).map(|r| r.to_vec()).unwrap_or_default();
    match args.get(1).map(String::as_str) {
        Some("run") => Ok(cmd_run(&paths, rest)),
        Some("sync") => Ok(cmd_sync(&paths, &rest)),
        Some("detect") => cmd_detect(&paths, &rest),
        _ => { println!("{DOC}"); Ok(2) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn x11_only_flatpak_runs_as_x11() {
        let tmp = std::env::temp_dir().join(format!("hl-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let mk = |id: &str, sockets: &str| {
            let app = tmp.join("data/flatpak/app").join(id).join("current/active");
            std::fs::create_dir_all(app.join("files")).unwrap();
            std::fs::write(app.join("metadata"), format!(
                "[Application]\nname={id}\nbase=org.electronjs.Electron2.BaseApp\n\n[Context]\nsockets={sockets};\n")).unwrap();
        };
        mk("org.x.Only", "x11");
        mk("org.x.Both", "wayland;fallback-x11");
        let rules_dir = tmp.join("rules");
        std::fs::create_dir_all(&rules_dir).unwrap();
        std::fs::copy(concat!(env!("CARGO_MANIFEST_DIR"), "/../../launch/rules.yaml"), rules_dir.join("rules.yaml")).unwrap();
        let paths = Paths { rule_dirs: vec![rules_dir], data_home: tmp.join("data"), out_dir: tmp.join("out"),
            cache: tmp.join("cache.json"), originals: tmp.join("orig"), shim_dir: tmp.join("shim") };
        let rules = load_rules(&paths);
        let run = |id: &str| {
            let argv: Vec<String> = ["flatpak", "run", id].iter().map(|s| s.to_string()).collect();
            plan(&paths, &argv, None, &rules, &mut Map::new()).cmd
        };
        let only = run("org.x.Only");
        assert!(only.contains(&"--ozone-platform=x11".to_string()), "{only:?}");
        assert!(only.contains(&"--env=XDG_SESSION_TYPE=x11".to_string()), "{only:?}");
        assert!(!only.iter().any(|a| a == "--ozone-platform=wayland"), "{only:?}");
        let both = run("org.x.Both");
        assert!(both.contains(&"--ozone-platform=wayland".to_string()), "{both:?}");
        assert!(!both.iter().any(|a| a.contains("XDG_SESSION_TYPE")), "{both:?}");
        // Electron: complete accessibility (an in-page menu bar), once.
        assert_eq!(both.iter().filter(|a| a.starts_with("--force-renderer-accessibility")).collect::<Vec<_>>(),
            vec!["--force-renderer-accessibility=complete"], "{both:?}");
        let _ = std::fs::remove_dir_all(&tmp);
    }
    #[test]
    fn shlex() {
        assert_eq!(shlex_split(r#"a "b c" 'd e' f\ g "x\$y" "q\"r" ''"#).unwrap(),
            vec!["a", "b c", "d e", "f g", "x\\$y", "q\"r", ""]);
        assert!(shlex_split("a 'b").is_err());
        assert_eq!(shlex_quote("abc"), "abc");
        assert_eq!(shlex_quote("a b'c"), "'a b'\"'\"'c'");
        assert_eq!(shlex_quote(""), "''");
    }
    #[test]
    fn quoting() {
        assert_eq!(exec_quote("/run/current-system/sw/bin/hearth-launch"), "/run/current-system/sw/bin/hearth-launch");
        assert_eq!(exec_quote("a b"), "\"a b\"");
        assert_eq!(exec_quote("a$b"), "\"a\\\\$b\"");
        assert_eq!(unescape_exec(r#"code --x "a b" %F"#), vec!["code", "--x", "a b", "%F"]);
    }
    #[test]
    fn rewriting() {
        let t = "[Desktop Entry]\nName=X\nExec=code %F\n[Desktop Action new]\nExec=code -n\n";
        let r = rewrite(t, "code", "/a/code.desktop", "/bin/hl");
        assert!(r.starts_with("[Desktop Entry]\nX-Hearth-Launch-Source=/a/code.desktop\nX-Hearth-Launch-Hash="));
        assert!(r.contains("\nExec=/bin/hl run --app code -- code %F\n"));
        assert!(r.contains("\nExec=/bin/hl run --app code -- code -n\n"));
    }
    #[test]
    fn rules() {
        let doc: serde_yaml::Value = serde_yaml::from_str("rules:\n - id: a\n   match: {toolkit: [electron], exe: [code]}\n   args: [--x=1, --y]\n - id: b\n   match: {app: [Code.desktop]}\n   args: [--x=2]\n").unwrap();
        let rules: Vec<Value> = yaml_to_json(doc)["rules"].as_array().unwrap().clone();
        let hit = matching(&rules, &[Some("code".into())], Some(".code-wrapped"), None);
        assert_eq!(hit.len(), 2);
        assert_eq!(merge_args(&hit), vec!["--x=2", "--y"]);
        let off: serde_yaml::Value = serde_yaml::from_str("id: c\nmatch: {exe: [code]}\noff: true\n").unwrap();
        let mut with_off = rules.clone();
        with_off.push(yaml_to_json(off));
        assert!(matching(&with_off, &[], Some("code"), None).is_empty());
        assert_eq!(norm("/x/.foo-wrapped"), "foo");
    }
    #[test]
    fn elf() {
        // A synthetic 64-bit little-endian ELF header: shoff 0x1000, 3 x 64-byte sections.
        let mut h = vec![0u8; 64];
        h[..4].copy_from_slice(b"\x7fELF");
        h[4] = 2; h[5] = 1;
        h[0x28..0x30].copy_from_slice(&0x1000u64.to_le_bytes());
        h[0x3A..0x3C].copy_from_slice(&64u16.to_le_bytes());
        h[0x3C..0x3E].copy_from_slice(&3u16.to_le_bytes());
        let p = std::env::temp_dir().join(format!("hl-elf-{}", std::process::id()));
        std::fs::write(&p, &h).unwrap();
        assert_eq!(elf_end(&p.to_string_lossy()), Some(0x1000 + 192));
        let _ = std::fs::remove_file(&p);
    }
}

/// os.path.normpath of a path given as text.
pub(crate) fn normpath_str(s: &str) -> String { normpath(Path::new(s)).to_string_lossy().into_owned() }

#[cfg(test)]
mod appimage_tests {
    /// HEARTH_TEST_APPIMAGE=path cargo test -- --ignored appimage_toolkit
    #[test]
    #[ignore]
    fn appimage_toolkit() {
        let p = std::env::var("HEARTH_TEST_APPIMAGE").expect("HEARTH_TEST_APPIMAGE");
        let want = std::env::var("HEARTH_TEST_TOOLKIT").ok();
        assert_eq!(super::toolkit_of_appimage(&p), want.as_deref());
    }
}
