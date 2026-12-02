//! hearth-search: the helper behind Search (shell/services/Search.qml,
//! README "Search").
//!
//! Runs next to the shell and answers queries as JSON lines, so the UI thread
//! never waits on the index, a subprocess or the network. Files come from
//! recoll (hearth-indexer keeps the index current; queried through its
//! `recollq` command), the calculator and unit conversions from
//! libqalculate's `qalc`, web suggestions (off by default) from DuckDuckGo's
//! suggestion endpoint.
//!
//!   stdin  {"id": 7, "q": "tax pdf", "web": false}          search
//!          {"id": 8, "cmd": "preview", "path": ..., "mime": ...}
//!          {"cmd": "status"}   {"cmd": "configure"}   {"cmd": "reindex"}
//!   stdout {"id": 7, "type": "files", "items": [...], "done": false}
//!          {"id": 7, "type": "calc", "items": [...]}
//!          {"id": 7, "type": "web", "items": [...]}
//!          {"id": 8, "type": "preview", "thumb": "/path.png", "text": "..."}
//!          {"type": "status", ...}
//!
//! A newer query makes older ones stop emitting. One-shot use (the voice
//! assistant, grove's search bar with "dir" = the folder searched):
//! hearth-search --once '{"q": "taxes", "kind": "pdf", "after": "2026-11-20", "dir": "/home/me/Documents"}'
//! Config: hearth-search --write-config (hearth-indexer runs it at start).
//! HEARTH_SEARCH_NO_SYSTEMD=1: never restart hearth-indexer (tests).

use base64::Engine;
use chrono::{Datelike, Duration as Days, Local, NaiveDate};
use hearth_common::{emit, json, Value};
use regex::Regex;
use std::io::BufRead;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const UNIT: &str = "hearth-indexer.service";
const DEFAULT_FOLDERS: &[&str] = &["~/Desktop", "~/Documents", "~/Downloads", "~/Pictures", "~/Music", "~/Videos"];
const DEFAULT_EXCLUDES: &[&str] = &["node_modules", ".git", "target", "__pycache__", ".venv", "result", ".direnv", ".cache"];

fn log(msg: &str) { eprintln!("hearth-search: {msg}"); }

fn settings_file() -> PathBuf { hearth_common::config_home().join("hearth/settings.json") }
fn confdir() -> PathBuf {
    hearth_common::env("RECOLL_CONFDIR").map(PathBuf::from)
        .unwrap_or_else(|| hearth_common::config_home().join("hearth/recoll"))
}
fn dbdir() -> PathBuf { hearth_common::cache_home().join("hearth/recoll/xapiandb") }
fn thumbs() -> PathBuf { hearth_common::cache_home().join("hearth/search-previews") }

// --- settings and recoll config --------------------------------------------

struct SearchSettings {
    folders: Vec<String>,
    exclude_names: Vec<String>,
    exclude_paths: Vec<String>,
    contents: bool,
    hidden: bool,
}

/// Python truthiness of a JSON value.
fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64() != Some(0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default()
}

fn search_settings() -> SearchSettings {
    let s = std::fs::read_to_string(settings_file()).ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| v.get("search").or_else(|| v.get("spotlight")).cloned())
        .filter(truthy)
        .unwrap_or(Value::Null);
    let list = |k: &str| s.get(k).filter(|v| truthy(v)).map(strings);
    let owned = |d: &[&str]| d.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    SearchSettings {
        folders: list("folders").unwrap_or_else(|| owned(DEFAULT_FOLDERS)),
        exclude_names: match s.get("excludeNames") {
            Some(v) if !v.is_null() => strings(v),
            _ => owned(DEFAULT_EXCLUDES),
        },
        exclude_paths: list("excludePaths").unwrap_or_default(),
        contents: s.get("contents").map(truthy).unwrap_or(true),
        hidden: s.get("hidden").map(truthy).unwrap_or(false),
    }
}

/// Python's os.path.abspath(os.path.expanduser(p)).
fn expand(p: &str) -> String {
    let home = hearth_common::home().to_string_lossy().into_owned();
    let p = if p == "~" {
        home
    } else if let Some(rest) = p.strip_prefix("~/") {
        format!("{}/{}", home.trim_end_matches('/'), rest)
    } else {
        p.to_string()
    };
    let abs = if p.starts_with('/') {
        p
    } else {
        let cwd = std::env::current_dir().map(|d| d.to_string_lossy().into_owned()).unwrap_or_else(|_| "/".into());
        format!("{cwd}/{p}")
    };
    normpath(&abs)
}

/// os.path.normpath for an absolute path.
fn normpath(p: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for c in p.split('/') {
        match c {
            "" | "." => {}
            ".." => { parts.pop(); }
            c => parts.push(c),
        }
    }
    format!("/{}", parts.join("/"))
}

/// recoll.conf lists are space separated; paths with spaces go in quotes.
fn conf_quote(p: &str) -> String {
    if p.contains(' ') { format!("\"{p}\"") } else { p.to_string() }
}

