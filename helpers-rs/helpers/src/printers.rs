//! hearth-printers: Settings > Printers (shell/popups/settings/PrintersPane.qml).
//!
//! Everything is IPP spoken in process (helpers/src/ipp.rs; no CUPS command
//! line tools), to whichever cupsd CUPS_SERVER names (the system one by
//! default; tests use a scratch one). Admin actions need CUPS rights: members
//! of CUPS's SystemGroup (root, wheel, lpadmin on NixOS) get them over the
//! local socket without a password.

use crate::ipp;
use hearth_common::{Value, emit, json};
use regex::Regex;
use std::path::Path;
use std::sync::LazyLock;
use std::time::Duration;

const USAGE: &str = r#"hearth-printers: Settings > Printers (shell/popups/settings/PrintersPane.qml).

Everything is IPP spoken in process, to whichever cupsd CUPS_SERVER names
(the system one by default; tests use a scratch one). Admin actions need
CUPS rights: members of CUPS's SystemGroup (root, wheel, lpadmin on NixOS)
get them over the local socket without a password.

  hearth-printers list                 {"default", "printers": [...]}
  hearth-printers discover [SECONDS]   one JSON line per printer found
                                       (network: IPP Everywhere / AirPrint
                                       through DNS-SD; USB), then {"done": true}
  hearth-printers probe ADDRESS        {"uri", "make", "driverless"} for an IP
                                       or host name, or {"error"}
  hearth-printers drivers              [{"model", "name"}] (CUPS's PPDs)
  hearth-printers options NAME         [{"key", "label", "choices", "default"}]
  hearth-printers add URI [MODEL [INFO [LOCATION]]]
                                       add a queue (MODEL defaults to
                                       "everywhere": driverless); {"ok", "name"}
  hearth-printers default|pause|resume|remove|testpage NAME
  hearth-printers cancel JOB           JOB is printer-id, or "all:NAME"
  hearth-printers setopt NAME KEY VALUE   a printer default (lpadmin -o)
  hearth-printers completed            "printer-id" of each completed job, one per line

Actions print {"ok": true, ...} or {"ok": false, "error": "..."}.
"#;

fn re(s: &str) -> Regex { Regex::new(s).unwrap() }

/// The last line of a (stripped) text, as Python's `.splitlines()[-1]`.
fn last_line(s: &str) -> String {
    hearth_common::py::splitlines(s).last().copied().unwrap_or("").to_string()
}

/// Sends an admin-ish request to cupsd and prints {"ok": ...}.
fn action(path: &str, req: &ipp::Request, doc: &[u8], timeout: u64, extra: &[(&str, Value)]) -> i32 {
    let r = ipp::cups_doc(path, req, doc, Duration::from_secs(timeout));
    let err = match r {
        Ok(r) if r.ok() => {
            let mut m = serde_json::Map::new();
            m.insert("ok".into(), true.into());
            for (k, v) in extra { m.insert((*k).into(), v.clone()); }
            emit(&Value::Object(m));
            return 0;
        }
        Ok(r) => r.message(),
        Err(e) => e,
    };
    let mut msg = last_line(&err);
    // "Forbidden" and friends: say what to do about it.
    static DENIED: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)Forbidden|not authorized|Unauthorized"));
    if DENIED.is_match(&msg) {
        msg.push_str(" — your account needs printer admin rights (the wheel or lpadmin group).");
    }
    emit(&json!({"ok": false, "error": msg}));
    1
}

/// A request about printer `name`.
fn for_printer(op: u16, name: &str) -> ipp::Request {
    let mut r = ipp::Request::new(op);
    r.add(ipp::URI, "printer-uri", &ipp::printer_uri(name)).user();
    r
}

const PRINTER_ATTRS: &[&str] = &["printer-name", "printer-info", "printer-location", "printer-make-and-model",
    "device-uri", "printer-state", "printer-state-reasons", "printer-state-message", "printer-is-accepting-jobs",
    "printer-is-shared", "media-default"];

/// An IPP group as the key=value words lpoptions printed.
fn group_attrs(g: &ipp::Group) -> Attrs {
    g.iter().map(|(k, _)| (k.clone(), ipp::text(g, k))).collect()
}

// --- list ---

pub type Attrs = Vec<(String, String)>;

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

