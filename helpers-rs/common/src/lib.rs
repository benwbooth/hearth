//! What every hearth helper shares: JSON lines on stdout (the shell reads
//! them through Quickshell's `Process` + `SplitParser`), the session bus,
//! XDG paths.

use std::io::Write;
use std::path::PathBuf;

pub use serde_json::{Value, json};

/// One JSON value as one line on stdout, flushed at once (the shell reads
/// line by line). A closed stdout (the shell went away) ends the helper.
pub fn emit(v: &Value) {
    let mut out = std::io::stdout().lock();
    let line = serde_json::to_string(v).unwrap_or_else(|_| "null".into());
    if writeln!(out, "{line}").and_then(|_| out.flush()).is_err() {
        std::process::exit(0);
    }
}

/// `$HOME`, or `/` when unset.
pub fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| "/".into())
}

fn xdg(var: &str, fallback: &str) -> PathBuf {
    match std::env::var_os(var) {
        Some(v) if !v.is_empty() => PathBuf::from(v),
        _ => home().join(fallback),
    }
}

pub fn config_home() -> PathBuf { xdg("XDG_CONFIG_HOME", ".config") }
pub fn cache_home() -> PathBuf { xdg("XDG_CACHE_HOME", ".cache") }
pub fn state_home() -> PathBuf { xdg("XDG_STATE_HOME", ".local/state") }
pub fn data_home() -> PathBuf { xdg("XDG_DATA_HOME", ".local/share") }

/// `$XDG_RUNTIME_DIR`, else /run/user/<uid>.
pub fn runtime_dir() -> PathBuf {
    match std::env::var_os("XDG_RUNTIME_DIR") {
        Some(v) if !v.is_empty() => PathBuf::from(v),
        _ => PathBuf::from(format!("/run/user/{}", unsafe_getuid())),
    }
}

fn unsafe_getuid() -> u32 {
    // /proc/self owner: no libc dependency for one number.
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata("/proc/self").map(|m| m.uid()).unwrap_or(0)
}

/// An environment variable that is set and not empty.
pub fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|s| !s.is_empty())
}

/// An environment flag: "1"/"true"/"yes" (any case).
pub fn env_flag(name: &str) -> bool {
    matches!(env(name).map(|s| s.to_ascii_lowercase()).as_deref(), Some("1" | "true" | "yes"))
}

/// `shutil.which`: the first executable file named `prog` on $PATH.
pub fn which(prog: &str) -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|d| d.join(prog))
        .find(|p| p.metadata().map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0).unwrap_or(false))
}

pub mod bus {
    //! The session and system bus through zbus's blocking API. Every call
    //! times out (25 s, dbus-python's default, unless given): an app that
    //! hangs must not hang the helper.
    use std::time::Duration;
    use zbus::blocking::{Connection, connection::Builder};

    pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(25);

    pub fn session() -> zbus::Result<Connection> { session_timeout(DEFAULT_TIMEOUT) }
    pub fn system() -> zbus::Result<Connection> { system_timeout(DEFAULT_TIMEOUT) }

    pub fn session_timeout(t: Duration) -> zbus::Result<Connection> {
        Builder::session()?.method_timeout(t).build()
    }
    pub fn system_timeout(t: Duration) -> zbus::Result<Connection> {
        Builder::system()?.method_timeout(t).build()
    }

    /// A D-Bus value as JSON (what the Python helpers printed for dbus types).
    pub fn to_json(v: &zbus::zvariant::Value) -> serde_json::Value {
        use serde_json::Value as J;
        use zbus::zvariant::Value as V;
        match v {
            V::U8(n) => J::from(*n), V::Bool(b) => J::from(*b),
            V::I16(n) => J::from(*n), V::U16(n) => J::from(*n),
            V::I32(n) => J::from(*n), V::U32(n) => J::from(*n),
            V::I64(n) => J::from(*n), V::U64(n) => J::from(*n),
            V::F64(n) => J::from(*n),
            V::Str(s) => J::from(s.as_str()),
            V::Signature(s) => J::from(s.to_string()),
            V::ObjectPath(p) => J::from(p.as_str()),
            V::Value(inner) => to_json(inner),
            V::Array(a) => J::Array(a.iter().map(to_json).collect()),
            V::Dict(d) => {
                let mut m = serde_json::Map::new();
                for (k, v) in d.iter() {
                    let key = match to_json(k) { J::String(s) => s, other => other.to_string() };
                    m.insert(key, to_json(v));
                }
                J::Object(m)
            }
            V::Structure(s) => J::Array(s.fields().iter().map(to_json).collect()),
            #[allow(unreachable_patterns)]
            _ => J::Null,
        }
    }
}