fn config_text(s: &SearchSettings) -> String {
    let home = hearth_common::home().to_string_lossy().into_owned();
    let db = dbdir().to_string_lossy().into_owned();
    // Folders that don't exist (no ~/Music yet) make recollindex complain.
    let mut folders: Vec<String> = s.folders.iter().map(|p| expand(p)).filter(|p| Path::new(p).is_dir()).collect();
    if folders.is_empty() { folders.push(home); }
    let mut skipped: Vec<String> = s.exclude_paths.iter().map(|p| expand(p)).collect();
    skipped.extend([expand("~/.cache"), expand("~/.local/share/Trash"), expand("~/.local/share/Steam"), db.clone()]);
    skipped.extend(["/nix", "/proc", "/sys", "/dev", "/run", "/tmp"].map(String::from));
    let mut names = s.exclude_names.clone();
    if !s.hidden { names.push(".*".into()); }
    let join = |v: &[String]| v.iter().map(|x| conf_quote(x)).collect::<Vec<_>>().join(" ");
    let mut lines = vec![
        "# Written by hearth (Settings > Search). Changes here are replaced.".to_string(),
        format!("topdirs = {}", join(&folders)),
        format!("skippedPaths = {}", join(&skipped)),
        format!("skippedNames+ = {}", join(&names)),
        format!("dbdir = {db}"),
        // Every file is findable by name, also those recoll can't read.
        "indexallfilenames = 1".into(),
        "usesystemfilecommand = 1".into(),
        // Low idle and peak cost: no spelling dictionary build, small flushes,
        // big text files capped.
        "noaspell = 1".into(),
        "loglevel = 1".into(),
        // Light on the machine (unlike Baloo): one indexing thread, small
        // write batches, and converters (pdftotext...) stopped after 20 s or
        // 300 MB so one odd file can't spin or bloat.
        "thrQSizes = -1 -1 -1".into(),
        "thrTCounts = 1 1 1".into(),
        "idxflushmb = 10".into(),
        "filtermaxseconds = 20".into(),
        "filtermaxmbytes = 300".into(),
        "textfilemaxmbs = 5".into(),
        "compressedfilemaxkbs = 20000".into(),
        "pdfocr = 0".into(),
        // Watching: apply changes every 2 s (default 30), so new files show
        // up in Search almost at once.
        "monixinterval = 2".into(),
        // inotify: wait a little before re-indexing a file that keeps changing.
        "mondelaypatterns = *.log:20 *.part:60 *.crdownload:60".into(),
    ];
    if !s.contents {
        // Names and metadata only.
        lines.push("indexedmimetypes = inode/directory".into());
        lines.push("excludedmimetypes = ".into());
    }
    lines.join("\n") + "\n"
}

/// Write recoll.conf from Settings > Search; true when it changed.
fn write_config() -> std::io::Result<bool> {
    let s = search_settings();
    let conf = confdir();
    std::fs::create_dir_all(&conf)?;
    std::fs::create_dir_all(dbdir())?;
    let text = config_text(&s);
    let path = conf.join("recoll.conf");
    if std::fs::read_to_string(&path).ok().as_deref() == Some(text.as_str()) {
        return Ok(false);
    }
    let tmp = conf.join("recoll.conf.tmp");
    std::fs::write(&tmp, &text)?;
    std::fs::rename(&tmp, &path)?;
    Ok(true)
}

fn systemctl(args: &[&str]) {
    if hearth_common::env("HEARTH_SEARCH_NO_SYSTEMD").is_some() { return; }
    let _ = hearth_common::run_timeout(Command::new("systemctl").arg("--user").args(args), Duration::from_secs(10));
}

fn status() -> Value {
    let mut indexer = "unknown".to_string();
    if let Ok(out) = hearth_common::run_timeout(
        Command::new("systemctl").args(["--user", "is-active", UNIT]), Duration::from_secs(5))
    {
        let s = String::from_utf8_lossy(&out).trim().to_string();
        indexer = if s.is_empty() { "inactive".into() } else { s };
    }
    let (mut phase, mut files, mut total, mut current) = (String::new(), 0i64, 0i64, String::new());
    // recollindex keeps its progress in idxstatus.txt (key = value).
    if let Ok(text) = std::fs::read_to_string(confdir().join("idxstatus.txt")) {
        let kv: std::collections::HashMap<&str, &str> = text.lines()
            .filter_map(|l| l.trim().split_once(" = ")).collect();
        let int = |k: &str| -> Option<i64> {
            match kv.get(k).map(|s| s.trim()) {
                None | Some("") => Some(0),
                Some(s) => s.parse().ok(),
            }
        };
        // Python reads them in this order and stops at the first bad number.
        if let Some(p) = int("phase") {
            phase = match p {
                0 => "idle", 1 => "indexing", 2 | 3 => "cleaning up", 4 => "indexing",
                5 => "saving", 6 => "checking", 7 => "done", _ => "indexing",
            }.into();
            if let Some(f) = int("filesdone") {
                files = f;
                if let Some(t) = int("totfiles") {
                    total = t;
                    current = kv.get("fn").map(|s| s.to_string()).unwrap_or_default();
                }
            }
        }
    }
    let db = dbdir();
    let has_index = db.is_dir() && std::fs::read_dir(&db).map(|mut d| d.next().is_some()).unwrap_or(false);
    let folders: Vec<String> = search_settings().folders.iter().map(|p| expand(p)).collect();
    json!({"type": "status", "indexer": indexer, "phase": phase, "files": files, "total": total,
           "current": current, "hasIndex": has_index, "folders": folders})
}

// --- recoll queries ----------------------------------------------------------

