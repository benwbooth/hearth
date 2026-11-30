//! hearth-calendar: relay Ben's calendar from Almanac (~/src/almanac) to the
//! menu bar clock (services/Calendar.qml).
//!
//! Almanac answers `almanac --events FROM TO` with JSON (events with repeats
//! expanded, without notes) straight from its data.json, whether or not the
//! app is running. This helper asks it for a range of days, prints the
//! answer as one JSON line, and asks again whenever data.json is replaced
//! (Almanac saves it in one go: write data.json.tmp, rename), so the clock
//! follows edits and syncs without polling.
//!
//! stdout, one line per answer (a repeat of the last line is left out):
//!   {"available": true, "from": "YYYY-MM-DD", "to": ..., "calendars": [...],
//!    "events": [{id, title, start, end, allDay, location, calendar, color,
//!                occurrence, readOnly, ...}]}
//!   {"available": false, "reason": "..."}     (no Almanac found / unreadable)
//!
//! stdin, one command per line (EOF ends the helper):
//!   range FROM TO      days to answer for (the clock's shown month + agenda)
//!   refresh            ask again now (e.g. after midnight)
//!   open ID START      show that event in Almanac
//!   new YYYY-MM-DD     Almanac's new-event editor on that day
//!
//! HEARTH_ALMANAC=<path> picks the almanac binary; HEARTH_ALMANAC_SAMPLE=1
//! shows Almanac's made-up sample calendar (tests and screenshots).

use hearth_common::{env, json, Value};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

enum Msg { Line(String), Eof, Changed }

fn executable(p: &Path) -> bool { hearth_common::access(p, libc::X_OK) }

/// Ben's PATH `almanac` is a devloop launcher script: running it with
/// --events would start or raise the app, so queries skip it.
fn is_devloop_wrapper(path: &Path) -> bool {
    use std::io::Read;
    let mut head = Vec::new();
    match std::fs::File::open(path) {
        Ok(f) => { let _ = f.take(4096).read_to_end(&mut head); }
        Err(_) => return false,
    }
    head.starts_with(b"#!") && head.windows(7).any(|w| w == b"devloop")
}

/// The almanac program to ask for events (never one that opens a window).
fn query_binary() -> Option<PathBuf> {
    if let Some(e) = env("HEARTH_ALMANAC") {
        let p = PathBuf::from(e);
        return executable(&p).then_some(p);
    }
    let dev = hearth_common::home().join(".local/state/devloop/almanac/bin/almanac");
    if executable(&dev) { return Some(dev); }
    hearth_common::which("almanac").filter(|f| !is_devloop_wrapper(f))
}

/// The almanac to open things with: the desktop's launcher (devloop's
/// passes arguments on to the running copy, or starts it under devloop).
fn launch_binary() -> Option<PathBuf> {
    env("HEARTH_ALMANAC").map(PathBuf::from).or_else(|| hearth_common::which("almanac")).or_else(query_binary)
}

// --- dates (proleptic Gregorian, days since 1970-01-01) ----------------------

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { yoe + era * 400 + 1 } else { yoe + era * 400 }, m, d)
}

fn iso(days: i64) -> String {
    let (y, m, d) = civil_from_days(days);
    format!("{y:04}-{m:02}-{d:02}")
}

fn today() -> (i64, i64, i64) {
    unsafe {
        let t = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut tm);
        (tm.tm_year as i64 + 1900, tm.tm_mon as i64 + 1, tm.tm_mday as i64)
    }
}

/// A week before this month to a week after the month after next.
fn default_range((y, m, _): (i64, i64, i64)) -> (String, String) {
    let first = days_from_civil(y, m, 1);
    let (ey, em, _) = civil_from_days(first + 70);
    (iso(first - 7), iso(days_from_civil(ey, em, 1) + 7))
}

// --- the relay ---------------------------------------------------------------

struct Relay {
    range: (String, String),
    sample: bool,
    watched: Option<PathBuf>,
    watch: Option<(inotify::Inotify, inotify::WatchDescriptor)>,
    tx: mpsc::Sender<Msg>,
    last: Option<String>,
}

