//! hearth-rclone: cloud drives for Settings > Accounts > Cloud Drives.
//!
//! Every kind of drive rclone knows (Google Drive, OneDrive, S3, SFTP... about
//! 70 backends) is set up through rclone's own config, so all apps that use
//! rclone (grove, mounts, backups) see the same drives. Prints one JSON line.
//!
//!   hearth-rclone providers          -> {"ok", "providers": [{name, prefix, title,
//!                                       description, preset, popular, rank}]}
//!                                      (S3's sub-providers are entries of their
//!                                      own with preset {"provider": "..."})
//!   hearth-rclone options TYPE       -> {"ok", "options": [...]} rclone's questions
//!                                      for that backend (secrets never filled in)
//!   hearth-rclone drives             -> {"ok", "drives": [{name, type, summary}]}
//!                                      (no secrets: tokens, keys and passwords
//!                                      are left out)
//!   hearth-rclone get NAME           -> {"ok", "type", "values": {...}, "secrets": [...]}
//!                                      its settings; passwords, keys and tokens
//!                                      are only named in "secrets", never shown
//!   hearth-rclone delete NAME
//!   hearth-rclone rename OLD NEW
//!   hearth-rclone test NAME          -> {"ok", "summary"} (rclone about / lsd, 25 s)
//!   hearth-rclone cancel             stop a step that's waiting (a browser
//!                                    sign-in the user gave up on)
//!   hearth-rclone step               reads one JSON line on stdin:
//!       {name, type, params: {option: value}, passwords: [option...],
//!        state, result, password: bool, started: bool}
//!     With "update": true the first call changes an existing drive's
//!     settings instead (`rclone config update NAME k=v...`).
//!     The first call (no state, started false) creates the drive from the
//!     form's answers (`rclone config create NAME TYPE k=v... --non-interactive`;
//!     password options obscured first); later calls answer the backend's own
//!     questions (`config update NAME --continue --state S --result R`).
//!     -> {"state", "option", "error"} for the next question, {"done": true},
//!        or {"error"} (nothing changed when it fails on the first call).
//!
//! RCLONE_CONFIG picks the config file as for rclone itself (tests point it at
//! a scratch file). On failure {"ok": false, "error": "<plain-language reason>"}.

use hearth_common::proc::{self, Ran};
use hearth_common::py::{str as pystr, truthy};
use hearth_common::{Value, emit, json};
use regex::Regex;
use serde_json::Map;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::LazyLock;
use std::time::Duration;

// Backends people pick most, shown first (rclone names, "s3:<provider>").
const POPULAR: &[&str] = &[
    "drive", "onedrive", "dropbox", "iclouddrive", "protondrive", "box", "pcloud", "mega",
    "s3:AWS", "s3:Cloudflare", "b2", "s3:Wasabi", "sftp", "webdav", "smb", "ftp",
    "google photos", "koofr", "yandex", "seafile", "jottacloud", "s3:DigitalOcean",
    "s3:Minio", "internetarchive", "crypt",
];

// Keys in a drive's config that say what it is without giving anything away.
const SUMMARY_KEYS: &[&str] = &["provider", "host", "user", "username", "url", "endpoint", "region", "remote",
    "upstreams", "account", "vendor", "apple_id", "email", "drive_type", "scope"];

static SECRET: LazyLock<Regex> = LazyLock::new(||
    Regex::new(r"(?i)pass|secret|token|key|cookie|credential|sas_url|connection_string|otp").unwrap());

fn pidfile() -> PathBuf {
    let run = hearth_common::env("XDG_RUNTIME_DIR").unwrap_or_else(|| "/tmp".into());
    PathBuf::from(run).join(format!("hearth-rclone-{}.pid", unsafe { libc::getuid() }))
}

fn out(pairs: Vec<(&str, Value)>) {
    let mut m = Map::new();
    for (k, v) in pairs { m.insert(k.into(), v); }
    emit(&Value::Object(m));
}

fn fail(msg: impl Into<String>) -> ! {
    out(vec![("ok", false.into()), ("error", msg.into().into())]);
    std::process::exit(1)
}

