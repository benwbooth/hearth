//! hearth-printers: Settings > Printers (shell/popups/settings/PrintersPane.qml).
//!
//! Everything goes through the CUPS command line tools (lpstat, lpoptions,
//! lpinfo, lpadmin, cupsenable/cupsdisable, cancel, lp, ipptool), so it talks
//! to whichever cupsd CUPS_SERVER names (the system one by default; tests use
//! a scratch one). Admin actions need CUPS rights: members of CUPS's
//! SystemGroup (root, wheel, lpadmin on NixOS) get them over the local socket
//! without a password.

use hearth_common::proc;
use hearth_common::{Value, emit, json};
use regex::Regex;
use std::io::{BufRead, BufReader, Read};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::LazyLock;
use std::time::Duration;

const USAGE: &str = r#"hearth-printers: Settings > Printers (shell/popups/settings/PrintersPane.qml).

Everything goes through the CUPS command line tools (lpstat, lpoptions,
lpinfo, lpadmin, cupsenable/cupsdisable, cancel, lp, ipptool), so it talks
to whichever cupsd CUPS_SERVER names (the system one by default; tests use
a scratch one). Admin actions need CUPS rights: members of CUPS's
SystemGroup (root, wheel, lpadmin on NixOS) get them over the local socket
without a password.

  hearth-printers list                 {"default", "printers": [...]}
  hearth-printers discover [SECONDS]   one JSON line per printer found
                                       (network: IPP Everywhere / AirPrint
                                       through DNS-SD; USB), then {"done": true}
  hearth-printers probe ADDRESS        {"uri", "make", "driverless"} for an IP
                                       or host name, or {"error"}
  hearth-printers drivers              [{"model", "name"}] (lpinfo -m)
  hearth-printers options NAME         [{"key", "label", "choices", "default"}]
  hearth-printers add URI [MODEL [INFO [LOCATION]]]
                                       add a queue (MODEL defaults to
                                       "everywhere": driverless); {"ok", "name"}
  hearth-printers default|pause|resume|remove|testpage NAME
  hearth-printers cancel JOB           JOB is printer-id, or "all:NAME"
  hearth-printers setopt NAME KEY VALUE   a printer default (lpadmin -o)

Actions print {"ok": true, ...} or {"ok": false, "error": "..."}.
"#;

fn re(s: &str) -> Regex { Regex::new(s).unwrap() }

fn run(cmd: &[&str], timeout: u64) -> (i32, String, String) {
    proc::run(cmd, Duration::from_secs(timeout), None).triple(cmd[0])
}

/// The last line of a (stripped) text, as Python's `.splitlines()[-1]`.
fn last_line(s: &str) -> String {
    hearth_common::py::splitlines(s).last().copied().unwrap_or("").to_string()
}

fn action(cmd: &[&str], timeout: u64, extra: &[(&str, Value)]) -> i32 {
    let (code, so, se) = run(cmd, timeout);
    if code == 0 {
        let mut m = serde_json::Map::new();
        m.insert("ok".into(), true.into());
        for (k, v) in extra { m.insert((*k).into(), v.clone()); }
        emit(&Value::Object(m));
        return 0;
    }
    let text = if !se.trim().is_empty() { se.trim().to_string() }
        else if !so.trim().is_empty() { so.trim().to_string() }
        else { format!("failed (exit {code})") };
    let mut msg = last_line(&text);
    // "lpadmin: Forbidden" and friends: say what to do about it.
    static DENIED: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)Forbidden|not authorized|Unauthorized"));
    if DENIED.is_match(&msg) {
        msg.push_str(" — your account needs printer admin rights (the wheel or lpadmin group).");
    }
    emit(&json!({"ok": false, "error": msg}));
    1
}

// --- list ---

type Attrs = Vec<(String, String)>;

fn get<'a>(a: &'a Attrs, k: &str) -> Option<&'a str> {
    // (A later word wins, as in a dict.)
    a.iter().rev().find(|(key, _)| key == k).map(|(_, v)| v.as_str())
}

