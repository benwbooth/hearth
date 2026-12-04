//! This user's processes from /proc (CLAUDE.md: no pgrep/pkill/pidof).

/// (pid, command line with arguments joined by spaces) of this user's
/// processes, ours left out.
pub fn list() -> Vec<(i32, String)> {
    use std::os::unix::fs::MetadataExt;
    let uid = crate::passwd::uid();
    let me = std::process::id() as i32;
    let mut out = Vec::new();
    for ent in std::fs::read_dir("/proc").into_iter().flatten().flatten() {
        let Some(pid) = ent.file_name().to_str().and_then(|s| s.parse::<i32>().ok()) else { continue };
        if pid == me || ent.metadata().map(|m| m.uid()).ok() != Some(uid) { continue; }
        let Ok(cmd) = std::fs::read(format!("/proc/{pid}/cmdline")) else { continue };
        let cmd = cmd.split(|&b| b == 0).filter(|s| !s.is_empty())
            .map(|s| String::from_utf8_lossy(s).into_owned()).collect::<Vec<_>>().join(" ");
        if !cmd.is_empty() { out.push((pid, cmd)); }
    }
    out
}

/// Processes whose executable name (comm, as `pgrep -x`) is `name`.
pub fn by_name(name: &str) -> Vec<i32> {
    list().into_iter().filter(|(pid, _)| {
        std::fs::read_to_string(format!("/proc/{pid}/comm")).is_ok_and(|c| c.trim_end() == name)
    }).map(|(p, _)| p).collect()
}

/// Processes whose command line matches `re` (`pgrep -f`).
pub fn matching(re: &regex::Regex) -> Vec<i32> {
    list().into_iter().filter(|(_, c)| re.is_match(c)).map(|(p, _)| p).collect()
}

/// Sends `signal` to each pid.
pub fn signal(pids: &[i32], signal: i32) {
    for &p in pids { unsafe { libc::kill(p, signal); } }
}