fn have_rclone() {
    if hearth_common::which("rclone").is_none() {
        fail("Cloud drives need rclone, which isn't installed.");
    }
}

/// `rclone ARGS`: (code, stdout, stderr), or None when it took too long.
fn try_run(args: &[&str], timeout: u64, stdin: Option<&str>) -> Option<(i32, String, String)> {
    let mut cmd = vec!["rclone"];
    cmd.extend_from_slice(args);
    match proc::run(&cmd, Duration::from_secs(timeout), stdin.map(str::as_bytes)) {
        Ran::TimedOut => None,
        r => Some(r.triple("rclone")),
    }
}

fn run(args: &[&str], timeout: u64, stdin: Option<&str>) -> (i32, String, String) {
    try_run(args, timeout, stdin).unwrap_or_else(|| fail("rclone didn't answer in time."))
}

fn last_error(stderr: &str, fallback: &str) -> String {
    let lines: Vec<&str> = hearth_common::py::splitlines(stderr).into_iter()
        .filter(|l| !l.trim().is_empty() && !l.contains("NOTICE")).collect();
    let Some(line) = lines.last() else { return fallback.into() };
    static RES: LazyLock<[Regex; 4]> = LazyLock::new(|| [
        // "2026/01/01 12:00:00 ERROR : x: message" / "Error: message"
        Regex::new(r"^\d{4}/\d\d/\d\d \d\d:\d\d:\d\d (ERROR|CRITICAL|Failed to \w+)\s*:?\s*").unwrap(),
        Regex::new(r"^(Error|Failed to \w+):\s*").unwrap(),
        Regex::new(r#"^Failed to create file system for "[^"]*":\s*"#).unwrap(),
        Regex::new(r"^NewFs:\s*").unwrap(),
    ]);
    let mut line = line.trim().to_string();
    for r in RES.iter() { line = r.replace(&line, "").into_owned(); }
    line.chars().take(400).collect()
}

fn all_providers() -> Vec<Value> {
    let (code, so, _) = run(&["config", "providers"], 60, None);
    if code != 0 { fail("rclone couldn't list the kinds of drives.") }
    match serde_json::from_str(&so) {
        Ok(Value::Array(a)) => a,
        _ => fail("rclone couldn't list the kinds of drives."),
    }
}

fn short_desc(d: &str) -> String {
    static RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(.*?)(\s+including\b|\s*\(|,)").unwrap());
    match RE.captures(d) {
        Some(c) if c[1].chars().count() > 2 => c[1].to_string(),
        _ => d.to_string(),
    }
}

fn s(v: Option<&Value>) -> String {
    v.and_then(Value::as_str).unwrap_or("").to_string()
}

/// The list the wizard picks from: every backend, S3's providers as their
/// own entries, popular ones first.
fn providers_json(all: &[Value]) -> Vec<Value> {
    let mut res: Vec<Map<String, Value>> = Vec::new();
    for p in all {
        if p.get("Hide").map(truthy).unwrap_or(false) { continue }
        let name = p["Name"].clone();
        let desc = s(p.get("Description"));
        let mut m = Map::new();
        m.insert("name".into(), name.clone());
        m.insert("prefix".into(), p.get("Prefix").cloned().unwrap_or(name.clone()));
        m.insert("title".into(), short_desc(&desc).into());
        m.insert("description".into(), p["Description"].clone());
        m.insert("preset".into(), json!({}));
        res.push(m);
        if name == "s3" {
            let opts = p.get("Options").and_then(Value::as_array).cloned().unwrap_or_default();
            if let Some(o) = opts.iter().find(|o| o["Name"] == "provider") {
                let examples = o.get("Examples").and_then(Value::as_array).cloned().unwrap_or_default();
                for e in examples {
                    let v = s(e.get("Value"));
                    let title = if v == "Other" { "Other S3-compatible storage".to_string() } else {
                        let help = e.get("Help").filter(|h| truthy(h)).and_then(Value::as_str).unwrap_or(&v);
                        help.split('\n').next().unwrap_or("").to_string()
                    };
                    let mut m = Map::new();
                    m.insert("name".into(), "s3".into());
                    m.insert("prefix".into(), "s3".into());
                    m.insert("title".into(), title.clone().into());
                    m.insert("description".into(), format!("S3 storage: {title}").into());
                    m.insert("preset".into(), json!({"provider": e["Value"].clone()}));
                    m.insert("key".into(), format!("s3:{v}").into());
                    res.push(m);
                }
            }
        }
    }
    for r in res.iter_mut() {
        let key = match r.get("key") { Some(k) if truthy(k) => k.clone(), _ => r["name"].clone() };
        let rank = key.as_str().and_then(|k| POPULAR.iter().position(|p| *p == k)).unwrap_or(999);
        r.insert("key".into(), key);
        r.insert("rank".into(), rank.into());
        r.insert("popular".into(), (rank < 999).into());
    }
    res.sort_by_key(|r| (r["rank"].as_u64().unwrap_or(999), s(r.get("title")).to_lowercase()));
    res.into_iter().map(Value::Object).collect()
}

fn cmd_providers() {
    have_rclone();
    out(vec![("ok", true.into()), ("providers", Value::Array(providers_json(&all_providers())))]);
}

/// rclone's questions for one backend (the ones its configurator shows).
fn options_json(p: &Value) -> Vec<Value> {
    const KEYS: &[&str] = &["Name", "Help", "Provider", "DefaultStr", "Examples", "Required",
        "IsPassword", "Advanced", "Exclusive", "Type", "Sensitive"];
    let opts = p.get("Options").and_then(Value::as_array).cloned().unwrap_or_default();
    opts.iter()
        // Hide & 2: hidden from the configurator.
        .filter(|o| o.get("Hide").and_then(Value::as_i64).unwrap_or(0) & 2 == 0)
        .map(|o| Value::Object(KEYS.iter().map(|k| (k.to_string(), o.get(*k).cloned().unwrap_or(Value::Null))).collect()))
        .collect()
}

fn cmd_options(typ: &str) {
    have_rclone();
    for p in all_providers() {
        if p["Name"] == typ || p.get("Prefix").and_then(Value::as_str) == Some(typ) {
            out(vec![("ok", true.into()), ("type", p["Name"].clone()), ("options", Value::Array(options_json(&p)))]);
            return;
        }
    }
    fail(format!("rclone doesn't know a drive of kind “{typ}”."));
}

fn dump() -> Map<String, Value> {
    let (code, so, se) = run(&["config", "dump"], 60, None);
    if code != 0 { fail(format!("Couldn't read rclone's drives: {}", last_error(&se, "rclone stopped"))) }
    match serde_json::from_str(if so.is_empty() { "{}" } else { &so }) {
        Ok(Value::Object(m)) => m,
        _ => Map::new(),
    }
}

fn drives_json(conf: &Map<String, Value>) -> Vec<Value> {
    let mut names: Vec<(&String, &Value)> = conf.iter().collect();
    names.sort_by_key(|(n, _)| n.to_lowercase());
    names.into_iter().map(|(name, c)| {
        let bits: Vec<String> = SUMMARY_KEYS.iter()
            .filter_map(|k| c.get(*k).filter(|v| truthy(v) && !SECRET.is_match(k)).map(pystr))
            .collect();
        json!({"name": name, "type": c.get("type").cloned().unwrap_or("".into()),
               "summary": bits.iter().take(3).cloned().collect::<Vec<_>>().join(" · "),
               "signedIn": c.get("token").is_some()})
    }).collect()
}

fn cmd_drives() {
    have_rclone();
    out(vec![("ok", true.into()), ("drives", Value::Array(drives_json(&dump())))]);
}

/// A drive's settings without its secrets: (values, names of the secrets).
fn split_secrets(conf: &Map<String, Value>) -> (Map<String, Value>, Vec<Value>) {
    const NOT_SECRET: &[&str] = &["key_file", "key_use_agent", "pubkey_file", "service_account_file", "box_config_file"];
    let (mut values, mut secrets) = (Map::new(), Vec::new());
    for (k, v) in conf {
        if k == "type" { continue }
        if SECRET.is_match(k) && !NOT_SECRET.contains(&k.as_str()) { secrets.push(Value::from(k.as_str())) }
        else { values.insert(k.clone(), v.clone()); }
    }
    (values, secrets)
}

fn cmd_get(name: &str) {
    have_rclone();
    let d = dump();
    let Some(Value::Object(conf)) = d.get(name) else { fail(format!("There's no drive called “{name}”.")) };
    let (values, secrets) = split_secrets(conf);
    out(vec![("ok", true.into()), ("type", conf.get("type").cloned().unwrap_or("".into())),
             ("values", Value::Object(values)), ("secrets", Value::Array(secrets))]);
}

fn valid_name(name: &str) -> bool {
    !name.is_empty() && !name.contains([':', '/', '\\']) && !name.starts_with('-') && name == name.trim()
}

fn cmd_delete(name: &str) {
    have_rclone();
    let (code, _, se) = run(&["config", "delete", name], 60, None);
    if code != 0 { fail(format!("Couldn't remove “{name}”: {}", last_error(&se, "rclone stopped"))) }
    out(vec![("ok", true.into())]);
}

/// An rclone config file read as Python's configparser (RawConfigParser,
/// strict=False) reads it: [(section, [(key, value)])], DEFAULT apart.
type Ini = Vec<(String, Vec<(String, String)>)>;

fn parse_ini(text: &str) -> Option<(Vec<(String, String)>, Ini)> {
    static HEADER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\[(.+)\]").unwrap());
    // secs[0] is DEFAULT; each option's value lines.
    let mut secs: Vec<(String, Vec<(String, Vec<String>)>)> = vec![("DEFAULT".into(), Vec::new())];
    let mut cur: Option<usize> = None;
    let mut opt: Option<usize> = None;
    let mut indent_level = usize::MAX;
    for raw in text.split('\n') {
        let stripped = raw.trim();
        let comment = stripped.starts_with('#') || stripped.starts_with(';');
        let clean = if comment { "" } else { stripped };
        if clean.is_empty() {
            // (A blank line inside a value is part of it; trailing ones go.)
            if let (false, Some(c), Some(o)) = (comment, cur, opt) { secs[c].1[o].1.push(String::new()) }
            continue;
        }
        let cur_indent = raw.len() - raw.trim_start().len();
        if let (Some(c), Some(o)) = (cur, opt) {
            if cur_indent > indent_level {
                secs[c].1[o].1.push(clean.to_string());
                continue;
            }
        }
        indent_level = cur_indent;
        if let Some(h) = HEADER.captures(clean) {
            let name = h[1].to_string();
            cur = Some(match secs.iter().position(|(n, _)| *n == name) {
                Some(i) => i,
                None => { secs.push((name, Vec::new())); secs.len() - 1 }
            });
            opt = None;
            continue;
        }
        let c = cur?;
        let at = clean.find(['=', ':'])?;
        let key = clean[..at].trim_end().to_string();
        if key.is_empty() { return None }
        let value = clean[at + 1..].trim().to_string();
        let list = &mut secs[c].1;
        opt = Some(match list.iter().position(|(k, _)| *k == key) {
            Some(i) => { list[i].1 = vec![value]; i }
            None => { list.push((key, vec![value])); list.len() - 1 }
        });
    }
    let join = |l: Vec<(String, Vec<String>)>| -> Vec<(String, String)> {
        l.into_iter().map(|(k, v)| (k, v.join("\n").trim_end().to_string())).collect()
    };
    let mut it = secs.into_iter();
    let defaults = join(it.next().unwrap().1);
    Some((defaults, it.map(|(n, l)| (n, join(l))).collect()))
}

/// The config with section `old` named `new` (rclone writes the file the
/// same way: no comments kept), or None when `old` isn't there.
fn renamed_ini(text: &str, old: &str, new: &str) -> Result<Option<String>, ()> {
    let (defaults, sections) = parse_ini(text).ok_or(())?;
    if !sections.iter().any(|(n, _)| n == old) { return Ok(None) }
    let mut lines = Vec::new();
    for (sec, items) in &sections {
        lines.push(format!("[{}]", if sec == old { new } else { sec }));
        // A section's items are DEFAULT's first, then its own (its own value wins).
        let mut merged = defaults.clone();
        for (k, v) in items {
            match merged.iter_mut().find(|(dk, _)| dk == k) { Some(e) => e.1 = v.clone(), None => merged.push((k.clone(), v.clone())) }
        }
        for (k, v) in merged { lines.push(format!("{k} = {v}")); }
        lines.push(String::new());
    }
    Ok(Some(lines.join("\n")))
}

fn cmd_rename(old: &str, new: &str) {
    have_rclone();
    let new = new.trim();
    if !valid_name(new) { fail("Give the drive a name without “:”, “/” or “\\”.") }
    if dump().contains_key(new) { fail(format!("There's already a drive called “{new}”.")) }
    // rclone has no rename: move the section in its config file.
    let (code, so, _) = run(&["config", "file"], 60, None);
    let path = if code == 0 {
        hearth_common::py::splitlines(so.trim()).last().copied().unwrap_or("").to_string()
    } else { String::new() };
    let Ok(text) = hearth_common::py::read_text(&path) else { fail("Couldn't read rclone's config file.") };
    if text.starts_with("# Encrypted rclone configuration") {
        fail("rclone's config file is encrypted; rename the drive with `rclone config`.");
    }
    let out_text = match renamed_ini(&text, old, new) {
        Ok(Some(t)) => t,
        Ok(None) => fail(format!("There's no drive called “{old}”.")),
        Err(()) => fail("Couldn't read rclone's config file."),
    };
    let tmp = format!("{path}.hearth-tmp");
    let written = std::fs::write(&tmp, out_text).and_then(|_| {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600))
    }).and_then(|_| std::fs::rename(&tmp, &path));
    if let Err(e) = written { fail(format!("Couldn't write rclone's config file: {e}")) }
    out(vec![("ok", true.into()), ("name", new.into())]);
}

