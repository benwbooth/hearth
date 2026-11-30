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

/// `access(2)`: may the real user read/write/run `path` (libc::R_OK, ...)?
pub fn access(path: &std::path::Path, mode: i32) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let Ok(c) = std::ffi::CString::new(path.as_os_str().as_bytes()) else { return false };
    unsafe { libc::access(c.as_ptr(), mode) == 0 }
}

/// Python's `shutil.which`: the first executable file named `cmd` on PATH
/// (or `cmd` itself when it has a slash).
pub fn which(cmd: &str) -> Option<PathBuf> {
    let ok = |p: &std::path::Path| p.is_file() && access(p, libc::X_OK);
    if cmd.contains('/') {
        let p = PathBuf::from(cmd);
        return ok(&p).then_some(p);
    }
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .filter(|d| !d.as_os_str().is_empty())
        .map(|d| d.join(cmd))
        .find(|p| ok(p))
}

/// How a `run_timeout` ended without output.
#[derive(Debug)]
pub enum RunError {
    /// It could not start (not found, not executable...).
    Spawn(std::io::Error),
    /// Still running at the deadline: killed.
    Timeout,
}

/// Run a command (stdin from /dev/null, stderr dropped), wait at most
/// `timeout`, and return its stdout; killed when late. Like Python's
/// `subprocess.run(cmd, capture_output=True, timeout=t).stdout`.
pub fn run_timeout(cmd: &mut std::process::Command, timeout: std::time::Duration)
    -> Result<Vec<u8>, RunError>
{
    use std::io::Read;
    use std::process::Stdio;
    let mut child = cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null())
        .spawn().map_err(RunError::Spawn)?;
    let mut out = child.stdout.take().expect("piped stdout");
    // Read on a thread so a chatty child can't fill the pipe and stall.
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = out.read_to_end(&mut buf);
        buf
    });
    let deadline = std::time::Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if std::time::Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(RunError::Timeout);
            }
            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(10)),
            Err(_) => break,
        }
    }
    // A grandchild may still hold the pipe open: don't wait on it forever.
    let left = deadline.saturating_duration_since(std::time::Instant::now())
        .max(std::time::Duration::from_millis(100));
    let start = std::time::Instant::now();
    while !reader.is_finished() {
        if start.elapsed() >= left { return Err(RunError::Timeout); }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    Ok(reader.join().unwrap_or_default())
}

pub mod passwd {
    //! The user database (getpwent/getpwuid: NSS, like Python's `pwd`).
    use std::ffi::CStr;

    #[derive(Debug, Clone)]
    pub struct Entry {
        pub name: String,
        pub uid: u32,
        pub gecos: String,
        pub dir: String,
        pub shell: String,
    }

    fn s(p: *const libc::c_char) -> String {
        if p.is_null() { return String::new(); }
        unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
    }

    unsafe fn entry(p: *const libc::passwd) -> Entry {
        let p = unsafe { &*p };
        Entry { name: s(p.pw_name), uid: p.pw_uid, gecos: s(p.pw_gecos), dir: s(p.pw_dir), shell: s(p.pw_shell) }
    }

    /// Every account (Python's `pwd.getpwall()`), in database order.
    pub fn all() -> Vec<Entry> {
        let mut out = Vec::new();
        unsafe {
            libc::setpwent();
            loop {
                let p = libc::getpwent();
                if p.is_null() { break; }
                out.push(entry(p));
            }
            libc::endpwent();
        }
        out
    }

    pub fn by_uid(uid: u32) -> Option<Entry> {
        let p = unsafe { libc::getpwuid(uid) };
        (!p.is_null()).then(|| unsafe { entry(p) })
    }

    pub fn by_name(name: &str) -> Option<Entry> {
        let c = std::ffi::CString::new(name).ok()?;
        let p = unsafe { libc::getpwnam(c.as_ptr()) };
        (!p.is_null()).then(|| unsafe { entry(p) })
    }

    pub fn uid() -> u32 { unsafe { libc::getuid() } }
}
