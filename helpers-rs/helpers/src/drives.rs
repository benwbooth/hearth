//! hearth-drives: removable drives through UDisks2 over D-Bus, for the
//! Drives menu (bar/indicators/Drives.qml), instead of lsblk and udisksctl.
//!
//!   hearth-drives watch           {"devices": [...]} now and after each UDisks2 change
//!                                 (debounced), until stdout closes
//!   hearth-drives mount DEV       mount a filesystem (/dev/sdb1); prints where
//!   hearth-drives unmount DEV
//!   hearth-drives remove DISK     unmount its filesystems, then power the drive off
//!
//! A device: {path, title, size, tran, filesystems: [{path, label, size,
//! fstype, mountpoint, used, total}]} (what the menu showed from lsblk).
//! Nothing here ever asks for a password (auth.no_user_interaction).

use std::collections::HashMap;
use std::time::{Duration, Instant};

use anyhow::Result;
use hearth_common::{emit, json};
use serde_json::Value;
use zbus::blocking::Connection;
use zbus::zvariant::{OwnedObjectPath, OwnedValue};

const UD: &str = "org.freedesktop.UDisks2";
const UD_PATH: &str = "/org/freedesktop/UDisks2";
const BLOCK: &str = "org.freedesktop.UDisks2.Block";
const FS: &str = "org.freedesktop.UDisks2.Filesystem";
const DRIVE: &str = "org.freedesktop.UDisks2.Drive";
const PART: &str = "org.freedesktop.UDisks2.Partition";

type Props = HashMap<String, OwnedValue>;
type Objects = HashMap<OwnedObjectPath, HashMap<String, Props>>;

fn e(err: impl std::fmt::Display) -> String {
    let s = err.to_string();
    match s.split_once(": ") {
        Some((name, rest)) if name.contains('.') && !name.contains(' ') => rest.to_string(),
        _ => s,
    }
}

fn objects(conn: &Connection) -> Result<Objects, String> {
    hearth_common::proxy(conn, UD, UD_PATH, "org.freedesktop.DBus.ObjectManager").map_err(e)?
        .call("GetManagedObjects", &()).map_err(e)
}

fn prop<'a>(o: &'a HashMap<String, Props>, iface: &str, key: &str) -> Option<&'a OwnedValue> {
    o.get(iface)?.get(key)
}
fn text(o: &HashMap<String, Props>, iface: &str, key: &str) -> String {
    prop(o, iface, key).and_then(|v| String::try_from(v.try_clone().ok()?).ok()).unwrap_or_default()
}
fn num(o: &HashMap<String, Props>, iface: &str, key: &str) -> u64 {
    prop(o, iface, key).and_then(|v| u64::try_from(v).ok()).unwrap_or(0)
}
fn flag(o: &HashMap<String, Props>, iface: &str, key: &str) -> bool {
    prop(o, iface, key).and_then(|v| bool::try_from(v).ok()).unwrap_or(false)
}
fn path(o: &HashMap<String, Props>, iface: &str, key: &str) -> String {
    prop(o, iface, key).and_then(|v| OwnedObjectPath::try_from(v.try_clone().ok()?).ok())
        .map(|p| p.to_string()).unwrap_or_else(|| "/".into())
}
/// A NUL-terminated byte string (Block.Device, MountPoints entries).
fn bytes_text(v: &OwnedValue) -> String {
    let b: Vec<u8> = Vec::<u8>::try_from(v.try_clone().unwrap_or_else(|_| OwnedValue::from(0u8))).unwrap_or_default();
    String::from_utf8_lossy(b.split(|&c| c == 0).next().unwrap_or(&[])).into_owned()
}
fn device(o: &HashMap<String, Props>) -> String {
    prop(o, BLOCK, "Device").map(bytes_text).unwrap_or_default()
}
fn mountpoints(o: &HashMap<String, Props>) -> Vec<String> {
    let Some(v) = prop(o, FS, "MountPoints") else { return Vec::new() };
    let list: Vec<Vec<u8>> = Vec::<Vec<u8>>::try_from(v.try_clone().unwrap_or_else(|_| OwnedValue::from(0u8))).unwrap_or_default();
    list.iter().map(|b| String::from_utf8_lossy(b.split(|&c| c == 0).next().unwrap_or(&[])).into_owned())
        .filter(|s| !s.is_empty()).collect()
}

