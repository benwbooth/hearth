//! hearth-accounts: your online accounts, set up once in Settings > Accounts and
//! used by every app (almanac's mail, calendars and contacts, grove's servers and
//! Google documents, …).
//!
//!   hearth-accounts serve                  the D-Bus service (started on demand)
//!   hearth-accounts list                   -> {"ok", "accounts": [...], "registrations": {...}}
//!   hearth-accounts save JSON|-           add or change an account -> {"ok", "id"} ("-": the JSON is in
//!                                          $HEARTH_ACCOUNTS_INPUT, so a password never shows in a command line)
//!   hearth-accounts remove ID
//!   hearth-accounts registration PROVIDER JSON   the app registration (client ID…) for a provider
//!   hearth-accounts sign-in PROVIDER [ID]  browser sign-in, waits -> {"ok", "id", "email"} or {"ok": false, "error"}
//!                                          (nextcloud: ID is the server address)
//!   hearth-accounts load-registration PROVIDER FILE   a downloaded client file (Google's client_secret_….json)
//!   hearth-accounts watch                  prints {"changed": true} each time the accounts change
//!   hearth-accounts code CODE              the code Yahoo/AOL show (or the whole address)
//!   hearth-accounts cancel                 stop a sign-in that is waiting
//!   hearth-accounts token ID PURPOSE       an access token (for testing)
//!   hearth-accounts test ID                try the account (mail: log in to IMAP/SMTP; server: reach it)
//!   hearth-accounts presets                the mail providers Settings offers, with their servers
//!   hearth-accounts discover EMAIL         find a mail address's servers (Thunderbird's database)
//!
//! Everything but `serve` prints one JSON line.
//!
//! D-Bus: io.github.benwbooth.Accounts at /io/github/benwbooth/Accounts,
//! interface io.github.benwbooth.Accounts1 (JSON strings in and out):
//!   List() -> s                    accounts, no secrets
//!   Password(s id) -> s
//!   AccessToken(s id, s purpose) -> s   {"token", "expires_in", "email"}; purpose is
//!                                  mail | calendar | contacts | drive (files the app
//!                                  made) | files (read all files) | sync (read and
//!                                  change every file: canopy's Google Drive sync)
//!       errors io.github.benwbooth.Accounts1.SignedOut (the provider ended the
//!       sign-in, e.g. Google's 7 days in Testing: sign in again), .NotAllowed (the
//!       account wasn't allowed that: sign in again and tick it), .Failed
//!   Save(s json) -> s id           inline "password" and grants[].refresh_token go to
//!                                  the keyring; the same account (kind + address, or
//!                                  server) is merged rather than added twice
//!   Remove(s id)
//!   Registrations() -> s, SaveRegistration(s provider, s json)
//!   SignIn(s provider, s id) -> s session   then signal SignInDone(s session, s result)
//!   SubmitCode(s code), CancelSignIn()
//!   OpenSettings(s id) -> b        Settings > Accounts (false without hearth)
//!   signal Changed()
//!
//! Accounts live in ~/.config/hearth/accounts.json (no secrets); passwords and
//! refresh tokens in the Secret Service (secret-tool, application=hearth-accounts
//! account=<id> key=password|refresh:<grant>).
//!
//! Tests: HEARTH_ACCOUNTS_BROWSER=CMD opens sign-in pages with CMD instead of
//! xdg-open; HEARTH_ACCOUNTS_DIR=DIR keeps accounts.json there, and secrets in
//! DIR/secrets.json instead of the keyring; HEARTH_ACCOUNTS_TEST_BASE=URL adds a
//! "test" provider whose sign-in pages are at URL/auth and URL/token.

use base64::Engine;
use hearth_common::{bus, emit, env, json, Value};
use serde_json::Map;
use std::collections::{BTreeSet, HashMap};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const BUS_NAME: &str = "io.github.benwbooth.Accounts";
const PATH: &str = "/io/github/benwbooth/Accounts";
const IFACE: &str = "io.github.benwbooth.Accounts1";
const STORAGE_PORT: u16 = 53682;

const G: &str = "https://www.googleapis.com/auth/";
const MS_MAIL: &str = "offline_access https://outlook.office.com/IMAP.AccessAsUser.All https://outlook.office.com/SMTP.Send";
const MS_DATA: &str = "offline_access openid email https://graph.microsoft.com/User.Read https://graph.microsoft.com/Calendars.ReadWrite https://graph.microsoft.com/Contacts.ReadWrite";
const MS_FILES: &str = "offline_access https://graph.microsoft.com/Files.ReadWrite";

// ------------------------------------------------------------------ providers

/// A sign-in provider: its pages, what a sign-in asks for, mail servers,
/// and which granted scopes allow each purpose (any one of them will do).
#[derive(Clone, Debug, Default)]
struct Provider {
    key: &'static str,
    name: &'static str,
    what: &'static str,
    auth: String,
    token: String,
    userinfo: &'static str,
    scope: String,
    mail: Option<(&'static str, u16, &'static str, u16)>,
    purposes: Option<Vec<(&'static str, Vec<String>)>>,
    /// Microsoft hands out one service's token at a time: the purpose's
    /// scope goes with every refresh.
    refresh_scope: Option<Vec<(&'static str, &'static str)>>,
    paste: bool,
    basic: bool,
    storage: bool,
    extra: Vec<(&'static str, &'static str)>,
    secret: bool,
}

fn g(s: &str) -> String { format!("{G}{s}") }

fn providers() -> Vec<Provider> {
    let mut v = vec![
        Provider {
            key: "google", name: "Google", what: "Gmail, Google Calendar, Contacts and Drive",
            auth: "https://accounts.google.com/o/oauth2/v2/auth".into(),
            token: "https://oauth2.googleapis.com/token".into(),
            userinfo: "https://openidconnect.googleapis.com/v1/userinfo",
            // drive: every file, read and write (canopy syncs the whole Drive);
            // drive.file / drive.readonly stay so older grants keep their meaning.
            scope: format!("openid email https://mail.google.com/ {} {} {} {} {}",
                           g("calendar"), g("contacts"), g("drive"), g("drive.file"), g("drive.readonly")),
            mail: Some(("imap.gmail.com", 993, "smtp.gmail.com", 465)),
            purposes: Some(vec![
                ("mail", vec!["https://mail.google.com/".into()]), ("calendar", vec![g("calendar")]),
                ("contacts", vec![g("contacts")]), ("drive", vec![g("drive.file"), g("drive")]),
                ("files", vec![g("drive.readonly"), g("drive")]), ("sync", vec![g("drive")]),
            ]),
            secret: true, ..Default::default()
        },
        Provider {
            key: "microsoft", name: "Microsoft", what: "Outlook, Hotmail, Microsoft 365 mail, calendars, contacts and OneDrive",
            auth: "https://login.microsoftonline.com/{tenant}/oauth2/v2.0/authorize".into(),
            token: "https://login.microsoftonline.com/{tenant}/oauth2/v2.0/token".into(),
            userinfo: "https://graph.microsoft.com/v1.0/me",
            scope: format!("{MS_DATA} https://graph.microsoft.com/Files.ReadWrite https://outlook.office.com/IMAP.AccessAsUser.All https://outlook.office.com/SMTP.Send"),
            mail: Some(("outlook.office365.com", 993, "smtp.office365.com", 587)),
            refresh_scope: Some(vec![("mail", MS_MAIL), ("calendar", MS_DATA), ("contacts", MS_DATA),
                                     ("drive", MS_FILES), ("files", MS_FILES)]),
            secret: false, ..Default::default()
        },
        Provider {
            key: "yahoo", name: "Yahoo", what: "Yahoo Mail",
            auth: "https://api.login.yahoo.com/oauth2/request_auth".into(),
            token: "https://api.login.yahoo.com/oauth2/get_token".into(),
            userinfo: "https://api.login.yahoo.com/openid/v1/userinfo",
            scope: "openid email mail-w".into(), paste: true, basic: true,
            mail: Some(("imap.mail.yahoo.com", 993, "smtp.mail.yahoo.com", 465)),
            purposes: Some(vec![("mail", vec!["mail-w".into()])]), secret: true, ..Default::default()
        },
        Provider {
            key: "aol", name: "AOL", what: "AOL Mail",
            auth: "https://api.login.aol.com/oauth2/request_auth".into(),
            token: "https://api.login.aol.com/oauth2/get_token".into(),
            userinfo: "https://api.login.aol.com/openid/v1/userinfo",
            scope: "openid email mail-w".into(), paste: true, basic: true,
            mail: Some(("imap.aol.com", 993, "smtp.aol.com", 465)),
            purposes: Some(vec![("mail", vec!["mail-w".into()])]), secret: true, ..Default::default()
        },
        Provider {
            key: "dropbox", name: "Dropbox", what: "Dropbox (big attachments sent as links)",
            auth: "https://www.dropbox.com/oauth2/authorize".into(),
            token: "https://api.dropboxapi.com/oauth2/token".into(),
            scope: "files.content.write files.content.read sharing.write sharing.read".into(),
            storage: true, extra: vec![("token_access_type", "offline")],
            purposes: Some(vec![("drive", vec!["files.content.write".into()]), ("files", vec!["files.content.read".into()])]),
            secret: true, ..Default::default()
        },
        Provider {
            key: "box", name: "Box", what: "Box (big attachments sent as links)",
            auth: "https://account.box.com/api/oauth2/authorize".into(),
            token: "https://api.box.com/oauth2/token".into(),
            scope: String::new(), storage: true, secret: true, ..Default::default()
        },
    ];
    if let Some(base) = env("HEARTH_ACCOUNTS_TEST_BASE") {
        v.push(Provider {
            key: "test", name: "Test", what: "", auth: format!("{base}/auth"), token: format!("{base}/token"),
            scope: "openid email".into(), mail: Some(("127.0.0.1", 993, "127.0.0.1", 465)), secret: false,
            ..Default::default()
        });
    }
    v
}

fn provider(kind: &str) -> Option<Provider> { providers().into_iter().find(|p| p.key == kind) }

fn env_registration(provider: &str) -> Option<Value> {
    let up = provider.to_uppercase();
    let cid = std::env::var(format!("HEARTH_{up}_CLIENT_ID")).unwrap_or_default();
    if cid.is_empty() { return None; }
    Some(json!({"client_id": cid, "client_secret": std::env::var(format!("HEARTH_{up}_CLIENT_SECRET")).unwrap_or_default()}))
}

// ------------------------------------------------------------------ Python-ish values

/// Python truthiness.
fn truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64() != Some(0.0),
        Some(Value::String(s)) => !s.is_empty(),
        Some(Value::Array(a)) => !a.is_empty(),
        Some(Value::Object(o)) => !o.is_empty(),
    }
}

