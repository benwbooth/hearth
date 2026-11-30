//! What the AI hub's modules share: Python-compatible JSON text (the
//! shell, saved prompt names and apps saw Python's json.dumps), reading
//! files that may be gone, subprocesses with a time limit, HTTP, and a few
//! accessors for JSON objects (most of the hub's data goes to the shell as
//! JSON as it is, so it stays JSON).

use serde_json::{Map, Value};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// A regex compiled once.
#[macro_export]
macro_rules! re {
    ($p:expr) => {{
        static R: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
        R.get_or_init(|| regex::Regex::new($p).unwrap())
    }};
}

pub fn now() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

pub fn home() -> String {
    hearth_common::home().to_string_lossy().into_owned()
}

pub fn log(msg: &str) {
    eprintln!("hearth-ai: {msg}");
}

/// "1.5 GB": B and KB whole, the rest to one decimal.
pub fn human_bytes(n: f64) -> String {
    let mut n = n;
    for unit in ["B", "KB", "MB", "GB", "TB"] {
        if n < 1024.0 || unit == "TB" {
            return if unit == "B" || unit == "KB" { format!("{} {unit}", py_round_half_even(n) as i64) }
                   else { format!("{:.1} {unit}", n) };
        }
        n /= 1024.0;
    }
    unreachable!()
}

/// Python's round(): halves to even.
pub fn py_round_half_even(x: f64) -> f64 {
    x.round_ties_even()
}

/// round(x, 1) as a float.
pub fn round1(x: f64) -> f64 {
    (x * 10.0).round_ties_even() / 10.0
}

/// A file's text, "" when it can't be read.
pub fn read(path: impl AsRef<Path>) -> String {
    match std::fs::read(path) {
        Ok(b) => String::from_utf8_lossy(&b).into_owned(),
        Err(_) => String::new(),
    }
}

pub fn read_json(path: impl AsRef<Path>) -> Option<Value> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

pub fn expanduser(p: &str) -> String {
    if p == "~" { return home(); }
    if let Some(rest) = p.strip_prefix("~/") { return format!("{}/{}", home(), rest); }
    p.to_string()
}

/// os.path.realpath: symlinks resolved as far as they exist.
pub fn realpath(p: &str) -> String {
    if p.is_empty() {
        return std::env::current_dir().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
    }
    if let Ok(c) = std::fs::canonicalize(p) { return c.to_string_lossy().into_owned(); }
    // The longest existing prefix, resolved, plus the rest.
    let path = Path::new(p);
    let abs: PathBuf = if path.is_absolute() { path.into() } else {
        std::env::current_dir().unwrap_or_default().join(path)
    };
    let mut parts: Vec<&std::ffi::OsStr> = Vec::new();
    let mut cur = abs.as_path();
    loop {
        if let Ok(c) = std::fs::canonicalize(cur) {
            let mut out = c;
            for x in parts.iter().rev() { out.push(x); }
            return normalize(&out.to_string_lossy());
        }
        match (cur.parent(), cur.file_name()) {
            (Some(par), Some(name)) => { parts.push(name); cur = par; }
            _ => return normalize(&abs.to_string_lossy()),
        }
    }
}

/// os.path.normpath for absolute paths.
fn normalize(p: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    for c in p.split('/') {
        match c {
            "" | "." => {}
            ".." => { out.pop(); }
            x => out.push(x),
        }
    }
    format!("/{}", out.join("/"))
}

pub fn dirname(p: &str) -> String {
    match p.rfind('/') {
        None => String::new(),
        Some(i) => {
            let head = &p[..i + 1];
            let t = head.trim_end_matches('/');
            if t.is_empty() { head.to_string() } else { t.to_string() }
        }
    }
}

pub fn basename(p: &str) -> String {
    p.rsplit('/').next().unwrap_or("").to_string()
}