/// (used, total) bytes of the filesystem mounted at `mp` (statvfs, as lsblk).
fn usage(mp: &str) -> (u64, u64) {
    let Ok(c) = std::ffi::CString::new(mp) else { return (0, 0) };
    let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(c.as_ptr(), &mut st) } != 0 { return (0, 0); }
    let total = st.f_blocks as u64 * st.f_frsize as u64;
    let free = st.f_bfree as u64 * st.f_frsize as u64;
    (total.saturating_sub(free), total)
}

fn basename(p: &str) -> &str { p.rsplit('/').next().unwrap_or(p) }

fn devices(objs: &Objects) -> Vec<Value> {
    // A block's drive, through an unlocked LUKS mapping's backing device too.
    let drive_of = |o: &HashMap<String, Props>| -> String {
        let d = path(o, BLOCK, "Drive");
        if d != "/" { return d; }
        let back = path(o, BLOCK, "CryptoBackingDevice");
        objs.iter().find(|(p, _)| p.as_str() == back).map(|(_, b)| path(b, BLOCK, "Drive")).unwrap_or_else(|| "/".into())
    };
    let mut out: Vec<(String, Value)> = Vec::new();
    for (dpath, d) in objs.iter().filter(|(_, o)| o.contains_key(DRIVE)) {
        let bus = text(d, DRIVE, "ConnectionBus");
        let removable = flag(d, DRIVE, "Removable") || flag(d, DRIVE, "MediaRemovable")
            || ["usb", "sdio", "ieee1394"].contains(&bus.as_str());
        if !removable { continue; }
        // The whole-disk block: on this drive, no Partition, not a mapping.
        let Some((_, disk)) = objs.iter().find(|(_, o)| o.contains_key(BLOCK) && !o.contains_key(PART)
            && path(o, BLOCK, "Drive") == dpath.as_str()) else { continue };
        let mut fss: Vec<(String, Value)> = Vec::new();
        for (_, b) in objs.iter().filter(|(_, o)| o.contains_key(BLOCK) && drive_of(o) == dpath.as_str()) {
            let fstype = text(b, BLOCK, "IdType");
            if !b.contains_key(FS) || fstype.is_empty() || fstype == "swap" || fstype == "crypto_LUKS" { continue; }
            if flag(b, BLOCK, "HintIgnore") { continue; }
            let dev = device(b);
            let mp = mountpoints(b).into_iter().next().unwrap_or_default();
            let (used, total) = if mp.is_empty() { (0, 0) } else { usage(&mp) };
            let label = text(b, BLOCK, "IdLabel");
            fss.push((dev.clone(), json!({
                "path": dev, "label": if label.is_empty() { basename(&dev).to_string() } else { label },
                "size": num(b, BLOCK, "Size"), "fstype": fstype, "mountpoint": mp, "used": used, "total": total,
            })));
        }
        if fss.is_empty() { continue; }
        fss.sort_by(|a, b| a.0.cmp(&b.0));
        let dev = device(disk);
        let model = [text(d, DRIVE, "Vendor"), text(d, DRIVE, "Model")].iter().map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ");
        let first_label = fss[0].1.get("label").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let title = if !model.is_empty() { model } else if !first_label.is_empty() { first_label } else { basename(&dev).to_string() };
        let tran = match bus.as_str() { "sdio" => "mmc".to_string(), other => other.to_string() };
        out.push((dev.clone(), json!({
            "path": dev, "title": title, "size": num(disk, BLOCK, "Size"), "tran": tran,
            "filesystems": fss.into_iter().map(|f| f.1).collect::<Vec<_>>(),
        })));
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out.into_iter().map(|d| d.1).collect()
}

fn watch() -> Result<i32> {
    let conn = hearth_common::bus::system()?;
    let rule = zbus::MatchRule::builder().msg_type(zbus::message::Type::Signal).sender(UD)?.build();
    let mut it = zbus::blocking::MessageIterator::for_match_rule(rule, &conn, None)?;
    let read = |c: &Connection| objects(c).map(|o| devices(&o)).unwrap_or_default();
    let mut last = read(&conn);
    emit(&json!({"devices": last}));
    let (tx, rx) = std::sync::mpsc::channel::<()>();
    std::thread::spawn(move || { while it.next().is_some() { if tx.send(()).is_err() { return; } } });
    loop {
        // Changes, or every 10 s anyway (used space on a mounted stick).
        match rx.recv_timeout(Duration::from_secs(10)) {
            Ok(()) => {
                let mut until = Instant::now() + Duration::from_millis(400);
                loop {
                    match rx.recv_timeout(until.saturating_duration_since(Instant::now())) {
                        Ok(()) => until = Instant::now() + Duration::from_millis(400),
                        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => break,
                        Err(_) => return Ok(0),
                    }
                }
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(_) => return Ok(0),
        }
        let now = read(&conn);
        if now != last { emit(&json!({"devices": now})); last = now; }
    }
}

fn no_ui() -> HashMap<&'static str, zbus::zvariant::Value<'static>> {
    HashMap::from([("auth.no_user_interaction", zbus::zvariant::Value::from(true))])
}

/// The object whose block device is `dev` (/dev/sdb1).
fn find<'a>(objs: &'a Objects, dev: &str) -> Option<(&'a OwnedObjectPath, &'a HashMap<String, Props>)> {
    objs.iter().find(|(_, o)| o.contains_key(BLOCK) && device(o) == dev)
}

fn act(verb: &str, dev: &str) -> Result<(), String> {
    // Mounting a big disk or flushing a slow stick takes a while.
    let conn = hearth_common::bus::system_timeout(Duration::from_secs(300)).map_err(e)?;
    let objs = objects(&conn)?;
    let (opath, o) = find(&objs, dev).ok_or_else(|| format!("{dev} isn't there any more"))?;
    match verb {
        "mount" => {
            let fs = hearth_common::proxy(&conn, UD, opath.as_str(), FS).map_err(e)?;
            let at: String = fs.call("Mount", &(no_ui(),)).map_err(|x| format!("Error mounting {dev}: {}", e(x)))?;
            println!("Mounted {dev} at {at}");
            Ok(())
        }
        "unmount" => {
            let fs = hearth_common::proxy(&conn, UD, opath.as_str(), FS).map_err(e)?;
            fs.call_method("Unmount", &(no_ui(),)).map_err(|x| format!("Error unmounting {dev}: {}", e(x)))?;
            Ok(())
        }
        "remove" => {
            let drive = path(o, BLOCK, "Drive");
            if drive == "/" { return Err(format!("{dev} isn't a drive")); }
            // Every mounted filesystem on that drive (LUKS mappings included).
            for (p, b) in objs.iter().filter(|(_, b)| b.contains_key(FS) && !mountpoints(b).is_empty()) {
                let back = path(b, BLOCK, "CryptoBackingDevice");
                let on = path(b, BLOCK, "Drive") == drive
                    || objs.iter().any(|(bp, bb)| bp.as_str() == back && path(bb, BLOCK, "Drive") == drive);
                if !on { continue; }
                let fs = hearth_common::proxy(&conn, UD, p.as_str(), FS).map_err(e)?;
                fs.call_method("Unmount", &(no_ui(),)).map_err(|x| format!("Error unmounting {}: {}", device(b), e(x)))?;
            }
            let d = hearth_common::proxy(&conn, UD, drive.as_str(), DRIVE).map_err(e)?;
            d.call_method("PowerOff", &(no_ui(),)).map_err(|x| format!("Error powering off {dev}: {}", e(x)))?;
            Ok(())
        }
        _ => Err(format!("unknown action {verb}")),
    }
}

pub fn main(args: Vec<String>) -> Result<i32> {
    match (args.get(1).map(String::as_str), args.get(2)) {
        (Some("watch"), _) => watch(),
        (Some(v @ ("mount" | "unmount" | "remove")), Some(dev)) => match act(v, dev) {
            Ok(()) => Ok(0),
            Err(err) => { eprintln!("{err}"); Ok(1) }
        },
        _ => { eprintln!("usage: hearth-drives watch | mount DEV | unmount DEV | remove DISK"); Ok(2) }
    }
}