/// Python's str() of a JSON value (as far as these records need it).
fn py_str(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => "None".into(),
        Value::Bool(b) => if *b { "True".into() } else { "False".into() },
        other => other.to_string(),
    }
}

/// `a.get(k) or ""` as text.
fn s(a: &Value, k: &str) -> String {
    let v = a.get(k);
    if truthy(v) { py_str(v.unwrap()) } else { String::new() }
}

/// The first of `keys` that is set (Python's `a.get(x) or a.get(y) or ...`).
fn first(a: &Value, keys: &[&str]) -> Option<Value> {
    keys.iter().map(|k| a.get(*k)).find(|v| truthy(*v)).flatten().cloned()
}

fn py_int(v: &Value) -> Option<i64> {
    match v {
        Value::Bool(b) => Some(*b as i64),
        Value::Number(n) => n.as_i64().or_else(|| n.as_f64().filter(|f| f.is_finite()).map(|f| f.trunc() as i64)),
        Value::String(s) => s.trim().replace('_', "").parse().ok(),
        _ => None,
    }
}

fn now() -> f64 { SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0) }

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    match c.next() { Some(f) => f.to_uppercase().chain(c.flat_map(char::to_lowercase)).collect(), None => String::new() }
}

/// Python's `urllib.parse.quote_plus` (what `urlencode` uses).
fn quote_plus(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'_' | b'.' | b'-' | b'~' => out.push(b as char),
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn urlencode(params: &[(&str, String)]) -> String {
    params.iter().map(|(k, v)| format!("{}={}", quote_plus(k), quote_plus(v))).collect::<Vec<_>>().join("&")
}

/// Python's `unquote` / `unquote_plus` (bad UTF-8 replaced).
fn unquote(s: &str, plus: bool) -> String {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'%' if i + 2 < b.len() => {
                let hex = std::str::from_utf8(&b[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok());
                match hex { Some(v) => { out.push(v); i += 3; continue; } None => out.push(b'%') }
            }
            b'+' if plus => out.push(b' '),
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// `dict(urllib.parse.parse_qsl(query))`: blank values dropped, the last one wins.
fn parse_qs(query: &str) -> HashMap<String, String> {
    let mut m = HashMap::new();
    for part in query.split('&') {
        let Some((k, v)) = part.split_once('=') else { continue };
        if v.is_empty() { continue; }
        m.insert(unquote(k, true), unquote(v, true));
    }
    m
}

fn b64url(b: &[u8]) -> String { base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(b) }

fn random_bytes(n: usize) -> Vec<u8> {
    let mut b = vec![0u8; n];
    getrandom::fill(&mut b).expect("random bytes");
    b
}

// ------------------------------------------------------------------ storage

/// Read-modify-write of accounts.json, one at a time.
static STORE_LOCK: Mutex<()> = Mutex::new(());
static SECRETS_LOCK: Mutex<()> = Mutex::new(());

fn test_dir() -> Option<PathBuf> { env("HEARTH_ACCOUNTS_DIR").map(PathBuf::from) }

fn conf_dir() -> PathBuf {
    test_dir().unwrap_or_else(|| {
        let base = env("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| hearth_common::home().join(".config"));
        base.join("hearth")
    })
}

fn store_path() -> PathBuf { conf_dir().join("accounts.json") }

fn load() -> Value {
    let mut d = std::fs::read_to_string(store_path()).ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .filter(Value::is_object).unwrap_or_else(|| json!({}));
    let m = d.as_object_mut().expect("object");
    m.entry("version").or_insert(json!(1));
    m.entry("registrations").or_insert(json!({}));
    m.entry("accounts").or_insert(json!([]));
    d
}

/// Python's `json.dump(d, f, indent=2)`: two-space indent, non-ASCII escaped.
fn py_json_pretty(v: &Value) -> String { ascii_escape(&serde_json::to_string_pretty(v).unwrap_or_default()) }

fn ascii_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if c.is_ascii() { out.push(c); continue; }
        let mut buf = [0u16; 2];
        for u in c.encode_utf16(&mut buf) { out.push_str(&format!("\\u{u:04x}")); }
    }
    out
}

fn save_store(d: &Value) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let dir = conf_dir();
    std::fs::create_dir_all(&dir)?;
    let path = store_path();
    let tmp = dir.join("accounts.json.tmp");
    std::fs::write(&tmp, py_json_pretty(d))?;
    std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600))?;
    std::fs::rename(&tmp, &path)
}

fn new_id(prefix: &str) -> String {
    let ms = (now() * 1000.0) as u64;
    let r = random_bytes(2);
    format!("{prefix}{ms:x}{:02x}{:02x}", r[0], r[1])
}

fn accounts_mut(d: &mut Value) -> &mut Vec<Value> {
    if !d["accounts"].is_array() { d["accounts"] = json!([]); }
    d["accounts"].as_array_mut().expect("array")
}

// Secrets: the Secret Service through secret-tool (or a file in tests).

fn secrets_file() -> Option<PathBuf> { test_dir().map(|d| d.join("secrets.json")) }

fn read_secrets(f: &PathBuf) -> Option<Map<String, Value>> {
    std::fs::read_to_string(f).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()).and_then(|v| v.as_object().cloned())
}

/// Runs a command with `input` on stdin; (exit ok, stdout) or None when it
/// couldn't run or took longer than `timeout`.
fn run_input(cmd: &mut Command, input: Option<&str>, timeout: Duration) -> Option<(bool, String)> {
    let mut child = cmd.stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    if let Some(i) = input {
        let mut sin = child.stdin.take()?;
        let i = i.to_owned();
        std::thread::spawn(move || { let _ = sin.write_all(i.as_bytes()); });
    }
    let mut out = child.stdout.take()?;
    let reader = std::thread::spawn(move || { let mut s = Vec::new(); let _ = out.read_to_end(&mut s); s });
    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) if Instant::now() >= deadline => { let _ = child.kill(); let _ = child.wait(); return None; }
            Ok(None) => std::thread::sleep(Duration::from_millis(10)),
            Err(_) => return None,
        }
    };
    let text = reader.join().unwrap_or_default();
    Some((status.success(), String::from_utf8_lossy(&text).into_owned()))
}

fn secret_get(account: &str, key: &str) -> Option<String> {
    if let Some(f) = secrets_file() {
        return read_secrets(&f)?.get(&format!("{account}/{key}")).map(|v| match v {
            Value::String(s) => s.clone(), other => other.to_string(),
        });
    }
    let (ok, out) = run_input(Command::new("secret-tool").args(["lookup", "application", "hearth-accounts", "account", account, "key", key]),
                              None, Duration::from_secs(20))?;
    (ok && !out.is_empty()).then_some(out)
}

fn secret_set(account: &str, key: &str, value: &str, label: &str) -> bool {
    if let Some(f) = secrets_file() {
        let _g = SECRETS_LOCK.lock().unwrap();
        let mut d = read_secrets(&f).unwrap_or_default();
        d.insert(format!("{account}/{key}"), Value::from(value));
        return std::fs::write(&f, serde_json::to_string(&Value::Object(d)).unwrap_or_default()).is_ok();
    }
    run_input(Command::new("secret-tool").args(["store", "--label", label, "application", "hearth-accounts", "account", account, "key", key]),
              Some(value), Duration::from_secs(30)).is_some_and(|(ok, _)| ok)
}

fn secret_clear(account: &str, key: Option<&str>) {
    if let Some(f) = secrets_file() {
        let _g = SECRETS_LOCK.lock().unwrap();
        let Some(d) = read_secrets(&f) else { return };
        let prefix = format!("{account}/");
        let d: Map<String, Value> = d.into_iter()
            .filter(|(k, _)| !(k.starts_with(&prefix) && key.is_none_or(|key| *k == format!("{account}/{key}"))))
            .collect();
        let _ = std::fs::write(&f, serde_json::to_string(&Value::Object(d)).unwrap_or_default());
        return;
    }
    let mut args = vec!["clear", "application", "hearth-accounts", "account", account];
    if let Some(k) = key { args.extend(["key", k]); }
    let _ = run_input(Command::new("secret-tool").args(&args), None, Duration::from_secs(20));
}

// ------------------------------------------------------------------ accounts

/// `(s or "").strip().lower()`
fn low(v: Option<&Value>) -> String {
    if truthy(v) { py_str(v.unwrap()).trim().to_lowercase() } else { String::new() }
}

/// Whether two records are the same account (so a save merges).
fn same_account(a: &Value, b: &Value) -> bool {
    if a.get("kind") != b.get("kind") { return false; }
    let k = a.get("kind").and_then(Value::as_str).unwrap_or("");
    let or_empty = |v: &Value, f: &str| if truthy(v.get(f)) { v.get(f).cloned().unwrap() } else { json!("") };
    match k {
        "server" => ["protocol", "host", "user"].iter().all(|f| low(a.get(*f)) == low(b.get(*f)))
            && s(a, "port") == s(b, "port") && or_empty(a, "path") == or_empty(b, "path"),
        "nextcloud" => low(a.get("server")) == low(b.get("server")) && low(a.get("user")) == low(b.get("user")),
        "dropbox" | "box" => true,
        "mail" => {
            let user = |v: &Value| low(first(v, &["username", "email"]).as_ref());
            low(a.get("email")) == low(b.get("email")) && user(a) == user(b)
        }
        _ => !low(a.get("email")).is_empty() && low(a.get("email")) == low(b.get("email")),
    }
}

fn grant_purposes(kind: &str, g: &Value) -> BTreeSet<String> {
    let Some(p) = provider(kind) else { return ["mail".to_string()].into() };
    if let Some(purposes) = &p.purposes {
        let have: BTreeSet<String> = s(g, "scope").split_whitespace().map(str::to_owned).collect();
        return purposes.iter().filter(|(_, need)| need.iter().any(|n| have.contains(n)))
            .map(|(k, _)| k.to_string()).collect();
    }
    if let Some(rs) = &p.refresh_scope {          // Microsoft: everything it signed in for
        return rs.iter().map(|(k, _)| k.to_string()).collect();
    }
    if kind == "box" { return ["drive".to_string(), "files".to_string()].into(); }
    ["mail".to_string()].into()
}