/// os.path.splitext(name)[0] of a basename-ish string (a leading dot is
/// not an extension).
pub fn stem(p: &str) -> String {
    let base_start = p.rfind('/').map(|i| i + 1).unwrap_or(0);
    let base = &p[base_start..];
    let lead = base.len() - base.trim_start_matches('.').len();
    match base[lead..].rfind('.') {
        Some(i) => p[..base_start + lead + i].to_string(),
        None => p.to_string(),
    }
}

pub fn join(a: &str, b: &str) -> String {
    if b.starts_with('/') { return b.into(); }
    if a.is_empty() { return b.into(); }
    if a.ends_with('/') { format!("{a}{b}") } else { format!("{a}/{b}") }
}

pub fn is_dir(p: &str) -> bool { Path::new(p).is_dir() }
pub fn is_file(p: &str) -> bool { Path::new(p).is_file() }
pub fn exists(p: &str) -> bool { Path::new(p).exists() }

pub fn file_size(p: &str) -> Option<u64> {
    std::fs::metadata(p).ok().map(|m| m.len())
}

pub fn mtime(p: &str) -> Option<f64> {
    let m = std::fs::metadata(p).ok()?;
    let t = m.modified().ok()?;
    Some(t.duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0))
}

/// os.access(path, X_OK)
pub fn executable(p: &str) -> bool {
    let Ok(c) = std::ffi::CString::new(p) else { return false };
    unsafe { libc::access(c.as_ptr(), libc::X_OK) == 0 }
}

pub fn readlink(p: &str) -> Option<String> {
    std::fs::read_link(p).ok().map(|x| x.to_string_lossy().into_owned())
}

/// shutil.which
pub fn which(name: &str) -> Option<String> {
    if name.contains('/') {
        return if executable(name) && is_file(name) { Some(name.into()) } else { None };
    }
    let path = std::env::var("PATH").unwrap_or_default();
    for d in path.split(':').filter(|d| !d.is_empty()) {
        let c = format!("{d}/{name}");
        if is_file(&c) && executable(&c) { return Some(c); }
    }
    None
}

/// Entries of a directory, sorted (names only).
pub fn listdir(d: &str) -> Vec<String> {
    let mut v: Vec<String> = match std::fs::read_dir(d) {
        Ok(rd) => rd.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().into_owned()).collect(),
        Err(_) => Vec::new(),
    };
    v.sort();
    v
}

/// glob's `d/**/*<suffix>` (recursive, hidden names skipped as glob does,
/// symlinked folders followed once).
pub fn walk_files(d: &str, pred: &dyn Fn(&str) -> bool) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    fn go(d: &str, pred: &dyn Fn(&str) -> bool, out: &mut Vec<String>,
          seen: &mut std::collections::HashSet<PathBuf>, depth: usize) {
        if depth > 24 { return; }
        if let Ok(c) = std::fs::canonicalize(d) {
            if !seen.insert(c) { return; }
        }
        for name in listdir(d) {
            if name.starts_with('.') { continue; }
            let p = join(d, &name);
            let md = std::fs::metadata(&p);
            match md {
                Ok(m) if m.is_dir() => go(&p, pred, out, seen, depth + 1),
                Ok(_) => if pred(&name) { out.push(p) },
                Err(_) => {}
            }
        }
    }
    go(d, pred, &mut out, &mut seen, 0);
    out
}

/// Names in `d` matching a simple `*`-glob pattern (hidden ones only when
/// the pattern starts with a dot).
pub fn glob_names(d: &str, pat: &str) -> Vec<String> {
    let rx = regex::Regex::new(&glob_to_regex(pat)).unwrap();
    listdir(d).into_iter()
        .filter(|n| (pat.starts_with('.') || !n.starts_with('.')) && rx.is_match(n))
        .map(|n| join(d, &n)).collect()
}

fn glob_to_regex(pat: &str) -> String {
    let mut s = String::from("^");
    for c in pat.chars() {
        match c {
            '*' => s.push_str(".*"),
            '?' => s.push('.'),
            c => s.push_str(&regex::escape(&c.to_string())),
        }
    }
    s.push('$');
    s
}