fn kinds(k: &str) -> Option<&'static [&'static str]> {
    Some(match k {
        "pdf" => &["mime:application/pdf"],
        "image" | "images" | "picture" | "photo" => &["mime:image/*"],
        "folder" | "folders" | "directory" => &["mime:inode/directory"],
        "music" | "audio" | "song" => &["mime:audio/*"],
        "video" | "movie" | "movies" => &["mime:video/*"],
        "text" | "document" | "documents" => &["rclcat:text"],
        "spreadsheet" => &["rclcat:spreadsheet"],
        "presentation" => &["rclcat:presentation"],
        _ => return None,
    })
}

fn kind_filters(k: &str) -> Vec<String> {
    let k = k.to_lowercase();
    match kinds(&k) {
        Some(f) => f.iter().map(|s| s.to_string()).collect(),
        None => vec![format!("ext:{k}")],
    }
}

/// 'today', 'yesterday', 'week', 'month', 'year', 'YYYY-MM-DD' -> (start, end) dates.
fn date_range(word: &str, today: NaiveDate) -> Option<(NaiveDate, NaiveDate)> {
    let w = word.to_lowercase();
    Some(match w.as_str() {
        "today" => (today, today),
        "yesterday" => { let y = today - Days::days(1); (y, y) }
        "week" | "thisweek" | "this-week" =>
            (today - Days::days(today.weekday().num_days_from_monday() as i64), today),
        "lastweek" | "last-week" => (today - Days::days(7), today),
        "month" | "thismonth" | "this-month" => (today.with_day(1)?, today),
        "year" | "thisyear" | "this-year" => (NaiveDate::from_ymd_opt(today.year(), 1, 1)?, today),
        _ => {
            let d = parse_iso_date(&w)?;
            (d, d)
        }
    })
}

/// date.fromisoformat: YYYY-MM-DD (also YYYYMMDD).
fn parse_iso_date(s: &str) -> Option<NaiveDate> {
    if !s.is_ascii() { return None; }
    let fmt = if s.len() == 10 { "%Y-%m-%d" } else if s.len() == 8 { "%Y%m%d" } else { return None };
    NaiveDate::parse_from_str(s, fmt).ok()
}

fn today() -> NaiveDate { Local::now().date_naive() }

static FILTER_TOK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^(kind|date|modified|created):(.+)$").unwrap());
static QUERY_JUNK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"[\\"():]"#).unwrap());

fn isalnum(w: &str) -> bool { !w.is_empty() && w.chars().all(char::is_alphanumeric) }

/// Search text -> (recoll query string, words for ranking).
///
/// kind:pdf / kind:image / kind:folder ..., date:today / date:yesterday /
/// date:2026-11-20 and modified:... narrow it; the last word is a prefix
/// (typing "tax" finds "taxes"); every word also matches file names.
fn build_query(text: &str, kind: Option<&str>, after: Option<&str>, before: Option<&str>,
               folder: Option<&str>, today: NaiveDate) -> (String, Vec<String>) {
    let mut words: Vec<String> = Vec::new();
    let mut filters: Vec<String> = Vec::new();
    for tok in text.split_whitespace() {
        if let Some(m) = FILTER_TOK.captures(tok) {
            let (key, val) = (m[1].to_lowercase(), &m[2]);
            if key == "kind" {
                filters.extend(kind_filters(val));
            } else if let Some((a, b)) = date_range(val, today) {
                filters.push(format!("date:{a}/{b}"));
            }
            continue;
        }
        let tok = QUERY_JUNK.replace_all(tok, " ");
        words.extend(tok.split_whitespace().map(String::from));
    }
    if let Some(k) = kind.filter(|k| !k.is_empty()) { filters.extend(kind_filters(k)); }
    let after = after.filter(|s| !s.is_empty());
    let before = before.filter(|s| !s.is_empty());
    if after.is_some() || before.is_some() {
        let a = after.unwrap_or("1970-01-01");
        let b = before.map(String::from).unwrap_or_else(|| today.to_string());
        filters.push(format!("date:{a}/{b}"));
    }
    if let Some(f) = folder.filter(|s| !s.is_empty()) {
        // Only below this folder (grove's search bar searches where you are).
        filters.push(format!("dir:\"{}\"", f.trim_end_matches('/').replace('"', "")));
    }
    let mut parts: Vec<String> = Vec::new();
    for (i, w) in words.iter().enumerate() {
        let last = i == words.len() - 1;
        let star = if last && w.chars().count() >= 2 && !w.ends_with('*') { "*" } else { "" };
        parts.push(if isalnum(w) || !star.is_empty() {
            format!("({w}{star} OR filename:{w}{star})")
        } else {
            format!("({w} OR filename:{w})")
        });
    }
    if parts.is_empty() && !filters.is_empty() && !filters.iter().any(|f| f.starts_with("mime:")) {
        parts.push("mime:*".into());
    }
    parts.extend(filters);
    let ranked = words.iter().map(|w| w.to_lowercase().trim_end_matches('*').to_string()).collect();
    (parts.join(" "), ranked)
}

fn kind_of(mime: &str) -> &'static str {
    if mime == "inode/directory" { return "folder"; }
    if mime.starts_with("image/") { return "image"; }
    if mime == "application/pdf" { return "pdf"; }
    if mime.starts_with("audio/") { return "music"; }
    if mime.starts_with("video/") { return "video"; }
    if mime.starts_with("text/") || mime.contains("document") || mime.contains("office") || mime.contains("opendocument") {
        return "document";
    }
    "other"
}

