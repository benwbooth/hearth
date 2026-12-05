//! hearth-sysinfo: About This Computer's data (shell/services/About.qml):
//! one JSON object on stdout, built in process (CLAUDE.md: no lspci, lsusb,
//! ip, nmcli, wpctl, vulkaninfo, df): /proc, /sys with hwdata's names,
//! statvfs, getifaddrs, NetworkManager and PipeWire, the Vulkan loader,
//! arbor's socket. Nothing from KDE (it replaces KDE's Info Center). A
//! missing source just leaves its section out.
//!
//!   hearth-sysinfo            the summary (About window)
//!   hearth-sysinfo --full     the summary plus every detail section (More Info…)

use hearth_common::{emit, json, Value};
use regex::Regex;
use std::cell::OnceCell;
use std::path::Path;
use std::time::{Duration, Instant};


fn read(path: &str) -> String {
    std::fs::read_to_string(path).map(|s| s.trim().to_owned()).unwrap_or_default()
}

fn re(p: &str) -> Regex { Regex::new(p).expect("regex") }

fn isdigit(s: &str) -> bool { !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()) }

/// Python's round(x) (ties to even), as an integer.
fn round_int(x: f64) -> i64 { x.round_ties_even() as i64 }

/// Python's round(x, n): the correctly rounded decimal.
fn round_to(x: f64, n: usize) -> f64 { format!("{x:.n$}").parse().unwrap_or(x) }

/// 1536 -> "2 KB", 1.5e9 (step 1000) -> "1.5 GB".
fn human(n: f64, unit: &str, step: f64) -> String {
    let mut n = n;
    for u in ["", "K", "M", "G", "T", "P"] {
        if n < step || u == "P" {
            return if u.is_empty() || u == "K" || n >= 100.0 { format!("{n:.0} {u}{unit}") }
                   else { format!("{n:.1} {u}{unit}") };
        }
        n /= step;
    }
    unreachable!()
}

struct Uname { release: String, machine: String }

fn uname() -> Uname {
    let mut u: libc::utsname = unsafe { std::mem::zeroed() };
    let f = |a: &[libc::c_char]| unsafe { std::ffi::CStr::from_ptr(a.as_ptr()) }.to_string_lossy().into_owned();
    if unsafe { libc::uname(&mut u) } != 0 {
        return Uname { release: String::new(), machine: String::new() };
    }
    Uname { release: f(&u.release), machine: f(&u.machine) }
}

fn hostname() -> String {
    let mut buf = [0u8; 256];
    if unsafe { libc::gethostname(buf.as_mut_ptr() as *mut libc::c_char, buf.len()) } != 0 {
        return String::new();
    }
    let end = buf.iter().position(|b| *b == 0).unwrap_or(buf.len());
    String::from_utf8_lossy(&buf[..end]).into_owned()
}

// --- summary -----------------------------------------------------------------

fn machine() -> Value {
    let dmi = "/sys/class/dmi/id/";
    let vendor = read(&format!("{dmi}sys_vendor"));
    let product = read(&format!("{dmi}product_name"));
    let board = format!("{} {}", read(&format!("{dmi}board_vendor")), read(&format!("{dmi}board_name")));
    let junk = re(r"(?i)to be filled|default string|system product name|not specified|^o\.e\.m");
    let mut name = [vendor, product].into_iter().filter(|x| !x.is_empty() && !junk.is_match(x))
        .collect::<Vec<_>>().join(" ");
    if name.is_empty() { name = board.trim().to_owned(); }
    json!({"hostname": hostname(), "model": if name.is_empty() { "PC".to_owned() } else { name },
           "board": board.trim(), "chassis": read(&format!("{dmi}chassis_type"))})
}

fn cpu_count() -> i64 {
    unsafe { libc::sysconf(libc::_SC_NPROCESSORS_ONLN) }.max(0) as i64
}