/// A path glob whose parts may hold `*` (no `**`).
pub fn glob(pattern: &str) -> Vec<String> {
    let abs = pattern.starts_with('/');
    let parts: Vec<&str> = pattern.split('/').filter(|p| !p.is_empty()).collect();
    let mut cur: Vec<String> = vec![if abs { "/".into() } else { ".".into() }];
    for (i, part) in parts.iter().enumerate() {
        let last = i + 1 == parts.len();
        let mut next = Vec::new();
        for base in &cur {
            if part.contains('*') || part.contains('?') {
                for p in glob_names(base, part) {
                    if last || is_dir(&p) { next.push(p); }
                }
            } else {
                let p = if base == "/" { format!("/{part}") } else { join(base, part) };
                if exists(&p) || std::fs::symlink_metadata(&p).is_ok() { next.push(p); }
            }
        }
        cur = next;
    }
    if !abs { cur = cur.into_iter().map(|p| p.trim_start_matches("./").to_string()).collect(); }
    cur
}

// --- subprocesses -------------------------------------------------------------

pub struct Run {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
    pub timed_out: bool,
}

pub struct Opts<'a> {
    pub timeout: f64,
    pub cwd: Option<&'a str>,
    pub new_session: bool,
}

impl Default for Opts<'_> {
    fn default() -> Self { Opts { timeout: 30.0, cwd: None, new_session: false } }
}

/// subprocess.run(capture_output=True, stdin=DEVNULL, timeout=...): on
/// timeout the process is killed and what it printed so far comes back
/// with timed_out set. Err only when it can't start.
pub fn run_opts(argv: &[String], o: Opts) -> std::io::Result<Run> {
    let mut cmd = Command::new(&argv[0]);
    cmd.args(&argv[1..]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    if let Some(c) = o.cwd { cmd.current_dir(c); }
    if o.new_session { new_session(&mut cmd); }
    let mut child = cmd.spawn()?;
    let mut so = child.stdout.take().unwrap();
    let mut se = child.stderr.take().unwrap();
    let t1 = std::thread::spawn(move || { let mut b = Vec::new(); let _ = so.read_to_end(&mut b); b });
    let t2 = std::thread::spawn(move || { let mut b = Vec::new(); let _ = se.read_to_end(&mut b); b });
    let deadline = Instant::now() + Duration::from_secs_f64(o.timeout.max(0.0));
    let mut timed_out = false;
    let status = loop {
        match child.try_wait()? {
            Some(s) => break s,
            None if Instant::now() >= deadline => {
                timed_out = true;
                let _ = child.kill();
                break child.wait()?;
            }
            None => std::thread::sleep(Duration::from_millis(10)),
        }
    };
    // A grandchild that kept the pipes open must not hold us past the end.
    let out = join_for(t1, Duration::from_secs(2));
    let err = join_for(t2, Duration::from_secs(2));
    Ok(Run { code: status.code().unwrap_or(-1), stdout: String::from_utf8_lossy(&out).into_owned(),
             stderr: String::from_utf8_lossy(&err).into_owned(), timed_out })
}

fn join_for(t: std::thread::JoinHandle<Vec<u8>>, d: Duration) -> Vec<u8> {
    let end = Instant::now() + d;
    while !t.is_finished() && Instant::now() < end { std::thread::sleep(Duration::from_millis(5)); }
    if t.is_finished() { t.join().unwrap_or_default() } else { Vec::new() }
}

pub fn run(argv: &[&str], timeout: f64) -> std::io::Result<Run> {
    let v: Vec<String> = argv.iter().map(|s| s.to_string()).collect();
    run_opts(&v, Opts { timeout, ..Default::default() })
}

/// The output of a command, "" when it fails to start or times out.
pub fn output(argv: &[&str], timeout: f64) -> String {
    match run(argv, timeout) { Ok(r) if !r.timed_out => r.stdout, _ => String::new() }
}

/// start_new_session=True
pub fn new_session(cmd: &mut Command) {
    use std::os::unix::process::CommandExt;
    unsafe { cmd.pre_exec(|| { libc::setsid(); Ok(()) }); }
}

/// Popen(argv, stdout=DEVNULL, stderr=DEVNULL, start_new_session=...),
/// not waited for (reaped in the background).
pub fn spawn_detached(argv: &[&str], session: bool) -> std::io::Result<()> {
    let mut cmd = Command::new(argv[0]);
    cmd.args(&argv[1..]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    if session { new_session(&mut cmd); }
    let mut child = cmd.spawn()?;
    std::thread::spawn(move || { let _ = child.wait(); });
    Ok(())
}

pub fn kill(pid: i64, sig: i32) -> std::io::Result<()> {
    if unsafe { libc::kill(pid as libc::pid_t, sig) } == 0 { Ok(()) } else { Err(std::io::Error::last_os_error()) }
}

/// The last non-empty line of a text, or `fallback`.
pub fn last_line(text: &str, fallback: &str) -> String {
    text.trim().lines().last().map(|s| s.to_string()).filter(|s| !s.is_empty()).unwrap_or_else(|| fallback.into())
}

// --- HTTP ---------------------------------------------------------------------

/// Python's urllib.error.URLError (a refused connection, a timeout, an
/// HTTP error status) vs. an answer that isn't JSON (ValueError): callers
/// word them differently.
#[derive(Debug)]
pub enum HttpError {
    Unreachable(String),
    Status(u16, String, Vec<u8>),
    BadJson(String),
}

impl std::fmt::Display for HttpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            HttpError::Unreachable(r) => write!(f, "<urlopen error {r}>"),
            HttpError::Status(c, r, _) => write!(f, "HTTP Error {c}: {r}"),
            HttpError::BadJson(r) => write!(f, "{r}"),
        }
    }
}
impl std::error::Error for HttpError {}