/// One result's fields, as recollq prints them (-F, base64 each).
const FIELDS: &[&str] = &["url", "ipath", "mtype", "mtime", "fmtime", "fbytes", "relevancyrating", "title"];

#[derive(Default, Debug)]
struct Doc {
    url: String, ipath: String, mtype: String, mtime: String, fmtime: String,
    fbytes: String, relevancyrating: String, title: String,
    abstract_: Option<String>,
}

/// A recollq -F line -> its fields; None for the header lines ("Recoll
/// query: ...", "N results").
fn parse_line(line: &str, with_abstract: bool) -> Option<Doc> {
    let n = FIELDS.len() + with_abstract as usize;
    let toks: Vec<&str> = line.trim_end_matches(['\n', '\r']).split(' ').collect();
    if toks.len() < n { return None; }
    let b64 = base64::engine::general_purpose::STANDARD;
    let mut vals = Vec::with_capacity(n);
    for t in &toks[..n] {
        let bytes = b64.decode(t).ok()?;
        vals.push(String::from_utf8_lossy(&bytes).into_owned());
    }
    // Only empty trailing tokens may follow.
    if toks[n..].iter().any(|t| !t.is_empty()) { return None; }
    let mut v = vals.into_iter();
    let mut next = || v.next().unwrap_or_default();
    Some(Doc {
        url: next(), ipath: next(), mtype: next(), mtime: next(), fmtime: next(),
        fbytes: next(), relevancyrating: next(), title: next(),
        abstract_: if with_abstract { Some(next()) } else { None },
    })
}