/// A byte count as people read it ("1.5 GB"), decimal units.
fn human(n: f64) -> String {
    let mut n = n;
    for unit in ["bytes", "KB", "MB", "GB", "TB", "PB"] {
        if n.abs() < 1000.0 || unit == "PB" {
            return if unit == "bytes" { format!("{} {unit}", n.trunc() as i64) } else { format!("{n:.1} {unit}") };
        }
        n /= 1000.0;
    }
    unreachable!()
}

fn human_v(v: &Value) -> String {
    human(v.as_f64().unwrap_or(0.0))
}

fn about_summary(a: &Value) -> String {
    let used = a.get("used").filter(|u| !u.is_null());
    match (used, a.get("total").filter(|t| truthy(t))) {
        (Some(u), Some(t)) => format!("Works. {} used of {}.", human_v(u), human_v(t)),
        (Some(u), None) => format!("Works. {} used.", human_v(u)),
        _ => "Works.".into(),
    }
}

fn cmd_test(name: &str) {
    have_rclone();
    let remote = format!("{name}:");
    let timeout = || fail("It didn't answer within 25 seconds.");
    let (code, so, _) = try_run(&["about", &remote, "--json"], 25, None).unwrap_or_else(timeout);
    if code == 0 {
        let a: Value = serde_json::from_str(if so.is_empty() { "{}" } else { &so }).unwrap_or(json!({}));
        out(vec![("ok", true.into()), ("summary", about_summary(&a).into())]);
        return;
    }
    let (code, so, se) = try_run(&["lsf", &remote, "--max-depth", "1", "--dirs-only"], 25, None).unwrap_or_else(timeout);
    if code == 0 {
        let n = hearth_common::py::splitlines(&so).iter().filter(|l| !l.trim().is_empty()).count();
        out(vec![("ok", true.into()), ("summary", format!("Works. {n} folder{} at the top.", if n == 1 { "" } else { "s" }).into())]);
        return;
    }
    fail(format!("It didn't answer: {}", last_error(&se, "rclone stopped")));
}