fn cpu(u: &Uname) -> Value {
    let info = read("/proc/cpuinfo");
    let model = info.lines().find(|l| l.starts_with("model name"))
        .and_then(|l| l.split_once(':')).map(|(_, v)| v.trim().to_owned()).unwrap_or_default();
    let model = re(r"\(R\)|\(TM\)|CPU @.*| \d+-Core Processor|Processor").replace_all(&model, "");
    let model = re(r"\s+").replace_all(&model, " ").trim().to_owned();
    let threads = cpu_count();
    let set = |p: &str| info.lines().filter(|l| l.starts_with(p)).collect::<std::collections::HashSet<_>>().len() as i64;
    let cores = match set("core id") * set("physical id").max(1) { 0 => threads, n => n };
    let mhz = read("/sys/devices/system/cpu/cpu0/cpufreq/cpuinfo_max_freq");
    let ghz = if isdigit(&mhz) { mhz.parse::<f64>().map(|k| Value::from(round_to(k / 1e6, 1))).unwrap_or(Value::Null) }
              else { Value::Null };
    json!({"model": model, "cores": cores, "threads": threads, "maxGHz": ghz, "arch": u.machine})
}


/// PCI devices from sysfs: (slot as lspci shows it, class, vendor, device ids).
fn pci_devices() -> Vec<(String, String, String, String)> {
    let mut v: Vec<(String, String, String, String)> = std::fs::read_dir("/sys/bus/pci/devices").into_iter().flatten().flatten()
        .map(|e| {
            let p = e.path();
            let r = |f: &str| read(&p.join(f).to_string_lossy());
            let slot = e.file_name().to_string_lossy().trim_start_matches("0000:").to_string();
            (slot, r("class"), r("vendor"), r("device"))
        }).collect();
    v.sort();
    v
}

fn gpus(vk: &dyn Fn() -> Vec<Value>, db: &hearth_common::hwids::PciDb) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    for (slot, class, vid, did) in pci_devices() {
        // Display controllers (class 0x03: VGA, 3D, Display).
        if !class.trim_start_matches("0x").starts_with("03") { continue; }
        let vendor = db.vendor(&vid);
        let dev = db.device(&vid, &did);
        let name = re(r"\[(.+)\]").captures(&dev).map(|c| c[1].to_owned()).unwrap_or(dev.clone());
        let vendor = vendor.replace("Advanced Micro Devices, Inc. [AMD/ATI]", "AMD")
            .replace("NVIDIA Corporation", "NVIDIA").replace("Intel Corporation", "Intel");
        let mut vram: i64 = 0;
        for card in std::fs::read_dir("/sys/class/drm").into_iter().flatten().flatten() {
            let card = card.file_name().to_string_lossy().into_owned();
            if card.contains('-') || !card.starts_with("card") { continue; }
            let dev_path = std::fs::canonicalize(format!("/sys/class/drm/{card}/device"))
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_else(|_| format!("/sys/class/drm/{card}/device"));
            if dev_path.ends_with(&slot) || dev_path.ends_with(&format!("0000:{slot}")) {
                let v = read(&format!("/sys/class/drm/{card}/device/mem_info_vram_total"));
                vram = if isdigit(&v) { v.parse().unwrap_or(0) } else { 0 };
            }
        }
        out.push(json!({"name": format!("{vendor} {name}"), "slot": slot, "vram": vram,
            "vramText": if vram != 0 { human(vram as f64, "B", 1024.0) } else { String::new() },
            "integrated": 0 < vram && vram < 4 << 30}));
    }
    // lspci lumps a family together ("RX 7900 XT/7900 XTX/7900 GRE/7900M");
    // the Vulkan driver knows the exact card ("AMD Radeon RX 7900 XTX").
    let name_of = |g: &Value| g["name"].as_str().unwrap_or("").to_owned();
    if out.iter().any(|g| name_of(g).contains('/')) {
        let paren = re(r"\s*\(.*\)$");
        let vks: Vec<String> = vk().iter().filter_map(|g| g.get("deviceName")?.as_str())
            .map(|n| paren.replace(n.trim(), "").into_owned()).collect();
        for g in out.iter_mut() {
            let name = name_of(g);
            if !name.contains('/') { continue; }
            let first = name.split('/').next().unwrap_or("");      // "AMD Radeon RX 7900 XT"
            let words: Vec<&str> = first.split_whitespace().collect();
            let tail = words[words.len().saturating_sub(2)..].join(" ");
            let hit = vks.iter().find(|v| !words.is_empty() && v.contains(&tail));
            if let Some(h) = hit {
                g["name"] = Value::from(if h.starts_with("AMD") || h.starts_with("NVIDIA") || h.starts_with("Intel") {
                    h.clone()
                } else {
                    format!("{} {h}", name.split(' ').next().unwrap_or(""))
                });
            }
        }
    }
    out.sort_by_key(|g| (g["integrated"].as_bool().unwrap_or(false), -g["vram"].as_i64().unwrap_or(0)));
    out
}