/// A proxy that never caches properties (each read is a fresh Get, no
/// PropertiesChanged subscription: the helpers mostly read once).
pub fn proxy<'a>(
    conn: &zbus::blocking::Connection, dest: &'a str, path: &'a str, iface: &'a str,
) -> zbus::Result<zbus::blocking::Proxy<'a>> {
    zbus::blocking::proxy::Builder::new(conn)
        .destination(dest)?.path(path)?.interface(iface)?
        .cache_properties(zbus::proxy::CacheProperties::No)
        .build()
}

pub mod proc {
    //! Running a command to its end with a time limit, its output captured
    //! (what the Python helpers did with `subprocess.run(..., timeout=)`).
    use std::io::{Read, Write};
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    #[derive(Debug)]
    pub enum Ran {
        /// It ran: the exit code (-N when signal N ended it, as Python's
        /// returncode) and its output.
        Done { code: i32, stdout: String, stderr: String },
        /// The program isn't there.
        NotFound,
        /// It took longer than the limit and was killed.
        TimedOut,
    }

    impl Ran {
        /// (exit code, stdout, stderr), with 127 for a missing program, 124
        /// for a timeout and -signal for a killed one (as the Python helpers
        /// reported them).
        pub fn triple(self, program: &str) -> (i32, String, String) {
            match self {
                Ran::Done { code, stdout, stderr } => (code, stdout, stderr),
                Ran::NotFound => (127, String::new(), format!("{program} is not installed")),
                Ran::TimedOut => (124, String::new(), format!("{program} took too long")),
            }
        }
    }

    /// Runs `cmd` (program and arguments), with `input` on its stdin (else
    /// /dev/null), killed after `timeout`.
    pub fn run(cmd: &[&str], timeout: Duration, input: Option<&[u8]>) -> Ran {
        let mut c = Command::new(cmd[0]);
        c.args(&cmd[1..]).stdout(Stdio::piped()).stderr(Stdio::piped())
            .stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() });
        let mut child = match c.spawn() {
            Ok(ch) => ch,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ran::NotFound,
            Err(_) => return Ran::NotFound,
        };
        let writer = input.map(|data| {
            let data = data.to_vec();
            let mut stdin = child.stdin.take().unwrap();
            std::thread::spawn(move || { let _ = stdin.write_all(&data); })
        });
        let mut so = child.stdout.take().unwrap();
        let mut se = child.stderr.take().unwrap();
        let out_t = std::thread::spawn(move || { let mut b = Vec::new(); let _ = so.read_to_end(&mut b); b });
        let err_t = std::thread::spawn(move || { let mut b = Vec::new(); let _ = se.read_to_end(&mut b); b });
        let deadline = Instant::now() + timeout;
        let status = loop {
            match child.try_wait() {
                Ok(Some(st)) => break Some(st),
                Ok(None) if Instant::now() >= deadline => break None,
                Ok(None) => std::thread::sleep(Duration::from_millis(5)),
                Err(_) => break None,
            }
        };
        let Some(status) = status else {
            let _ = child.kill();
            let _ = child.wait();
            return Ran::TimedOut;
        };
        if let Some(w) = writer { let _ = w.join(); }
        let stdout = String::from_utf8_lossy(&out_t.join().unwrap_or_default()).into_owned();
        let stderr = String::from_utf8_lossy(&err_t.join().unwrap_or_default()).into_owned();
        use std::os::unix::process::ExitStatusExt;
        let code = status.code().unwrap_or_else(|| -status.signal().unwrap_or(0));
        Ran::Done { code, stdout, stderr }
    }
}

pub mod py {
    //! Python's ways with text and JSON, where a port must write the same
    //! bytes the Python helper wrote (files other programs read and diff).

    /// `str.splitlines()`: every line break Python knows, no ends kept.
    pub fn splitlines(s: &str) -> Vec<&str> {
        let mut out = Vec::new();
        let mut start = 0;
        let mut it = s.char_indices().peekable();
        while let Some((i, c)) = it.next() {
            let brk = matches!(c, '\n' | '\r' | '\x0b' | '\x0c' | '\x1c' | '\x1d' | '\x1e'
                | '\u{85}' | '\u{2028}' | '\u{2029}');
            if brk {
                out.push(&s[start..i]);
                let mut end = i + c.len_utf8();
                if c == '\r' {
                    if let Some(&(j, '\n')) = it.peek() { it.next(); end = j + 1; }
                }
                start = end;
            }
        }
        if start < s.len() { out.push(&s[start..]); }
        out
    }

