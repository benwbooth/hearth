//! Hyprland's IPC socket in process (no hyprctl): `request("j/devices")`,
//! `request("dispatch ...")`, `request("switchxkblayout all 1")`; commands
//! starting with "hyprsunset " go to hyprsunset's own socket.

use std::io::{Read, Write};

/// Sends `cmd` as hyprctl would and returns the reply.
pub fn request(cmd: &str) -> Result<String, String> {
    let sig = crate::env("HYPRLAND_INSTANCE_SIGNATURE").ok_or("not running under Hyprland")?;
    let dir = crate::runtime_dir().join("hypr").join(&sig);
    let (sock, body) = match cmd.strip_prefix("hyprsunset ") {
        Some(rest) => (dir.join(".hyprsunset.sock"), rest.to_string()),
        None => (dir.join(".socket.sock"), cmd.to_string()),
    };
    let mut s = std::os::unix::net::UnixStream::connect(&sock).map_err(|e| format!("{}: {e}", sock.display()))?;
    let _ = s.set_read_timeout(Some(std::time::Duration::from_secs(5)));
    s.write_all(body.as_bytes()).map_err(|e| e.to_string())?;
    let mut out = String::new();
    let _ = s.read_to_string(&mut out);
    Ok(out)
}
