//! hearth-session lock [manual|idle|sleep] [--wait]|suspend|hibernate|reboot|poweroff|logout|menu
//!
//! One place for the session actions, used by the launcher footer, the
//! `session` IPC target and the wlogout layout (hypr/wlogout/layout).
//! HEARTH_SESSION_DRYRUN=1 only logs what would run (for testing).

use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;

fn dry() -> bool { std::env::var("HEARTH_SESSION_DRYRUN").map(|v| v == "1").unwrap_or(false) }

/// Runs the command in place of this process (bash's `exec`); with
/// HEARTH_SESSION_DRYRUN=1 only says what it would run.
fn run(cmd: &[&str]) -> i32 {
    if dry() {
        let line = cmd.join(" ");
        eprintln!("hearth-session: dry run: {line}");
        // The journal, through syslog(3) (no logger).
        if let Ok(msg) = std::ffi::CString::new(format!("hearth-session: dry run: {line}")) {
            unsafe { libc::syslog(libc::LOG_USER | libc::LOG_NOTICE, c"%s".as_ptr(), msg.as_ptr()); }
        }
        return 0;
    }
    exec(cmd)
}

fn exec(cmd: &[&str]) -> i32 {
    let e = Command::new(cmd[0]).args(&cmd[1..]).exec();
    eprintln!("hearth-session: exec: {}: {e}", cmd[0]);
    if e.kind() == std::io::ErrorKind::NotFound { 127 } else { 126 }
}