/// "key=value ..." words as lpoptions prints them (shell-quoted).
fn parse_attrs(text: &str) -> Attrs {
    let words = shlex::split(text).unwrap_or_else(|| text.split_whitespace().map(String::from).collect());
    words.into_iter().map(|w| match w.split_once('=') {
        Some((k, v)) => (k.to_string(), v.to_string()),
        None => (w, String::new()),
    }).collect()
}

/// The queue's attributes as lpoptions -p shows them (shell-quoted).
fn attrs(name: &str) -> Attrs {
    let (code, so, _) = run(&["lpoptions", "-p", name], 10);
    if code != 0 { return Vec::new() }
    parse_attrs(&so)
}

/// lpq's job lines (lpq has the file names lpstat leaves out).
fn parse_jobs(text: &str) -> Vec<Value> {
    let mut res = Vec::new();
    for line in hearth_common::py::splitlines(text).into_iter().skip(2) {
        let f: Vec<&str> = line.split_whitespace().collect();
        if f.len() < 5 || f[2].is_empty() || !f[2].chars().all(|c| c.is_ascii_digit()) { continue }
        let file = f[3..f.len() - 2].join(" ");
        res.push(json!({
            "rank": f[0], "active": f[0] == "active", "owner": f[1], "id": f[2],
            "file": if file.is_empty() { "(untitled)".to_string() } else { file },
            "size": f[f.len() - 2..].join(" "),
        }));
    }
    res
}

fn jobs(name: &str) -> Vec<Value> {
    let (code, so, _) = run(&["lpq", "-P", name], 10);
    if code != 0 { return Vec::new() }
    parse_jobs(&so)
}

fn state_of(a: &Attrs) -> (String, Vec<String>) {
    let st = get(a, "printer-state").unwrap_or("3");
    let reasons: Vec<&str> = get(a, "printer-state-reasons").unwrap_or("none").split(',')
        .filter(|r| !r.is_empty() && *r != "none")
        // Reasons that only mean "fine": ignore them.
        .filter(|r| !r.starts_with("cups-ipp-") && !r.starts_with("cups-missing-filter-warning"))
        .collect();
    let errors: Vec<&str> = reasons.iter().copied()
        .filter(|r| r.ends_with("-error") || *r == "offline-report" || *r == "cups-insecure-filter").collect();
    let warnings: Vec<&str> = reasons.iter().copied()
        .filter(|r| (r.ends_with("-warning") || r.ends_with("-report")) && !errors.contains(r)).collect();
    let state = if st == "5" {
        if !errors.is_empty() && !reasons.contains(&"paused") { "error" } else { "paused" }
    } else if !errors.is_empty() { "error" } else if st == "4" { "printing" } else { "idle" };
    static SUFFIX: LazyLock<Regex> = LazyLock::new(|| re(r"-(error|warning|report)$"));
    let words = errors.iter().chain(warnings.iter())
        .map(|r| SUFFIX.replace(r, "").replace('-', " ")).collect();
    (state.to_string(), words)
}

/// lpstat -p: [(queue, status message)] (the printer's own words, e.g. "Out
/// of paper", on the indented line after "printer NAME is idle. ...").
fn parse_queues(text: &str) -> Vec<(String, String)> {
    static HEAD: LazyLock<Regex> = LazyLock::new(|| re(r"^printer (\S+) "));
    let mut messages: Vec<(String, String)> = Vec::new();
    let mut cur: Option<usize> = None;
    for line in hearth_common::py::splitlines(text) {
        if let Some(c) = HEAD.captures(line) {
            let name = c[1].to_string();
            let i = match messages.iter().position(|(n, _)| *n == name) {
                Some(i) => { messages[i].1.clear(); i }
                None => { messages.push((name, String::new())); messages.len() - 1 }
            };
            cur = Some(i);
        } else if let Some(i) = cur {
            if (line.starts_with('\t') || line.starts_with(' ')) && messages[i].1.is_empty() {
                messages[i].1 = line.trim().to_string();
            }
        }
    }
    messages
}