/// An account as apps see it: no secrets, plus what it can be used for.
fn public(a: &Value) -> Value {
    let mut a = a.clone();
    let kind = a.get("kind").and_then(Value::as_str).unwrap_or("").to_owned();
    let uses: Option<Vec<String>> = if let Some(p) = provider(&kind) {
        let mut uses = BTreeSet::new();
        for g in a.get("grants").and_then(Value::as_array).into_iter().flatten() {
            uses.extend(grant_purposes(&kind, g));
        }
        let u: Vec<String> = uses.into_iter().collect();
        a["uses"] = json!(u);
        a["provider_name"] = json!(p.name);
        None
    } else {
        match kind.as_str() {
            "mail" => {
                let mut u = vec!["mail".to_string()];
                if truthy(a.get("caldav_url")) { u.push("calendar".into()); }
                if truthy(a.get("carddav_url")) { u.push("contacts".into()); }
                Some(u)
            }
            "nextcloud" => Some(vec!["drive".into(), "files".into()]),
            "server" => Some(vec!["files".into()]),
            _ => None,
        }
    };
    if let Some(u) = uses { a["uses"] = json!(u); }
    if let Some(gs) = a.get_mut("grants").and_then(Value::as_array_mut) {
        for g in gs { if let Some(m) = g.as_object_mut() { m.shift_remove("refresh_token"); } }
    }
    if let Some(m) = a.as_object_mut() { m.shift_remove("password"); }
    a
}

fn label_for(a: &Value) -> String {
    let kind = a.get("kind").and_then(Value::as_str).unwrap_or("");
    let pname = provider(kind).map(|p| p.name.to_owned()).unwrap_or_else(|| capitalize(kind));
    let who = first(a, &["email", "name", "host", "server", "id"]).map(|v| py_str(&v)).unwrap_or_else(|| "None".into());
    format!("{pname} account: {who}")
}

/// Adds or updates an account; returns its id.
fn do_save(rec: &Value) -> Result<String, AccountError> {
    let Some(rec) = rec.as_object() else { return Err(AccountError::failed("The account must be a JSON object.")) };
    let mut rec = rec.clone();
    let password = rec.shift_remove("password").filter(|v| !v.is_null());
    let grants = rec.shift_remove("grants");
    let _g = STORE_LOCK.lock().unwrap();
    let mut d = load();
    let rec_v = Value::Object(rec.clone());
    let accounts = accounts_mut(&mut d);
    let mut idx = None;
    if truthy(rec.get("id")) {
        idx = accounts.iter().position(|a| a.get("id") == rec.get("id"));
    }
    if idx.is_none() {
        idx = accounts.iter().position(|a| same_account(a, &rec_v));
    }
    let idx = match idx {
        Some(i) => i,
        None => {
            let id = if truthy(rec.get("id")) { rec["id"].clone() } else { json!(new_id("a")) };
            accounts.push(json!({"id": id, "created": now() as i64}));
            accounts.len() - 1
        }
    };
    let cur = accounts[idx].as_object_mut().ok_or_else(|| AccountError::failed("A stored account isn't an object."))?;
    let mut app_ids = cur.get("app_ids").filter(|v| truthy(Some(v))).and_then(Value::as_object).cloned().unwrap_or_default();
    if let Some(Value::Object(more)) = rec.shift_remove("app_ids") {
        for (k, v) in more { app_ids.insert(k, v); }
    }
    rec.shift_remove("id");
    for (k, v) in rec {
        if k == "mail" && v.is_object() {
            let m = cur.entry("mail").or_insert_with(|| json!({}));
            if let (Some(m), Some(v)) = (m.as_object_mut(), v.as_object()) {
                for (kk, vv) in v { m.insert(kk.clone(), vv.clone()); }
            }
        } else {
            cur.insert(k, v);
        }
    }
    if !app_ids.is_empty() { cur.insert("app_ids".into(), Value::Object(app_ids)); }
    let kind = cur.get("kind").and_then(Value::as_str).unwrap_or("").to_owned();
    let prov = provider(&kind);
    if let Some((ih, ip, sh, sp)) = prov.as_ref().and_then(|p| p.mail) {
        if !cur.contains_key("mail") {
            cur.insert("mail".into(), json!({"imap_host": ih, "imap_port": ip, "smtp_host": sh, "smtp_port": sp}));
        }
    }
    if !truthy(cur.get("name")) {
        let curv = Value::Object(cur.clone());
        let name = first(&curv, &["email", "host", "server"])
            .unwrap_or_else(|| json!(prov.as_ref().map(|p| p.name).unwrap_or("Account")));
        cur.insert("name".into(), name);
    }
    let id = py_str(&cur["id"]);
    if let Some(pw) = password {
        let pw = py_str(&pw);
        if pw.is_empty() {
            secret_clear(&id, Some("password"));
        } else {
            secret_set(&id, "password", &pw, &label_for(&Value::Object(cur.clone())));
        }
    }
    if let Some(Value::Array(grants)) = grants.filter(|g| truthy(Some(g))) {
        let label = label_for(&Value::Object(cur.clone())) + " (sign-in)";
        let have = cur.entry("grants").or_insert_with(|| json!([]));
        if !have.is_array() { *have = json!([]); }
        let have = have.as_array_mut().expect("array");
        for g in grants {
            let Some(mut g) = g.as_object().cloned() else { continue };
            let tok = g.shift_remove("refresh_token");
            let mut same = None;
            if truthy(g.get("id")) {
                same = have.iter().position(|x| x.get("client_id") == g.get("client_id") && x.get("id") == g.get("id"));
            }
            if same.is_none() {
                same = have.iter().position(|x| x.get("client_id") == g.get("client_id"));
            }
            let same = match same {
                Some(i) => i,
                None => {
                    let gid = if truthy(g.get("id")) { g["id"].clone() } else { json!(new_id("g")) };
                    have.insert(0, json!({"id": gid}));
                    0
                }
            };
            g.shift_remove("id");
            let x = have[same].as_object_mut().expect("object");
            for (k, v) in g { x.insert(k, v); }
            if truthy(tok.as_ref()) {
                let gid = py_str(&x["id"]);
                secret_set(&id, &format!("refresh:{gid}"), &py_str(tok.as_ref().unwrap()), &label);
            }
        }
        cur.insert("signed_out".into(), json!(false));
        cur.insert("error".into(), json!(""));
    }
    save_store(&d).map_err(|e| AccountError::failed(&e.to_string()))?;
    tokens().pop_account(&id);
    Ok(id)
}

fn do_remove(aid: &str) -> Result<(), AccountError> {
    {
        let _g = STORE_LOCK.lock().unwrap();
        let mut d = load();
        accounts_mut(&mut d).retain(|a| a.get("id").and_then(Value::as_str) != Some(aid));
        save_store(&d).map_err(|e| AccountError::failed(&e.to_string()))?;
    }
    secret_clear(aid, None);
    tokens().pop_account(aid);
    Ok(())
}

fn get_account(aid: &str) -> Option<Value> {
    let d = load();
    let accounts = d["accounts"].as_array().cloned().unwrap_or_default();
    accounts.iter().find(|a| a.get("id").and_then(Value::as_str) == Some(aid)).cloned().or_else(|| {
        // An app's own id works too.
        accounts.iter().find(|a| a.get("app_ids").and_then(Value::as_object)
            .is_some_and(|m| m.values().any(|v| v.as_str() == Some(aid)))).cloned()
    })
}

fn registration(provider: &str, d: &Value) -> Option<Value> {
    let r = d["registrations"].get(provider);
    if r.is_some_and(|r| truthy(r.get("client_id"))) { return r.cloned(); }
    env_registration(provider)
}

// ------------------------------------------------------------------ OAuth

#[derive(Debug, Clone)]
struct AccountError { kind: &'static str, msg: String }

impl AccountError {
    fn new(kind: &'static str, msg: &str) -> Self { AccountError { kind, msg: msg.to_owned() } }
    fn failed(msg: &str) -> Self { Self::new("Failed", msg) }
}

impl std::fmt::Display for AccountError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.write_str(&self.msg) }
}

/// GET (no body) or POST; (status, body). Only a failure to reach the server
/// is an error.
fn http(url: &str, data: Option<Vec<u8>>, headers: &[(&str, String)], timeout: u64) -> Result<(u16, String), AccountError> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(timeout)))
        .build().into();
    let unreachable = |e: ureq::Error| AccountError::failed(&format!("Couldn't reach the sign-in service: {e}"));
    let mut resp = match data {
        Some(body) => {
            let mut req = agent.post(url);
            for (k, v) in headers { req = req.header(*k, v); }
            req.send(&body[..]).map_err(unreachable)?
        }
        None => {
            let mut req = agent.get(url);
            for (k, v) in headers { req = req.header(*k, v); }
            req.call().map_err(unreachable)?
        }
    };
    let status = resp.status().as_u16();
    let body = resp.body_mut().with_config().limit(64 << 20).read_to_vec().map_err(unreachable)?;
    Ok((status, String::from_utf8_lossy(&body).into_owned()))
}

/// What an OAuth token endpoint's answer means: its JSON, or the error.
fn token_answer(status: u16, text: &str) -> Result<Value, AccountError> {
    let v: Value = serde_json::from_str(text).map_err(|_| {
        let head: String = text.chars().take(200).collect();
        AccountError::failed(&format!("The sign-in service answered {status}: {head}"))
    })?;
    if let Some(err) = v.get("error") {
        let code = err.as_str().unwrap_or("error");
        let desc = s(&v, "error_description");
        if code == "invalid_grant" {
            return Err(AccountError::new("SignedOut", &format!("Signed out: {desc} Sign in again (Settings > Accounts).")));
        }
        let hint = match code {
            "invalid_client" | "unauthorized_client" => " (check the app's client ID and secret in Settings > Accounts)",
            _ => "",
        };
        return Err(AccountError::failed(format!("Sign-in failed: {code} {desc}{hint}").trim()));
    }
    Ok(v)
}

fn post_form(url: &str, body: &[(&str, String)], basic: Option<(&str, &str)>) -> Result<Value, AccountError> {
    let mut headers = vec![("Content-Type", "application/x-www-form-urlencoded".to_string()),
                           ("Accept", "application/json".to_string())];
    if let Some((u, p)) = basic {
        headers.push(("Authorization", format!("Basic {}", base64::engine::general_purpose::STANDARD.encode(format!("{u}:{p}")))));
    }
    let (status, text) = http(url, Some(urlencode(body).into_bytes()), &headers, 60)?;
    token_answer(status, &text)
}

fn provider_url(u: &str, tenant: &str) -> String {
    u.replace("{tenant}", if tenant.is_empty() { "common" } else { tenant })
}