fn memory() -> Value {
    let mut total = 0i64;
    let mut avail = 0i64;
    let mut swap = 0i64;
    for l in read("/proc/meminfo").lines() {
        let f: Vec<&str> = l.split_whitespace().collect();
        let Some(v) = f.get(1).filter(|v| isdigit(v)).and_then(|v| v.parse::<i64>().ok()) else { continue };
        match l.split(':').next().unwrap_or("") {
            "MemTotal" => total = v * 1024,
            "MemAvailable" => avail = v * 1024,
            "SwapTotal" => swap = v * 1024,
            _ => {}
        }
    }
    json!({"total": total, "installed": installed(total), "installedText": format!("{} GB", installed(total) >> 30),
           "available": avail, "swap": swap})
}

/// The kernel and firmware keep some: installed RAM is the next common
/// module total (61.9 GB visible = 64 GB installed).
fn installed(total: i64) -> i64 {
    let gib = total as f64 / (1u64 << 30) as f64;
    const SIZES: &[i64] = &[2, 4, 6, 8, 12, 16, 24, 32, 48, 64, 96, 128, 192, 256, 384, 512, 768, 1024, 1536, 2048];
    SIZES.iter().copied().find(|g| *g as f64 >= gib * 0.999).unwrap_or(gib as i64 + 1) << 30
}


fn storage() -> Vec<Value> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for m in hearth_common::mounts(&["tmpfs", "devtmpfs", "efivarfs", "overlay", "squashfs", "fuse.portal"]) {
        let f = [m.source.as_str(), m.fstype.as_str(), "", "", "", m.target.as_str()];
        if !f[0].starts_with("/dev/") { continue; }
        if seen.contains(f[0]) || ["/nix/store", "/boot", "/efi"].iter().any(|p| f[5].starts_with(p)) { continue; }
        seen.insert(f[0].to_owned());
        let (size, used, free) = (m.size as i64, m.used as i64, m.avail as i64);
        if size < 1 << 30 { continue; }
        let base = f[5].rsplit('/').next().unwrap_or("");
        let label = if f[5] == "/" { "System" } else if base.is_empty() { f[5] } else { base };
        out.push(json!({"device": f[0], "fstype": f[1], "size": size, "used": used, "free": free, "mount": f[5],
            "label": label, "sizeText": human(size as f64, "B", 1000.0), "freeText": human(free as f64, "B", 1000.0)}));
    }
    out
}

fn os_info(u: &Uname) -> Value {
    let mut rel = std::collections::HashMap::new();
    for l in read("/etc/os-release").lines() {
        if let Some((k, v)) = l.split_once('=') {
            rel.insert(k.to_owned(), v.trim_matches('"').to_owned());
        }
    }
    let get = |k: &str, d: &str| rel.get(k).cloned().unwrap_or_else(|| d.to_owned());
    let arbor = hearth_common::arbor::request(&json!("Version"), Duration::from_secs(4)).ok()
        .and_then(|v| v.as_str().map(String::from)).unwrap_or_default();
    let uptime = read("/proc/uptime");
    let uptime = uptime.split_whitespace().next().and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0) as i64;
    json!({"name": get("NAME", "Linux"), "pretty": get("PRETTY_NAME", ""), "version": get("VERSION_ID", ""),
           "codename": get("VERSION_CODENAME", ""), "nixos": nixos_version(&get("VERSION", "")),
           "kernel": u.release, "arbor": arbor.replace("arbor ", ""),
           "hearth": std::env::var("HEARTH_VERSION").unwrap_or_else(|_| "development checkout".into()),
           "uptime": uptime})
}

/// Python truthiness of a JSON value.
fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false, Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
        Value::String(s) => !s.is_empty(), Value::Array(a) => !a.is_empty(), Value::Object(o) => !o.is_empty(),
    }
}