impl HttpError {
    /// URLError.reason
    pub fn reason(&self) -> String {
        match self {
            HttpError::Unreachable(r) => r.clone(),
            HttpError::Status(_, r, _) => r.clone(),
            HttpError::BadJson(r) => r.clone(),
        }
    }
    pub fn is_url_error(&self) -> bool { !matches!(self, HttpError::BadJson(_)) }
}

pub fn agent(timeout: Option<f64>, local: bool) -> ureq::Agent {
    let mut b = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .user_agent("hearth-ai");
    if let Some(t) = timeout {
        b = b.timeout_global(Some(Duration::from_secs_f64(t)));
    } else {
        b = b.timeout_connect(Some(Duration::from_secs(30))).timeout_recv_response(Some(Duration::from_secs(600)));
    }
    if local { b = b.proxy(None); }
    b.build().into()
}

fn is_local(url: &str) -> bool {
    url.starts_with("http://127.0.0.1") || url.starts_with("http://localhost") || url.starts_with("http://[::1]")
}

fn reason_of(e: &ureq::Error) -> String {
    match e {
        ureq::Error::Io(io) => {
            let code = io.raw_os_error().map(|c| format!("[Errno {c}] ")).unwrap_or_default();
            let mut s = io.to_string();
            if let Some(i) = s.find(" (os error") { s.truncate(i); }
            format!("{code}{s}")
        }
        ureq::Error::Timeout(_) => "timed out".into(),
        ureq::Error::ConnectionFailed => "[Errno 111] Connection refused".into(),
        other => other.to_string(),
    }
}

pub fn reason_phrase(code: u16) -> &'static str {
    match code {
        200 => "OK", 201 => "Created", 204 => "No Content", 400 => "Bad Request", 401 => "Unauthorized",
        403 => "Forbidden", 404 => "Not Found", 405 => "Method Not Allowed", 408 => "Request Timeout",
        409 => "Conflict", 413 => "Payload Too Large", 422 => "Unprocessable Entity", 429 => "Too Many Requests",
        500 => "Internal Server Error", 501 => "Not Implemented", 502 => "Bad Gateway",
        503 => "Service Unavailable", 504 => "Gateway Timeout", _ => "",
    }
}

