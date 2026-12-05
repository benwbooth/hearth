//! IPP in process (CLAUDE.md: no lpstat, lpq, lpoptions, lpinfo, lpadmin,
//! cupsenable, cancel, lp, ipptool): requests encoded here and sent to cupsd
//! over its local socket (where members of CUPS's SystemGroup get admin
//! rights without a password, as with the CLI tools), or to a printer's own
//! ipp(s):// address. CUPS_SERVER is honoured (a socket path or host[:port]).

use std::io::{BufRead, BufReader, Read, Write};
use std::time::Duration;

// Delimiter tags.
const OPERATION: u8 = 0x01;
const JOB: u8 = 0x02;
const END: u8 = 0x03;
const PRINTER: u8 = 0x04;

// Value tags.
pub const INTEGER: u8 = 0x21;
pub const BOOLEAN: u8 = 0x22;
pub const ENUM: u8 = 0x23;
pub const RANGE: u8 = 0x33;
pub const TEXT: u8 = 0x41;
pub const NAME: u8 = 0x42;
pub const KEYWORD: u8 = 0x44;
pub const URI: u8 = 0x45;
pub const CHARSET: u8 = 0x47;
pub const LANGUAGE: u8 = 0x48;
pub const MIME: u8 = 0x49;

#[derive(Debug, Clone, PartialEq)]
pub enum V { Int(i32), Bool(bool), Str(String), Range(i32, i32), Other }

impl V {
    /// As the CLI tools print it ("true", "3", "a-b").
    pub fn text(&self) -> String {
        match self {
            V::Int(n) => n.to_string(),
            V::Bool(b) => b.to_string(),
            V::Str(s) => s.clone(),
            V::Range(a, b) => format!("{a}-{b}"),
            V::Other => String::new(),
        }
    }
}

/// One attribute group of a response: name -> values.
pub type Group = Vec<(String, Vec<V>)>;

pub fn get<'a>(g: &'a Group, name: &str) -> Option<&'a [V]> {
    g.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_slice())
}
pub fn text(g: &Group, name: &str) -> String {
    get(g, name).map(|v| v.iter().map(V::text).collect::<Vec<_>>().join(",")).unwrap_or_default()
}

/// A request being built: operation attributes first (charset, language
/// and the user filled in), then any other groups.
pub struct Request { op: u16, buf: Vec<u8>, group: u8 }

impl Request {
    pub fn new(op: u16) -> Request {
        let mut r = Request { op, buf: Vec::new(), group: 0 };
        r.group(OPERATION);
        r.add(CHARSET, "attributes-charset", "utf-8");
        r.add(LANGUAGE, "attributes-natural-language", "en");
        r
    }
    pub fn group(&mut self, tag: u8) -> &mut Self {
        if self.group != tag { self.buf.push(tag); self.group = tag; }
        self
    }
    pub fn printer_group(&mut self) -> &mut Self { self.group(PRINTER) }
    pub fn job_group(&mut self) -> &mut Self { self.group(JOB) }
    fn raw(&mut self, tag: u8, name: &str, value: &[u8]) -> &mut Self {
        self.buf.push(tag);
        self.buf.extend((name.len() as u16).to_be_bytes());
        self.buf.extend(name.as_bytes());
        self.buf.extend((value.len() as u16).to_be_bytes());
        self.buf.extend(value);
        self
    }
    pub fn add(&mut self, tag: u8, name: &str, value: &str) -> &mut Self { self.raw(tag, name, value.as_bytes()) }
    pub fn int(&mut self, tag: u8, name: &str, value: i32) -> &mut Self { self.raw(tag, name, &value.to_be_bytes()) }
    pub fn boolean(&mut self, name: &str, value: bool) -> &mut Self { self.raw(BOOLEAN, name, &[value as u8]) }
    /// A 1setOf: the first value named, the rest with an empty name.
    pub fn list(&mut self, tag: u8, name: &str, values: &[&str]) -> &mut Self {
        for (i, v) in values.iter().enumerate() { self.raw(tag, if i == 0 { name } else { "" }, v.as_bytes()); }
        self
    }
    pub fn user(&mut self) -> &mut Self {
        let u = hearth_common::passwd::by_uid(hearth_common::passwd::uid()).map(|e| e.name).unwrap_or_else(|| "user".into());
        self.group(OPERATION);
        self.add(NAME, "requesting-user-name", &u)
    }
    fn bytes(&self) -> Vec<u8> {
        let mut b = vec![2, 0];
        b.extend(self.op.to_be_bytes());
        b.extend(1u32.to_be_bytes());
        b.extend(&self.buf);
        b.push(END);
        b
    }
}