/// Access tokens by "account:purpose" -> (token, good until).
struct TokenCache { m: Mutex<HashMap<String, (String, f64)>> }

impl TokenCache {
    fn get(&self, key: &str) -> Option<(String, f64)> {
        self.m.lock().unwrap().get(key).filter(|v| v.1 > now()).cloned()
    }
    fn put(&self, key: &str, tok: &str, secs: i64) {
        self.m.lock().unwrap().insert(key.into(), (tok.into(), now() + (secs - 120).max(60) as f64));
    }
    fn pop_account(&self, aid: &str) {
        let prefix = format!("{aid}:");
        self.m.lock().unwrap().retain(|k, _| !k.starts_with(&prefix));
    }
}

fn tokens() -> &'static TokenCache {
    static T: OnceLock<TokenCache> = OnceLock::new();
    T.get_or_init(|| TokenCache { m: Mutex::new(HashMap::new()) })
}

/// One refresh at a time per account (Microsoft hands out a new refresh token
/// with each one: two at once would each spend the same old one).
fn refresh_lock(aid: &str) -> Arc<Mutex<()>> {
    static L: OnceLock<Mutex<HashMap<String, Arc<Mutex<()>>>>> = OnceLock::new();
    L.get_or_init(Mutex::default).lock().unwrap().entry(aid.into()).or_default().clone()
}

fn token_json(tok: &str, expires_in: i64, a: &Value) -> Value {
    json!({"token": tok, "expires_in": expires_in, "email": a.get("email").cloned().unwrap_or(json!(""))})
}

fn access_token(aid: &str, purpose: &str) -> Result<Value, AccountError> {
    let a = get_account(aid).ok_or_else(|| AccountError::failed("No such account."))?;
    let aid = py_str(&a["id"]);
    let kind = a.get("kind").and_then(Value::as_str).unwrap_or("").to_owned();
    let p = provider(&kind).ok_or_else(|| AccountError::failed("This account signs in with a password, not a token."))?;
    let key = format!("{aid}:{purpose}");
    let cached = |a: &Value| tokens().get(&key).map(|(t, until)| token_json(&t, (until - now()) as i64, a));
    if let Some(hit) = cached(&a) { return Ok(hit); }
    let grants: Vec<Value> = a.get("grants").and_then(Value::as_array).into_iter().flatten()
        .filter(|g| grant_purposes(&kind, g).contains(purpose)).cloned().collect();
    if grants.is_empty() {
        let who = if truthy(a.get("email")) { py_str(&a["email"]) } else { p.name.to_owned() };
        return Err(AccountError::new("NotAllowed", &format!(
            "{who} isn't allowed to be used for {purpose}: sign in again (Settings > Accounts) and allow it on {}'s page.", p.name)));
    }
    let lock = refresh_lock(&aid);
    let _g = lock.lock().unwrap();
    if let Some(hit) = cached(&a) { return Ok(hit); }
    let mut last: Option<AccountError> = None;
    for g in &grants {
        let gid = py_str(g.get("id").unwrap_or(&Value::Null));
        let Some(refresh) = secret_get(&aid, &format!("refresh:{gid}")).filter(|r| !r.is_empty()) else {
            last = Some(AccountError::new("SignedOut", "Signed out: the sign-in isn't in the keyring. Sign in again (Settings > Accounts)."));
            continue;
        };
        let client_id = g.get("client_id").map(py_str).unwrap_or_default();
        let mut body = vec![("client_id", client_id.clone()), ("grant_type", "refresh_token".to_string()),
                            ("refresh_token", refresh.clone())];
        if let Some(rs) = p.refresh_scope.as_ref().and_then(|r| r.iter().find(|(k, _)| *k == purpose)) {
            if !rs.1.is_empty() { body.push(("scope", rs.1.to_string())); }
        }
        let secret = s(g, "client_secret");
        let mut basic = None;
        if p.basic && !secret.is_empty() {
            basic = Some((client_id.as_str(), secret.as_str()));
        } else if !secret.is_empty() {
            body.push(("client_secret", secret.clone()));
        }
        let v = match post_form(&provider_url(&p.token, &s(g, "tenant")), &body, basic) {
            Ok(v) => v,
            Err(e) => { last = Some(e); continue; }
        };
        let tok = s(&v, "access_token");
        if tok.is_empty() {
            last = Some(AccountError::failed("The sign-in service gave no access token."));
            continue;
        }
        let secs = if truthy(v.get("expires_in")) { v.get("expires_in").and_then(py_int).unwrap_or(3000) } else { 3000 };
        let nr = s(&v, "refresh_token");
        if !nr.is_empty() && nr != refresh {
            secret_set(&aid, &format!("refresh:{gid}"), &nr, &(label_for(&a) + " (sign-in)"));
        }
        tokens().put(&key, &tok, secs);
        if truthy(a.get("signed_out")) || truthy(a.get("error")) {
            mark(&aid, &[("signed_out", json!(false)), ("error", json!(""))]);
        }
        return Ok(token_json(&tok, secs, &a));
    }
    if let Some(e) = &last {
        if e.kind == "SignedOut" { mark(&aid, &[("signed_out", json!(true)), ("error", json!(e.msg))]); }
    }
    Err(last.unwrap_or_else(|| AccountError::failed("Couldn't get a token.")))
}

/// Sets an account's state; Changed only when something really changed.
fn mark(aid: &str, kw: &[(&str, Value)]) {
    let changed = {
        let _g = STORE_LOCK.lock().unwrap();
        let mut d = load();
        let mut changed = false;
        for a in accounts_mut(&mut d).iter_mut() {
            if a.get("id").and_then(Value::as_str) == Some(aid) && kw.iter().any(|(k, v)| a.get(*k) != Some(v)) {
                for (k, v) in kw { a[*k] = v.clone(); }
                changed = true;
            }
        }
        if changed { let _ = save_store(&d); }
        changed
    };
    if changed { changed_soon(); }
}

fn who_am_i(p: &Provider, access: &str, id_token: &str) -> String {
    if !id_token.is_empty() {
        let payload = id_token.split('.').nth(1).and_then(|seg| {
            let seg = seg.trim_end_matches('=');
            base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(seg).ok()
        }).and_then(|b| serde_json::from_slice::<Value>(&b).ok());
        if let Some(v) = payload {
            for k in ["email", "preferred_username", "upn"] {
                if let Some(e) = v.get(k).and_then(Value::as_str).filter(|e| e.contains('@')) { return e.to_owned(); }
            }
        }
    }
    if p.userinfo.is_empty() || access.is_empty() { return String::new(); }
    let Ok((_, text)) = http(p.userinfo, None, &[("Authorization", format!("Bearer {access}"))], 60) else { return String::new() };
    let Ok(v) = serde_json::from_str::<Value>(&text) else { return String::new() };
    for k in ["email", "mail", "userPrincipalName"] {
        if truthy(v.get(k)) { return py_str(&v[k]); }
    }
    String::new()
}

/// The sign-in that is waiting (only one at a time).
static ROUND: AtomicU64 = AtomicU64::new(0);
static PASTED: Mutex<Option<String>> = Mutex::new(None);

fn cancel_sign_in() { ROUND.fetch_add(1, Ordering::SeqCst); }

fn submit_code(code: &str) {
    let mut c = code.trim();
    if let Some((_, rest)) = c.split_once("code=") { c = rest.split('&').next().unwrap_or(""); }
    *PASTED.lock().unwrap() = Some(unquote(c, false));
}

fn page(ok: bool) -> String {
    let (h, b) = if ok { ("Signed in", "You can close this page.") } else { ("Sign-in did not finish", "Go back to Settings and try again.") };
    format!("<html><body style='font-family:sans-serif;padding:40px'><h2>{h}</h2>{b}</body></html>")
}

/// The provider's sign-in page address.
fn auth_url(p: &Provider, cid: &str, tenant: &str, redirect: &str, state: &str, verifier: &str) -> String {
    use sha2::Digest;
    let mut params: Vec<(&str, String)> = vec![
        ("client_id", cid.into()), ("response_type", "code".into()), ("redirect_uri", redirect.into()),
        ("state", state.into()), ("code_challenge", b64url(&sha2::Sha256::digest(verifier.as_bytes()))),
        ("code_challenge_method", "S256".into()),
    ];
    if !p.scope.is_empty() { params.push(("scope", p.scope.clone())); }
    let mut set = |k: &'static str, v: &str| match params.iter_mut().find(|(n, _)| *n == k) {
        Some(e) => e.1 = v.into(),
        None => params.push((k, v.into())),
    };
    if p.key == "google" {
        // Always the account chooser, so the account picked is the one listed
        // under Test users rather than whichever is signed in already.
        set("access_type", "offline");
        set("prompt", "select_account consent");
        set("include_granted_scopes", "true");
    } else if p.key == "microsoft" {
        set("prompt", "select_account");
    }
    for (k, v) in &p.extra { set(k, v); }
    format!("{}?{}", provider_url(&p.auth, tenant), urlencode(&params))
}

/// What came back to the redirect page: the query of the request line's path.
fn request_query(line: &str) -> HashMap<String, String> {
    let path = if line.matches(' ').count() >= 2 { line.split(' ').nth(1).unwrap_or("") } else { "" };
    let query = path.split_once('?').map(|(_, q)| q).unwrap_or("");
    let query = query.split('#').next().unwrap_or("");
    parse_qs(query)
}