fn cmd_cancel() {
    if let Ok(t) = std::fs::read_to_string(pidfile()) {
        if let Ok(pid) = t.trim().parse::<i32>() {
            unsafe { libc::kill(pid, libc::SIGTERM); }
        }
    }
    out(vec![("ok", true.into())]);
}

fn obscure(pw: &str) -> String {
    let (code, so, _) = run(&["obscure", "-"], 20, Some(pw));
    if code != 0 { fail("rclone couldn't prepare the password.") }
    so.trim().to_string()
}

/// Runs a config step; rclone waits here for browser sign-ins (`cancel`
/// stops it through the pid file).
fn rclone_json(args: &[String]) -> Value {
    let child = Command::new("rclone").args(args)
        .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn();
    let Ok(child) = child else { fail("Cloud drives need rclone, which isn't installed.") };
    let _ = std::fs::write(pidfile(), child.id().to_string());
    let res = child.wait_with_output();
    let _ = std::fs::remove_file(pidfile());
    let Ok(o) = res else { fail("Stopped.") };
    if o.status.code().is_none() { fail("Stopped.") }
    let so = String::from_utf8_lossy(&o.stdout);
    match serde_json::from_str::<Value>(so.trim()) {
        Ok(v) => v,
        Err(_) if o.status.success() => json!({"State": ""}),
        Err(_) => fail(last_error(&String::from_utf8_lossy(&o.stderr), "rclone stopped")),
    }
}