/// {queue: status message}. Only real queues: lpstat -e also names printers
/// DNS-SD finds on the network that were never added.
fn queues() -> (Vec<(String, String)>, String) {
    let (code, ps, se) = run(&["lpstat", "-p"], 10);
    if code != 0 && !se.contains("No destinations") {
        let t = se.trim();
        return (Vec::new(), last_line(if t.is_empty() { "CUPS isn't running" } else { t }));
    }
    (parse_queues(&ps), String::new())
}

fn cmd_list() -> i32 {
    let (_, so, _) = run(&["lpstat", "-d"], 10);
    static DEF: LazyLock<Regex> = LazyLock::new(|| re(r"system default destination: (\S+)"));
    let default = DEF.captures(&so).map(|c| c[1].to_string()).unwrap_or_default();
    let (messages, err) = queues();
    if !err.is_empty() {
        emit(&json!({"default": "", "printers": [], "error": err}));
        return 0;
    }
    // Each lpoptions / lpq run asks cupsd on its own: all at once.
    let got: Vec<(Attrs, Vec<Value>)> = std::thread::scope(|s| {
        let handles: Vec<_> = messages.iter().map(|(n, _)| {
            (s.spawn(move || attrs(n)), s.spawn(move || jobs(n)))
        }).collect();
        handles.into_iter().map(|(a, j)| (a.join().unwrap_or_default(), j.join().unwrap_or_default())).collect()
    });
    let mut printers = Vec::new();
    for ((name, message), (a, jobs)) in messages.iter().zip(got) {
        printers.push(printer_json(name, message, &a, jobs, &default));
    }
    emit(&json!({"default": default, "printers": printers}));
    0
}

fn printer_json(name: &str, message: &str, a: &Attrs, jobs: Vec<Value>, default: &str) -> Value {
    let (state, reasons) = state_of(a);
    static DRIVERLESS: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)IPP Everywhere|driverless"));
    let make = get(a, "printer-make-and-model").unwrap_or("");
    json!({
        "name": name,
        "info": get(a, "printer-info").filter(|s| !s.is_empty()).map(String::from)
            .unwrap_or_else(|| name.replace('_', " ")),
        "location": get(a, "printer-location").unwrap_or(""),
        "make": make,
        "uri": get(a, "device-uri").unwrap_or(""),
        "state": state,
        "reasons": reasons,
        "message": message,
        "accepting": get(a, "printer-is-accepting-jobs").unwrap_or("true") == "true",
        "shared": get(a, "printer-is-shared").unwrap_or("false") == "true",
        "driverless": DRIVERLESS.is_match(make),
        "isDefault": name == default,
        "jobs": jobs,
    })
}

// --- discover ---

/// One `lpinfo -l -v` device ("Device: uri = ..." then "key = value"
/// lines) as the pane's JSON, or None for a bare scheme name ("ipp",
/// "socket": just "this backend exists").
fn device_json(dev: &[(String, String)]) -> Option<Value> {
    let g = |k: &str| dev.iter().rev().find(|(key, _)| key == k).map(|(_, v)| v.as_str()).unwrap_or("");
    let uri = g("uri");
    if !uri.contains("://") { return None }
    Some(json!({
        "uri": uri, "kind": g("class"), "info": g("info"), "make": g("make-and-model"),
        "location": g("location"), "deviceId": g("device-id"),
        "driverless": uri.starts_with("dnssd://") || uri.starts_with("ipp://") || uri.starts_with("ipps://")
            || g("make-and-model").contains("IPP Everywhere"),
    }))
}