/// Runs a browser sign-in; returns the account id and address.
fn sign_in(provider_key: &str, open_url: &dyn Fn(&str), account_id: &str) -> Result<Value, AccountError> {
    if provider_key == "nextcloud" {
        return Err(AccountError::failed("Nextcloud signs in with its server address: use nextcloud_sign_in."));
    }
    let p = provider(provider_key).ok_or_else(|| AccountError::failed(&format!("Unknown provider {provider_key}.")))?;
    let reg = registration(provider_key, &load())
        .ok_or_else(|| AccountError::failed(&format!("Set up {0} sign-in first (Settings > Accounts > {0}).", p.name)))?;
    let cid = py_str(&reg["client_id"]);
    let secret = reg.get("client_secret").map(py_str).unwrap_or_default();
    let tenant = reg.get("tenant").map(py_str).unwrap_or_default();
    let srv = std::net::TcpListener::bind(("127.0.0.1", if p.storage { STORAGE_PORT } else { 0 }))
        .map_err(|e| AccountError::failed(&format!("Port {STORAGE_PORT} is busy ({e}): close what's using it and try again.")))?;
    srv.set_nonblocking(true).map_err(|e| AccountError::failed(&e.to_string()))?;
    let port = srv.local_addr().map(|a| a.port()).unwrap_or(0);
    let redirect = if p.paste { "oob".to_string() }
        else if p.key == "microsoft" { format!("http://localhost:{port}") }
        else { format!("http://127.0.0.1:{port}") };
    *PASTED.lock().unwrap() = None;
    let my_round = ROUND.fetch_add(1, Ordering::SeqCst) + 1;
    let verifier = b64url(&random_bytes(36));
    let state = b64url(&random_bytes(12));
    open_url(&auth_url(&p, &cid, &tenant, &redirect, &state, &verifier));

    let deadline = Instant::now() + Duration::from_secs(300);
    let code = loop {
        if Instant::now() > deadline { return Err(AccountError::failed("Sign-in timed out.")); }
        if ROUND.load(Ordering::SeqCst) != my_round { return Err(AccountError::new("Cancelled", "Sign-in stopped.")); }
        if let Some(c) = PASTED.lock().unwrap().clone().filter(|c| !c.is_empty()) { break c; }
        let mut conn = match srv.accept() {
            Ok((c, _)) => c,
            Err(_) => { std::thread::sleep(Duration::from_millis(200)); continue; }
        };
        let _ = conn.set_nonblocking(false);
        let _ = conn.set_read_timeout(Some(Duration::from_secs(5)));
        let _ = conn.set_write_timeout(Some(Duration::from_secs(5)));
        let mut buf = vec![0u8; 8192];
        let Ok(n) = conn.read(&mut buf) else { continue };
        let text = String::from_utf8_lossy(&buf[..n]).into_owned();
        let line = text.split("\r\n").next().unwrap_or("");
        let q = request_query(line);
        let ok = q.contains_key("code") && q.get("state") == Some(&state);
        let body = page(ok);
        let _ = conn.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes());
        drop(conn);
        if let Some(err) = q.get("error") {
            let hint = if p.key == "google" && err == "access_denied" {
                " If Google said “Access blocked”, add your address under Test users (setup step 7), then sign in again."
            } else { "" };
            return Err(AccountError::failed(&format!("Sign-in was not allowed: {err} {}{hint}",
                                                     q.get("error_description").map(String::as_str).unwrap_or(""))));
        }
        if ok { break q["code"].clone(); }
    };
    drop(srv);

    let mut body = vec![("client_id", cid.clone()), ("grant_type", "authorization_code".to_string()),
                        ("code", code), ("redirect_uri", redirect.clone()), ("code_verifier", verifier)];
    let mut basic = None;
    if p.basic && !secret.is_empty() { basic = Some((cid.as_str(), secret.as_str())); }
    else if !secret.is_empty() { body.push(("client_secret", secret.clone())); }
    if p.key == "microsoft" { body.push(("scope", MS_DATA.to_string())); }
    let v = post_form(&provider_url(&p.token, &tenant), &body, basic)?;
    let refresh = s(&v, "refresh_token");
    if refresh.is_empty() {
        return Err(AccountError::failed(&format!("{} gave no lasting sign-in (refresh token).", p.name)));
    }
    let email = if p.storage { String::new() } else { who_am_i(&p, &s(&v, "access_token"), &s(&v, "id_token")) };
    let mut scope = if truthy(v.get("scope")) { py_str(&v["scope"]) } else { p.scope.clone() };
    if p.key == "microsoft" { scope = p.scope.clone(); }
    let grant = json!({"client_id": cid, "client_secret": secret, "tenant": tenant, "scope": scope,
                       "refresh_token": refresh, "signed_in": now() as i64});
    let mut rec = json!({"kind": p.key, "grants": [grant]});
    if !email.is_empty() { rec["email"] = json!(email); }
    let target = if account_id.is_empty() { None } else { get_account(account_id) };
    if let Some(target) = target.filter(|t| email.is_empty() || s(t, "email").to_lowercase() == email.to_lowercase()) {
        // Signing in again: the new sign-in replaces the old ones.
        let tid = py_str(&target["id"]);
        for g in target.get("grants").and_then(Value::as_array).into_iter().flatten() {
            secret_clear(&tid, Some(&format!("refresh:{}", g.get("id").map(py_str).unwrap_or_default())));
        }
        {
            let _g = STORE_LOCK.lock().unwrap();
            let mut d = load();
            for a in accounts_mut(&mut d).iter_mut() {
                if a.get("id").and_then(Value::as_str) == Some(&tid) { a["grants"] = json!([]); }
            }
            let _ = save_store(&d);
        }
        rec["id"] = json!(tid);
    }
    let aid = do_save(&rec)?;
    Ok(json!({"id": aid, "email": email, "scope": scope}))
}

/// Nextcloud's login flow v2: its page hands over an app password.
fn nextcloud_sign_in(server: &str, open_url: &dyn Fn(&str)) -> Result<Value, AccountError> {
    let mut server = server.trim().trim_end_matches('/').to_owned();
    if !server.starts_with("http") { server = format!("https://{server}"); }
    let (status, text) = http(&format!("{server}/index.php/login/v2"), Some(Vec::new()), &[("User-Agent", "hearth".into())], 60)?;
    let v: Value = serde_json::from_str(&text)
        .map_err(|_| AccountError::failed(&format!("That doesn't look like a Nextcloud server (it answered {status}).")))?;
    let missing = |k: &str| AccountError::failed(&format!("Sign-in failed: '{k}'"));
    let login = v.get("login").and_then(Value::as_str).ok_or_else(|| missing("login"))?;
    let endpoint = v.pointer("/poll/endpoint").and_then(Value::as_str).ok_or_else(|| missing("poll"))?.to_owned();
    let token = v.pointer("/poll/token").map(py_str).ok_or_else(|| missing("poll"))?;
    open_url(login);
    let my_round = ROUND.fetch_add(1, Ordering::SeqCst) + 1;
    let deadline = Instant::now() + Duration::from_secs(600);
    while Instant::now() < deadline {
        if ROUND.load(Ordering::SeqCst) != my_round { return Err(AccountError::new("Cancelled", "Sign-in stopped.")); }
        std::thread::sleep(Duration::from_secs(2));
        let (st, t) = http(&endpoint, Some(urlencode(&[("token", token.clone())]).into_bytes()), &[], 60)?;
        if st == 200 {
            let r: Value = serde_json::from_str(&t).map_err(|e| AccountError::failed(&format!("Sign-in failed: {e}")))?;
            let user = r.get("loginName").map(py_str).ok_or_else(|| missing("loginName"))?;
            let aid = do_save(&json!({"kind": "nextcloud", "server": r.get("server").cloned().unwrap_or(Value::Null),
                                      "user": user, "name": format!("Nextcloud ({user})"),
                                      "password": r.get("appPassword").cloned().unwrap_or(Value::Null)}))?;
            return Ok(json!({"id": aid, "email": user}));
        }
    }
    Err(AccountError::failed("Sign-in timed out."))
}

// ------------------------------------------------------------------ mail helpers

/// Mail services Settings offers: how they sign in and their servers.
fn presets() -> Value {
    json!([
        {"id": "google", "name": "Google", "how": "oauth", "detail": "Gmail, Google Calendar and Contacts"},
        {"id": "microsoft", "name": "Microsoft", "how": "oauth", "detail": "Outlook.com, Hotmail, Live, Microsoft 365"},
        {"id": "yahoo", "name": "Yahoo", "how": "oauth", "detail": "Yahoo Mail"},
        {"id": "aol", "name": "AOL", "how": "oauth", "detail": "AOL Mail"},
        {"id": "icloud", "name": "iCloud", "how": "password", "detail": "Mail, calendars and contacts; needs an app-specific password from account.apple.com",
         "imap": ["imap.mail.me.com", 993], "smtp": ["smtp.mail.me.com", 587], "caldav": "https://caldav.icloud.com", "carddav": "https://contacts.icloud.com",
         "help": "https://account.apple.com/account/manage", "username": "email"},
        {"id": "exchange", "name": "Microsoft Exchange", "how": "password", "detail": "Your organization's Exchange server (EWS)", "incoming": "ews"},
        {"id": "proton", "name": "Proton Mail", "how": "password", "detail": "Through Proton Mail Bridge running on this computer",
         "imap": ["127.0.0.1", 1143], "smtp": ["127.0.0.1", 1025], "help": "https://proton.me/mail/bridge"},
        {"id": "fastmail", "name": "Fastmail", "how": "password", "detail": "Needs an app password (Settings > Privacy & Security)",
         "imap": ["imap.fastmail.com", 993], "smtp": ["smtp.fastmail.com", 465], "caldav": "https://caldav.fastmail.com", "carddav": "https://carddav.fastmail.com",
         "help": "https://app.fastmail.com/settings/security/apppasswords"},
        {"id": "zoho", "name": "Zoho Mail", "how": "password", "detail": "Needs an app password if two-factor sign-in is on",
         "imap": ["imap.zoho.com", 993], "smtp": ["smtp.zoho.com", 465], "caldav": "https://calendar.zoho.com", "carddav": "https://contacts.zoho.com"},
        {"id": "gmx", "name": "GMX", "how": "password", "detail": "Turn on IMAP in GMX's settings first",
         "imap": ["imap.gmx.com", 993], "smtp": ["mail.gmx.com", 587]},
        {"id": "mailcom", "name": "mail.com", "how": "password", "detail": "Turn on IMAP in mail.com's settings first",
         "imap": ["imap.mail.com", 993], "smtp": ["smtp.mail.com", 587]},
        {"id": "yandex", "name": "Yandex Mail", "how": "password", "detail": "Needs an app password",
         "imap": ["imap.yandex.com", 993], "smtp": ["smtp.yandex.com", 465], "caldav": "https://caldav.yandex.ru", "carddav": "https://carddav.yandex.ru"},
        {"id": "mailboxorg", "name": "mailbox.org", "how": "password", "detail": "",
         "imap": ["imap.mailbox.org", 993], "smtp": ["smtp.mailbox.org", 465], "caldav": "https://dav.mailbox.org", "carddav": "https://dav.mailbox.org"},
        {"id": "posteo", "name": "Posteo", "how": "password", "detail": "",
         "imap": ["posteo.de", 993], "smtp": ["posteo.de", 465], "caldav": "https://posteo.de:8443", "carddav": "https://posteo.de:8843"},
        {"id": "other", "name": "Other mail account", "how": "password", "detail": "Any IMAP or POP mail service, CalDAV calendars and CardDAV contacts"}
    ])
}

