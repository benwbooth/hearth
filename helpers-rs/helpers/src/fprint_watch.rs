//! hearth-fprint-watch: tells the shell when sudo is waiting for a
//! fingerprint (popups/FingerprintPrompt.qml).
//!
//! sudo's pam_fprintd runs before the password: for up to 30 s it waits for
//! a finger, and the only sign is "Place your right index finger on the
//! fingerprint reader" printed to sudo's terminal, which an app or an agent
//! running sudo has none of. Only when that times out does the password
//! dialog (hearth-askpass) appear. fprintd announces each verify on the
//! system bus (VerifyFingerSelected, VerifyStatus, the finger-needed
//! property), so this watches those and finds the sudo that asked.
//!
//! JSON lines on stdout:
//!   {"type": "ready"}          listening
//!   {"who": "sudo", "command": "nixos-rebuild switch --flake /etc/nixos",
//!    "pid": 123, "tty": false, "type": "start", "finger": "right-index-finger"}
//!   {"type": "status", "result": "verify-no-match", "done": true}
//!   {"type": "end"}            the verify is over (sudo moved on or exited)
//!
//! polkit (hearth's PolkitDialog shows its own fingerprint line) and other
//! callers (the lock screen) are reported with "who" set accordingly; the
//! shell decides what to show.

use hearth_common::{bus, emit, json, Value};
use std::collections::HashMap;
use std::sync::mpsc;
use std::time::{Duration, Instant};
use zbus::zvariant::OwnedValue;

const DEV_IFACE: &str = "net.reactivated.Fprint.Device";
const FPRINT: &str = "net.reactivated.Fprint";

enum Event {
    Start(String),
    Status(String, bool),
    FingerNeeded,
}

pub fn main(_args: Vec<String>) -> anyhow::Result<i32> {
    let conn = bus::system()?;
    let rules = [
        zbus::MatchRule::builder().msg_type(zbus::message::Type::Signal).sender(FPRINT)?
            .interface(DEV_IFACE)?.member("VerifyFingerSelected")?.build(),
        zbus::MatchRule::builder().msg_type(zbus::message::Type::Signal).sender(FPRINT)?
            .interface(DEV_IFACE)?.member("VerifyStatus")?.build(),
        zbus::MatchRule::builder().msg_type(zbus::message::Type::Signal).sender(FPRINT)?
            .interface("org.freedesktop.DBus.Properties")?.member("PropertiesChanged")?.build(),
    ];
    let (tx, rx) = mpsc::channel();
    for rule in rules {
        let iter = zbus::blocking::MessageIterator::for_match_rule(rule, &conn, Some(64))?;
        let tx = tx.clone();
        std::thread::spawn(move || {
            for msg in iter {
                let Ok(msg) = msg else { continue };
                if let Some(ev) = event(&msg) {
                    if tx.send(ev).is_err() { break; }
                }
            }
        });
    }
    drop(tx);
    emit(&json!({"type": "ready"}));

    let mut active: Option<Value> = None;
    let mut next_check: Option<Instant> = None;
    loop {
        let ev = match next_check {
            Some(t) => match rx.recv_timeout(t.saturating_duration_since(Instant::now())) {
                Ok(ev) => Some(ev),
                Err(mpsc::RecvTimeoutError::Timeout) => None,
                Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(0),
            },
            None => match rx.recv() { Ok(ev) => Some(ev), Err(_) => return Ok(0) },
        };
        match ev {
            Some(Event::Start(finger)) => start(&mut active, &mut next_check, finger),
            Some(Event::FingerNeeded) => if active.is_none() { start(&mut active, &mut next_check, String::new()) },
            Some(Event::Status(result, done)) =>
                emit(&json!({"type": "status", "result": result, "done": done})),
            None => {
                // Every 500 ms while a verify runs.
                if check(active.as_ref()) {
                    next_check = Some(Instant::now() + Duration::from_millis(500));
                } else {
                    if active.take().is_some() { emit(&json!({"type": "end"})); }
                    next_check = None;
                }
            }
        }
    }
}

fn start(active: &mut Option<Value>, next_check: &mut Option<Instant>, finger: String) {
    let mut who = claimant();
    *active = Some(who.clone());
    who["type"] = Value::from("start");
    who["finger"] = Value::from(finger);
    emit(&who);
    if next_check.is_none() {
        *next_check = Some(Instant::now() + Duration::from_millis(500));
    }
}

fn event(msg: &zbus::message::Message) -> Option<Event> {
    let h = msg.header();
    match h.member()?.as_str() {
        "VerifyFingerSelected" => msg.body().deserialize::<String>().ok().map(Event::Start),
        "VerifyStatus" => msg.body().deserialize::<(String, bool)>().ok().map(|(r, d)| Event::Status(r, d)),
        "PropertiesChanged" => {
            let (iface, changed, _inv) = msg.body()
                .deserialize::<(String, HashMap<String, OwnedValue>, Vec<String>)>().ok()?;
            if iface != DEV_IFACE { return None; }
            match changed.get("finger-needed").map(|v| bool::try_from(v.clone())) {
                Some(Ok(true)) => Some(Event::FingerNeeded),
                _ => None,
            }
        }
        _ => None,
    }
}