    /// A text file as Python's `open(path).read()` gives it: \r\n and \r
    /// read as \n.
    pub fn read_text(path: impl AsRef<std::path::Path>) -> std::io::Result<String> {
        let b = std::fs::read(path)?;
        let s = String::from_utf8_lossy(&b);
        Ok(if s.contains('\r') { s.replace("\r\n", "\n").replace('\r', "\n") } else { s.into_owned() })
    }

    /// Python's truth of a JSON value (`if v:`).
    pub fn truthy(v: &serde_json::Value) -> bool {
        use serde_json::Value as V;
        match v {
            V::Null => false, V::Bool(b) => *b,
            V::Number(n) => n.as_f64().map(|f| f != 0.0).unwrap_or(true),
            V::String(s) => !s.is_empty(), V::Array(a) => !a.is_empty(), V::Object(o) => !o.is_empty(),
        }
    }

    /// `str(v)` of a JSON value: strings as they are, True/False/None.
    pub fn str(v: &serde_json::Value) -> String {
        use serde_json::Value as V;
        match v {
            V::Null => "None".into(), V::Bool(true) => "True".into(), V::Bool(false) => "False".into(),
            V::String(s) => s.clone(),
            V::Number(n) if n.is_f64() => float(n.as_f64().unwrap()),
            V::Number(n) => n.to_string(),
            other => dumps(other),
        }
    }

    /// `json.dumps(v)`: ", " and ": " between items, non-ASCII as \uXXXX.
    pub fn dumps(v: &serde_json::Value) -> String {
        let mut s = String::new();
        write(v, &mut s);
        s
    }

    fn write(v: &serde_json::Value, s: &mut String) {
        use serde_json::Value as V;
        match v {
            V::Null => s.push_str("null"),
            V::Bool(b) => s.push_str(if *b { "true" } else { "false" }),
            V::Number(n) => {
                if let Some(f) = n.as_f64().filter(|_| n.is_f64()) { s.push_str(&float(f)) } else { s.push_str(&n.to_string()) }
            }
            V::String(t) => string(t, s),
            V::Array(a) => {
                s.push('[');
                for (i, x) in a.iter().enumerate() { if i > 0 { s.push_str(", ") } write(x, s) }
                s.push(']');
            }
            V::Object(m) => {
                s.push('{');
                for (i, (k, x)) in m.iter().enumerate() {
                    if i > 0 { s.push_str(", ") }
                    string(k, s);
                    s.push_str(": ");
                    write(x, s);
                }
                s.push('}');
            }
        }
    }

    fn string(t: &str, s: &mut String) {
        s.push('"');
        for c in t.chars() {
            match c {
                '"' => s.push_str("\\\""), '\\' => s.push_str("\\\\"),
                '\n' => s.push_str("\\n"), '\r' => s.push_str("\\r"), '\t' => s.push_str("\\t"),
                '\x08' => s.push_str("\\b"), '\x0c' => s.push_str("\\f"),
                c if (c as u32) < 0x20 || (c as u32) > 0x7f => {
                    let mut buf = [0u16; 2];
                    for u in c.encode_utf16(&mut buf) { s.push_str(&format!("\\u{:04x}", u)); }
                }
                c => s.push(c),
            }
        }
        s.push('"');
    }

    /// `repr(float)`: the shortest round-trip digits, exponent form outside
    /// 1e-4 <= |x| < 1e16.
    pub fn float(f: f64) -> String {
        if f.is_nan() { return "NaN".into() }
        if f.is_infinite() { return if f > 0.0 { "Infinity".into() } else { "-Infinity".into() } }
        if f == 0.0 { return if f.is_sign_negative() { "-0.0".into() } else { "0.0".into() } }
        let e = format!("{f:e}");
        let (mant, exp) = e.split_once('e').unwrap();
        let exp: i32 = exp.parse().unwrap();
        if (-4..16).contains(&exp) {
            let d = format!("{f}");
            if d.contains('.') { d } else { d + ".0" }
        } else {
            format!("{mant}e{}{:02}", if exp < 0 { '-' } else { '+' }, exp.abs())
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        #[test]
        fn lines() {
            assert_eq!(splitlines("a\r\nb\rc\n\nd"), vec!["a", "b", "c", "", "d"]);
            assert_eq!(splitlines("a\n"), vec!["a"]);
            assert!(splitlines("").is_empty());
        }
        #[test]
        fn json() {
            let v: serde_json::Value = serde_json::from_str(r#"{"b": [1, 2.5, 1e20, 0.00001, "é\u0001"], "a": null}"#).unwrap();
            assert_eq!(dumps(&v), r#"{"b": [1, 2.5, 1e+20, 1e-05, "\u00e9\u0001"], "a": null}"#);
            assert_eq!(float(100.0), "100.0");
            assert_eq!(float(0.0001), "0.0001");
        }
    }
}