/// Servers from a Thunderbird autoconfig document, or None.
fn parse_autoconfig(text: &str) -> Option<Value> {
    let doc = roxmltree::Document::parse(text).ok()?;
    let child_text = |n: roxmltree::Node, name: &str| -> Option<String> {
        n.children().find(|c| c.has_tag_name(name)).map(|c| c.text().unwrap_or("").to_owned())
    };
    let port = |n: roxmltree::Node, dflt: i64| -> i64 {
        child_text(n, "port").filter(|p| !p.is_empty()).and_then(|p| p.trim().parse().ok()).unwrap_or(dflt)
    };
    let mut out = Map::new();
    for s in doc.descendants().filter(|n| n.has_tag_name("incomingServer")) {
        let t = s.attribute("type").unwrap_or("");
        if (t == "imap" || t == "pop3") && !out.contains_key("imap") {
            out.insert("incoming".into(), json!(if t == "imap" { "" } else { "pop" }));
            out.insert("imap".into(), json!([child_text(s, "hostname"), port(s, 993)]));
            let user = child_text(s, "username").unwrap_or_default();
            out.insert("username".into(), json!(if user.contains("%EMAILADDRESS%") { "email" } else { "local" }));
        }
    }
    for s in doc.descendants().filter(|n| n.has_tag_name("outgoingServer")) {
        if !out.contains_key("smtp") {
            out.insert("smtp".into(), json!([child_text(s, "hostname"), port(s, 465)]));
        }
    }
    if !out.contains_key("imap") { return None; }
    out.insert("ok".into(), json!(true));
    Some(Value::Object(out))
}

/// Servers for an address: Thunderbird's ISPDB, then the domain's own autoconfig.
fn discover(email: &str) -> Value {
    let domain = email.rsplit('@').next().unwrap_or("").trim().to_lowercase();
    if domain.is_empty() { return json!({"ok": false, "error": "Type the whole address first."}); }
    let quoted: String = email.bytes().map(|b| match b {
        b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'_' | b'.' | b'-' | b'~' | b'/' => (b as char).to_string(),
        _ => format!("%{b:02X}"),
    }).collect();
    for url in [format!("https://autoconfig.thunderbird.net/v1.1/{domain}"),
                format!("https://autoconfig.{domain}/mail/config-v1.1.xml?emailaddress={quoted}")] {
        let Ok((st, text)) = http(&url, None, &[], 10) else { continue };
        if st != 200 { continue; }
        if let Some(out) = parse_autoconfig(&text) { return out; }
    }
    json!({"ok": false, "error": format!("Couldn't find {domain}'s servers: type them in.")})
}

/// An IMAP conversation (TLS on 993, plain otherwise, as imaplib did).
trait Stream: Read + Write {}
impl<T: Read + Write> Stream for T {}

struct Imap { r: BufReader<Box<dyn Stream>>, n: u32 }

impl Imap {
    fn connect(host: &str, port: u16) -> Result<Imap, String> {
        use std::net::ToSocketAddrs;
        let addr = (host, port).to_socket_addrs().map_err(|e| e.to_string())?.next().ok_or("no address")?;
        let tcp = std::net::TcpStream::connect_timeout(&addr, Duration::from_secs(15)).map_err(|e| e.to_string())?;
        tcp.set_read_timeout(Some(Duration::from_secs(15))).ok();
        tcp.set_write_timeout(Some(Duration::from_secs(15))).ok();
        let stream: Box<dyn Stream> = if port == 993 {
            let roots = rustls::RootCertStore { roots: webpki_roots::TLS_SERVER_ROOTS.to_vec() };
            let cfg = rustls::ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
                .with_safe_default_protocol_versions().map_err(|e| e.to_string())?
                .with_root_certificates(roots).with_no_client_auth();
            let name = rustls::pki_types::ServerName::try_from(host.to_owned()).map_err(|e| e.to_string())?;
            let conn = rustls::ClientConnection::new(Arc::new(cfg), name).map_err(|e| e.to_string())?;
            Box::new(rustls::StreamOwned::new(conn, tcp))
        } else {
            Box::new(tcp)
        };
        let mut c = Imap { r: BufReader::new(stream), n: 0 };
        let greeting = c.line()?;
        if !(greeting.starts_with("* OK") || greeting.starts_with("* PREAUTH")) {
            return Err(format!("unexpected greeting {greeting:?}"));
        }
        Ok(c)
    }

    fn line(&mut self) -> Result<String, String> {
        let mut l = String::new();
        if self.r.read_line(&mut l).map_err(|e| e.to_string())? == 0 { return Err("connection closed".into()); }
        Ok(l.trim_end_matches(['\r', '\n']).to_owned())
    }

    fn send(&mut self, s: &str) -> Result<(), String> {
        let w = self.r.get_mut();
        w.write_all(s.as_bytes()).and_then(|_| w.write_all(b"\r\n")).and_then(|_| w.flush()).map_err(|e| e.to_string())
    }

    /// Runs a command; `cont` answers "+" continuation requests.
    fn command(&mut self, cmd: &str, mut cont: impl FnMut(&str) -> String) -> Result<(), String> {
        self.n += 1;
        let tag = format!("H{}", self.n);
        self.send(&format!("{tag} {cmd}"))?;
        loop {
            let l = self.line()?;
            if let Some(rest) = l.strip_prefix("+") {
                let answer = cont(rest.trim());
                self.send(&answer)?;
            } else if let Some(rest) = l.strip_prefix(&format!("{tag} ")) {
                return if rest.starts_with("OK") { Ok(()) } else { Err(rest.to_owned()) };
            }
        }
    }
}

/// imaplib's `_quote`.
fn imap_quote(s: &str) -> String { format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\"")) }

fn test_account(aid: &str) -> Value {
    let Some(a) = get_account(aid) else { return json!({"ok": false, "error": "No such account."}) };
    if a.get("kind").and_then(Value::as_str) == Some("server") {
        let host = s(&a, "host");
        let dflt = match a.get("protocol").and_then(Value::as_str) { Some("sftp") => 22, Some("smb") => 445, Some("webdav") => 443, _ => 0 };
        let port = if truthy(a.get("port")) { a.get("port").and_then(py_int).unwrap_or(0) } else { dflt };
        use std::net::ToSocketAddrs;
        let r = (host.as_str(), port as u16).to_socket_addrs().and_then(|mut it| {
            let mut last = std::io::Error::other("no address");
            for addr in it.by_ref() {
                match std::net::TcpStream::connect_timeout(&addr, Duration::from_secs(8)) { Ok(_) => return Ok(()), Err(e) => last = e }
            }
            Err(last)
        });
        return match r {
            Ok(()) => json!({"ok": true, "detail": format!("{host} answers on port {port}.")}),
            Err(e) => json!({"ok": false, "error": format!("Couldn't reach {}: {e}", a.get("host").map(py_str).unwrap_or("None".into()))}),
        };
    }
    let m = a.get("mail").filter(|m| truthy(Some(m))).cloned().unwrap_or(json!({}));
    if !truthy(m.get("imap_host")) || m.get("incoming").and_then(Value::as_str) == Some("ews") {
        return json!({"ok": true, "detail": "Nothing to try here."});
    }
    let host = py_str(&m["imap_host"]);
    let user = first(&a, &["username", "email"]).map(|v| py_str(&v)).unwrap_or_else(|| "None".into());
    let port = if truthy(m.get("imap_port")) { m.get("imap_port").and_then(py_int).unwrap_or(993) } else { 993 } as u16;
    let oauth = provider(a.get("kind").and_then(Value::as_str).unwrap_or("")).is_some();
    let r = (|| -> Result<Result<(), String>, AccountError> {
        let mut c = match Imap::connect(&host, port) { Ok(c) => c, Err(e) => return Ok(Err(e)) };
        let r = if oauth {
            let tok = access_token(&py_str(&a["id"]), "mail")?;
            let auth = format!("user={}\x01auth=Bearer {}\x01\x01", s(&a, "email"), s(&tok, "token"));
            let b = base64::engine::general_purpose::STANDARD.encode(auth);
            let mut sent = false;
            c.command("AUTHENTICATE XOAUTH2", |_| if std::mem::replace(&mut sent, true) { String::new() } else { b.clone() })
        } else {
            let pw = secret_get(&py_str(&a["id"]), "password").unwrap_or_default();
            c.command(&format!("LOGIN {} {}", imap_quote(&user), imap_quote(&pw)), |_| String::new())
        };
        if r.is_ok() { let _ = c.command("LOGOUT", |_| String::new()); }
        Ok(r)
    })();
    match r {
        Err(e) => json!({"ok": false, "error": e.msg}),
        Ok(Err(e)) => json!({"ok": false, "error": format!("Mail sign-in failed: {e}")}),
        Ok(Ok(())) => json!({"ok": true, "detail": format!("Signed in to {host}.")}),
    }
}

// ------------------------------------------------------------------ D-Bus service

#[derive(Debug, zbus::DBusError)]
#[zbus(prefix = "io.github.benwbooth.Accounts1")]
enum AccErr {
    #[zbus(error)]
    ZBus(zbus::Error),
    SignedOut(String),
    NotAllowed(String),
    Cancelled(String),
    Failed(String),
}

impl From<AccountError> for AccErr {
    fn from(e: AccountError) -> AccErr {
        match e.kind {
            "SignedOut" => AccErr::SignedOut(e.msg),
            "NotAllowed" => AccErr::NotAllowed(e.msg),
            "Cancelled" => AccErr::Cancelled(e.msg),
            _ => AccErr::Failed(e.msg),
        }
    }
}

/// The running service's connection (for Changed from anywhere).
static SERVICE: OnceLock<zbus::blocking::Connection> = OnceLock::new();
static CHANGED_PENDING: AtomicBool = AtomicBool::new(false);

fn changed_soon() {
    let Some(conn) = SERVICE.get().cloned() else { return };
    if CHANGED_PENDING.swap(true, Ordering::SeqCst) { return; }
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(20));
        CHANGED_PENDING.store(false, Ordering::SeqCst);
        let _ = conn.emit_signal(None::<()>, PATH, IFACE, "Changed", &());
    });
}

fn signal(name: &'static str, a: String, b: String) {
    if let Some(conn) = SERVICE.get().cloned() {
        let _ = conn.emit_signal(None::<()>, PATH, IFACE, name, &(a, b));
    }
}