/// Feeds `lpinfo -l -v` lines; returns the device a new "Device:" line ends.
fn device_line(dev: &mut Vec<(String, String)>, line: &str) -> Option<Value> {
    static DEV: LazyLock<Regex> = LazyLock::new(|| re(r"^Device: uri = (.*)"));
    let line = line.trim();
    if let Some(c) = DEV.captures(line) {
        let done = device_json(dev);
        dev.clear();
        dev.push(("uri".into(), c[1].trim().to_string()));
        return done;
    }
    if let Some((k, v)) = line.split_once(" = ") {
        dev.push((k.to_string(), v.trim().to_string()));
    }
    None
}

/// lpinfo asks every backend: dnssd (IPP Everywhere / AirPrint through
/// Avahi), usb, snmp (older network printers on port 9100).
fn cmd_discover(seconds: i64) -> i32 {
    // First what libcups already sees through DNS-SD (lpstat -e lists
    // network printers that aren't queues yet): instant.
    let (mine, _) = queues();
    let (_, so, _) = run(&["lpstat", "-e"], 10);
    for name in so.split_whitespace() {
        if mine.iter().any(|(n, _)| n == name) { continue }
        let a = attrs(name);
        let uri = get(&a, "device-uri").unwrap_or("");
        if uri.contains("://") {
            emit(&json!({
                "uri": uri, "kind": "network",
                "info": get(&a, "printer-info").filter(|s| !s.is_empty()).map(String::from)
                    .unwrap_or_else(|| name.replace('_', " ")),
                "make": get(&a, "printer-make-and-model").unwrap_or(""),
                "location": get(&a, "printer-location").unwrap_or(""),
                "deviceId": "", "driverless": true,
            }));
        }
    }
    let child = Command::new("lpinfo")
        .args(["--timeout", &seconds.to_string(), "-l",
               "--include-schemes", "dnssd,usb,snmp,ipp,ipps,socket,lpd", "-v"])
        .stdout(Stdio::piped()).stderr(Stdio::piped()).spawn();
    let mut child = match child {
        Ok(c) => c,
        Err(_) => {
            emit(&json!({"done": true, "error": "lpinfo is not installed"}));
            return 1;
        }
    };
    let mut se = child.stderr.take().unwrap();
    let err_t = std::thread::spawn(move || { let mut b = Vec::new(); let _ = se.read_to_end(&mut b); b });
    let mut dev = Vec::new();
    for line in BufReader::new(child.stdout.take().unwrap()).split(b'\n') {
        let Ok(line) = line else { break };
        if let Some(v) = device_line(&mut dev, &String::from_utf8_lossy(&line)) { emit(&v) }
    }
    if let Some(v) = device_json(&dev) { emit(&v) }
    let err = String::from_utf8_lossy(&err_t.join().unwrap_or_default()).trim().to_string();
    let ok = child.wait().map(|s| s.success()).unwrap_or(false);
    emit(&json!({"done": true, "error": if !ok && !err.is_empty() { last_line(&err) } else { String::new() }}));
    0
}

// --- probe (add by address) ---

/// `ipptool -tv` output: "    name (type) = value" lines.
fn parse_ipp(text: &str) -> Vec<(String, String)> {
    static LINE: LazyLock<Regex> = LazyLock::new(|| re(r"^\s*([\w-]+) \([^)]*\) = (.*)"));
    hearth_common::py::splitlines(text).into_iter()
        .filter_map(|l| LINE.captures(l).map(|c| (c[1].to_string(), c[2].to_string())))
        .collect()
}

fn ipp_attrs(uri: &str) -> Option<Vec<(String, String)>> {
    let dirs = [hearth_common::env("CUPS_DATADIR").unwrap_or_default(), datadir()];
    let test = dirs.iter().filter(|d| !d.is_empty())
        .map(|d| Path::new(d).join("ipptool").join("get-printer-attributes.test"))
        .find(|t| t.exists())?;
    let (code, so, _) = run(&["ipptool", "-T", "5", "-tv", uri, &test.to_string_lossy()], 12);
    if code != 0 { return None }
    let res = parse_ipp(&so);
    if res.is_empty() { None } else { Some(res) }
}

