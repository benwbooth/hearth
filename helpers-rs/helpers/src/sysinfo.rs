//! hearth-sysinfo: About This Computer's data (shell/services/About.qml):
//! one JSON object on stdout, built from /proc, /sys and standard tools
//! (lspci, lsusb, ip, nmcli, wpctl, vulkaninfo, df). Nothing from KDE (it
//! replaces KDE's Info Center). Each probe has a short timeout; a missing
//! tool just leaves its section out.
//!
//!   hearth-sysinfo            the summary (About window)
//!   hearth-sysinfo --full     the summary plus every detail section (More Info…)

use hearth_common::{emit, json, Value};
use regex::Regex;
use std::cell::OnceCell;
use std::path::Path;
use std::time::{Duration, Instant};

fn run(cmd: &[&str], timeout: u64) -> String {
    if hearth_common::which(cmd[0]).is_none() {
        return String::new();
    }
    let mut c = std::process::Command::new(cmd[0]);
    c.args(&cmd[1..]);
    // NixOS keeps the Vulkan drivers here; some environments miss it.
    if cmd[0] == "vulkaninfo" {
        let dirs = std::env::var("XDG_DATA_DIRS").ok();
        if !dirs.as_deref().unwrap_or("").contains("/run/opengl-driver/share") {
            c.env("XDG_DATA_DIRS", format!("/run/opengl-driver/share:{}",
                dirs.as_deref().unwrap_or("/run/current-system/sw/share")));
        }
    }
    hearth_common::run_timeout(&mut c, Duration::from_secs(timeout))
        .map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default()
}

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