/// urllib.parse.unquote: %XX escapes, decoded as UTF-8 (bad bytes replaced).
fn unquote(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let (Some(h), Some(l)) = ((b[i + 1] as char).to_digit(16), (b[i + 2] as char).to_digit(16)) {
                out.push((h * 16 + l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// urllib.parse.quote (safe = "/").
fn quote(s: &str) -> String {
    let mut out = String::new();
    for &c in s.as_bytes() {
        if c.is_ascii_alphanumeric() || b"_.-~/".contains(&c) {
            out.push(c as char);
        } else {
            out.push_str(&format!("%{c:02X}"));
        }
    }
    out
}

/// Python's int(float(s)) / int(s), 0 when it isn't a number.
fn num(s: &str) -> f64 { s.trim().parse::<f64>().ok().filter(|f| f.is_finite()).unwrap_or(0.0) }

static PAGE_MARK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\[(?:L|P)\. \d+\]").unwrap());
static TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[^>]+>").unwrap());
static SPACES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").unwrap());
static ELLIPSIS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\.\.\.(\S)").unwrap());

fn snippet(ab: &str) -> String {
    // recollq joins the abstract's pieces with "..." where recoll's Python
    // module put "... ".
    let ab = ELLIPSIS.replace_all(ab, "... $1");
    let ab = PAGE_MARK.replace_all(&ab, " ");        // recoll's line/page markers
    let ab = TAG.replace_all(&ab, "");
    let ab = ab.replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&").replace("&quot;", "\"");
    SPACES.replace_all(&ab, " ").trim().chars().take(300).collect()
}

fn doc_item(doc: &Doc, words: &[String], want_snippet: bool, now: f64) -> Option<Value> {
    let path = unquote(doc.url.strip_prefix("file://")?);
    if !doc.ipath.is_empty() { return None; }  // inside an archive or mailbox: show the container
    let mime = doc.mtype.as_str();
    let trimmed = path.trim_end_matches('/');
    let name = match trimmed.rsplit_once('/') {
        Some((_, n)) if !n.is_empty() => n.to_string(),
        None if !trimmed.is_empty() => trimmed.to_string(),
        _ => path.clone(),
    };
    let mtime_s = if !doc.mtime.is_empty() { &doc.mtime } else { &doc.fmtime };
    let mtime = num(mtime_s).trunc() as i64;
    let size = num(&doc.fbytes).trunc() as i64;
    let rel: i64 = doc.relevancyrating.trim().trim_end_matches('%').trim().parse().unwrap_or(0);
    let lname = name.to_lowercase();
    // Search ranks names that start with what you typed first.
    let mut score = rel as f64;
    let mut is_float = false;
    if !words.is_empty() {
        if words.iter().all(|w| lname.contains(w.as_str())) { score += 60.0; }
        if lname.starts_with(words[0].as_str()) { score += 40.0; }
        if splitext(&lname) == words.join(" ") { score += 80.0; }
    }
    if mtime != 0 {
        let age_days = ((now - mtime as f64) / 86400.0).max(0.0);
        let bonus = 20.0 - age_days / 15.0;
        // Python's max(0, x) keeps the int 0 when x <= 0.
        if bonus > 0.0 { score += bonus; is_float = true; }
    }
    let dir = match path.rsplit_once('/') { Some(("", _)) => "/".to_string(), Some((d, _)) => d.to_string(), None => String::new() };
    let kind = kind_of(mime);
    let score_v = if is_float { json!((score * 10.0).round() / 10.0) } else { json!(score as i64) };
    let mut item = json!({
        "path": path, "name": name, "dir": dir, "mime": mime, "kind": kind,
        "mtime": mtime, "size": size, "title": doc.title, "score": score_v,
    });
    if want_snippet && (kind == "document" || kind == "pdf") {
        if let Some(ab) = &doc.abstract_ { item["snippet"] = json!(snippet(ab)); }
    }
    Some(item)
}

/// os.path.splitext(name)[0] for a bare name.
fn splitext(name: &str) -> &str {
    match name.rfind('.') {
        Some(i) if name[..i].chars().any(|c| c != '.') => &name[..i],
        _ => name,
    }
}

fn score_of(v: &Value) -> f64 { v["score"].as_f64().unwrap_or(0.0) }

/// Can the index be queried? (recollq installed, config and index there.)
fn have_index() -> bool {
    if hearth_common::which("recollq").is_none() || !confdir().join("recoll.conf").exists() { return false; }
    let db = dbdir();
    db.is_dir() && std::fs::read_dir(&db).map(|mut d| d.next().is_some()).unwrap_or(false)
}

/// recollq for results [first, first+count): the docs, or recoll's error.
fn recollq(qs: &str, first: usize, count: usize, with_abstract: bool) -> Result<Vec<Doc>, String> {
    let mut fields = FIELDS.join(" ");
    if with_abstract { fields.push_str(" abstract"); }
    let out = Command::new("recollq")
        .arg("-c").arg(confdir())
        .args(["-s", "english", "-n", &format!("{first}-{count}"), "-F", &fields, "--", qs])
        .stdin(std::process::Stdio::null())
        .output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        let line = err.lines().map(str::trim).filter(|l| !l.is_empty()).last().unwrap_or("recollq failed");
        return Err(line.to_string());
    }
    Ok(String::from_utf8_lossy(&out.stdout).lines().filter_map(|l| parse_line(l, with_abstract)).collect())
}

struct Searcher {
    latest: AtomicI64,
    db_lock: Mutex<()>,
}

struct FileQuery<'a> {
    text: &'a str, limit: usize, kind: Option<&'a str>, after: Option<&'a str>,
    before: Option<&'a str>, folder: Option<&'a str>, stream: bool,
}

impl Searcher {
    fn new() -> Self { Searcher { latest: AtomicI64::new(0), db_lock: Mutex::new(()) } }

    fn stale(&self, qid: i64) -> bool { qid != 0 && qid < self.latest.load(Ordering::SeqCst) }

    fn files(&self, qid: i64, q: FileQuery) -> Vec<Value> {
        let (qs, words) = build_query(q.text, q.kind, q.after, q.before, q.folder, today());
        if qs.is_empty() { return Vec::new(); }
        let mut results: Vec<Value> = Vec::new();
        {
            let _g = self.db_lock.lock().unwrap_or_else(|e| e.into_inner());
            if self.stale(qid) { return results; }
            if !have_index() {
                if q.stream { emit(&json!({"id": qid, "type": "files", "items": [], "done": true, "error": "noindex"})); }
                return results;
            }
            // Stream: a first small batch for the top of the list, then the
            // rest in chunks; stop as soon as a newer query arrives.
            let mut batch = 12;
            let mut offset = 0;
            let mut seen = std::collections::HashSet::new();
            let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0);
            while results.len() < q.limit {
                if self.stale(qid) { return results; }
                // Snippets for the first 20 results only (recollq makes
                // abstracts for every result it prints).
                let want_abstract = results.len() < 20;
                let docs = match recollq(&qs, offset, batch, want_abstract) {
                    Ok(d) => d,
                    Err(e) if offset == 0 => {
                        if q.stream { emit(&json!({"id": qid, "type": "files", "items": [], "done": true, "error": e})); }
                        return results;
                    }
                    Err(_) => Vec::new(),
                };
                if docs.is_empty() { break; }
                offset += docs.len();
                let mut chunk: Vec<Value> = Vec::new();
                for d in &docs {
                    let want = results.len() + chunk.len() < 20;
                    if let Some(it) = doc_item(d, &words, want, now) {
                        let p = it["path"].as_str().unwrap_or_default().to_string();
                        if seen.insert(p) { chunk.push(it); }
                    }
                }
                let got = docs.len();
                if q.stream && !chunk.is_empty() && !self.stale(qid) {
                    emit(&json!({"id": qid, "type": "files", "items": chunk, "done": false}));
                }
                results.extend(chunk);
                if got < batch { break; }
                batch = 24;
            }
        }
        if q.stream && !self.stale(qid) {
            emit(&json!({"id": qid, "type": "files", "items": [], "done": true, "count": results.len()}));
        }
        results
    }

    fn calc(&self, qid: i64, text: &str) {
        let Some(value) = calc_value(text) else { return };
        if self.stale(qid) { return; }
        let t = text.trim();
        let kind = if CONVERSION.is_match(t) { "conversion" } else { "calculator" };
        emit(&json!({"id": qid, "type": "calc", "items": [{"kind": kind, "expr": t, "result": value}]}));
    }

    fn web(&self, qid: i64, text: &str) {
        let t = text.trim();
        if t.chars().count() < 2 { return; }
        let url = format!("https://duckduckgo.com/ac/?type=list&q={}", quote(t));
        // Offline, blocked: no suggestions.
        let Some(data) = fetch_json(&url) else { return };
        let sugg: Vec<Value> = match &data {
            Value::Array(a) if a.len() > 1 => a[1].as_array().cloned().unwrap_or_default(),
            _ => Vec::new(),
        };
        if self.stale(qid) { return; }
        let items: Vec<Value> = sugg.into_iter().take(4).map(|s| json!({"text": s})).collect();
        emit(&json!({"id": qid, "type": "web", "items": items}));
    }

    fn preview(&self, qid: i64, path: &str, mime: &str) {
        emit(&preview(qid, path, mime));
    }
}

