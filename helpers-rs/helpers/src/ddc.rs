//! Monitor brightness over DDC/CI in process (CLAUDE.md: no ddcutil, and no
//! sh/od/awk to find the monitors). Only the I2C buses of connected DRM
//! connectors are ever opened: never a scan of every bus (`ddcutil detect`
//! probed the GPU's SMU buses and ran at every 7900 XTX hang, Nov 22–Dec 1).
//!
//!   hearth-sys ddc-detect       JSON [{bus, connector, model}]
//!   hearth-sys ddc-get BUS      "VCP 10 C <current> <max>" (ddcutil --brief's line)
//!   hearth-sys ddc-set BUS N    set brightness (VCP 0x10) to N

use std::io::{Read, Write};
use std::time::Duration;

const DDC_ADDR: u64 = 0x37;
const I2C_SLAVE: u64 = 0x0703;
const BRIGHTNESS: u8 = 0x10;

/// The connected external connectors with their DDC bus and monitor name.
pub fn detect() -> Vec<serde_json::Value> {
    let mut out = Vec::new();
    let mut cards: Vec<_> = glob::glob("/sys/class/drm/card*-*").into_iter().flatten().flatten().collect();
    cards.sort();
    for c in cards {
        let full = c.file_name().unwrap_or_default().to_string_lossy().into_owned();
        // card1-DP-1 -> DP-1
        let name = full.split_once('-').map(|(_, n)| n.to_string()).unwrap_or(full.clone());
        if ["eDP", "LVDS", "DSI", "Writeback"].iter().any(|p| name.starts_with(p)) { continue; }
        if std::fs::read_to_string(c.join("status")).map(|s| s.trim().to_string()).unwrap_or_default() != "connected" { continue; }
        // DisplayPort: DDC/CI goes over the AUX channel, the i2c-N adapter in
        // the connector's own folder (its `ddc` link names the DM bus, which
        // a DP monitor doesn't answer on). HDMI/DVI: the `ddc` link.
        // (The first i2c-* by name, as `ls -d | head -1` took it.)
        let mut own: Vec<String> = std::fs::read_dir(&c).into_iter().flatten().flatten()
            .filter_map(|e| e.file_name().to_str().filter(|n| n.starts_with("i2c-")).map(String::from)).collect();
        own.sort();
        let own = own.first().and_then(|n| n["i2c-".len()..].parse::<u32>().ok());
        let bus = own.or_else(|| std::fs::read_link(c.join("ddc")).ok()
            .and_then(|l| l.file_name()?.to_str()?.strip_prefix("i2c-")?.parse().ok()));
        let Some(bus) = bus else { continue };
        let model = std::fs::read(c.join("edid")).ok().map(|e| edid_name(&e)).unwrap_or_default();
        out.push(serde_json::json!({"bus": bus, "connector": name, "model": model}));
    }
    out
}

/// The monitor name descriptor (tag 0xFC) of an EDID block.
fn edid_name(e: &[u8]) -> String {
    for d in (54..=108).step_by(18) {
        let Some(b) = e.get(d..d + 18) else { break };
        if b[0] == 0 && b[1] == 0 && b[3] == 0xfc {
            let s: Vec<u8> = b[5..].iter().take_while(|&&c| c != 0x0a).copied().collect();
            return String::from_utf8_lossy(&s).trim_end().to_string();
        }
    }
    String::new()
}

fn open(bus: u32) -> Result<std::fs::File, String> {
    use std::os::fd::AsRawFd;
    let f = std::fs::OpenOptions::new().read(true).write(true).open(format!("/dev/i2c-{bus}"))
        .map_err(|e| format!("/dev/i2c-{bus}: {e}"))?;
    if unsafe { libc::ioctl(f.as_raw_fd(), I2C_SLAVE as _, DDC_ADDR) } < 0 {
        return Err(format!("i2c-{bus}: {}", std::io::Error::last_os_error()));
    }
    Ok(f)
}

/// A DDC/CI packet from the host: length byte, payload, checksum (the
/// destination address 0x6E is part of the sum).
fn packet(payload: &[u8]) -> Vec<u8> {
    let mut p = vec![0x51, 0x80 | payload.len() as u8];
    p.extend(payload);
    let sum = p.iter().fold(0x6eu8, |a, b| a ^ b);
    p.push(sum);
    p
}

/// (current, max) of VCP feature `code`; a few tries, as ddcutil does.
pub fn get(bus: u32, code: u8) -> Result<(u16, u16), String> {
    let mut f = open(bus)?;
    let mut last = String::from("no reply over DDC/CI");
    for _ in 0..4 {
        f.write_all(&packet(&[0x01, code])).map_err(|e| e.to_string())?;
        std::thread::sleep(Duration::from_millis(50));
        let mut r = [0u8; 11];
        if f.read_exact(&mut r).is_err() { std::thread::sleep(Duration::from_millis(50)); continue; }
        // 6E 88 02 RC VCP TYPE MH ML SH SL CHK; the checksum covers 0x50 and the rest.
        let sum = r[..10].iter().fold(0x50u8, |a, b| a ^ b);
        if r[2] != 0x02 || r[4] != code || sum != r[10] { last = "garbled reply over DDC/CI".into(); continue; }
        if r[3] != 0 { return Err(format!("the monitor doesn't support VCP {code:02x}")); }
        return Ok((u16::from_be_bytes([r[8], r[9]]), u16::from_be_bytes([r[6], r[7]])));
    }
    Err(last)
}

pub fn set(bus: u32, code: u8, value: u16) -> Result<(), String> {
    let mut f = open(bus)?;
    let [h, l] = value.to_be_bytes();
    f.write_all(&packet(&[0x03, code, h, l])).map_err(|e| e.to_string())?;
    // Monitors want a pause before the next command.
    std::thread::sleep(Duration::from_millis(50));
    Ok(())
}

pub fn brightness_line(bus: u32) -> Result<String, String> {
    get(bus, BRIGHTNESS).map(|(cur, max)| format!("VCP 10 C {cur} {max}"))
}

pub fn set_brightness(bus: u32, value: u16) -> Result<(), String> { set(bus, BRIGHTNESS, value) }