/// One request; the body as bytes. A status >= 400 is an error (urllib's
/// HTTPError) carrying the body.
pub fn request(method: &str, url: &str, body: Option<&[u8]>, headers: &[(&str, &str)], timeout: Option<f64>)
    -> Result<Vec<u8>, HttpError> {
    let mut resp = send(method, url, body, headers, timeout)?;
    let status = resp.status().as_u16();
    let bytes = resp.body_mut().with_config().limit(u64::MAX).read_to_vec()
        .map_err(|e| HttpError::Unreachable(reason_of(&e)))?;
    if status >= 400 {
        return Err(HttpError::Status(status, reason_phrase(status).into(), bytes));
    }
    Ok(bytes)
}

/// The response itself (any status), for streaming.
pub fn send(method: &str, url: &str, body: Option<&[u8]>, headers: &[(&str, &str)], timeout: Option<f64>)
    -> Result<ureq::http::Response<ureq::Body>, HttpError> {
    let ag = agent(timeout, is_local(url));
    let res = match (method, body) {
        ("GET", _) | ("HEAD", _) => {
            let mut r = if method == "GET" { ag.get(url) } else { ag.head(url) };
            for (k, v) in headers { r = r.header(*k, *v); }
            r.call()
        }
        ("DELETE", b) => {
            let mut r = ag.delete(url);
            for (k, v) in headers { r = r.header(*k, *v); }
            match b { Some(b) => r.force_send_body().send(b), None => r.call() }
        }
        (_, b) => {
            let mut r = if method == "PUT" { ag.put(url) } else { ag.post(url) };
            for (k, v) in headers { r = r.header(*k, *v); }
            r.send(b.unwrap_or(b""))
        }
    };
    res.map_err(|e| HttpError::Unreachable(reason_of(&e)))
}

/// hearth-ai's http(): JSON in, JSON out; {} for an empty answer.
pub fn http(url: &str, body: Option<&Value>, timeout: f64, method: Option<&str>) -> Result<Value, HttpError> {
    let data = body.map(|b| dumps(b, &PY).into_bytes());
    let m = method.unwrap_or(if data.is_some() { "POST" } else { "GET" });
    // A real User-Agent: Magnitude answers Python's default with 503.
    let raw = request(m, url, data.as_deref(), &[("Content-Type", "application/json")], Some(timeout))?;
    let text = String::from_utf8_lossy(&raw);
    if text.trim().is_empty() { return Ok(Value::Object(Map::new())); }
    serde_json::from_str(&text).map_err(|e| HttpError::BadJson(e.to_string()))
}

/// The runtimes' get(): parsed JSON, or Null when it isn't JSON.
pub fn get_json(url: &str, timeout: f64, headers: &[(&str, &str)]) -> Result<Value, HttpError> {
    let mut h = vec![("Accept", "application/json")];
    h.extend_from_slice(headers);
    let raw = request("GET", url, None, &h, Some(timeout))?;
    let text = String::from_utf8_lossy(&raw);
    Ok(serde_json::from_str(if text.is_empty() { "null" } else { &text }).unwrap_or(Value::Null))
}

pub fn post_json(url: &str, body: &Value, timeout: f64, headers: &[(&str, &str)]) -> Result<Value, HttpError> {
    let mut h = vec![("Accept", "application/json"), ("Content-Type", "application/json")];
    h.extend_from_slice(headers);
    let raw = request("POST", url, Some(dumps(body, &PY).as_bytes()), &h, Some(timeout))?;
    let text = String::from_utf8_lossy(&raw);
    Ok(serde_json::from_str(if text.is_empty() { "null" } else { &text }).unwrap_or(Value::Null))
}

// --- JSON as Python wrote it ----------------------------------------------------