fn displays_from(data: &Value) -> Vec<Value> {
    let mut out = Vec::new();
    let Some(data) = data.as_object() else { return out };
    for (name, o) in data {
        let Some(o) = o.as_object() else { continue };
        let modes = o.get("modes").filter(|m| truthy(m)).and_then(|m| m.as_array()).cloned().unwrap_or_default();
        let mode = o.get("current_mode").and_then(|c| c.as_u64())
            .and_then(|c| modes.get(c as usize)).cloned();
        let empty = json!({});
        let logical = o.get("logical").filter(|l| truthy(l)).unwrap_or(&empty);
        let size = o.get("physical_size").filter(|s| truthy(s)).cloned().unwrap_or(json!([0, 0]));
        let w = size.get(0).and_then(|v| v.as_f64()).unwrap_or(0.0);
        let h = size.get(1).and_then(|v| v.as_f64()).unwrap_or(0.0);
        let inches = if w != 0.0 { Value::from(round_int((w * w + h * h).sqrt() / 25.4)) } else { Value::Null };
        let m = |k: &str| mode.as_ref().and_then(|m| m.get(k)).cloned().unwrap_or(Value::from(0));
        let refresh = mode.as_ref().and_then(|m| m.get("refresh_rate")).and_then(|r| r.as_f64())
            .map(|r| round_int(r / 1000.0)).unwrap_or(0);
        out.push(json!({"name": name, "make": o.get("make").cloned().unwrap_or(json!("")),
            "model": o.get("model").cloned().unwrap_or(json!("")),
            "width": m("width"), "height": m("height"), "refresh": refresh,
            "scale": logical.get("scale").cloned().unwrap_or(Value::Null), "inches": inches}));
    }
    out
}

fn displays() -> Vec<Value> {
    let data = hearth_common::arbor::request(&json!("Outputs"), Duration::from_secs(4)).unwrap_or(json!({}));
    displays_from(&data)
}

// --- More Info… --------------------------------------------------------------

fn pci(db: &hearth_common::hwids::PciDb) -> Vec<Value> {
    pci_devices().into_iter().map(|(slot, class, v, d)| json!({"slot": slot,
        "class": db.class(&class), "vendor": db.vendor(&v), "device": db.device(&v, &d)})).collect()
}

/// USB devices from sysfs, named from usb.ids (else the device's own
/// strings), root hubs left out: what lsusb listed.
fn usb() -> Vec<Value> {
    let mut rows: Vec<(u32, u32, Value)> = Vec::new();
    for e in std::fs::read_dir("/sys/bus/usb/devices").into_iter().flatten().flatten() {
        let p = e.path();
        let r = |f: &str| read(&p.join(f).to_string_lossy());
        let (vid, pid) = (r("idVendor"), r("idProduct"));
        if vid.is_empty() || vid == "1d6b" { continue; }
        let (bus, dev): (u32, u32) = (r("busnum").parse().unwrap_or(0), r("devnum").parse().unwrap_or(0));
        let (vn, pn) = hearth_common::hwids::usb_names(&vid, &pid);
        let (vn, pn) = (if vn.is_empty() { r("manufacturer") } else { vn }, if pn.is_empty() { r("product") } else { pn });
        let name = format!("{vn} {pn}").trim().to_string();
        rows.push((bus, dev, json!({"bus": format!("{bus:03}"), "device": format!("{dev:03}"), "id": format!("{vid}:{pid}"),
            "name": if name.is_empty() { "Unknown device".to_string() } else { name }})));
    }
    rows.sort_by_key(|r| (r.0, r.1));
    rows.into_iter().map(|r| r.2).collect()
}

fn inputs_from(text: &str) -> Vec<Value> {
    let mut out = Vec::new();
    let mut name: Option<String> = None;
    for line in text.lines() {
        if let Some(n) = line.strip_prefix("N: Name=") {
            name = Some(n.trim_matches('"').to_owned());
        } else if let (Some(h), Some(n)) = (line.strip_prefix("H: Handlers="), name.as_ref()) {
            let kind = if h.contains("kbd") && !h.contains("mouse") { "Keyboard" }
                       else if h.contains("mouse") { "Mouse / touchpad" } else { "" };
            if !kind.is_empty() && !n.is_empty() {
                out.push(json!({"name": n, "kind": kind}));
            }
            if !n.is_empty() { name = None; }
        }
    }
    out
}