/// Blocking work off the bus's thread; its result or error goes back to the caller.
async fn in_thread<T: Send + 'static>(f: impl FnOnce() -> Result<T, AccountError> + Send + 'static) -> Result<T, AccErr> {
    let (tx, rx) = async_channel::bounded(1);
    std::thread::spawn(move || {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f))
            .unwrap_or_else(|_| Err(AccountError::failed("internal error")));
        let _ = tx.try_send(r);
    });
    rx.recv().await.unwrap_or_else(|_| Err(AccountError::failed("internal error"))).map_err(AccErr::from)
}

fn registrations_json() -> Value {
    let d = load();
    let mut out = Map::new();
    for p in providers() {
        let r = registration(p.key, &d);
        let saved = d["registrations"].get(p.key);
        let rs = |k: &str| r.as_ref().and_then(|r| r.get(k)).map(py_str).unwrap_or_default();
        out.insert(p.key.into(), json!({
            "ready": r.is_some(), "client_id": rs("client_id"),
            "has_secret": truthy(r.as_ref().and_then(|r| r.get("client_secret"))),
            "source": if saved.is_some_and(|s| truthy(s.get("client_id"))) { "saved" } else if r.is_some() { "built in" } else { "" },
            "project": saved.and_then(|s| s.get("project")).cloned().unwrap_or(json!("")),
            "needs_secret": p.secret, "name": p.name, "what": p.what, "paste": p.paste,
        }));
    }
    Value::Object(out)
}

fn save_registration(provider: &str, rec: &str) -> Result<(), AccountError> {
    let mut r: Value = if rec.is_empty() { json!({}) } else {
        serde_json::from_str(rec).map_err(|e| AccountError::failed(&e.to_string()))?
    };
    {
        let _g = STORE_LOCK.lock().unwrap();
        let mut d = load();
        if !d["registrations"].is_object() { d["registrations"] = json!({}); }
        let regs = d["registrations"].as_object_mut().expect("object");
        if !truthy(r.get("client_id")) {
            regs.shift_remove(provider);
        } else {
            let old = regs.get(provider).and_then(Value::as_object).cloned().unwrap_or_default();
            if !truthy(r.get("client_secret")) && truthy(old.get("client_secret")) && old.get("client_id") == r.get("client_id") {
                r["client_secret"] = old["client_secret"].clone();
            }
            let mut merged = old;
            for (k, v) in r.as_object().cloned().unwrap_or_default() { merged.insert(k, v); }
            regs.insert(provider.into(), Value::Object(merged));
        }
        save_store(&d).map_err(|e| AccountError::failed(&e.to_string()))?;
    }
    changed_soon();
    Ok(())
}

struct Service;

#[zbus::interface(name = "io.github.benwbooth.Accounts1")]
impl Service {
    #[zbus(name = "List")]
    async fn list(&self) -> Result<String, AccErr> {
        in_thread(|| {
            let d = load();
            let list: Vec<Value> = d["accounts"].as_array().into_iter().flatten().map(public).collect();
            Ok(Value::Array(list).to_string())
        }).await
    }

    #[zbus(name = "Password")]
    async fn password(&self, aid: String) -> Result<String, AccErr> {
        in_thread(move || {
            let a = get_account(&aid).ok_or_else(|| AccountError::failed("No such account."))?;
            secret_get(&py_str(&a["id"]), "password").ok_or_else(|| AccountError::failed(&format!(
                "{}: the password isn't in the keyring. Type it again in Settings > Accounts.",
                a.get("name").map(py_str).unwrap_or("None".into()))))
        }).await
    }

    #[zbus(name = "AccessToken")]
    async fn access_token(&self, aid: String, purpose: String) -> Result<String, AccErr> {
        in_thread(move || access_token(&aid, &purpose).map(|v| v.to_string())).await
    }

    #[zbus(name = "Save")]
    async fn save(&self, rec: String) -> Result<String, AccErr> {
        in_thread(move || {
            let v: Value = serde_json::from_str(&rec).map_err(|e| AccountError::failed(&e.to_string()))?;
            let id = do_save(&v)?;
            changed_soon();
            Ok(id)
        }).await
    }

    #[zbus(name = "Remove")]
    async fn remove(&self, aid: String) -> Result<(), AccErr> {
        in_thread(move || { do_remove(&aid)?; changed_soon(); Ok(()) }).await
    }

    #[zbus(name = "Registrations")]
    async fn registrations(&self) -> Result<String, AccErr> {
        in_thread(|| Ok(registrations_json().to_string())).await
    }

    #[zbus(name = "SaveRegistration")]
    async fn save_registration(&self, provider: String, rec: String) -> Result<(), AccErr> {
        in_thread(move || save_registration(&provider, &rec)).await
    }