pub struct Dumps {
    pub item: &'static str,
    pub key: &'static str,
    pub ascii: bool,
    pub sort: bool,
    pub indent: Option<usize>,
}

/// json.dumps(obj)
pub const PY: Dumps = Dumps { item: ", ", key: ": ", ascii: true, sort: false, indent: None };
/// json.dumps(obj, separators=(",", ":"))
pub const COMPACT: Dumps = Dumps { item: ",", key: ":", ascii: true, sort: false, indent: None };
/// json.dumps(obj, separators=(",", ":"), ensure_ascii=False)
pub const COMPACT_UTF8: Dumps = Dumps { item: ",", key: ":", ascii: false, sort: false, indent: None };
/// json.dumps(obj, sort_keys=True)
pub const SORTED: Dumps = Dumps { item: ", ", key: ": ", ascii: true, sort: true, indent: None };

pub fn dumps(v: &Value, o: &Dumps) -> String {
    let mut s = String::new();
    write_value(&mut s, v, o, 0);
    s
}

fn write_value(s: &mut String, v: &Value, o: &Dumps, level: usize) {
    match v {
        Value::Null => s.push_str("null"),
        Value::Bool(b) => s.push_str(if *b { "true" } else { "false" }),
        Value::Number(n) => {
            if let Some(f) = n.as_f64().filter(|_| n.is_f64()) { s.push_str(&py_float(f)); } else { s.push_str(&n.to_string()); }
        }
        Value::String(x) => write_str(s, x, o.ascii),
        Value::Array(a) => {
            if a.is_empty() { s.push_str("[]"); return; }
            s.push('[');
            for (i, x) in a.iter().enumerate() {
                if i > 0 { s.push_str(if o.indent.is_some() { "," } else { o.item }); }
                newline(s, o, level + 1);
                write_value(s, x, o, level + 1);
            }
            newline(s, o, level);
            s.push(']');
        }
        Value::Object(m) => {
            if m.is_empty() { s.push_str("{}"); return; }
            s.push('{');
            let mut keys: Vec<&String> = m.keys().collect();
            if o.sort { keys.sort(); }
            for (i, k) in keys.iter().enumerate() {
                if i > 0 { s.push_str(if o.indent.is_some() { "," } else { o.item }); }
                newline(s, o, level + 1);
                write_str(s, k, o.ascii);
                s.push_str(o.key);
                write_value(s, &m[*k], o, level + 1);
            }
            newline(s, o, level);
            s.push('}');
        }
    }
}

fn newline(s: &mut String, o: &Dumps, level: usize) {
    if let Some(n) = o.indent {
        s.push('\n');
        for _ in 0..n * level { s.push(' '); }
    }
}

fn py_float(f: f64) -> String {
    if f.is_finite() && f == f.trunc() && f.abs() < 1e16 {
        return format!("{f:.1}");
    }
    let r = format!("{f}");
    // Python writes exponents as e+NN / e-NN.
    if let Some(i) = r.find('e') {
        let (m, e) = r.split_at(i);
        let e = &e[1..];
        let (sign, digits) = if let Some(d) = e.strip_prefix('-') { ("-", d) } else { ("+", e) };
        return format!("{m}e{sign}{digits:0>2}");
    }
    r
}

fn write_str(s: &mut String, x: &str, ascii: bool) {
    s.push('"');
    for c in x.chars() {
        match c {
            '"' => s.push_str("\\\""),
            '\\' => s.push_str("\\\\"),
            '\n' => s.push_str("\\n"),
            '\r' => s.push_str("\\r"),
            '\t' => s.push_str("\\t"),
            '\u{8}' => s.push_str("\\b"),
            '\u{c}' => s.push_str("\\f"),
            c if (c as u32) < 0x20 => s.push_str(&format!("\\u{:04x}", c as u32)),
            c if ascii && (c as u32) > 0x7e && (c as u32) != 0x7f => {
                let mut buf = [0u16; 2];
                for u in c.encode_utf16(&mut buf) { s.push_str(&format!("\\u{:04x}", u)); }
            }
            c => s.push(c),
        }
    }
    s.push('"');
}