fn port_open(host: &str, port: u16) -> bool {
    use std::net::ToSocketAddrs;
    let Ok(addrs) = (host, port).to_socket_addrs() else { return false };
    addrs.into_iter().any(|a| std::net::TcpStream::connect_timeout(&a, Duration::from_secs(3)).is_ok())
}

/// What the user typed as a printer's address: the host[:port] part, or
/// None when it can't be one.
fn probe_address(addr: &str) -> Option<String> {
    static SCHEME: LazyLock<Regex> = LazyLock::new(|| re(r"^[a-z]+://"));
    static OK: LazyLock<Regex> = LazyLock::new(|| re(r"^[\w.:\[\]-]+$"));
    let addr = SCHEME.replace(addr.trim(), "").split('/').next().unwrap_or("").to_string();
    if addr.is_empty() || !OK.is_match(&addr) { None } else { Some(addr) }
}

fn cmd_probe(addr: &str) -> i32 {
    let Some(addr) = probe_address(addr) else {
        emit(&json!({"error": "That doesn't look like an IP address or host name."}));
        return 1;
    };
    let host = if addr.matches(':').count() == 1 { addr.rsplit_once(':').unwrap().0.to_string() } else { addr.clone() };
    for scheme in ["ipp", "ipps"] {
        for path in ["ipp/print", "ipp", ""] {
            let uri = format!("{scheme}://{addr}/{path}");
            if let Some(a) = ipp_attrs(&uri) {
                let g = |k: &str| a.iter().rev().find(|(key, _)| key == k).map(|(_, v)| v.as_str()).unwrap_or("");
                let fmts = g("document-format-supported");
                let driverless = ["image/pwg-raster", "image/urf", "application/pdf"].iter().any(|f| fmts.contains(f));
                let info = if g("printer-info").is_empty() { g("printer-name") } else { g("printer-info") };
                emit(&json!({"uri": uri, "make": g("printer-make-and-model"), "info": info,
                             "location": g("printer-location"), "driverless": driverless}));
                return 0;
            }
        }
    }
    // No IPP: an older printer. Raw port 9100 or LPD need a driver.
    if port_open(&host, 9100) {
        emit(&json!({"uri": format!("socket://{host}:9100"), "make": "", "info": "", "location": "", "driverless": false}));
        return 0;
    }
    if port_open(&host, 515) {
        emit(&json!({"uri": format!("lpd://{host}/queue"), "make": "", "info": "", "location": "", "driverless": false}));
        return 0;
    }
    emit(&json!({"error": format!("No printer answered at {addr}. Check the address, and that the printer is on and on this network.")}));
    1
}

// --- drivers / options ---

fn parse_drivers(text: &str) -> Vec<Value> {
    let mut res: Vec<(String, String)> = Vec::new();
    for line in hearth_common::py::splitlines(text) {
        let (model, name) = line.split_once(' ').unwrap_or((line, ""));
        if model == "raw" || model == "everywhere" || name.is_empty() { continue }
        res.push((model.to_string(), name.trim().to_string()));
    }
    res.sort_by_key(|(_, n)| n.to_lowercase());
    res.into_iter().map(|(m, n)| json!({"model": m, "name": n})).collect()
}

fn cmd_drivers() -> i32 {
    let (_, so, _) = run(&["lpinfo", "-m"], 60);
    emit(&Value::Array(parse_drivers(&so)));
    0
}

fn parse_options(text: &str) -> Vec<Value> {
    static LINE: LazyLock<Regex> = LazyLock::new(|| re(r"^([^/:]+)/([^:]*):\s*(.*)"));
    let mut res = Vec::new();
    for line in hearth_common::py::splitlines(text) {
        let Some(m) = LINE.captures(line) else { continue };
        let mut choices = Vec::new();
        let mut default = String::new();
        for c in m[3].split_whitespace() {
            let c = match c.strip_prefix('*') { Some(c) => { default = c.to_string(); c } None => c };
            choices.push(c.to_string());
        }
        res.push(json!({"key": &m[1], "label": &m[2], "choices": choices, "default": default}));
    }
    res
}

