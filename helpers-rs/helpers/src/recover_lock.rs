//! hearth-recover-lock: run from a text console (Ctrl+Alt+F2, log in) when
//! the lock screen is stuck or hearth died while the screen was locked.
//!
//! arbor keeps the session locked when its lock client dies
//! (ext-session-lock), so the desktop stays safe but you can't unlock it.
//! This restarts hearth inside the arbor session; hearth finds its lock
//! marker and shows the lock screen again. Then switch back to the
//! graphical console (Ctrl+Alt+F1, or whichever VT arbor runs on) and unlock.
//! `--hyprlock` takes over the lock with hyprlock instead.

use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// The newest arbor.wayland-*.sock in the runtime dir.
fn newest_session(rt: &Path) -> Option<PathBuf> {
    let mut socks: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(rt).ok()?.flatten()
        .filter(|e| {
            let n = e.file_name().to_string_lossy().into_owned();
            n.starts_with("arbor.wayland-") && n.ends_with(".sock")
        })
        .filter_map(|e| Some((std::fs::metadata(e.path()).ok()?.modified().ok()?, e.path())))
        .collect();
    socks.sort_by(|a, b| b.0.cmp(&a.0));
    socks.into_iter().next().map(|(_, p)| p)
}

/// arbor.wayland-1.123.sock -> wayland-1 (`sed -E 's/^arbor\.(wayland-[0-9]+)\..*/\1/'`).
fn display_of(sock: &Path) -> String {
    let n = sock.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    static RE: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"^arbor\.(wayland-[0-9]+)\..*").unwrap());
    RE.replace(&n, "$1").into_owned()
}

/// Starts `cmd` in its own session, detached (`setsid CMD >/dev/null 2>&1 </dev/null &`).
fn detach(cmd: &Path) -> std::io::Result<()> {
    let mut c = Command::new(cmd);
    c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    unsafe { c.pre_exec(|| { libc::setsid(); Ok(()) }); }
    c.spawn().map(|_| ())
}

pub fn main(args: Vec<String>) -> anyhow::Result<i32> {
    let uid = hearth_common::passwd::uid();
    let rt = hearth_common::runtime_dir();
    let Some(sock) = newest_session(&rt) else {
        eprintln!("hearth-recover-lock: no arbor session found in {}", rt.display());
        return Ok(1);
    };
    let wd = display_of(&sock);
    // SAFETY: single-threaded; the commands below inherit these.
    unsafe {
        std::env::set_var("XDG_RUNTIME_DIR", &rt);
        std::env::set_var("WAYLAND_DISPLAY", &wd);
        std::env::set_var("ARBOR_SOCKET", &sock);
    }
    println!("arbor session: WAYLAND_DISPLAY={wd}");

    if args.get(1).map(String::as_str) == Some("--hyprlock") {
        if let Some(h) = hearth_common::which("hyprlock") { let _ = detach(&h); }
        println!("hyprlock started; switch back to the graphical console and unlock.");
        return Ok(0);
    }

    // The hearth of the same build: $out/bin/hearth beside share/hearth/helpers.
    let hearth = hearth_common::helpers_dir().map(|d| d.join("../../../bin/hearth"))
        .filter(|p| hearth_common::access(p, libc::X_OK))
        .or_else(|| hearth_common::which("hearth"));
    let Some(hearth) = hearth else { return Ok(1) };
    // Stop the old hearth (if it hangs rather than died) and mark the session
    // locked so the new one locks again straight away.
    let _ = uid;
    let re = regex::Regex::new("quickshell -p /nix/store/[^ ]*-hearth-[^ ]*/share/hearth/shell").unwrap();
    hearth_common::procs::signal(&hearth_common::procs::matching(&re), libc::SIGTERM);
    std::thread::sleep(std::time::Duration::from_secs(1));
    {
        use std::os::unix::fs::OpenOptionsExt;
        std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600)
            .open(rt.join(format!("hearth-locked-{wd}")))?;
    }
    detach(&hearth)?;
    println!("hearth restarted; switch back to the graphical console (Ctrl+Alt+F1 or arbor's VT) and unlock.");
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn display_names() {
        assert_eq!(display_of(Path::new("/run/user/1000/arbor.wayland-1.4242.sock")), "wayland-1");
        assert_eq!(display_of(Path::new("/x/arbor.wayland-12.sock")), "wayland-12");
        assert_eq!(display_of(Path::new("/x/other.sock")), "other.sock");
    }
}