impl Relay {
    fn emit(&mut self, v: &Value) {
        let line = serde_json::to_string(v).unwrap_or_default();
        if self.last.as_deref() != Some(line.as_str()) {
            let mut out = std::io::stdout().lock();
            if writeln!(out, "{line}").and_then(|_| out.flush()).is_err() { std::process::exit(0); }
            self.last = Some(line);
        }
    }

    fn unavailable(&mut self, reason: Value) {
        self.emit(&json!({"available": false, "reason": reason}));
    }

    fn refresh(&mut self) {
        let Some(binary) = query_binary() else {
            return self.unavailable("Almanac isn't installed".into());
        };
        let mut cmd = std::process::Command::new(&binary);
        cmd.args(["--events", &self.range.0, &self.range.1]);
        if self.sample { cmd.arg("--sample"); }
        let out = match hearth_common::run_timeout(&mut cmd, Duration::from_secs(20)) {
            Ok(o) => o,
            Err(e) => return self.unavailable(format!("Almanac didn't answer ({})", run_error_name(&e)).into()),
        };
        let data: Value = match String::from_utf8(out) {
            Err(_) => return self.unavailable("Almanac didn't answer (UnicodeDecodeError)".into()),
            Ok(s) => match serde_json::from_str(if s.is_empty() { "{}" } else { &s }) {
                Ok(v) => v,
                Err(_) => return self.unavailable("Almanac didn't answer (JSONDecodeError)".into()),
            },
        };
        let Value::Object(mut data) = data else {
            return self.unavailable("Almanac didn't answer".into());
        };
        if data.contains_key("error") || !data.contains_key("events") {
            let reason = data.get("error").cloned().unwrap_or("Almanac didn't answer".into());
            return self.unavailable(reason);
        }
        data.insert("available".into(), Value::from(true));
        let file = data.get("dataFile").and_then(|f| f.as_str()).unwrap_or("").to_owned();
        self.watch(&file);
        self.emit(&Value::Object(data));
    }

    fn watch(&mut self, path: &str) {
        if self.sample || path.is_empty() || self.watched.as_deref() == Some(Path::new(path)) {
            return;
        }
        let path = PathBuf::from(path);
        self.watched = Some(path.clone());
        if let Some((ino, wd)) = self.watch.take() {
            let _ = ino.watches().remove(wd);
        }
        // The folder, not the file: data.json is replaced by a rename (and
        // may not exist yet before Almanac is first set up).
        let folder = path.parent().map(Path::to_path_buf).unwrap_or_default();
        let _ = std::fs::create_dir_all(&folder);
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let Ok(ino) = inotify::Inotify::init() else { return };
        use inotify::WatchMask as W;
        let Ok(wd) = ino.watches().add(&folder, W::MODIFY | W::ATTRIB | W::CLOSE_WRITE | W::MOVED_FROM
                                       | W::MOVED_TO | W::CREATE | W::DELETE) else { return };
        // The reading thread ends when the watch is removed (IN_IGNORED).
        let tx = self.tx.clone();
        let fd = dup_inotify(&ino);
        std::thread::spawn(move || {
            let Some(mut ino) = fd else { return };
            let mut buf = [0u8; 4096];
            loop {
                let Ok(events) = ino.read_events_blocking(&mut buf) else { return };
                for ev in events {
                    if ev.mask.contains(inotify::EventMask::IGNORED) { return; }
                    if ev.name.map(|n| n.to_string_lossy() == name.as_str()).unwrap_or(false)
                        && tx.send(Msg::Changed).is_err() { return; }
                }
            }
        });
        self.watch = Some((ino, wd));
    }

    fn command(&mut self, line: &str) {
        let parts: Vec<&str> = line.split_whitespace().collect();
        match parts.as_slice() {
            ["range", from, to] => {
                if (from.to_string(), to.to_string()) != self.range {
                    self.range = (from.to_string(), to.to_string());
                    self.refresh();
                }
            }
            ["refresh", ..] => self.refresh(),
            ["open", id, start] => launch(&["--open-event", id, start]),
            ["new", day] => launch(&["--new-event", day]),
            _ => {}
        }
    }
}