static CALC_HINT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b(pi|e|sqrt|sin|cos|tan|log)\b").unwrap());
static DIGIT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\d").unwrap());
static BARE_NUMBER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[\d\s.,-]+$").unwrap());
static SUBTRACTION: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\d\s*[-]\s*\d").unwrap());
static UNIT_WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+(?:in|as|->|→)\s+").unwrap());
static UNIT_TAIL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Za-z°$€£¥][\w°/^ ]*$").unwrap());
static PERCENT_OF: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(\d(?:\.\d+)?)\s*%\s+of\s+").unwrap());
static TEMP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(\d)\s*°?([FCfc])\b").unwrap());
static TO_TEMP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\bto\s+°?([FCfc])\s*$").unwrap());
static CONVERSION: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s(to|in|as|->)\s|→").unwrap());
static WS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").unwrap());

/// re.sub(r"\s+(?:in|as|->|→)\s+(?=<unit>$)", " to ", t): the regex crate
/// has no lookahead, so each candidate is checked by hand.
fn unit_words_to(t: &str) -> String {
    let mut out = String::new();
    let mut last = 0;
    let mut pos = 0;
    while pos <= t.len() {
        let Some(m) = UNIT_WORD.find_at(t, pos) else { break };
        if UNIT_TAIL.is_match(&t[m.end()..]) {
            out.push_str(&t[last..m.start()]);
            out.push_str(" to ");
            last = m.end();
            pos = m.end();
        } else {
            // Try again from the next character.
            pos = m.start() + t[m.start()..].chars().next().map(char::len_utf8).unwrap_or(1);
        }
    }
    out.push_str(&t[last..]);
    out
}

/// The qalc expression for what was typed, or None when there's nothing to compute.
fn calc_expr(text: &str) -> Option<String> {
    let t = text.trim();
    if t.is_empty() || (!DIGIT.is_match(t) && !CALC_HINT.is_match(t)) { return None; }
    if BARE_NUMBER.is_match(t) && !SUBTRACTION.is_match(t) { return None; }  // a bare number: nothing to compute
    // "100 usd in eur": qalc reads "in" as inches; Search means "to".
    let mut expr = unit_words_to(t);
    expr = PERCENT_OF.replace_all(&expr, "${1}% * ").into_owned();
    if expr != t || expr.contains(" to ") {
        // Temperatures: "72F to C" means degrees, not farads and coulombs.
        expr = TEMP.replace_all(&expr, |c: &regex::Captures| format!("{} °{}", &c[1], c[2].to_uppercase())).into_owned();
        expr = TO_TEMP.replace_all(&expr, |c: &regex::Captures| format!("to °{}", c[1].to_uppercase())).into_owned();
    }
    Some(expr)
}

fn calc_value(text: &str) -> Option<String> {
    let t = text.trim();
    let expr = calc_expr(text)?;
    hearth_common::which("qalc")?;
    let out = hearth_common::run_timeout(
        Command::new("qalc").args(["-t", "-defaults", "-s", "autocalc 0", "-s", "max_decimals 4", &expr]),
        Duration::from_secs(3)).ok()?;
    let out = String::from_utf8_lossy(&out);
    let value = out.trim().lines().last()?.trim().to_string();
    let norm = |s: &str| WS.replace_all(s, "").to_lowercase();
    if value.is_empty() || norm(&value) == norm(t) || value.to_lowercase().contains("error") || value.starts_with("warning") {
        return None;
    }
    Some(value)
}

fn fetch_json(url: &str) -> Option<Value> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(2)))
        .build().into();
    let mut r = agent.get(url).header("User-Agent", "hearth-search").call().ok()?;
    let body = r.body_mut().read_to_string().ok()?;
    serde_json::from_str(&body).ok()
}