/// The queue's attributes (Get-Printer-Attributes), as lpoptions -p shows them.
pub fn attrs(name: &str) -> Attrs {
    let mut r = for_printer(0x000b, name);
    r.list(ipp::KEYWORD, "requested-attributes", PRINTER_ATTRS);
    match ipp::cups("/", &r, Duration::from_secs(10)) {
        Ok(resp) if resp.ok() => resp.printers().next().map(group_attrs).unwrap_or_default(),
        _ => Vec::new(),
    }
}


/// Queued jobs per printer (Get-Jobs, not completed), as lpq listed them:
/// rank ("active" or 1st, 2nd...), owner, id, file, size.
fn all_jobs() -> std::collections::HashMap<String, Vec<Value>> {
    let mut r = ipp::Request::new(0x000a);
    r.add(ipp::URI, "printer-uri", "ipp://localhost/").user()
        .add(ipp::KEYWORD, "which-jobs", "not-completed")
        .list(ipp::KEYWORD, "requested-attributes", &["job-id", "job-name", "job-originating-user-name",
            "job-k-octets", "job-state", "job-printer-uri"]);
    let mut out: std::collections::HashMap<String, Vec<Value>> = Default::default();
    let Ok(resp) = ipp::cups("/", &r, Duration::from_secs(10)) else { return out };
    let mut rows: Vec<(String, bool, Value)> = Vec::new();
    for g in resp.jobs() {
        let printer = ipp::text(g, "job-printer-uri").rsplit('/').next().unwrap_or("").to_string();
        let active = ipp::text(g, "job-state") == "5";
        let file = ipp::text(g, "job-name");
        let kb: u64 = ipp::text(g, "job-k-octets").parse().unwrap_or(0);
        rows.push((printer, active, json!({"owner": ipp::text(g, "job-originating-user-name"), "id": ipp::text(g, "job-id"),
            "file": if file.is_empty() { "(untitled)".to_string() } else { file }, "size": format!("{} bytes", kb * 1024)})));
    }
    // Processing first, then in queue order; ranks as lpq printed them.
    rows.sort_by_key(|r| !r.1);
    for (printer, active, mut j) in rows {
        let list = out.entry(printer).or_default();
        let n = list.len() + 1;
        let rank = if active { "active".to_string() } else {
            let suf = match (n % 10, n % 100) { (1, x) if x != 11 => "st", (2, x) if x != 12 => "nd", (3, x) if x != 13 => "rd", _ => "th" };
            format!("{n}{suf}")
        };
        j["rank"] = Value::from(rank);
        j["active"] = Value::from(active);
        list.push(j);
    }
    out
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


/// [(queue, its attributes)] from CUPS-Get-Printers; Err when CUPS can't
/// be reached.
fn queues_full() -> Result<Vec<(String, Attrs)>, String> {
    let mut r = ipp::Request::new(0x4002);
    r.user().list(ipp::KEYWORD, "requested-attributes", PRINTER_ATTRS);
    let resp = ipp::cups("/", &r, Duration::from_secs(10))?;
    // No printers at all is "not found", not an error.
    if !resp.ok() && resp.status != 0x0406 { return Err(resp.message()); }
    Ok(resp.printers().map(|g| (ipp::text(g, "printer-name"), group_attrs(g))).filter(|(n, _)| !n.is_empty()).collect())
}

fn queues() -> (Vec<(String, String)>, String) {
    match queues_full() {
        Ok(q) => (q.into_iter().map(|(n, a)| { let m = get(&a, "printer-state-message").unwrap_or("").to_string(); (n, m) }).collect(), String::new()),
        Err(e) => (Vec::new(), e),
    }
}

fn default_printer() -> String {
    let mut r = ipp::Request::new(0x4001);
    r.user().list(ipp::KEYWORD, "requested-attributes", &["printer-name"]);
    ipp::cups("/", &r, Duration::from_secs(10)).ok()
        .and_then(|resp| resp.printers().next().map(|g| ipp::text(g, "printer-name"))).unwrap_or_default()
}

/// {"default", "printers": [...]} (or with "error").
pub fn list_json() -> Value {
    let default = default_printer();
    let qs = match queues_full() {
        Ok(q) => q,
        Err(err) => return json!({"default": "", "printers": [], "error": err}),
    };
    let mut jobs = all_jobs();
    let printers: Vec<Value> = qs.iter().map(|(name, a)| {
        let message = get(a, "printer-state-message").unwrap_or("");
        printer_json(name, message, a, jobs.remove(name).unwrap_or_default(), &default)
    }).collect();
    json!({"default": default, "printers": printers})
}

fn cmd_list() -> i32 {
    emit(&list_json());
    0
}

/// "printer-id" of each completed job (what `lpstat -W completed -o` listed first).
fn cmd_completed() -> i32 {
    let mut r = ipp::Request::new(0x000a);
    r.add(ipp::URI, "printer-uri", "ipp://localhost/").user()
        .add(ipp::KEYWORD, "which-jobs", "completed")
        .list(ipp::KEYWORD, "requested-attributes", &["job-id", "job-printer-uri"]);
    if let Ok(resp) = ipp::cups("/", &r, Duration::from_secs(10)) {
        for g in resp.jobs() {
            println!("{}-{}", ipp::text(g, "job-printer-uri").rsplit('/').next().unwrap_or(""), ipp::text(g, "job-id"));
        }
    }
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


/// CUPS-Get-Devices asks every backend: dnssd (IPP Everywhere / AirPrint
/// through Avahi), usb, snmp (older network printers on port 9100). Each
/// device is printed as soon as cupsd sends it.
fn cmd_discover(seconds: i64) -> i32 {
    let mut r = ipp::Request::new(0x400b);
    r.user().int(ipp::INTEGER, "timeout", seconds as i32)
        .list(ipp::NAME, "include-schemes", &["dnssd", "usb", "snmp", "ipp", "ipps", "socket", "lpd"]);
    let mut sent = 0usize;
    let dev_json = |g: &ipp::Group| -> Option<Value> {
        let dev: Vec<(String, String)> = [("uri", "device-uri"), ("class", "device-class"), ("info", "device-info"),
            ("make-and-model", "device-make-and-model"), ("location", "device-location"), ("device-id", "device-id")]
            .iter().map(|(k, a)| (k.to_string(), ipp::text(g, a))).collect();
        device_json(&dev)
    };
    let res = ipp::cups_stream("/", &r, &[], Duration::from_secs(seconds as u64 + 30), |partial| {
        // All but the last group are complete.
        let groups: Vec<&ipp::Group> = partial.printers().collect();
        let complete = groups.len().saturating_sub(1);
        while sent < complete {
            if let Some(v) = dev_json(groups[sent]) { emit(&v); }
            sent += 1;
        }
    });
    let err = match res {
        Ok(resp) => {
            let groups: Vec<&ipp::Group> = resp.printers().collect();
            for g in &groups[sent.min(groups.len())..] { if let Some(v) = dev_json(g) { emit(&v); } }
            if resp.ok() || resp.status == 0x0406 { String::new() } else { resp.message() }
        }
        Err(e) => e,
    };
    emit(&json!({"done": true, "error": err}));
    0
}

// --- probe (add by address) ---

/// The printer's own answer to Get-Printer-Attributes at `uri`.
fn ipp_attrs(uri: &str) -> Option<Vec<(String, String)>> {
    let mut r = ipp::Request::new(0x000b);
    r.add(ipp::URI, "printer-uri", uri).user().list(ipp::KEYWORD, "requested-attributes",
        &["printer-make-and-model", "printer-info", "printer-name", "printer-location", "document-format-supported"]);
    let resp = ipp::printer(uri, &r, Duration::from_secs(5)).ok().filter(|r| r.ok())?;
    let g = resp.printers().next()?;
    let res = group_attrs(g);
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
    let mut r = ipp::Request::new(0x400c);
    r.user().list(ipp::KEYWORD, "requested-attributes", &["ppd-name", "ppd-make-and-model"]);
    let text = ipp::cups("/", &r, Duration::from_secs(60)).map(|resp| resp.printers()
        .map(|g| format!("{} {}", ipp::text(g, "ppd-name"), ipp::text(g, "ppd-make-and-model"))).collect::<Vec<_>>().join("\n"))
        .unwrap_or_default();
    emit(&Value::Array(parse_drivers(&text)));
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

/// The queue's PPD (CUPS-Get-PPD), or None.
fn ppd(name: &str) -> Option<String> {
    let mut r = ipp::Request::new(0x400f);
    r.add(ipp::URI, "printer-uri", &ipp::printer_uri(name)).user();
    let resp = ipp::cups("/", &r, Duration::from_secs(15)).ok().filter(|r| r.ok())?;
    Some(String::from_utf8_lossy(&resp.data).into_owned())
}

/// The user's own defaults for a queue (~/.cups/lpoptions "Dest NAME k=v").
fn user_options(name: &str) -> Vec<(String, String)> {
    let t = std::fs::read_to_string(hearth_common::home().join(".cups/lpoptions")).unwrap_or_default();
    for l in t.lines() {
        let mut w = l.split_whitespace();
        if !matches!(w.next(), Some("Dest" | "Default")) { continue; }
        if w.next().map(|d| d.split('/').next().unwrap_or(d)) != Some(name) { continue; }
        return parse_attrs(&w.collect::<Vec<_>>().join(" "));
    }
    Vec::new()
}

/// `lpoptions -l` from the PPD: "Key/Label: choice *default ..." lines.
fn ppd_options(ppd: &str, user: &[(String, String)]) -> String {
    let mut out = Vec::new();
    let mut cur: Option<(String, String, Vec<String>)> = None;
    let mut defaults = std::collections::HashMap::new();
    // Labels from "*en.Translation Key/Label: ..." (driverless PPDs).
    let mut labels = std::collections::HashMap::new();
    for l in ppd.lines() {
        let Some(rest) = l.strip_prefix('*') else { continue };
        let Some((head, tail)) = rest.split_once(' ') else { continue };
        if head == "Translation" || head.ends_with(".Translation") {
            if let Some((k, label)) = tail.split(':').next().and_then(|h| h.split_once('/')) {
                labels.entry(k.trim().to_string()).or_insert_with(|| label.trim().to_string());
            }
        }
    }
    for l in ppd.lines() {
        if let Some(rest) = l.strip_prefix("*OpenUI *") {
            let head = rest.split(':').next().unwrap_or("");
            let (k, label) = head.split_once('/').unwrap_or((head, head));
            cur = Some((k.to_string(), label.to_string(), Vec::new()));
        } else if l.starts_with("*CloseUI") {
            if let Some(c) = cur.take() { out.push(c); }
        } else if let Some(rest) = l.strip_prefix("*Default") {
            if let Some((k, v)) = rest.split_once(':') { defaults.insert(k.trim().to_string(), v.trim().to_string()); }
        } else if let Some((k, _, choices)) = cur.as_mut() {
            if let Some(rest) = l.strip_prefix(&format!("*{k} ")) {
                let choice = rest.split([':', '/']).next().unwrap_or("").trim();
                if !choice.is_empty() { choices.push(choice.to_string()); }
            }
        }
    }
    // (lpoptions -l leaves out PageRegion: PageSize sets it.)
    out.into_iter().filter(|(k, _, _)| k != "PageRegion").map(|(k, label, choices)| {
        // libcups's own names for the standard options (what lpoptions shows),
        // then the PPD's translations.
        let std_label = match k.as_str() {
            "PageSize" => Some("Media Size"), "InputSlot" => Some("Media Source"), "MediaType" => Some("Media Type"),
            "ColorModel" => Some("Output Mode"), "Duplex" => Some("Duplex"), "OutputBin" => Some("OutputBin"),
            "cupsPrintQuality" => Some("cupsPrintQuality"), _ => None,
        };
        let label = if label == k { std_label.map(String::from).or_else(|| labels.get(&k).cloned()).unwrap_or(label) } else { label };
        let def = user.iter().rev().find(|(uk, _)| *uk == k).map(|(_, v)| v.clone()).or_else(|| defaults.get(&k).cloned()).unwrap_or_default();
        let cs: Vec<String> = choices.iter().map(|c| if *c == def { format!("*{c}") } else { c.clone() }).collect();
        format!("{k}/{label}: {}", cs.join(" "))
    }).collect::<Vec<_>>().join("\n")
}

fn cmd_options(name: &str) -> i32 {
    let text = ppd(name).map(|p| ppd_options(&p, &user_options(name))).unwrap_or_default();
    emit(&Value::Array(parse_options(&text)));
    0
}

// --- actions ---

/// CUPS's DataDir (the test page lives there).
fn datadir() -> String {
    if let Ok(t) = std::fs::read_to_string("/etc/cups/cups-files.conf") {
        for line in t.split_inclusive('\n') {
            if let Some(rest) = line.strip_prefix("DataDir ") {
                return rest.trim().to_string();
            }
        }
    }
    // NixOS: the cups package's share/cups beside the running cupsd.
    for d in ["/run/current-system/sw/share/cups", "/usr/share/cups"] {
        if std::path::Path::new(d).join("data").is_dir() { return d.into(); }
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
    // lpadmin -p NAME -E -v URI -m MODEL [-D INFO] [-L LOCATION]
    let mut r = for_printer(0x4003, &name);
    r.printer_group().add(ipp::URI, "device-uri", uri).add(ipp::NAME, "ppd-name", model)
        .int(ipp::ENUM, "printer-state", 3).boolean("printer-is-accepting-jobs", true);
    if !info.is_empty() { r.add(ipp::TEXT, "printer-info", info); }
    if !location.is_empty() { r.add(ipp::TEXT, "printer-location", location); }
    // IPP Everywhere asks the printer for its capabilities: allow it time.
    action("/admin/", &r, &[], 90, &[("name", Value::from(name.clone()))])
}

/// `lpadmin -p NAME -o KEY=VALUE`: the "KEY-default" attribute, and for a
/// PPD option its *DefaultKEY line in the queue's PPD (sent back with the
/// request, as lpadmin does).
fn cmd_setopt(name: &str, key: &str, value: &str) -> i32 {
    let mut r = for_printer(0x4003, name);
    r.printer_group().add(ipp::NAME, &format!("{key}-default"), value);
    let mut doc = Vec::new();
    if let Some(p) = ppd(name) {
        let want = format!("*Default{key}:");
        if p.lines().any(|l| l.starts_with(&want)) {
            doc = p.lines().map(|l| if l.starts_with(&want) { format!("{want} {value}") } else { l.to_string() })
                .collect::<Vec<_>>().join("\n").into_bytes();
            doc.push(b'\n');
        }
    }
    action("/admin/", &r, &doc, 60, &[])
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
        "default" if !a.is_empty() => action("/admin/", &for_printer(0x400a, a[0]), &[], 60, &[]),
        "pause" if !a.is_empty() => action("/admin/", &for_printer(0x0010, a[0]), &[], 60, &[]),
        // (Accepting jobs again only once it's enabled: two answers then.)
        "resume" if !a.is_empty() => match action("/admin/", &for_printer(0x0011, a[0]), &[], 60, &[]) {
            0 => action("/admin/", &for_printer(0x4008, a[0]), &[], 60, &[]),
            n => n,
        },
        "remove" if !a.is_empty() => action("/admin/", &for_printer(0x4004, a[0]), &[], 60, &[]),
        "cancel" if !a.is_empty() => match a[0].strip_prefix("all:") {
            Some(q) => action("/admin/", &for_printer(0x0012, q), &[], 60, &[]),
            None => {
                // "Printer-123": Cancel-Job by its id on that printer.
                let (q, id) = a[0].rsplit_once('-').unwrap_or(("", a[0]));
                let mut r = for_printer(0x0008, q);
                r.int(ipp::INTEGER, "job-id", id.parse().unwrap_or(0));
                action("/jobs/", &r, &[], 60, &[])
            }
        },
        "completed" => cmd_completed(),
        "testpage" if !a.is_empty() => {
            let page = Path::new(&datadir()).join("data").join("testprint");
            if !page.exists() {
                emit(&json!({"ok": false, "error": "CUPS's test page isn't installed."}));
                1
            } else {
                let doc = std::fs::read(&page).unwrap_or_default();
                let mut r = for_printer(0x0002, a[0]);
                r.add(ipp::NAME, "job-name", "Test Page").add(ipp::MIME, "document-format", "application/octet-stream");
                action(&format!("/printers/{}", a[0]), &r, &doc, 60, &[])
            }
        }
        "setopt" if a.len() == 3 => cmd_setopt(a[0], a[1], a[2]),
        _ => { println!("{USAGE}"); 2 }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[allow(dead_code)]
    const LPSTAT_P: &str = "printer Brother_HL is idle.  enabled since Sat 29 Nov 2026 10:00:00 AM\n\
        printer Office now printing Office-12.  enabled since Sun 30 Nov 2026\n\
        \tOut of paper\n\
        \tsecond line\n\
        printer Old disabled since Fri 01 Jan 2026 -\n\
        \treason unknown\n";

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