/// NetworkManager's devices: interface -> (type as nmcli says it, connection).
fn nm_devices() -> std::collections::HashMap<String, (String, String)> {
    let mut out = std::collections::HashMap::new();
    let Ok(conn) = hearth_common::bus::system() else { return out };
    const NM: &str = "org.freedesktop.NetworkManager";
    let Ok(mgr) = hearth_common::proxy(&conn, NM, "/org/freedesktop/NetworkManager", NM) else { return out };
    let Ok(devs) = mgr.call::<_, _, Vec<zbus::zvariant::OwnedObjectPath>>("GetDevices", &()) else { return out };
    for d in devs {
        let Ok(p) = hearth_common::proxy(&conn, NM, d.as_str(), "org.freedesktop.NetworkManager.Device") else { continue };
        let iface: String = p.get_property("Interface").unwrap_or_default();
        let ty = match p.get_property::<u32>("DeviceType").unwrap_or(0) {
            1 => "ethernet", 2 => "wifi", 5 => "bt", 8 => "modem", 11 => "vlan", 13 => "bridge", 14 => "loopback",
            16 => "tun", 20 => "veth", 22 => "wireguard", 29 => "wifi-p2p", 32 => "loopback", _ => "",
        };
        let ac: zbus::zvariant::OwnedObjectPath = p.get_property("ActiveConnection")
            .unwrap_or_else(|_| zbus::zvariant::OwnedObjectPath::try_from("/").unwrap());
        let id = if ac.as_str() == "/" { String::new() } else {
            hearth_common::proxy(&conn, NM, ac.as_str(), "org.freedesktop.NetworkManager.Connection.Active").ok()
                .and_then(|a| a.get_property::<String>("Id").ok()).unwrap_or_default()
        };
        out.insert(iface, (ty.to_string(), id));
    }
    out
}

/// Interfaces with their MAC, state and global addresses (getifaddrs +
/// sysfs), typed by NetworkManager: what `ip -j addr` + nmcli gave.
fn network() -> Vec<Value> {
    let nm = nm_devices();
    let mut addrs: std::collections::BTreeMap<String, Vec<String>> = std::collections::BTreeMap::new();
    let mut names: Vec<String> = Vec::new();
    unsafe {
        let mut ifa: *mut libc::ifaddrs = std::ptr::null_mut();
        if libc::getifaddrs(&mut ifa) == 0 {
            let mut cur = ifa;
            while !cur.is_null() {
                let a = &*cur;
                let name = std::ffi::CStr::from_ptr(a.ifa_name).to_string_lossy().into_owned();
                if !names.contains(&name) { names.push(name.clone()); }
                if !a.ifa_addr.is_null() && !a.ifa_netmask.is_null() {
                    match (*a.ifa_addr).sa_family as i32 {
                        libc::AF_INET => {
                            let ip = std::net::Ipv4Addr::from(u32::from_be((*(a.ifa_addr as *const libc::sockaddr_in)).sin_addr.s_addr));
                            let mask = u32::from_be((*(a.ifa_netmask as *const libc::sockaddr_in)).sin_addr.s_addr).count_ones();
                            if !ip.is_loopback() && !ip.is_link_local() { addrs.entry(name).or_default().push(format!("{ip}/{mask}")); }
                        }
                        libc::AF_INET6 => {
                            let ip = std::net::Ipv6Addr::from((*(a.ifa_addr as *const libc::sockaddr_in6)).sin6_addr.s6_addr);
                            let mask: u32 = (*(a.ifa_netmask as *const libc::sockaddr_in6)).sin6_addr.s6_addr.iter().map(|b| b.count_ones()).sum();
                            let link_local = (ip.segments()[0] & 0xffc0) == 0xfe80;
                            if !ip.is_loopback() && !link_local { addrs.entry(name).or_default().push(format!("{ip}/{mask}")); }
                        }
                        _ => {}
                    }
                }
                cur = a.ifa_next;
            }
            libc::freeifaddrs(ifa);
        }
    }
    let mut out = Vec::new();
    for name in names {
        if name == "lo" || ["veth", "br-", "docker", "virbr"].iter().any(|p| name.starts_with(p)) { continue; }
        let n = nm.get(&name);
        let sys = |f: &str| read(&format!("/sys/class/net/{name}/{f}"));
        out.push(json!({"name": name, "mac": sys("address"), "state": sys("operstate").to_uppercase(),
            "type": n.map(|n| n.0.as_str()).unwrap_or(""), "connection": n.map(|n| n.1.as_str()).unwrap_or(""),
            "addresses": addrs.get(&name).cloned().unwrap_or_default()}));
    }
    out
}