/// A second handle on the same inotify instance for the reading thread
/// (the relay keeps the first to change the watch).
fn dup_inotify(ino: &inotify::Inotify) -> Option<inotify::Inotify> {
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    let fd = unsafe { libc::dup(ino.as_raw_fd()) };
    if fd < 0 { return None; }
    Some(inotify::Inotify::from(unsafe { OwnedFd::from_raw_fd(fd) }))
}

fn run_error_name(e: &hearth_common::RunError) -> &'static str {
    use std::io::ErrorKind;
    match e {
        hearth_common::RunError::Timeout => "TimeoutExpired",
        hearth_common::RunError::Spawn(io) => match io.kind() {
            ErrorKind::NotFound => "FileNotFoundError",
            ErrorKind::PermissionDenied => "PermissionError",
            _ => "OSError",
        },
    }
}

fn launch(args: &[&str]) {
    let Some(binary) = launch_binary() else { return };
    use std::os::unix::process::CommandExt;
    use std::process::Stdio;
    // Detached: it may be the app itself starting up.
    let mut cmd = std::process::Command::new(binary);
    cmd.args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    unsafe { cmd.pre_exec(|| { libc::setsid(); Ok(()) }); }
    if let Ok(mut child) = cmd.spawn() {
        std::thread::spawn(move || { let _ = child.wait(); });
    }
}

pub fn main(_args: Vec<String>) -> anyhow::Result<i32> {
    let (tx, rx) = mpsc::channel();
    let mut relay = Relay {
        range: default_range(today()),
        sample: std::env::var("HEARTH_ALMANAC_SAMPLE").as_deref() == Ok("1"),
        watched: None, watch: None, tx: tx.clone(), last: None,
    };
    std::thread::spawn(move || {
        let stdin = std::io::stdin();
        for line in stdin.lock().lines() {
            let Ok(line) = line else { break };
            if tx.send(Msg::Line(line)).is_err() { return; }
        }
        let _ = tx.send(Msg::Eof);
    });
    relay.refresh();
    // Ask again a moment after a change (a save is a write + rename).
    let mut pending: Option<Instant> = None;
    loop {
        let msg = match pending {
            Some(t) => rx.recv_timeout(t.saturating_duration_since(Instant::now())),
            None => rx.recv().map_err(|_| mpsc::RecvTimeoutError::Disconnected),
        };
        match msg {
            Ok(Msg::Line(l)) => relay.command(l.trim()),
            Ok(Msg::Changed) => pending = Some(Instant::now() + Duration::from_millis(400)),
            Ok(Msg::Eof) | Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(0),
            Err(mpsc::RecvTimeoutError::Timeout) => { pending = None; relay.refresh(); }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(iso(days_from_civil(2024, 3, 1) - 1), "2024-02-29");
        assert_eq!(civil_from_days(days_from_civil(2026, 11, 30)), (2026, 11, 30));
    }

    #[test]
    fn ranges_like_python() {
        // first = Nov 1; Nov 1 + 70 days = Jan 10 -> Jan 1 + 7.
        assert_eq!(default_range((2026, 11, 30)), ("2026-10-25".into(), "2027-01-08".into()));
        assert_eq!(default_range((2024, 1, 15)), ("2023-12-25".into(), "2024-03-08".into()));
        assert_eq!(default_range((2024, 12, 1)), ("2024-11-24".into(), "2025-02-08".into()));
    }

    #[test]
    fn devloop_wrapper() {
        let d = std::env::temp_dir().join(format!("hearth-cal-test-{}", std::process::id()));
        std::fs::write(&d, "#!/bin/sh\nexec devloop run almanac \"$@\"\n").unwrap();
        assert!(is_devloop_wrapper(&d));
        std::fs::write(&d, "\x7fELF devloop").unwrap();
        assert!(!is_devloop_wrapper(&d));
        let _ = std::fs::remove_file(&d);
    }
}