/// /proc/PID/stat: (tty_nr, starttime).
fn stat(pid: &str) -> Option<(i64, u64)> {
    let s = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    parse_stat(&s)
}

fn parse_stat(s: &str) -> Option<(i64, u64)> {
    let rest: Vec<&str> = s.get(s.rfind(')')? + 2..)?.split_whitespace().collect();
    Some((rest.get(4)?.parse().ok()?, rest.get(19)?.parse().ok()?))
}

fn comm(pid: &str) -> String {
    std::fs::read_to_string(format!("/proc/{pid}/comm")).map(|s| s.trim().to_owned()).unwrap_or_default()
}

fn argv(pid: u32) -> Vec<String> {
    std::fs::read(format!("/proc/{pid}/cmdline"))
        .map(|b| b.split(|c| *c == 0).filter(|a| !a.is_empty())
            .map(|a| String::from_utf8_lossy(a).into_owned()).collect())
        .unwrap_or_default()
}

fn pids() -> Vec<String> {
    std::fs::read_dir("/proc").map(|d| d.flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        .collect()).unwrap_or_default()
}

/// The newest process that runs pam_fprintd: sudo, or polkit's agent
/// helper. (fprintd doesn't say who claimed the reader.)
fn claimant() -> Value {
    let mut best: Option<(i64, u64, u32, String)> = None;
    for pid in pids() {
        let c = comm(&pid);
        if !matches!(c.as_str(), "sudo" | "polkit-agent-he" | "polkit-agent-helper-1" | "su" | "run0") {
            continue;
        }
        let Some((tty, start)) = stat(&pid) else { continue };
        if best.as_ref().is_none_or(|b| start > b.1) {
            best = Some((tty, start, pid.parse().unwrap_or(0), c));
        }
    }
    let Some((tty, _, pid, c)) = best else {
        return json!({"who": "other", "command": "", "pid": 0, "tty": false});
    };
    let who = if c.starts_with("polkit") { "polkit".to_owned() } else { c };
    let args = argv(pid).into_iter().skip(1).collect::<Vec<_>>();
    let command = command_of(&who, args);
    json!({"who": who, "command": command, "pid": pid, "tty": tty != 0})
}

/// The command line shown: sudo's own options (and the values of the ones
/// that take one) dropped, at most 200 characters.
fn command_of(who: &str, mut args: Vec<String>) -> String {
    if who == "sudo" {
        const TAKES: &[&str] = &["-u", "-g", "-C", "-D", "-h", "-p", "-r", "-t", "-U", "-T",
                                 "--user", "--group", "--prompt"];
        let mut i = 0;
        while i < args.len() && args[i].starts_with('-') {
            i += if TAKES.contains(&args[i].as_str()) { 2 } else { 1 };
        }
        args = args.split_off(i.min(args.len()));
    }
    args.join(" ").chars().take(200).collect()
}

/// Whether the verify still runs: false when the asking process is gone or
/// has moved on to its password prompt (sudo starts the askpass helper).
fn check(active: Option<&Value>) -> bool {
    let Some(a) = active else { return false };
    let pid = a["pid"].as_u64().unwrap_or(0);
    if pid == 0 { return true; }
    if !std::path::Path::new(&format!("/proc/{pid}")).exists() { return false; }
    for p in pids() {
        if !comm(&p).starts_with("hearth-askpass") { continue; }
        let st = stat(&p);
        let ppid = std::fs::read_to_string(format!("/proc/{p}/status")).ok()
            .and_then(|s| s.lines().find(|l| l.starts_with("PPid:"))
                .and_then(|l| l.split_whitespace().nth(1)?.parse::<u64>().ok()))
            .unwrap_or(0);
        if st.is_some() && ppid == pid { return false; }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stat_fields() {
        let s = "1234 (sudo (x)) S 1 1234 1234 34816 1234 4194560 100 0 0 0 0 0 0 0 20 0 1 0 98765 0 0";
        assert_eq!(parse_stat(s), Some((34816, 98765)));
        assert_eq!(parse_stat("garbage"), None);
    }

    #[test]
    fn sudo_command() {
        let a = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(command_of("sudo", a(&["-A", "-u", "root", "nixos-rebuild", "switch"])), "nixos-rebuild switch");
        assert_eq!(command_of("sudo", a(&["-u"])), "");
        assert_eq!(command_of("su", a(&["-", "ben"])), "- ben");
        assert_eq!(command_of("sudo", a(&[&"x".repeat(300)])).len(), 200);
    }

    #[test]
    fn start_line_order() {
        let mut who = json!({"who": "sudo", "command": "ls", "pid": 5, "tty": true});
        who["type"] = Value::from("start");
        who["finger"] = Value::from("any");
        assert_eq!(serde_json::to_string(&who).unwrap(),
            r#"{"who":"sudo","command":"ls","pid":5,"tty":true,"type":"start","finger":"any"}"#);
    }
}