fn quoted(line: &str) -> Vec<String> {
    re(r#""([^"]*)""#).captures_iter(line).map(|c| c[1].to_owned()).collect()
}

fn gpus(vk: &dyn Fn() -> String) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    let id_tail = re(r"\s*\[[0-9a-f]{4}\]$");
    for line in run(&["lspci", "-mm", "-nn"], 4).lines() {
        let parts = quoted(line);
        if parts.len() < 3 || !re("VGA|3D|Display").is_match(&parts[0]) { continue; }
        let slot = line.split_whitespace().next().unwrap_or("").to_owned();
        let vendor = id_tail.replace(&parts[1], "").into_owned();
        let dev = id_tail.replace(&parts[2], "").into_owned();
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
        let vks: Vec<String> = re(r"deviceName\s*=\s*(.*)").captures_iter(&vk())
            .map(|c| paren.replace(c[1].trim(), "").into_owned()).collect();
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

/// Python's str.split(None, n): at most n splits, the last part keeps the rest.
fn split_max(s: &str, n: usize) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = s.trim_start();
    while !rest.is_empty() {
        if out.len() == n { out.push(rest); break; }
        let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        out.push(&rest[..end]);
        rest = rest[end..].trim_start();
    }
    out
}

fn storage() -> Vec<Value> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    let df = run(&["df", "-B1", "--output=source,fstype,size,used,avail,target", "-x", "tmpfs", "-x", "devtmpfs",
                   "-x", "efivarfs", "-x", "overlay", "-x", "squashfs", "-x", "fuse.portal"], 4);
    for line in df.lines().skip(1) {
        let f = split_max(line, 5);
        if f.len() < 6 || !f[0].starts_with("/dev/") { continue; }
        if seen.contains(f[0]) || ["/nix/store", "/boot", "/efi"].iter().any(|p| f[5].starts_with(p)) { continue; }
        seen.insert(f[0].to_owned());
        let (Ok(size), Ok(used), Ok(free)) = (f[2].parse::<i64>(), f[3].parse::<i64>(), f[4].parse::<i64>()) else { continue };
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
    let arbor = run(&["arbor", "--version"], 4).trim().to_owned();
    let uptime = read("/proc/uptime");
    let uptime = uptime.split_whitespace().next().and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0) as i64;
    json!({"name": get("NAME", "Linux"), "pretty": get("PRETTY_NAME", ""), "version": get("VERSION_ID", ""),
           "codename": get("VERSION_CODENAME", ""), "nixos": run(&["nixos-version"], 4).trim(),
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
    let txt = run(&["arbor", "msg", "--json", "outputs"], 4);
    let data = serde_json::from_str(if txt.trim().is_empty() { "{}" } else { &txt }).unwrap_or(json!({}));
    displays_from(&data)
}

// --- More Info… --------------------------------------------------------------

fn pci() -> Vec<Value> {
    run(&["lspci", "-mm"], 4).lines().filter_map(|line| {
        let p = quoted(line);
        (p.len() >= 3).then(|| json!({"slot": line.split_whitespace().next().unwrap_or(""),
            "class": p[0], "vendor": p[1], "device": p[2]}))
    }).collect()
}

fn usb() -> Vec<Value> {
    let r = re(r"^Bus (\d+) Device (\d+): ID ([0-9a-f:]+) ?(.*)");
    run(&["lsusb"], 4).lines().filter_map(|line| {
        let m = r.captures(line)?;
        if m[4].to_lowercase().contains("root hub") { return None; }
        Some(json!({"bus": &m[1], "device": &m[2], "id": &m[3],
                    "name": if m[4].is_empty() { "Unknown device" } else { &m[4] }}))
    }).collect()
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

fn audio_from(text: &str) -> Value {
    let mut outputs = Vec::new();
    let mut inputs = Vec::new();
    let mut section: Option<bool> = None; // Some(true) = outputs
    let other = re(r"^(Sink endpoints|Source endpoints|Filters|Streams|Devices|Clients|Video|Settings):");
    let item = re(r"^\*?\s*\d+\.");
    let entry = re(r"^\*?\s*\d+\.\s*(.*?)(\s*\[vol: ([\d.]+)( MUTED)?\])?$");
    for line in text.lines() {
        let s = line.trim_matches(|c| " │├└─".contains(c));
        if s.starts_with("Sinks:") { section = Some(true); }
        else if s.starts_with("Sources:") { section = Some(false); }
        else if other.is_match(s) { section = None; }
        else if let Some(out) = section.filter(|_| item.is_match(s)) {
            if let Some(m) = entry.captures(s) {
                let vol = m.get(3).and_then(|v| v.as_str().parse::<f64>().ok()).map(|v| round_int(v * 100.0));
                let e = json!({"name": m[1].trim(), "default": s.starts_with('*'), "volume": vol, "muted": m.get(4).is_some()});
                if out { outputs.push(e) } else { inputs.push(e) }
            }
        }
    }
    json!({"outputs": outputs, "inputs": inputs})
}

/// Python's "%s" of a JSON value.
fn py_str(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => "None".into(),
        Value::Bool(b) => if *b { "True".into() } else { "False".into() },
        other => other.to_string(),
    }
}

fn network_from(addrs: &Value, nmcli: &str) -> Vec<Value> {
    let mut nm = std::collections::HashMap::new();
    for line in nmcli.lines() {
        let f: Vec<&str> = line.split(':').collect();
        if f.len() >= 4 { nm.insert(f[0].to_owned(), (f[1].to_owned(), f[3].to_owned())); }
    }
    let mut out = Vec::new();
    for a in addrs.as_array().into_iter().flatten() {
        let name = a.get("ifname").and_then(|n| n.as_str()).unwrap_or("").to_owned();
        if name == "lo" || ["veth", "br-", "docker", "virbr"].iter().any(|p| name.starts_with(p)) { continue; }
        let n = nm.get(&name);
        let addresses: Vec<String> = a.get("addr_info").and_then(|i| i.as_array()).into_iter().flatten()
            .filter(|i| i.get("scope").and_then(|s| s.as_str()) == Some("global"))
            .map(|i| format!("{}/{}", py_str(&i["local"]), py_str(&i["prefixlen"]))).collect();
        out.push(json!({"name": name, "mac": a.get("address").cloned().unwrap_or(json!("")),
            "state": a.get("operstate").cloned().unwrap_or(json!("")),
            "type": n.map(|n| n.0.as_str()).unwrap_or(""), "connection": n.map(|n| n.1.as_str()).unwrap_or(""),
            "addresses": addresses}));
    }
    out
}

fn network() -> Vec<Value> {
    let txt = run(&["ip", "-j", "addr"], 4);
    let addrs = serde_json::from_str(if txt.trim().is_empty() { "[]" } else { &txt }).unwrap_or(json!([]));
    network_from(&addrs, &run(&["nmcli", "-t", "-f", "DEVICE,TYPE,STATE,CONNECTION", "device"], 4))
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

fn graphics_from(txt: &str) -> Vec<Value> {
    let mut out = Vec::new();
    let blocks: Vec<&str> = re(r"\nGPU\d+:").split(txt).skip(1).collect();
    for block in blocks {
        let mut g = serde_json::Map::new();
        for key in ["deviceName", "driverName", "driverInfo", "apiVersion"] {
            if let Some(m) = re(&format!(r"{key}\s*=\s*(.*)")).captures(block) {
                g.insert(key.into(), Value::from(m[1].trim()));
            }
        }
        if !g.is_empty() && !g.get("deviceName").and_then(|v| v.as_str()).unwrap_or("").contains("llvmpipe") {
            out.push(Value::Object(g));
        }
    }
    out
}

pub fn main(args: Vec<String>) -> anyhow::Result<i32> {
    let full = args.iter().skip(1).any(|a| a == "--full");
    let t0 = Instant::now();
    let u = uname();
    // vulkaninfo is slow: asked at most once.
    let vk_cell = OnceCell::new();
    let vk = || vk_cell.get_or_init(|| run(&["vulkaninfo", "--summary"], 6)).clone();
    let mut info = json!({"machine": machine(), "cpu": cpu(&u), "gpus": gpus(&vk), "memory": memory(),
        "storage": storage(), "os": os_info(&u), "displays": displays()});
    if full {
        let extra = json!({"pci": pci(), "usb": usb(), "inputs": inputs_from(&read("/proc/bus/input/devices")),
            "audio": audio_from(&run(&["wpctl", "status"], 4)), "network": network(),
            "firmware": firmware(), "energy": energy(), "graphics": graphics_from(&vk())});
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
    fn splits() {
        assert_eq!(split_max("  /dev/a ext4 1 2 3 /mnt/my disk ", 5), vec!["/dev/a", "ext4", "1", "2", "3", "/mnt/my disk "]);
        assert_eq!(split_max("a b", 5), vec!["a", "b"]);
    }

    #[test]
    fn audio_lines() {
        let t = "Audio\n ├─ Sinks:\n │  *   52. Speakers [vol: 0.45]\n │      60. HDMI [vol: 1.00 MUTED]\n │\n ├─ Sources:\n │  *   70. Mic\n ├─ Filters:\n │      80. x\n";
        assert_eq!(audio_from(t), json!({"outputs": [
            {"name": "Speakers", "default": true, "volume": 45, "muted": false},
            {"name": "HDMI", "default": false, "volume": 100, "muted": true}],
            "inputs": [{"name": "Mic", "default": true, "volume": null, "muted": false}]}));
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

    #[test]
    fn vulkan_blocks() {
        let t = "Devices:\n========\nGPU0:\n\tapiVersion = 1.4.3\n\tdeviceName = AMD Radeon RX 7900 XTX (RADV NAVI31)\n\tdriverName = radv\nGPU1:\n\tdeviceName = llvmpipe (LLVM)\n";
        assert_eq!(graphics_from(t), vec![json!({"deviceName": "AMD Radeon RX 7900 XTX (RADV NAVI31)", "driverName": "radv", "apiVersion": "1.4.3"})]);
    }
}