/// The rclone arguments for one wizard step (obscuring passwords on the
/// way), or Err(()) when an update changes nothing.
fn step_args(v: &Value, name: &str, obscure: &mut dyn FnMut(&str) -> String,
             exists: &mut dyn FnMut() -> bool) -> Result<Vec<String>, ()> {
    let typ = v.get("type").filter(|t| truthy(t)).map(pystr).unwrap_or_default();
    let state = v.get("state").filter(|t| truthy(t)).map(pystr).unwrap_or_default();
    let mut result = match v.get("result") { Some(r) if !r.is_null() => pystr(r), _ => String::new() };
    let secret: Vec<String> = v.get("passwords").and_then(Value::as_array)
        .map(|a| a.iter().map(pystr).collect()).unwrap_or_default();
    let params: Vec<(String, String)> = v.get("params").and_then(Value::as_object)
        .map(|m| m.iter().map(|(k, x)| (k.clone(), pystr(x))).collect()).unwrap_or_default();
    let flag = |k: &str| v.get(k).map(truthy).unwrap_or(false);
    let mut args: Vec<String>;
    if flag("update") && state.is_empty() {
        if !exists() { fail(format!("There's no drive called “{name}”.")) }
        args = vec!["config".into(), "update".into(), name.into()];
        for (k, val) in params {
            let val = if secret.contains(&k) && !val.is_empty() { obscure(&val) } else { val };
            args.push(format!("{k}={val}"));
        }
        if args.len() == 3 { return Err(()) }
        args.extend(["--non-interactive".into(), "--no-obscure".into()]);
    } else if state.is_empty() && !flag("started") {
        if exists() { fail(format!("There's already a drive called “{name}”. Pick another name.")) }
        args = vec!["config".into(), "create".into(), name.into(), typ];
        for (k, val) in params {
            if val.is_empty() { continue }
            let val = if secret.contains(&k) { obscure(&val) } else { val };
            args.push(format!("{k}={val}"));
        }
        args.extend(["--non-interactive".into(), "--no-obscure".into()]);
    } else {
        if flag("password") && !result.is_empty() { result = obscure(&result) }
        args = ["config", "update", name, "--continue", "--state", &state, "--result", &result,
                "--non-interactive", "--no-obscure"].iter().map(|s| s.to_string()).collect();
    }
    Ok(args)
}