fn sha1_hex(s: &str) -> String {
    use sha1::{Digest, Sha1};
    Sha1::digest(s.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

fn preview(qid: i64, path: &str, mime: &str) -> Value {
    use std::os::unix::fs::MetadataExt;
    let mut out = json!({"id": qid, "type": "preview", "path": path});
    let Ok(st) = std::fs::metadata(path) else {
        out["error"] = json!("missing");
        return out;
    };
    let key = sha1_hex(&format!("{}:{}:{}", path, st.mtime(), st.size()));
    let dir = thumbs();
    let thumb = dir.join(format!("{key}.png"));
    let _ = std::fs::create_dir_all(&dir);
    let thumb_s = thumb.to_string_lossy().into_owned();
    let run = |cmd: &mut Command, secs: u64| -> Result<(), String> {
        match hearth_common::run_timeout(cmd, Duration::from_secs(secs)) {
            Ok(_) => Ok(()),
            Err(hearth_common::RunError::Spawn(e)) => Err(e.to_string()),
            Err(hearth_common::RunError::Timeout) => Err(format!("Command timed out after {secs} seconds")),
        }
    };
    let res: Result<(), String> = (|| {
        if mime == "application/pdf" {
            if !thumb.exists() {
                run(Command::new("pdftoppm").args(["-png", "-singlefile", "-f", "1", "-l", "1", "-scale-to", "640"])
                    .arg(path).arg(&thumb_s[..thumb_s.len() - 4]), 10)?;
            }
            if thumb.exists() { out["thumb"] = json!(thumb_s); }
        } else if mime.starts_with("video/") {
            if !thumb.exists() {
                run(Command::new("ffmpeg").args(["-v", "quiet", "-ss", "3", "-i"]).arg(path)
                    .args(["-frames:v", "1", "-vf", "scale=640:-2", "-y"]).arg(&thumb_s), 15)?;
            }
            if thumb.exists() { out["thumb"] = json!(thumb_s); }
        } else if mime.starts_with("text/") || mime == "application/json" || mime == "application/x-shellscript" {
            use std::io::Read;
            let mut buf = Vec::new();
            std::fs::File::open(path).and_then(|f| f.take(4000).read_to_end(&mut buf)).map_err(|e| e.to_string())?;
            out["text"] = json!(String::from_utf8_lossy(&buf));
        } else if mime == "inode/directory" {
            if let Ok(rd) = std::fs::read_dir(path) {
                let mut names: Vec<String> = rd.filter_map(|e| e.ok())
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .filter(|n| !n.starts_with('.')).collect();
                names.sort();
                out["items"] = json!(names.len());
                out["text"] = json!(names.iter().take(40).cloned().collect::<Vec<_>>().join("\n"));
            }
        }
        Ok(())
    })();
    if let Err(e) = res { out["error"] = json!(e); }
    out
}

/// int(req.get("id", 0)).
fn int_of(v: Option<&Value>, default: i64) -> i64 {
    match v {
        None => default,
        Some(Value::Number(n)) => n.as_i64().or_else(|| n.as_f64().map(|f| f.trunc() as i64)).unwrap_or(default),
        Some(Value::String(s)) => s.trim().parse().unwrap_or(default),
        Some(Value::Bool(b)) => *b as i64,
        _ => default,
    }
}

fn str_of<'a>(req: &'a Value, k: &str) -> Option<&'a str> { req.get(k).and_then(Value::as_str) }

fn serve() -> anyhow::Result<i32> {
    let s = Arc::new(Searcher::new());
    if let Err(e) = write_config() { log(&format!("can't write recoll config: {e}")); }
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        let Ok(req) = serde_json::from_str::<Value>(&line) else { continue };
        if !req.is_object() { continue; }
        let cmd = str_of(&req, "cmd").unwrap_or("search").to_string();
        let qid = int_of(req.get("id"), 0);
        match cmd.as_str() {
            "search" => {
                s.latest.fetch_max(qid, Ordering::SeqCst);
                let text = str_of(&req, "q").unwrap_or_default().to_string();
                let limit = int_of(req.get("limit"), 60).max(0) as usize;
                { let (s, text) = (s.clone(), text.clone()); std::thread::spawn(move || s.calc(qid, &text)); }
                if req.get("web").is_some_and(truthy) {
                    let (s, text) = (s.clone(), text.clone());
                    std::thread::spawn(move || s.web(qid, &text));
                }
                let s = s.clone();
                std::thread::spawn(move || {
                    s.files(qid, FileQuery { text: &text, limit, kind: None, after: None, before: None,
                                             folder: None, stream: true });
                });
            }
            "preview" => {
                let (s, path, mime) = (s.clone(), str_of(&req, "path").unwrap_or_default().to_string(),
                                       str_of(&req, "mime").unwrap_or_default().to_string());
                std::thread::spawn(move || s.preview(qid, &path, &mime));
            }
            "status" => { std::thread::spawn(|| emit(&status())); }
            "configure" => {
                std::thread::spawn(|| {
                    if write_config().unwrap_or(false) { systemctl(&["try-restart", UNIT]); }
                    emit(&status());
                });
            }
            "reindex" => {
                std::thread::spawn(|| {
                    let _ = write_config();
                    systemctl(&["restart", UNIT]);
                    emit(&status());
                });
            }
            _ => {}
        }
    }
    Ok(0)
}