fn cmd_options(name: &str) -> i32 {
    let (_, so, _) = run(&["lpoptions", "-p", name, "-l"], 15);
    emit(&Value::Array(parse_options(&so)));
    0
}

// --- actions ---

fn which(prog: &str) -> Option<std::path::PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect::<Vec<_>>()).unwrap_or_default()
        .into_iter().map(|d| d.join(prog))
        .find(|p| p.metadata().map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0).unwrap_or(false))
}

/// CUPS's DataDir (the test page lives there).
fn datadir() -> String {
    if let Ok(t) = std::fs::read_to_string("/etc/cups/cups-files.conf") {
        for line in t.split_inclusive('\n') {
            if let Some(rest) = line.strip_prefix("DataDir ") {
                return rest.trim().to_string();
            }
        }
    }
    if let Some(lp) = which("lp") {
        let real = std::fs::canonicalize(&lp).unwrap_or(lp);
        let dir = real.parent().map(|p| p.to_path_buf()).unwrap_or_default();
        return dir.join("..").join("share").join("cups").to_string_lossy().into_owned();
    }
    String::new()
}

fn queue_name(text: &str, taken: &[String]) -> String {
    static BAD: LazyLock<Regex> = LazyLock::new(|| re(r"[^A-Za-z0-9_-]+"));
    let cleaned = BAD.replace_all(text, "_");
    let mut base: String = cleaned.trim_matches('_').chars().take(100).collect();
    if base.is_empty() { base = "Printer".into() }
    let (mut name, mut i) = (base.clone(), 2);
    while taken.contains(&name.to_lowercase()) {
        name = format!("{base}_{i}");
        i += 1;
    }
    name
}

/// The queue's label when the user gave none: the address ("192.168.1.50").
fn uri_host(uri: &str) -> String {
    static SCHEME: LazyLock<Regex> = LazyLock::new(|| re(r"^\w+://"));
    let rest = SCHEME.replace(uri, "");
    rest.split('/').next().unwrap_or("").split(':').next().unwrap_or("").to_string()
}

fn cmd_add(uri: &str, model: &str, info: &str, location: &str) -> i32 {
    let taken: Vec<String> = queues().0.into_iter().map(|(n, _)| n.to_lowercase()).collect();
    // Named after the printer, else its address ("192_168_1_50").
    let label = if info.is_empty() { uri_host(uri) } else { info.to_string() };
    let name = queue_name(&label, &taken);
    let model = if model.is_empty() { "everywhere" } else { model };
    let mut cmd = vec!["lpadmin", "-p", &name, "-E", "-v", uri, "-m", model];
    if !info.is_empty() { cmd.extend(["-D", info]) }
    if !location.is_empty() { cmd.extend(["-L", location]) }
    // IPP Everywhere asks the printer for its capabilities: allow it time.
    action(&cmd, 90, &[("name", Value::from(name.clone()))])
}