/// The hub's stdout: one JSON line per event, as Python's emit wrote it.
static OUT: OnceLock<std::sync::Mutex<()>> = OnceLock::new();

pub fn emit(v: &Value) {
    let _g = OUT.get_or_init(|| std::sync::Mutex::new(())).lock().unwrap_or_else(|e| e.into_inner());
    let line = dumps(v, &COMPACT);
    let mut out = std::io::stdout().lock();
    if writeln!(out, "{line}").and_then(|_| out.flush()).is_err() {
        std::process::exit(0);
    }
}

// --- reading JSON objects ---------------------------------------------------------

/// dict.get(key) with Python's loose types, for JSON objects.
pub trait J {
    fn g(&self, k: &str) -> &Value;
    /// str value or ""
    fn s(&self, k: &str) -> &str;
    fn i(&self, k: &str) -> i64;
    fn f(&self, k: &str) -> f64;
    /// truthiness of the value
    fn t(&self, k: &str) -> bool;
    fn arr(&self, k: &str) -> &[Value];
    fn has(&self, k: &str) -> bool;
}

static NULL: Value = Value::Null;

impl J for Value {
    fn g(&self, k: &str) -> &Value { self.get(k).unwrap_or(&NULL) }
    fn s(&self, k: &str) -> &str { self.g(k).as_str().unwrap_or("") }
    fn i(&self, k: &str) -> i64 { num_i(self.g(k)) }
    fn f(&self, k: &str) -> f64 { num_f(self.g(k)) }
    fn t(&self, k: &str) -> bool { truthy(self.g(k)) }
    fn arr(&self, k: &str) -> &[Value] { self.g(k).as_array().map(|v| v.as_slice()).unwrap_or(&[]) }
    fn has(&self, k: &str) -> bool { self.get(k).is_some() }
}

pub fn num_i(v: &Value) -> i64 {
    match v {
        Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)).unwrap_or(0),
        Value::Bool(b) => *b as i64,
        Value::String(s) => s.trim().parse::<i64>().or_else(|_| s.trim().parse::<f64>().map(|f| f as i64)).unwrap_or(0),
        _ => 0,
    }
}

pub fn num_f(v: &Value) -> f64 {
    match v {
        Value::Number(n) => n.as_f64().unwrap_or(0.0),
        Value::Bool(b) => *b as i64 as f64,
        Value::String(s) => s.trim().parse::<f64>().unwrap_or(0.0),
        _ => 0.0,
    }
}

pub fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().map(|f| f != 0.0).unwrap_or(true),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(m) => !m.is_empty(),
    }
}

/// A Python-ish str() of a JSON value for messages.
pub fn py_str(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => "None".into(),
        Value::Bool(b) => if *b { "True".into() } else { "False".into() },
        other => other.to_string(),
    }
}

/// Set a key on a JSON object (in place, keeping its position when present).
pub fn set(v: &mut Value, k: &str, x: impl Into<Value>) {
    if let Value::Object(m) = v { m.insert(k.to_string(), x.into()); }
}

pub fn obj() -> Value { Value::Object(Map::new()) }

/// A float that prints like Python's.
pub fn fl(x: f64) -> Value {
    serde_json::Number::from_f64(x).map(Value::Number).unwrap_or(Value::Null)
}

/// Random URL-safe text (secrets.token_urlsafe(n)).
pub fn token_urlsafe(n: usize) -> String {
    let mut buf = vec![0u8; n];
    if let Ok(mut f) = std::fs::File::open("/dev/urandom") { let _ = f.read_exact(&mut buf); }
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut s = String::new();
    for ch in buf.chunks(3) {
        let b = [ch[0], *ch.get(1).unwrap_or(&0), *ch.get(2).unwrap_or(&0)];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        let out = [A[(n >> 18) as usize & 63], A[(n >> 12) as usize & 63], A[(n >> 6) as usize & 63], A[n as usize & 63]];
        let take = ch.len() + 1;
        s.push_str(std::str::from_utf8(&out[..take]).unwrap());
    }
    s
}