/// A response: status, its groups (the operation group first), and what
/// follows the attributes (CUPS-Get-PPD's file).
#[derive(Debug, Default)]
pub struct Response { pub status: u16, pub groups: Vec<(u8, Group)>, pub data: Vec<u8> }

impl Response {
    pub fn ok(&self) -> bool { self.status < 0x0100 }
    /// The groups with this tag (each printer, job, device).
    pub fn all(&self, tag: u8) -> impl Iterator<Item = &Group> { self.groups.iter().filter(move |(t, _)| *t == tag).map(|(_, g)| g) }
    pub fn printers(&self) -> impl Iterator<Item = &Group> { self.all(PRINTER) }
    pub fn jobs(&self) -> impl Iterator<Item = &Group> { self.all(JOB) }
    /// status-message, else the status code in words.
    pub fn message(&self) -> String {
        let m = self.groups.first().map(|(_, g)| text(g, "status-message")).unwrap_or_default();
        if !m.is_empty() { return m; }
        match self.status {
            0x0401 => "Forbidden".into(), 0x0403 => "Not authorized".into(), 0x0406 => "Not found".into(),
            s => format!("IPP status {s:#06x}"),
        }
    }
}

/// Parses as much of a response as `b` holds: (response, complete?). The
/// last group may still be growing until the end tag arrives.
pub fn parse(b: &[u8]) -> (Response, bool) {
    let mut r = Response::default();
    if b.len() < 8 { return (r, false); }
    r.status = u16::from_be_bytes([b[2], b[3]]);
    let mut i = 8;
    let mut cur: Option<(u8, Group)> = None;
    while i < b.len() {
        let tag = b[i];
        if tag < 0x10 {
            if let Some(g) = cur.take() { r.groups.push(g); }
            i += 1;
            if tag == END { r.data = b[i..].to_vec(); return (r, true); }
            cur = Some((tag, Vec::new()));
            continue;
        }
        if i + 3 > b.len() { break; }
        let nl = u16::from_be_bytes([b[i + 1], b[i + 2]]) as usize;
        if i + 3 + nl + 2 > b.len() { break; }
        let name = String::from_utf8_lossy(&b[i + 3..i + 3 + nl]).into_owned();
        let vo = i + 3 + nl;
        let vl = u16::from_be_bytes([b[vo], b[vo + 1]]) as usize;
        if vo + 2 + vl > b.len() { break; }
        let v = &b[vo + 2..vo + 2 + vl];
        i = vo + 2 + vl;
        let val = match tag {
            INTEGER | ENUM if vl == 4 => V::Int(i32::from_be_bytes(v.try_into().unwrap())),
            BOOLEAN if vl == 1 => V::Bool(v[0] != 0),
            RANGE if vl == 8 => V::Range(i32::from_be_bytes(v[..4].try_into().unwrap()), i32::from_be_bytes(v[4..].try_into().unwrap())),
            0x35 | 0x36 if vl >= 2 => {
                // textWithLanguage: language length + language + text length + text.
                let ll = u16::from_be_bytes([v[0], v[1]]) as usize;
                let t = v.get(2 + ll + 2..).unwrap_or(&[]);
                V::Str(String::from_utf8_lossy(t).into_owned())
            }
            0x30 | 0x40..=0x4f => V::Str(String::from_utf8_lossy(v).into_owned()),
            _ => V::Other,
        };
        let g = cur.get_or_insert_with(|| (OPERATION, Vec::new()));
        if name.is_empty() { if let Some(last) = g.1.last_mut() { last.1.push(val); } }
        else { g.1.push((name, vec![val])); }
    }
    if let Some(g) = cur.take() { r.groups.push(g); }
    (r, false)
}