/// Sinks and sources from PipeWire: names, the default, volume (as wpctl
/// shows it, in %) and mute.
fn audio() -> Value {
    let Ok((outs, ins)) = crate::pw_audio::devices() else { return json!({"outputs": [], "inputs": []}) };
    let rows = |v: Vec<crate::pw_audio::Device>| v.into_iter().map(|d| json!({"name": d.name, "default": d.default,
        "volume": d.volume.map(|x| round_int(x * 100.0)), "muted": d.muted})).collect::<Vec<_>>();
    json!({"outputs": rows(outs), "inputs": rows(ins)})
}

/// The Vulkan devices (llvmpipe left out): deviceName, driverName,
/// driverInfo, apiVersion, from the loader in process (vulkaninfo before).
fn vulkan() -> Vec<Value> {
    use ash::vk;
    // NixOS keeps the drivers' manifests here; some environments miss it.
    let dirs = std::env::var("XDG_DATA_DIRS").unwrap_or_default();
    if !dirs.contains("/run/opengl-driver/share") {
        // SAFETY: hearth-sysinfo is single-threaded here.
        unsafe { std::env::set_var("XDG_DATA_DIRS", format!("/run/opengl-driver/share:{}",
            if dirs.is_empty() { "/run/current-system/sw/share" } else { &dirs })); }
    }
    let entry = match option_env!("HEARTH_VULKAN_LOADER") {
        Some(p) => unsafe { ash::Entry::load_from(p) },
        None => unsafe { ash::Entry::load() },
    };
    let Ok(entry) = entry else { return Vec::new() };
    let app = vk::ApplicationInfo::default().api_version(vk::API_VERSION_1_1);
    let Ok(inst) = (unsafe { entry.create_instance(&vk::InstanceCreateInfo::default().application_info(&app), None) }) else { return Vec::new() };
    let mut out = Vec::new();
    for pd in unsafe { inst.enumerate_physical_devices() }.unwrap_or_default() {
        let mut drv = vk::PhysicalDeviceDriverProperties::default();
        let mut p2 = vk::PhysicalDeviceProperties2::default().push_next(&mut drv);
        unsafe { inst.get_physical_device_properties2(pd, &mut p2) };
        let p = p2.properties;
        let name = p.device_name_as_c_str().map(|c| c.to_string_lossy().into_owned()).unwrap_or_default();
        if name.contains("llvmpipe") { continue; }
        let v = p.api_version;
        out.push(json!({"deviceName": name,
            "driverName": drv.driver_name_as_c_str().map(|c| c.to_string_lossy().into_owned()).unwrap_or_default(),
            "driverInfo": drv.driver_info_as_c_str().map(|c| c.to_string_lossy().into_owned()).unwrap_or_default(),
            "apiVersion": format!("{}.{}.{}", vk::api_version_major(v), vk::api_version_minor(v), vk::api_version_patch(v))}));
    }
    unsafe { inst.destroy_instance(None) };
    out
}

fn firmware() -> Value {
    let dmi = |f: &str| read(&format!("/sys/class/dmi/id/{f}"));
    let mut secure = Value::Null;
    let vars = "/sys/firmware/efi/efivars";
    if let Some(sb) = std::fs::read_dir(vars).into_iter().flatten().flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned()).find(|f| f.starts_with("SecureBoot-"))
    {
        if let Ok(b) = std::fs::read(format!("{vars}/{sb}")) {
            if let Some(last) = b.last() { secure = Value::from(*last == 1); }
        }
    }
    json!({"biosVendor": dmi("bios_vendor"), "biosVersion": dmi("bios_version"), "biosDate": dmi("bios_date"),
           "board": format!("{} {}", dmi("board_vendor"), dmi("board_name")).trim(),
           "boardVersion": dmi("board_version"),
           "boot": if Path::new("/sys/firmware/efi").is_dir() { "UEFI" } else { "BIOS (legacy)" },
           "secureBoot": secure})
}