/// str.split(None, maxsplit)
pub fn split_ws_max(s: &str, max: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = s.trim_start();
    while !rest.is_empty() {
        if out.len() == max { out.push(rest.to_string()); break; }
        match rest.find(char::is_whitespace) {
            Some(i) => { out.push(rest[..i].to_string()); rest = rest[i..].trim_start(); }
            None => { out.push(rest.to_string()); break; }
        }
    }
    out
}

/// urllib.parse.quote(s, safe="/")
pub fn quote(s: &str, safe: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        let c = b as char;
        if c.is_ascii_alphanumeric() || "_.-~".contains(c) || safe.contains(c) { out.push(c); }
        else { out.push_str(&format!("%{:02X}", b)); }
    }
    out
}

/// urllib.parse.urlencode of (key, value) pairs (quote_plus).
pub fn urlencode(pairs: &[(&str, &str)]) -> String {
    pairs.iter().map(|(k, v)| format!("{}={}", quote(k, "").replace("%20", "+"), quote(v, " ").replace(' ', "+")))
        .collect::<Vec<_>>().join("&")
}

/// time.strftime with the local zone.
pub fn strftime(fmt: &str, t: f64) -> String {
    use chrono::{Local, TimeZone};
    let dt = Local.timestamp_opt(t as i64, 0).single().unwrap_or_else(Local::now);
    dt.format(fmt).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn human() {
        assert_eq!(human_bytes(0.0), "0 B");
        assert_eq!(human_bytes(1023.0), "1023 B");
        assert_eq!(human_bytes(2048.0), "2 KB");
        assert_eq!(human_bytes(1536.0 * 1024.0), "1.5 MB");
        assert_eq!(human_bytes(20.0 * (1u64 << 30) as f64), "20.0 GB");
    }

    #[test]
    fn py_dumps() {
        let v = json!({"a": 1, "b": [1.0, "é…", null], "c": {}});
        let esc = format!("{}u00e9{}u2026", '\\', '\\');
        assert_eq!(dumps(&v, &COMPACT), format!(r#"{{"a":1,"b":[1.0,"{esc}",null],"c":{{}}}}"#));
        assert_eq!(dumps(&v, &PY), format!(r#"{{"a": 1, "b": [1.0, "{esc}", null], "c": {{}}}}"#));
        assert_eq!(dumps(&json!({"b": 1, "a": "x\n"}), &SORTED), r#"{"a": "x\n", "b": 1}"#);
        assert_eq!(dumps(&json!({"a": [1]}), &Dumps { indent: Some(1), ..PY }), "{\n \"a\": [\n  1\n ]\n}");
        assert_eq!(dumps(&json!("\u{1f600}"), &COMPACT), format!("\"{}ud83d{}ude00\"", '\\', '\\'));
        assert_eq!(dumps(&fl(5.0), &COMPACT), "5.0");
        assert_eq!(dumps(&fl(0.25), &COMPACT), "0.25");
    }

    #[test]
    fn paths() {
        assert_eq!(stem("/a/b/model.Q4.gguf"), "/a/b/model.Q4");
        assert_eq!(stem(".hidden"), ".hidden");
        assert_eq!(dirname("/a/b/c"), "/a/b");
        assert_eq!(dirname("/a"), "/");
        assert_eq!(basename("/a/b/c.gguf"), "c.gguf");
        assert_eq!(split_ws_max("  a  b c d e f g", 5), vec!["a", "b", "c", "d", "e", "f g"]);
        assert_eq!(quote("Org/Name x", "/"), "Org/Name%20x");
        assert_eq!(token_urlsafe(32).len(), 43);
    }
}
