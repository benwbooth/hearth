//! hearth-camera-users: which processes have a camera open, for the menu
//! bar's camera indicator (bar/indicators/Camera.qml). One JSON line:
//! `[{"pid": n, "name": comm, "device": "<v4l2 name or /dev/videoN>"}]`.
//! PipeWire and WirePlumber keep every camera open, so they don't count.

use hearth_common::{emit, Value, json};
use std::fs;
use std::path::Path;

pub fn main(_args: Vec<String>) -> anyhow::Result<i32> {
    let mut out = Vec::new();
    let Ok(procs) = fs::read_dir("/proc") else { emit(&Value::Array(out)); return Ok(0) };
    for p in procs.flatten() {
        let name = p.file_name();
        let Some(pid) = name.to_str().and_then(|s| s.parse::<i64>().ok()) else { continue };
        let Some(dev) = video_fd(pid) else { continue };
        let Ok(comm) = fs::read_to_string(format!("/proc/{pid}/comm")) else { continue };
        let comm = comm.trim().to_owned();
        if skipped(&comm) { continue; }
        let base = Path::new(&dev).file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let device = fs::read_to_string(format!("/sys/class/video4linux/{base}/name"))
            .map(|s| s.trim().to_owned()).unwrap_or(dev);
        out.push(json!({"pid": pid, "name": comm, "device": device}));
    }
    emit(&Value::Array(out));
    Ok(0)
}

/// The first /dev/video* among a process's open files.
fn video_fd(pid: i64) -> Option<String> {
    let fds = fs::read_dir(format!("/proc/{pid}/fd")).ok()?;
    fds.flatten().find_map(|fd| {
        let t = fs::read_link(fd.path()).ok()?;
        let t = t.to_string_lossy().into_owned();
        t.starts_with("/dev/video").then_some(t)
    })
}

fn skipped(comm: &str) -> bool {
    matches!(comm, "pipewire" | "wireplumber" | "pipewire-media-session") || comm.starts_with(".pipewire")
}

#[cfg(test)]
mod tests {
    #[test]
    fn skips_pipewire() {
        assert!(super::skipped("pipewire"));
        assert!(super::skipped(".pipewire-wrapped"));
        assert!(!super::skipped("zoom"));
    }
}