pub fn main(args: Vec<String>) -> anyhow::Result<i32> {
    match args.get(1).map(String::as_str) {
        Some("--write-config") => {
            let changed = write_config()?;
            println!("{} {}", confdir().join("recoll.conf").display(), if changed { "changed" } else { "unchanged" });
            Ok(0)
        }
        Some("--status") => {
            println!("{}", status());
            Ok(0)
        }
        Some("--once") if args.len() > 2 => {
            let req: Value = serde_json::from_str(&args[2])?;
            let s = Searcher::new();
            let mut items = s.files(0, FileQuery {
                text: str_of(&req, "q").unwrap_or_default(),
                limit: int_of(req.get("limit"), 10).max(0) as usize,
                kind: str_of(&req, "kind"), after: str_of(&req, "after"), before: str_of(&req, "before"),
                folder: str_of(&req, "dir"), stream: false,
            });
            items.sort_by(|a, b| score_of(b).partial_cmp(&score_of(a)).unwrap_or(std::cmp::Ordering::Equal));
            println!("{}", Value::Array(items));
            Ok(0)
        }
        _ => serve(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate { NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap() }

    #[test]
    fn query_words_and_prefix() {
        let (q, w) = build_query("tax pdf", None, None, None, None, d("2026-11-30"));
        assert_eq!(q, "(tax OR filename:tax) (pdf* OR filename:pdf*)");
        assert_eq!(w, vec!["tax", "pdf"]);
        let (q, _) = build_query("a", None, None, None, None, d("2026-11-30"));
        assert_eq!(q, "(a OR filename:a)");
        let (q, _) = build_query("foo-bar x.y", None, None, None, None, d("2026-11-30"));
        assert_eq!(q, "(foo-bar OR filename:foo-bar) (x.y* OR filename:x.y*)");
        let (q, w) = build_query("say \"hi\" (now):", None, None, None, None, d("2026-11-30"));
        assert_eq!(q, "(say OR filename:say) (hi OR filename:hi) (now* OR filename:now*)");
        assert_eq!(w, vec!["say", "hi", "now"]);
    }

    #[test]
    fn query_filters() {
        let t = d("2026-11-26"); // a Thursday
        let (q, _) = build_query("kind:pdf date:today", None, None, None, None, t);
        assert_eq!(q, "mime:application/pdf date:2026-11-26/2026-11-26");
        let (q, _) = build_query("kind:zip date:week", None, None, None, None, t);
        assert_eq!(q, "mime:* ext:zip date:2026-11-23/2026-11-26");
        let (q, _) = build_query("Modified:2026-01-02 x", Some("Image"), Some("2026-11-20"), None, Some("/home/me/Do\"cs/"), t);
        assert_eq!(q, "(x OR filename:x) date:2026-01-02/2026-01-02 mime:image/* date:2026-11-20/2026-11-26 dir:\"/home/me/Docs\"");
        let (q, _) = build_query("date:nonsense", None, None, None, None, t);
        assert_eq!(q, "");
        let (q, _) = build_query("", None, None, Some("2026-01-01"), None, t);
        assert_eq!(q, "mime:* date:1970-01-01/2026-01-01");
    }

    #[test]
    fn dates() {
        let t = d("2026-11-26");
        assert_eq!(date_range("yesterday", t), Some((d("2026-11-25"), d("2026-11-25"))));
        assert_eq!(date_range("last-week", t), Some((d("2026-11-19"), t)));
        assert_eq!(date_range("month", t), Some((d("2026-11-01"), t)));
        assert_eq!(date_range("YEAR", t), Some((d("2026-01-01"), t)));
        assert_eq!(date_range("2026-02-30", t), None);
    }

    #[test]
    fn calc_expressions() {
        assert_eq!(calc_expr("42"), None);
        assert_eq!(calc_expr("hello"), None);
        assert_eq!(calc_expr("5 - 3").as_deref(), Some("5 - 3"));
        assert_eq!(calc_expr("100 usd in eur").as_deref(), Some("100 usd to eur"));
        assert_eq!(calc_expr("72F to C").as_deref(), Some("72 °F to °C"));
        assert_eq!(calc_expr("72 f in c").as_deref(), Some("72 °F to °C"));
        assert_eq!(calc_expr("15% of 80").as_deref(), Some("15% * 80"));
        assert_eq!(calc_expr("sqrt(2)").as_deref(), Some("sqrt(2)"));
        // "in" before something that isn't a unit stays.
        assert_eq!(calc_expr("2 in 3").as_deref(), Some("2 in 3"));
        assert_eq!(calc_expr("5 km → mi").as_deref(), Some("5 km to mi"));
    }

    #[test]
    fn recollq_lines() {
        let b = |s: &str| base64::engine::general_purpose::STANDARD.encode(s);
        let line = format!("{} {} {} {} {} {} {} {} {} ", b("file:///a/b%20c.txt"), "", b("text/plain"),
                           b("01795593600"), b("01795593600"), b("48"), b(" 39%"), b("T"), b("Ab...cd..."));
        let doc = parse_line(&line, true).unwrap();
        assert_eq!(doc.url, "file:///a/b%20c.txt");
        assert_eq!(doc.abstract_.as_deref(), Some("Ab...cd..."));
        assert!(parse_line("Recoll query: Query(x)", true).is_none());
        assert!(parse_line("6 results", false).is_none());
        let item = doc_item(&doc, &["b".into()], true, 1795593600.0 + 86400.0 * 3.0).unwrap();
        assert_eq!(item["path"], "/a/b c.txt");
        assert_eq!(item["name"], "b c.txt");
        assert_eq!(item["dir"], "/a");
        assert_eq!(item["kind"], "document");
        assert_eq!(item["snippet"], "Ab... cd...");
        // 39 + 60 + 40 + (20 - 3/15)
        assert_eq!(item["score"], json!(158.8));
        let old = doc_item(&doc, &[], false, 1795593600.0 + 86400.0 * 400.0).unwrap();
        assert_eq!(serde_json::to_string(&old["score"]).unwrap(), "39");
        assert!(old.get("snippet").is_none());
    }

    #[test]
    fn snippets() {
        assert_eq!(snippet(" [P. 3] a <b>x</b> &amp; y\n\n z "), "a x & y z");
    }

    #[test]
    fn quoting() {
        assert_eq!(quote("a b/ü&"), "a%20b/%C3%BC%26");
        assert_eq!(unquote("/a%20b/%C3%BC%zz%"), "/a b/ü%zz%");
        assert_eq!(splitext("taxes.txt"), "taxes");
        assert_eq!(splitext(".bashrc"), ".bashrc");
        assert_eq!(normpath("/a/./b/../c//"), "/a/c");
    }
}