/// Where cupsd listens: CUPS_SERVER, else ServerName in client.conf, else
/// its socket.
fn server() -> String {
    if let Some(s) = hearth_common::env("CUPS_SERVER") { return s; }
    for f in [hearth_common::home().join(".cups/client.conf"), "/etc/cups/client.conf".into()] {
        if let Ok(t) = std::fs::read_to_string(f) {
            for l in t.lines() { if let Some(v) = l.trim().strip_prefix("ServerName ") { return v.trim().to_string(); } }
        }
    }
    "/run/cups/cups.sock".into()
}

trait Stream: Read + Write {}
impl<T: Read + Write> Stream for T {}

fn connect(timeout: Duration) -> Result<Box<dyn Stream>, String> {
    let s = server();
    let unreachable = |e: std::io::Error| format!("CUPS isn't running ({s}: {e})");
    if s.starts_with('/') {
        let c = std::os::unix::net::UnixStream::connect(&s).map_err(unreachable)?;
        let _ = c.set_read_timeout(Some(timeout));
        Ok(Box::new(c))
    } else {
        let addr = if s.contains(':') { s.clone() } else { format!("{s}:631") };
        let c = std::net::TcpStream::connect(&addr).map_err(unreachable)?;
        let _ = c.set_read_timeout(Some(timeout));
        Ok(Box::new(c))
    }
}

/// Sends `req` (plus `doc`) to cupsd at `path` ("/", "/admin/",
/// "/printers/NAME"), calling `progress` with each partial parse as the
/// answer streams in (CUPS-Get-Devices); returns the whole response.
pub fn cups_stream(path: &str, req: &Request, doc: &[u8], timeout: Duration,
                   mut progress: impl FnMut(&Response)) -> Result<Response, String> {
    match cups_once(path, req, doc, timeout, None, &mut progress) {
        // Admin operations: as libcups does, again with PeerCred (cupsd checks
        // our uid on its socket: SystemGroup members need no password).
        Err(e) if e == "Unauthorized" && server().starts_with('/') => {
            let user = hearth_common::passwd::by_uid(hearth_common::passwd::uid()).map(|e| e.name).unwrap_or_default();
            cups_once(path, req, doc, timeout, Some(format!("PeerCred {user}")), &mut progress)
        }
        r => r,
    }
}

fn cups_once(path: &str, req: &Request, doc: &[u8], timeout: Duration, auth: Option<String>,
             progress: &mut impl FnMut(&Response)) -> Result<Response, String> {
    let mut c = connect(timeout)?;
    let body = req.bytes();
    let auth = auth.map(|a| format!("Authorization: {a}\r\n")).unwrap_or_default();
    let head = format!("POST {path} HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/ipp\r\n{auth}\
        Content-Length: {}\r\nConnection: close\r\n\r\n", body.len() + doc.len());
    c.write_all(head.as_bytes()).and_then(|_| c.write_all(&body)).and_then(|_| c.write_all(doc))
        .map_err(|e| e.to_string())?;
    let mut rd = BufReader::new(c);
    // Status line and headers.
    let mut line = String::new();
    rd.read_line(&mut line).map_err(|e| e.to_string())?;
    let code: u16 = line.split_whitespace().nth(1).and_then(|c| c.parse().ok()).unwrap_or(0);
    let (mut chunked, mut len) = (false, None::<usize>);
    loop {
        line.clear();
        if rd.read_line(&mut line).map_err(|e| e.to_string())? == 0 { break; }
        let l = line.trim_end();
        if l.is_empty() { break; }
        if let Some((k, v)) = l.split_once(':') {
            match k.trim().to_ascii_lowercase().as_str() {
                "transfer-encoding" => chunked = v.to_ascii_lowercase().contains("chunked"),
                "content-length" => len = v.trim().parse().ok(),
                _ => {}
            }
        }
    }
    match code {
        200 => {}
        401 => return Err("Unauthorized".into()),
        403 => return Err("Forbidden".into()),
        0 => return Err("no answer from CUPS".into()),
        c => return Err(format!("CUPS answered HTTP {c}")),
    }
    let mut buf = Vec::new();
    if chunked {
        loop {
            line.clear();
            if rd.read_line(&mut line).map_err(|e| e.to_string())? == 0 { break; }
            let n = usize::from_str_radix(line.trim().split(';').next().unwrap_or("0"), 16).unwrap_or(0);
            if n == 0 { break; }
            let mut chunk = vec![0u8; n + 2];
            rd.read_exact(&mut chunk).map_err(|e| e.to_string())?;
            buf.extend(&chunk[..n]);
            progress(&parse(&buf).0);
        }
    } else if let Some(n) = len {
        buf.resize(n, 0);
        rd.read_exact(&mut buf).map_err(|e| e.to_string())?;
    } else {
        rd.read_to_end(&mut buf).map_err(|e| e.to_string())?;
    }
    Ok(parse(&buf).0)
}

