//! hearth-indexer: Spotlight's indexer (README "Spotlight"), run by the
//! systemd user unit hearth-indexer.service: writes recoll's config from
//! Settings > Spotlight, then recollindex catches up with what changed and
//! keeps watching the folders with inotify (near zero cost while nothing
//! changes). The unit runs it at idle CPU and I/O priority.

use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};

pub fn main(_args: Vec<String>) -> anyhow::Result<i32> {
    match Command::new("hearth-search").arg("--write-config").stdout(Stdio::null()).status() {
        Ok(s) if s.success() => {}
        Ok(s) => return Ok(s.code().unwrap_or(1)),
        Err(e) => { eprintln!("hearth-indexer: hearth-search: {e}"); return Ok(127); }
    }
    let conf = hearth_common::env("RECOLL_CONFDIR")
        .unwrap_or_else(|| hearth_common::config_home().join("hearth/recoll").to_string_lossy().into_owned());
    let delay = hearth_common::env("HEARTH_INDEX_DELAY").unwrap_or_else(|| "60".into());
    // -m: monitor, -D: stay in the foreground, -x: no X11 session needed,
    // -w: wait before the first pass so login stays quick.
    let e = Command::new("recollindex").args(["-c", &conf, "-m", "-D", "-x", "-w", &delay]).exec();
    eprintln!("hearth-indexer: recollindex: {e}");
    Ok(if e.kind() == std::io::ErrorKind::NotFound { 127 } else { 126 })
}