pub fn main(args: Vec<String>) -> anyhow::Result<i32> {
    let argv: Vec<&str> = args.iter().skip(1).map(String::as_str).collect();
    let Some((&c, a)) = argv.split_first() else {
        println!("{USAGE}");
        return Ok(2);
    };
    let arg = |i: usize| a.get(i).copied().unwrap_or("");
    Ok(match c {
        "list" => cmd_list(),
        "discover" => {
            let secs = if a.is_empty() { 8 } else {
                a[0].trim().parse::<i64>().map_err(|_| anyhow::anyhow!("invalid literal for int(): {:?}", a[0]))?
            };
            cmd_discover(secs)
        }
        "probe" if !a.is_empty() => cmd_probe(a[0]),
        "drivers" => cmd_drivers(),
        "options" if !a.is_empty() => cmd_options(a[0]),
        "add" if !a.is_empty() => cmd_add(a[0], if a.len() > 1 { a[1] } else { "everywhere" }, arg(2), arg(3)),
        "default" if !a.is_empty() => action(&["lpadmin", "-d", a[0]], 60, &[]),
        "pause" if !a.is_empty() => action(&["cupsdisable", a[0]], 60, &[]),
        // (Accepting jobs again only once it's enabled: two answers then.)
        "resume" if !a.is_empty() => match action(&["cupsenable", a[0]], 60, &[]) {
            0 => action(&["cupsaccept", a[0]], 60, &[]),
            n => n,
        },
        "remove" if !a.is_empty() => action(&["lpadmin", "-x", a[0]], 60, &[]),
        "cancel" if !a.is_empty() => match a[0].strip_prefix("all:") {
            Some(q) => action(&["cancel", "-a", q], 60, &[]),
            None => action(&["cancel", a[0]], 60, &[]),
        },
        "testpage" if !a.is_empty() => {
            let page = Path::new(&datadir()).join("data").join("testprint");
            if !page.exists() {
                emit(&json!({"ok": false, "error": "CUPS's test page isn't installed."}));
                1
            } else {
                action(&["lp", "-d", a[0], "-t", "Test Page", &page.to_string_lossy()], 60, &[])
            }
        }
        "setopt" if a.len() == 3 => action(&["lpadmin", "-p", a[0], "-o", &format!("{}={}", a[1], a[2])], 60, &[]),
        _ => { println!("{USAGE}"); 2 }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const LPSTAT_P: &str = "printer Brother_HL is idle.  enabled since Sat 29 Nov 2026 10:00:00 AM\n\
        printer Office now printing Office-12.  enabled since Sun 30 Nov 2026\n\
        \tOut of paper\n\
        \tsecond line\n\
        printer Old disabled since Fri 01 Jan 2026 -\n\
        \treason unknown\n";

    #[test]
    fn queues_and_messages() {
        let q = parse_queues(LPSTAT_P);
        assert_eq!(q, vec![
            ("Brother_HL".into(), "".into()),
            ("Office".into(), "Out of paper".into()),
            ("Old".into(), "reason unknown".into()),
        ]);
    }

    #[test]
    fn lpoptions_attrs() {
        let a = parse_attrs("copies=1 device-uri=ipp://10.0.0.5/ipp/print printer-info='Brother HL-L2350DW' \
            printer-make-and-model='Brother HL-L2350DW series, driverless, cups-filters 2.0' printer-state=5 \
            printer-state-reasons=paused,media-empty-error printer-is-shared=false");
        assert_eq!(get(&a, "printer-info"), Some("Brother HL-L2350DW"));
        let (state, reasons) = state_of(&a);
        assert_eq!(state, "paused");
        assert_eq!(reasons, vec!["media empty"]);
        let v = printer_json("Brother_HL", "", &a, vec![], "Brother_HL");
        assert_eq!(v["driverless"], true);
        assert_eq!(v["isDefault"], true);
        assert_eq!(v["accepting"], true);
        assert_eq!(serde_json::to_string(&v).unwrap(), "{\"name\":\"Brother_HL\",\"info\":\"Brother HL-L2350DW\",\
            \"location\":\"\",\"make\":\"Brother HL-L2350DW series, driverless, cups-filters 2.0\",\
            \"uri\":\"ipp://10.0.0.5/ipp/print\",\"state\":\"paused\",\"reasons\":[\"media empty\"],\"message\":\"\",\
            \"accepting\":true,\"shared\":false,\"driverless\":true,\"isDefault\":true,\"jobs\":[]}");
    }

    #[test]
    fn states() {
        let a = |r: &str, st: &str| vec![("printer-state".to_string(), st.to_string()), ("printer-state-reasons".to_string(), r.to_string())];
        assert_eq!(state_of(&a("none", "3")).0, "idle");
        assert_eq!(state_of(&a("toner-low-warning,cups-ipp-conformance-failure-report", "4")),
                   ("printing".into(), vec!["toner low".to_string()]));
        assert_eq!(state_of(&a("offline-report", "3")), ("error".into(), vec!["offline".to_string()]));
        assert_eq!(state_of(&a("media-jam-error", "5")).0, "error");
        assert_eq!(state_of(&vec![]).0, "idle");
    }

    #[test]
    fn lpq_jobs() {
        let t = "Office is ready and printing\nRank    Owner   Job     File(s)                         Total Size\n\
                 active  ben     12      report final.pdf                123904 bytes\n\
                 1st     ben     13                                      1024 bytes\n\
                 junk line\n";
        let j = parse_jobs(t);
        assert_eq!(j.len(), 2);
        assert_eq!(j[0], json!({"rank": "active", "active": true, "owner": "ben", "id": "12",
                               "file": "report final.pdf", "size": "123904 bytes"}));
        assert_eq!(j[1]["file"], "(untitled)");
    }

    #[test]
    fn lpinfo_devices() {
        let t = "Device: uri = socket\n        class = network\n        info = AppSocket/HP JetDirect\n\
                 Device: uri = dnssd://Brother%20HL._ipp._tcp.local/?uuid=e3248000\n        class = network\n\
                 \x20       info = Brother HL\n        make-and-model = Brother HL-L2350DW series\n\
                 \x20       device-id = MFG:Brother;\n        location = Office\n\
                 Device: uri = usb://HP/LaserJet?serial=1\n        class = direct\n        make-and-model = HP LaserJet IPP Everywhere\n";
        let mut dev = Vec::new();
        let mut out: Vec<Value> = t.lines().filter_map(|l| device_line(&mut dev, l)).collect();
        out.extend(device_json(&dev));
        assert_eq!(out.len(), 2);
        assert_eq!(out[0], json!({"uri": "dnssd://Brother%20HL._ipp._tcp.local/?uuid=e3248000", "kind": "network",
            "info": "Brother HL", "make": "Brother HL-L2350DW series", "location": "Office",
            "deviceId": "MFG:Brother;", "driverless": true}));
        assert_eq!(out[1]["driverless"], true);
        assert_eq!(out[1]["kind"], "direct");
    }

    #[test]
    fn drivers_and_options() {
        let d = parse_drivers("raw Raw Queue\neverywhere IPP Everywhere\ndrv:///x/b.ppd brother B\nlsb/a.ppd  apple A\nlonely\n");
        assert_eq!(d, vec![json!({"model": "lsb/a.ppd", "name": "apple A"}), json!({"model": "drv:///x/b.ppd", "name": "brother B"})]);
        let o = parse_options("PageSize/Media Size: Letter *A4 Legal\nDuplex/2-Sided: *None DuplexNoTumble\nbogus\n");
        assert_eq!(o[0], json!({"key": "PageSize", "label": "Media Size", "choices": ["Letter", "A4", "Legal"], "default": "A4"}));
        assert_eq!(o[1]["default"], "None");
    }

    #[test]
    fn ipp_and_names() {
        let a = parse_ipp("    printer-make-and-model (textWithoutLanguage) = HP Color LaserJet\n    \
                           document-format-supported (1setOf mimeMediaType) = application/pdf,image/urf\nother\n");
        assert_eq!(a[0], ("printer-make-and-model".into(), "HP Color LaserJet".into()));
        assert_eq!(probe_address(" ipp://10.0.0.5:631/ipp/print "), Some("10.0.0.5:631".into()));
        assert_eq!(probe_address("bad host!"), None);
        assert_eq!(uri_host("ipp://192.168.1.50:631/ipp"), "192.168.1.50");
        assert_eq!(queue_name("192.168.1.50", &[]), "192_168_1_50");
        assert_eq!(queue_name("HP LaserJet", &["hp_laserjet".into(), "hp_laserjet_2".into()]), "HP_LaserJet_3");
        assert_eq!(queue_name("!!!", &[]), "Printer");
    }
}