    #[zbus(name = "SignIn")]
    async fn sign_in(&self, provider: String, aid: String) -> String {
        let session = new_id("s");
        let sess = session.clone();
        std::thread::spawn(move || {
            let opener = |url: &str| {
                let browser = env("HEARTH_ACCOUNTS_BROWSER").unwrap_or_else(|| "xdg-open".into());
                let mut cmd = Command::new(browser);
                cmd.arg(url).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
                use std::os::unix::process::CommandExt;
                unsafe { cmd.pre_exec(|| { libc::setsid(); Ok(()) }); }
                let _ = cmd.spawn();
                signal("SignInOpened", sess.clone(), url.to_owned());
            };
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                if provider == "nextcloud" { nextcloud_sign_in(&aid, &opener) } else { self::sign_in(&provider, &opener, &aid) }
            }));
            let r = match r {
                Ok(Ok(mut v)) => { v["ok"] = json!(true); v }
                Ok(Err(e)) => json!({"ok": false, "error": e.msg, "cancelled": e.kind == "Cancelled"}),
                Err(_) => json!({"ok": false, "error": "Sign-in failed: internal error"}),
            };
            signal("SignInDone", sess, r.to_string());
            changed_soon();
        });
        session
    }

    #[zbus(name = "SubmitCode")]
    async fn submit_code(&self, code: String) { submit_code(&code); }

    #[zbus(name = "CancelSignIn")]
    async fn cancel_sign_in(&self) { cancel_sign_in(); }

    #[zbus(name = "OpenSettings")]
    async fn open_settings(&self, aid: String) -> bool {
        in_thread(move || {
            let pane = if aid.is_empty() { "accounts".to_string() } else { format!("accounts:{aid}") };
            Ok(run_input(Command::new("hearth-ipc").args(["call", "settings", "openPane", &pane]), None, Duration::from_secs(10))
                .is_some_and(|(ok, _)| ok))
        }).await.unwrap_or(false)
    }

    #[zbus(signal, name = "Changed")]
    async fn changed(e: &zbus::object_server::SignalEmitter<'_>) -> zbus::Result<()>;

    #[zbus(signal, name = "SignInDone")]
    async fn sign_in_done(e: &zbus::object_server::SignalEmitter<'_>, session: &str, result: &str) -> zbus::Result<()>;

    #[zbus(signal, name = "SignInOpened")]
    async fn sign_in_opened(e: &zbus::object_server::SignalEmitter<'_>, session: &str, url: &str) -> zbus::Result<()>;
}

fn serve() -> anyhow::Result<i32> {
    let conn = zbus::blocking::connection::Builder::session()?
        .method_timeout(bus::DEFAULT_TIMEOUT)
        .serve_at(PATH, Service)?
        .name(BUS_NAME)?
        .build()?;
    let messages = zbus::blocking::MessageIterator::from(&conn);
    let _ = SERVICE.set(conn);
    // Runs until the bus goes away (dbus-python's exit on disconnect).
    for m in messages {
        if m.is_err() { break; }
    }
    Ok(0)
}

// ------------------------------------------------------------------ CLI

fn out(v: Value) { emit(&v); }

fn client() -> zbus::Result<zbus::blocking::Connection> { bus::session_timeout(Duration::from_secs(120)) }

/// A service call; on failure prints the error and exits 1.
fn call<B>(method: &str, body: &B) -> String
where B: serde::Serialize + zbus::zvariant::DynamicType {
    let r = client().and_then(|c| {
        let p = hearth_common::proxy(&c, BUS_NAME, PATH, IFACE)?;
        p.call::<_, _, String>(method, body)
    });
    match r {
        Ok(v) => v,
        Err(e) => call_failed(&e),
    }
}

fn call_failed(e: &zbus::Error) -> ! {
    let (name, msg) = match e {
        zbus::Error::MethodError(n, m, _) => (n.to_string(), m.clone().unwrap_or_default()),
        zbus::Error::FDO(f) => { use zbus::DBusError; (f.name().to_string(), f.description().unwrap_or("").to_owned()) }
        other => ("org.freedesktop.DBus.Error.Failed".to_owned(), other.to_string()),
    };
    if name == "org.freedesktop.DBus.Error.ServiceUnknown" || name == "org.freedesktop.DBus.Error.NameHasNoOwner" {
        out(json!({"ok": false, "kind": "NotInstalled",
                   "error": "The accounts service isn't installed yet: it comes with the next system update (rebuild NixOS), then accounts can be added here."}));
    } else {
        out(json!({"ok": false, "error": msg, "kind": name.rsplit('.').next().unwrap_or("")}));
    }
    std::process::exit(1);
}

/// A call whose reply is empty.
fn call_unit<B>(method: &str, body: &B)
where B: serde::Serialize + zbus::zvariant::DynamicType {
    let r = client().and_then(|c| {
        let p = hearth_common::proxy(&c, BUS_NAME, PATH, IFACE)?;
        p.call::<_, _, ()>(method, body)
    });
    if let Err(e) = r { call_failed(&e); }
}

fn parse(text: &str) -> Value { serde_json::from_str(text).unwrap_or(Value::Null) }

fn arg(args: &[String], i: usize) -> anyhow::Result<&str> {
    args.get(i).map(String::as_str).ok_or_else(|| anyhow::anyhow!("missing argument"))
}

/// Listens for the service's signals named `members`.
fn signals(conn: &zbus::blocking::Connection, members: &[&str]) -> anyhow::Result<Vec<zbus::blocking::MessageIterator>> {
    members.iter().map(|m| -> anyhow::Result<_> {
        let rule = zbus::MatchRule::builder().msg_type(zbus::message::Type::Signal)
            .sender(BUS_NAME)?.path(PATH)?.interface(IFACE)?.member(*m)?.build();
        Ok(zbus::blocking::MessageIterator::for_match_rule(rule, conn, None)?)
    }).collect()
}

fn sign_in_cli(provider: &str, aid: &str) -> anyhow::Result<i32> {
    let conn = bus::session()?;
    let mut its = signals(&conn, &["SignInDone", "SignInOpened"])?;
    let (tx, rx) = std::sync::mpsc::channel::<(bool, String, String)>();
    for (done, it) in [true, false].into_iter().zip(its.drain(..)) {
        let tx = tx.clone();
        std::thread::spawn(move || {
            for m in it.flatten() {
                if let Ok((a, b)) = m.body().deserialize::<(String, String)>() {
                    if tx.send((done, a, b)).is_err() { break; }
                }
            }
        });
    }
    let p = hearth_common::proxy(&conn, BUS_NAME, PATH, IFACE)?;
    let session: String = p.call("SignIn", &(provider, aid))?;
    for (done, sess, text) in rx {
        if sess != session { continue; }
        if !done {
            out(json!({"ok": true, "opened": text}));
            continue;
        }
        let r = parse(&text);
        out(r.clone());
        return Ok(if truthy(r.get("ok")) { 0 } else { 1 });
    }
    Ok(1)
}

fn watch() -> anyhow::Result<i32> {
    let conn = bus::session()?;
    let mut its = signals(&conn, &["Changed"])?;
    out(json!({"watching": true}));
    for m in its.remove(0) {
        if m.is_ok() { out(json!({"changed": true})); }
    }
    Ok(0)
}

fn load_registration(provider: &str, file: &str) -> i32 {
    let reg = (|| -> Option<Value> {
        let text = std::fs::read_to_string(file).ok()?;
        let v: Value = serde_json::from_str(&text).ok()?;
        let v = first(&v, &["installed", "web"]).unwrap_or(v);
        let v = v.as_object()?;
        let mut reg = json!({"client_id": v.get("client_id")?, "client_secret": v.get("client_secret").cloned().unwrap_or(json!(""))});
        if truthy(v.get("project_id")) { reg["project"] = v["project_id"].clone(); }
        Some(reg)
    })();
    let Some(reg) = reg else {
        out(json!({"ok": false, "error": "That isn't a client file: download it again with Download JSON."}));
        return 1;
    };
    call_unit("SaveRegistration", &(provider, reg.to_string()));
    out(json!({"ok": true, "client_id": reg["client_id"]}));
    0
}

const USAGE: &str = "hearth-accounts: your online accounts (Settings > Accounts).
  serve | list | save JSON|- | remove ID | registration PROVIDER JSON | sign-in PROVIDER [ID]
  load-registration PROVIDER FILE | watch | code CODE | cancel | token ID PURPOSE | test ID
  presets | discover EMAIL";

pub fn main(args: Vec<String>) -> anyhow::Result<i32> {
    let args = &args[1..];
    let cmd = args.first().map(String::as_str).unwrap_or("");
    match cmd {
        "serve" => return serve(),
        "list" => {
            let accounts = parse(&call("List", &()));
            let regs = parse(&call("Registrations", &()));
            out(json!({"ok": true, "accounts": accounts, "registrations": regs}));
        }
        "save" => {
            let rec = if arg(args, 1)? == "-" { std::env::var("HEARTH_ACCOUNTS_INPUT").unwrap_or_default() } else { args[1].clone() };
            out(json!({"ok": true, "id": call("Save", &(rec))}));
        }
        "load-registration" => return Ok(load_registration(arg(args, 1)?, arg(args, 2)?)),
        "watch" => return watch(),
        "remove" => { call_unit("Remove", &(arg(args, 1)?)); out(json!({"ok": true})); }
        "registration" => {
            call_unit("SaveRegistration", &(arg(args, 1)?, args.get(2).map(String::as_str).unwrap_or("")));
            out(json!({"ok": true}));
        }
        "sign-in" => return sign_in_cli(arg(args, 1)?, args.get(2).map(String::as_str).unwrap_or("")),
        "code" => { call_unit("SubmitCode", &(arg(args, 1)?)); out(json!({"ok": true})); }
        "cancel" => { call_unit("CancelSignIn", &()); out(json!({"ok": true})); }
        "token" => {
            let mut m = Map::new();
            m.insert("ok".into(), json!(true));
            if let Value::Object(t) = parse(&call("AccessToken", &(arg(args, 1)?, arg(args, 2)?))) { m.extend(t); }
            out(Value::Object(m));
        }
        "password-set" => {
            // (Settings types a password: it never goes on a command line.)
            let mut pw = String::new();
            let _ = std::io::stdin().read_to_string(&mut pw);
            let rec = json!({"id": arg(args, 1)?, "password": pw});
            out(json!({"ok": true, "id": call("Save", &(rec.to_string()))}));
        }
        "test" => out(test_account(arg(args, 1)?)),
        "presets" => out(json!({"ok": true, "presets": presets()})),
        "discover" => out(discover(arg(args, 1)?)),
        _ => { println!("{USAGE}"); return Ok(2); }
    }
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls_match_python() {
        // urllib.parse.urlencode / quote_plus
        assert_eq!(quote_plus("a b+c/d*e~f_g.h-i@ü"), "a+b%2Bc%2Fd%2Ae~f_g.h-i%40%C3%BC");
        let google = provider("google").unwrap();
        assert_eq!(auth_url(&google, "cid.apps", "", "http://127.0.0.1:4242", "STATE", "VERIFIER"),
                   include_str!("accounts_google_url.txt").trim());
        let ms = provider("microsoft").unwrap();
        assert_eq!(auth_url(&ms, "c", "", "http://localhost:1", "S", "V"),
                   include_str!("accounts_ms_url.txt").trim());
        let dropbox = provider("dropbox").unwrap();
        assert!(auth_url(&dropbox, "c", "", "r", "s", "v").ends_with("&token_access_type=offline"));
        assert_eq!(provider_url(&ms.token, "org"), "https://login.microsoftonline.com/org/oauth2/v2.0/token");
    }

    #[test]
    fn redirect_query() {
        let q = request_query("GET /?code=4%2F0Ab+c&state=xyz&scope=a%20b&empty= HTTP/1.1");
        assert_eq!(q["code"], "4/0Ab c");
        assert_eq!(q["state"], "xyz");
        assert_eq!(q["scope"], "a b");
        assert!(!q.contains_key("empty"));
        assert!(request_query("garbage").is_empty());
        submit_code("  https://x/cb?code=ab%2Fc&state=1 ");
        assert_eq!(PASTED.lock().unwrap().as_deref(), Some("ab/c"));
        submit_code("plain+code");
        assert_eq!(PASTED.lock().unwrap().as_deref(), Some("plain+code"));
    }

    #[test]
    fn token_answers() {
        assert_eq!(token_answer(200, r#"{"access_token": "t"}"#).unwrap()["access_token"], "t");
        let e = token_answer(400, r#"{"error": "invalid_grant", "error_description": "Token expired."}"#).unwrap_err();
        assert_eq!((e.kind, e.msg.as_str()), ("SignedOut", "Signed out: Token expired. Sign in again (Settings > Accounts)."));
        let e = token_answer(401, r#"{"error": "invalid_client"}"#).unwrap_err();
        assert_eq!(e.msg, "Sign-in failed: invalid_client  (check the app's client ID and secret in Settings > Accounts)");
        let e = token_answer(400, r#"{"error": {"code": 1}}"#).unwrap_err();
        assert_eq!(e.msg, "Sign-in failed: error");
        let e = token_answer(502, "<html>bad gateway</html>").unwrap_err();
        assert_eq!(e.msg, "The sign-in service answered 502: <html>bad gateway</html>");
        // A JWT id_token names the account without a userinfo call.
        let payload = b64url(br#"{"email": "me@example.com"}"#);
        assert_eq!(who_am_i(&provider("box").unwrap(), "", &format!("h.{payload}.s")), "me@example.com");
    }

    #[test]
    fn accounts_logic() {
        let a = json!({"kind": "mail", "email": "Me@X.org ", "username": ""});
        assert!(same_account(&a, &json!({"kind": "mail", "email": "me@x.org"})));
        assert!(!same_account(&a, &json!({"kind": "mail", "email": "me@x.org", "username": "other"})));
        assert!(same_account(&json!({"kind": "server", "host": "h", "port": 22, "protocol": "sftp", "user": "u"}),
                             &json!({"kind": "server", "host": "H", "port": "22", "protocol": "sftp", "user": "u", "path": ""})));
        assert!(same_account(&json!({"kind": "box"}), &json!({"kind": "box", "email": "x"})));
        assert!(!same_account(&json!({"kind": "google"}), &json!({"kind": "google"})));
        let g = json!({"kind": "google", "id": "a1", "password": "x", "grants": [
            {"id": "g1", "scope": "openid https://mail.google.com/ https://www.googleapis.com/auth/drive", "refresh_token": "r"}]});
        assert_eq!(public(&g).to_string(),
            r#"{"kind":"google","id":"a1","grants":[{"id":"g1","scope":"openid https://mail.google.com/ https://www.googleapis.com/auth/drive"}],"uses":["drive","files","mail","sync"],"provider_name":"Google"}"#);
        assert_eq!(public(&json!({"kind": "mail", "caldav_url": "u"}))["uses"], json!(["mail", "calendar"]));
        assert_eq!(public(&json!({"kind": "microsoft", "grants": [{}]}))["uses"], json!(["calendar", "contacts", "drive", "files", "mail"]));
        assert_eq!(label_for(&json!({"kind": "nextcloud", "server": "s"})), "Nextcloud account: s");
        assert_eq!(label_for(&json!({"kind": "yahoo", "email": "e"})), "Yahoo account: e");
    }

    #[test]
    fn autoconfig() {
        let xml = r#"<clientConfig version="1.1"><emailProvider id="x">
          <incomingServer type="pop3"><hostname>pop.x.org</hostname><port>995</port><username>%EMAILLOCALPART%</username></incomingServer>
          <incomingServer type="imap"><hostname>imap.x.org</hostname><port>993</port><username>%EMAILADDRESS%</username></incomingServer>
          <outgoingServer type="smtp"><hostname>smtp.x.org</hostname><port>587</port></outgoingServer>
        </emailProvider></clientConfig>"#;
        assert_eq!(parse_autoconfig(xml).unwrap().to_string(),
                   r#"{"incoming":"pop","imap":["pop.x.org",995],"username":"local","smtp":["smtp.x.org",587],"ok":true}"#);
        assert!(parse_autoconfig("<clientConfig/>").is_none());
        assert_eq!(imap_quote(r#"a"b\c"#), r#""a\"b\\c""#);
    }

    #[test]
    fn python_json_file() {
        assert_eq!(py_json_pretty(&json!({"a": [1, "ü"], "b": {}})), "{\n  \"a\": [\n    1,\n    \"\\u00fc\"\n  ],\n  \"b\": {}\n}");
    }
}