fn quiet(cmd: &[&str]) -> bool {
    Command::new(cmd[0]).args(&cmd[1..]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
        .status().map(|s| s.success()).unwrap_or(false)
}

/// share/hearth: the folder above the helpers'.
fn here() -> PathBuf {
    hearth_common::helpers_dir()
        .or_else(|| std::env::current_exe().ok().and_then(|e| e.parent().map(|p| p.to_path_buf())))
        .and_then(|d| d.parent().map(|p| p.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("/"))
}

/// The focused monitor's logical size from `hyprctl -j monitors`
/// (rotated ones swapped, divided by the scale, rounded down).
fn focused_size(json: &[u8]) -> Option<(i64, i64)> {
    let v: serde_json::Value = serde_json::from_slice(json).ok()?;
    let m = v.as_array()?.iter().find(|m| m.get("focused").and_then(|f| f.as_bool()).unwrap_or(false))?;
    let t = m.get("transform")?.as_i64()?;
    let (w, h) = (m.get("width")?.as_f64()?, m.get("height")?.as_f64()?);
    let s = m.get("scale")?.as_f64()?;
    let (w, h) = if t % 2 == 1 { (h, w) } else { (w, h) };
    Some(((w / s).floor() as i64, (h / s).floor() as i64))
}

/// wlogout's margins centring five bw x bh buttons (gap apart) on a w x h
/// screen: (left/right, top/bottom).
fn margins(w: i64, h: i64) -> (i64, i64) {
    let (bw, bh, gap) = (200, 220, 20);
    // (bash's arithmetic: division towards zero)
    (((w - 5 * bw - 4 * gap) / 2).max(0), ((h - bh) / 2).max(0))
}

pub fn main(args: Vec<String>) -> anyhow::Result<i32> {
    let a = |i: usize| args.get(i).map(String::as_str).unwrap_or("");
    let action = if args.len() > 1 && !a(1).is_empty() { a(1) } else { "menu" };
    Ok(match action {
        "lock" => {
            // hearth's own lock screen (services/Lock.qml). why: manual (asks for
            // the password at once), idle (the "Require password after" grace
            // period applies) or sleep; --wait returns once the screen is locked
            // (for swayidle's before-sleep). hyprlock only when hearth can't lock.
            let why = if a(2).is_empty() { "manual" } else { a(2) };
            if dry() {
                let mut cmd = vec!["hearth-ipc", "call", "lock", "lock", why];
                cmd.extend(a(3).split_whitespace());
                run(&cmd);
                return Ok(0);
            }
            if quiet(&["hearth-ipc", "call", "lock", "lock", why]) {
                if a(3) == "--wait" {
                    for _ in 0..30 {
                        let secure = Command::new("hearth-ipc").args(["call", "lock", "isSecure"])
                            .stdin(Stdio::null()).stderr(Stdio::null()).output()
                            .map(|o| String::from_utf8_lossy(&o.stdout).trim_end_matches('\n') == "true")
                            .unwrap_or(false);
                        if secure { return Ok(0); }
                        std::thread::sleep(Duration::from_millis(100));
                    }
                }
                return Ok(0);
            }
            eprintln!("hearth-session: hearth didn't answer, locking with hyprlock");
            if !hearth_common::procs::by_name("hyprlock").is_empty() { 0 } else { exec(&["hyprlock"]) }
        }
        // logind over D-Bus (no systemctl).
        what @ ("suspend" | "hibernate" | "reboot" | "poweroff") => {
            if dry() { run(&["power", what]); return Ok(0); }
            match hearth_common::systemd::login::power(what) {
                Ok(()) => 0,
                Err(e) => { eprintln!("hearth-session: {what}: {e}"); 1 }
            }
        }
        "logout" => {
            // End the Hyprland session cleanly: through uwsm when it started it (so the
            // graphical-session units stop too), else ask Hyprland to exit.
            if hearth_common::which("uwsm").is_some() && quiet(&["uwsm", "check", "is-active"]) {
                run(&["uwsm", "stop"])
            } else {
                if dry() { run(&["hypr", "dispatch", "hl.dsp.exit()"]) }
                else { hearth_common::hypr::request("dispatch hl.dsp.exit()").map(|_| 0).unwrap_or(1) }
            }
        }
        "menu" => {
            // Plasma-style logout screen. Already open: leave it be.
            let uid = hearth_common::passwd::uid().to_string();
            let _ = &uid;
            let open = !hearth_common::procs::by_name("wlogout").is_empty();
            if open { return Ok(0); }
            // Size the five buttons (bw x bh) by centring them on the focused
            // monitor with margins; wlogout only takes margins.
            let (w, h) = arbor_focused_size()
                .or_else(|| hearth_common::hypr::request("j/monitors").ok().and_then(|o| focused_size(o.as_bytes())))
                .unwrap_or((1920, 1080));
            let (lr, tb) = margins(w, h);
            let here = here();
            let (lr, tb) = (lr.to_string(), tb.to_string());
            let layout = here.join("hypr/wlogout/layout");
            let css = here.join("hypr/wlogout/style.css");
            exec(&["wlogout", "-l", &layout.to_string_lossy(), "-C", &css.to_string_lossy(),
                "-b", "5", "-c", "20", "-L", &lr, "-R", &lr, "-T", &tb, "-B", &tb, "-n"])
        }
        _ => {
            eprintln!("usage: hearth-session lock|suspend|hibernate|reboot|poweroff|logout|menu");
            2
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn monitor_size() {
        let j = br#"[{"focused": false, "width": 1000, "height": 500, "scale": 1.0, "transform": 0},
                     {"focused": true, "width": 3840, "height": 1620, "scale": 1.3333, "transform": 0}]"#;
        assert_eq!(focused_size(j), Some((2880, 1215)));
        let r = br#"[{"focused": true, "width": 3840, "height": 2160, "scale": 2, "transform": 1}]"#;
        assert_eq!(focused_size(r), Some((1080, 1920)));
        assert_eq!(focused_size(b"[]"), None);
        assert_eq!(margins(1920, 1080), (420, 430));
        assert_eq!(margins(800, 100), (0, 0));
    }
}

/// The focused output's logical size, from arbor's socket.
fn arbor_focused_size() -> Option<(i64, i64)> {
    let o = hearth_common::arbor::request(&serde_json::json!("FocusedOutput"), Duration::from_secs(2)).ok()?;
    let l = o.get("logical")?;
    Some((l.get("width")?.as_i64()?, l.get("height")?.as_i64()?))
}