fn cmd_step() {
    have_rclone();
    let mut line = String::new();
    let _ = std::io::stdin().read_line(&mut line);
    let v: Value = match serde_json::from_str(if line.is_empty() { "{}" } else { &line }) {
        Ok(v @ Value::Object(_)) => v,
        _ => fail("The setup sent something rclone can't read."),
    };
    let name = v.get("name").filter(|n| truthy(n)).map(pystr).unwrap_or_default().trim().to_string();
    if !valid_name(&name) { fail("Give the drive a name without “:”, “/” or “\\”.") }
    let args = match step_args(&v, &name, &mut |p| obscure(p), &mut || dump().contains_key(&name)) {
        Ok(a) => a,
        Err(()) => {
            out(vec![("ok", true.into()), ("done", true.into()), ("name", name.into()), ("error", "".into())]);
            return;
        }
    };
    let r = rclone_json(&args);
    let err = r.get("Error").filter(|e| truthy(e)).cloned().unwrap_or("".into());
    match r.get("State").filter(|s| truthy(s)) {
        None => out(vec![("ok", true.into()), ("done", true.into()), ("name", name.into()), ("error", err)]),
        Some(nxt) => out(vec![("ok", true.into()), ("state", nxt.clone()),
                              ("option", r.get("Option").cloned().unwrap_or(Value::Null)), ("error", err)]),
    }
}