pub fn cups(path: &str, req: &Request, timeout: Duration) -> Result<Response, String> {
    cups_stream(path, req, &[], timeout, |_| {})
}

pub fn cups_doc(path: &str, req: &Request, doc: &[u8], timeout: Duration) -> Result<Response, String> {
    cups_stream(path, req, doc, timeout, |_| {})
}

/// A request straight to a printer (`ipp://host[:port]/path`, `ipps://`),
/// as ipptool does; TLS certificates aren't checked (printers' are
/// self-signed).
pub fn printer(uri: &str, req: &Request, timeout: Duration) -> Result<Response, String> {
    let url = if let Some(r) = uri.strip_prefix("ipps://") { format!("https://{}", with_port(r)) }
        else if let Some(r) = uri.strip_prefix("ipp://") { format!("http://{}", with_port(r)) }
        else { return Err(format!("{uri}: not an ipp:// address")) };
    let tls = ureq::tls::TlsConfig::builder().disable_verification(true).build();
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(timeout)).tls_config(tls)
        .http_status_as_error(false).build().into();
    let mut resp = agent.post(&url).header("Content-Type", "application/ipp").send(&req.bytes()[..]).map_err(|e| e.to_string())?;
    if resp.status().as_u16() != 200 { return Err(format!("HTTP {}", resp.status().as_u16())); }
    let b = resp.body_mut().with_config().limit(16 << 20).read_to_vec().map_err(|e| e.to_string())?;
    Ok(parse(&b).0)
}

/// host[:port]/path with IPP's default port 631 filled in.
fn with_port(rest: &str) -> String {
    let (host, path) = rest.split_once('/').map(|(h, p)| (h, format!("/{p}"))).unwrap_or((rest, "/".into()));
    let has_port = if host.starts_with('[') { host.contains("]:") } else { host.contains(':') };
    if has_port { format!("{host}{path}") } else { format!("{host}:631{path}") }
}

pub fn printer_uri(name: &str) -> String { format!("ipp://localhost/printers/{name}") }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn round_trip() {
        let mut r = Request::new(0x000b);
        r.add(URI, "printer-uri", "ipp://localhost/printers/P").list(KEYWORD, "requested-attributes", &["a", "b"]);
        let mut b = r.bytes();
        b[2] = 0; b[3] = 0; // status successful-ok
        let (p, done) = parse(&b);
        assert!(done && p.ok());
        let g = &p.groups[0].1;
        assert_eq!(text(g, "printer-uri"), "ipp://localhost/printers/P");
        assert_eq!(get(g, "requested-attributes").unwrap().len(), 2);
    }
    #[test]
    fn ports() {
        assert_eq!(with_port("10.0.0.5/ipp/print"), "10.0.0.5:631/ipp/print");
        assert_eq!(with_port("h:8631/x"), "h:8631/x");
        assert_eq!(with_port("[fe80::1]/ipp"), "[fe80::1]:631/ipp");
    }
}