fn energy() -> Vec<Value> {
    let base = "/sys/class/power_supply";
    let mut names: Vec<String> = std::fs::read_dir(base).into_iter().flatten().flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    names.sort();
    let mut out = Vec::new();
    for name in names {
        let p = format!("{base}/{name}");
        let r = |f: &str| read(&format!("{p}/{f}"));
        let or = |a: String, b: &str| if a.is_empty() { r(b) } else { a };
        match r("type").as_str() {
            "Battery" => {
                let full = or(r("energy_full"), "charge_full");
                let design = or(r("energy_full_design"), "charge_full_design");
                let health = match (full.parse::<f64>(), design.parse::<f64>()) {
                    (Ok(f), Ok(d)) if isdigit(&full) && isdigit(&design) && d != 0.0 => Value::from(round_int(100.0 * f / d)),
                    _ => Value::Null,
                };
                out.push(json!({"name": name, "kind": "Battery", "status": r("status"), "capacity": r("capacity"),
                    "health": health, "cycles": r("cycle_count"), "model": r("model_name")}));
            }
            "Mains" => out.push(json!({"name": name, "kind": "Power adapter", "online": r("online") == "1"})),
            _ => {}
        }
    }
    out
}


pub fn main(args: Vec<String>) -> anyhow::Result<i32> {
    let full = args.iter().skip(1).any(|a| a == "--full");
    let t0 = Instant::now();
    let u = uname();
    // The Vulkan drivers: asked at most once.
    let vk_cell = OnceCell::new();
    let vk = || vk_cell.get_or_init(vulkan).clone();
    let pci_db = hearth_common::hwids::PciDb::load();
    let mut info = json!({"machine": machine(), "cpu": cpu(&u), "gpus": gpus(&vk, &pci_db), "memory": memory(),
        "storage": storage(), "os": os_info(&u), "displays": displays()});
    if full {
        let extra = json!({"pci": pci(&pci_db), "usb": usb(), "inputs": inputs_from(&read("/proc/bus/input/devices")),
            "audio": audio(), "network": network(),
            "firmware": firmware(), "energy": energy(), "graphics": vk()});
        for (k, v) in extra.as_object().cloned().unwrap_or_default() { info[k] = v; }
    }
    info["seconds"] = Value::from(round_to(t0.elapsed().as_secs_f64(), 2));
    emit(&info);
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn human_sizes() {
        assert_eq!(human(0.0, "B", 1024.0), "0 B");
        assert_eq!(human(1536.0, "B", 1024.0), "2 KB");
        assert_eq!(human(2560.0, "B", 1024.0), "2 KB");
        assert_eq!(human(25753026560.0, "B", 1024.0), "24.0 GB");
        assert_eq!(human(1.5e9, "B", 1000.0), "1.5 GB");
        assert_eq!(human(512e9, "B", 1000.0), "512 GB");
    }

    #[test]
    fn rounding_like_python() {
        assert_eq!(round_int(2.5), 2);
        assert_eq!(round_int(3.5), 4);
        assert_eq!(round_to(5.75, 1), 5.8);
        assert_eq!(installed(66_458_210_304), 64 << 30);
    }

            #[test]
    fn displays_json() {
        let d = json!({"DP-1": {"make": "LG", "model": "OLED", "modes": [{"width": 3840, "height": 2160, "refresh_rate": 119880}],
            "current_mode": 0, "logical": {"scale": 1.5}, "physical_size": [600, 340]}, "X": {"modes": []}});
        assert_eq!(displays_from(&d), vec![
            json!({"name": "DP-1", "make": "LG", "model": "OLED", "width": 3840, "height": 2160, "refresh": 120, "scale": 1.5, "inches": 27}),
            json!({"name": "X", "make": "", "model": "", "width": 0, "height": 0, "refresh": 0, "scale": null, "inches": null})]);
    }

    #[test]
    fn input_devices() {
        let t = "N: Name=\"Kbd\"\nH: Handlers=sysrq kbd event3\n\nN: Name=\"Mouse\"\nH: Handlers=mouse0 event4\nN: Name=\"Power\"\nH: Handlers=event0\n";
        assert_eq!(inputs_from(t), vec![json!({"name": "Kbd", "kind": "Keyboard"}), json!({"name": "Mouse", "kind": "Mouse / touchpad"})]);
    }

    }

/// What `nixos-version` prints: the system's version file plus the
/// codename os-release has in parentheses ("26.11.2026... (Zokor)").
fn nixos_version(os_version: &str) -> String {
    let v = read("/run/current-system/nixos-version").trim().to_owned();
    if v.is_empty() { return v; }
    match os_version.find('(') {
        Some(i) => format!("{v} {}", &os_version[i..]),
        None => v,
    }
}