pub fn main(args: Vec<String>) -> anyhow::Result<i32> {
    let a: Vec<&str> = args.iter().skip(1).map(String::as_str).collect();
    if a.is_empty() { fail("usage: hearth-rclone providers|options|drives|delete|rename|test|cancel|step") }
    match (a[0], a.len()) {
        ("providers", _) => cmd_providers(),
        ("options", 2) => cmd_options(a[1]),
        ("drives", _) => cmd_drives(),
        ("get", 2) => cmd_get(a[1]),
        ("delete", 2) => cmd_delete(a[1]),
        ("rename", 3) => cmd_rename(a[1], a[2]),
        ("test", 2) => cmd_test(a[1]),
        ("cancel", _) => cmd_cancel(),
        ("step", _) => cmd_step(),
        _ => fail("unknown command"),
    }
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_in_plain_words() {
        assert_eq!(last_error("2026/01/01 12:00:00 NOTICE: x\n2026/01/01 12:00:00 ERROR : Failed to create file system for \"g:\": didn't find section in config file\n", "x"),
                   "didn't find section in config file");
        assert_eq!(last_error("Error: bad thing\n\n", "x"), "bad thing");
        assert_eq!(last_error("NOTICE only\n", "fallback"), "fallback");
        assert_eq!(last_error("NewFs: nope", "x"), "nope");
    }

    #[test]
    fn descriptions() {
        assert_eq!(short_desc("Amazon S3 Compliant Storage Providers including AWS, Alibaba"), "Amazon S3 Compliant Storage Providers");
        assert_eq!(short_desc("Google Drive"), "Google Drive");
        assert_eq!(short_desc("FTP (File Transfer Protocol)"), "FTP");
        assert_eq!(short_desc("ab, c"), "ab, c");
    }

    #[test]
    fn providers_list() {
        let all = json!([
            {"Name": "zzz", "Description": "Zed store", "Prefix": "zzz", "Options": []},
            {"Name": "hidden", "Description": "x", "Hide": true, "Options": []},
            {"Name": "drive", "Description": "Google Drive", "Prefix": "drive", "Options": []},
            {"Name": "s3", "Description": "Amazon S3 Compliant Storage Providers including AWS", "Prefix": "s3", "Options": [
                {"Name": "provider", "Examples": [{"Value": "AWS", "Help": "Amazon Web Services (AWS) S3\nmore"}, {"Value": "Other", "Help": "x"}, {"Value": "Ceph"}]}
            ]},
        ]);
        let p = providers_json(all.as_array().unwrap());
        let keys: Vec<&str> = p.iter().map(|r| r["key"].as_str().unwrap()).collect();
        assert_eq!(keys, vec!["drive", "s3:AWS", "s3", "s3:Ceph", "s3:Other", "zzz"]);
        assert_eq!(serde_json::to_string(&p[1]).unwrap(), "{\"name\":\"s3\",\"prefix\":\"s3\",\"title\":\"Amazon Web Services (AWS) S3\",\
            \"description\":\"S3 storage: Amazon Web Services (AWS) S3\",\"preset\":{\"provider\":\"AWS\"},\"key\":\"s3:AWS\",\"rank\":8,\"popular\":true}");
        assert_eq!(p[0].as_object().unwrap().keys().collect::<Vec<_>>(), vec!["name", "prefix", "title", "description", "preset", "key", "rank", "popular"]);
    }

    #[test]
    fn options_hidden() {
        let p = json!({"Options": [{"Name": "a", "Hide": 2}, {"Name": "b", "Hide": 1, "Help": "h"}, {"Name": "c"}]});
        let o = options_json(&p);
        assert_eq!(o.len(), 2);
        assert_eq!(o[0]["Name"], "b");
        assert_eq!(o[0]["Examples"], Value::Null);
        assert_eq!(o[0].as_object().unwrap().len(), 11);
    }

    #[test]
    fn drives_without_secrets() {
        let conf: Map<String, Value> = serde_json::from_value(json!({
            "work": {"type": "sftp", "host": "h.example", "user": "ben", "pass": "OBSCURED", "key_file": "~/.ssh/id"},
            "Gd": {"type": "drive", "scope": "drive", "token": "{...}", "client_secret": "s"},
        })).unwrap();
        let d = drives_json(&conf);
        assert_eq!(d[0], json!({"name": "Gd", "type": "drive", "summary": "drive", "signedIn": true}));
        assert_eq!(d[1], json!({"name": "work", "type": "sftp", "summary": "h.example · ben", "signedIn": false}));
        let (values, secrets) = split_secrets(conf["work"].as_object().unwrap());
        assert_eq!(Value::Object(values), json!({"host": "h.example", "user": "ben", "key_file": "~/.ssh/id"}));
        assert_eq!(secrets, vec![json!("pass")]);
    }

    #[test]
    fn rename_section() {
        let text = "# comment\n[a]\ntype = drive\ntoken = {\"x\": 1}\n\n[b]\ntype=sftp\nhost: h\n  continued\n[a]\nscope = drive\n";
        assert_eq!(renamed_ini(text, "a", "c").unwrap().unwrap(),
                   "[c]\ntype = drive\ntoken = {\"x\": 1}\nscope = drive\n\n[b]\ntype = sftp\nhost = h\ncontinued\n");
        assert_eq!(renamed_ini(text, "zz", "c").unwrap(), None);
        assert!(renamed_ini("no section\n", "a", "b").is_err());
        let d = "[DEFAULT]\nx = 1\n[a]\ny = 2\nx = 3\n";
        assert_eq!(renamed_ini(d, "a", "b").unwrap().unwrap(), "[b]\nx = 3\ny = 2\n");
    }

    #[test]
    fn sizes() {
        assert_eq!(about_summary(&json!({"used": 512, "total": 2_000_000_000u64})), "Works. 512 bytes used of 2.0 GB.");
        assert_eq!(about_summary(&json!({"used": 1_550_000})), "Works. 1.6 MB used.");
        assert_eq!(about_summary(&json!({"used": null, "total": 5})), "Works.");
        assert_eq!(about_summary(&json!({"used": 0, "total": 0})), "Works. 0 bytes used.");
        assert_eq!(human(5e18), "5000.0 PB");
    }

    #[test]
    fn steps() {
        let mut obs = |p: &str| format!("OBS({p})");
        let v = json!({"name": "g", "type": "drive", "params": {"scope": "drive", "client_secret": "s3cret", "empty": ""},
                       "passwords": ["client_secret"]});
        assert_eq!(step_args(&v, "g", &mut obs, &mut || false).unwrap(),
                   vec!["config", "create", "g", "drive", "scope=drive", "client_secret=OBS(s3cret)", "--non-interactive", "--no-obscure"]);
        let v = json!({"name": "g", "state": "*oauth", "result": 5, "password": true});
        assert_eq!(step_args(&v, "g", &mut obs, &mut || true).unwrap(),
                   vec!["config", "update", "g", "--continue", "--state", "*oauth", "--result", "OBS(5)", "--non-interactive", "--no-obscure"]);
        let v = json!({"name": "g", "update": true, "params": {"pass": "", "x": true}, "passwords": ["pass"]});
        assert_eq!(step_args(&v, "g", &mut obs, &mut || true).unwrap(),
                   vec!["config", "update", "g", "pass=", "x=True", "--non-interactive", "--no-obscure"]);
        let v = json!({"name": "g", "update": true, "params": {}});
        assert!(step_args(&v, "g", &mut obs, &mut || true).is_err());
        assert!(valid_name("my drive") && !valid_name(" x") && !valid_name("a:b") && !valid_name("-x"));
    }
}
