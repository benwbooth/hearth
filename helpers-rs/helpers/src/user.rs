//! hearth-user: your account's picture and name (Settings > Users & Accounts).
//!
//!   hearth-user info              -> {"ok", "user", "realName", "icon", "mock"}
//!   hearth-user set-icon FILE     picture for the login and lock screens
//!   hearth-user set-name NAME     the full name shown there
//!
//! Changes go through AccountsService on the system bus (org.freedesktop.Accounts,
//! FindUserByName -> User.SetIconFile / SetRealName; polkit lets you change your
//! own account). The picture is also copied to ~/.face (and ~/.face.icon when
//! that exists) for apps that read those. Prints one JSON line; on failure
//! {"ok": false, "error": "<plain-language reason>"} and exit 1.
//!
//! HEARTH_USER_MOCK_DIR=DIR (tests): never touches the system bus or $HOME;
//! the "account" lives in DIR/account.json, the icon in DIR/icons/$USER and the
//! ~/.face copy in DIR/face. HEARTH_USER_MOCK_FAIL=REASON makes changes fail.

use hearth_common::{bus, emit, env, json, passwd, Value};
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

const ICON_DIR: &str = "/var/lib/AccountsService/icons";
const USER_IFACE: &str = "org.freedesktop.Accounts.User";

struct Ctx { user: String, home: PathBuf, mock: Option<PathBuf> }

/// A refused change, in plain language.
struct Refused(String);

fn gecos_name(user: &str) -> String {
    passwd::by_name(user).map(|p| p.gecos.split(',').next().unwrap_or("").to_owned()).unwrap_or_default()
}

fn first_readable(paths: &[PathBuf]) -> String {
    paths.iter().find(|p| std::fs::metadata(p).map(|m| m.len() > 0).unwrap_or(false)
                          && hearth_common::access(p, libc::R_OK))
        .map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()
}

// ------------------------------------------------------------------ backends

enum Backend {
    Mock { dir: PathBuf },
    Accounts { conn: Option<zbus::blocking::Connection>, path: Option<zbus::zvariant::OwnedObjectPath>, error: String },
}

impl Backend {
    fn mock(dir: &Path) -> Backend {
        let _ = std::fs::create_dir_all(dir.join("icons"));
        Backend::Mock { dir: dir.to_owned() }
    }

    fn accounts(ctx: &Ctx) -> Backend {
        let found = (|| -> zbus::Result<(zbus::blocking::Connection, zbus::zvariant::OwnedObjectPath)> {
            let conn = bus::system_timeout(Duration::from_secs(5))?;
            let mgr = hearth_common::proxy(&conn, "org.freedesktop.Accounts", "/org/freedesktop/Accounts",
                                           "org.freedesktop.Accounts")?;
            let path = mgr.call("FindUserByName", &(ctx.user.as_str()))?;
            Ok((conn, path))
        })();
        match found {
            Ok((conn, path)) => Backend::Accounts { conn: Some(conn), path: Some(path), error: String::new() },
            Err(e) => Backend::Accounts { conn: None, path: None, error: explain(&e) },
        }
    }

    fn face_dir(&self, ctx: &Ctx) -> PathBuf {
        match self { Backend::Mock { dir } => dir.clone(), Backend::Accounts { .. } => ctx.home.clone() }
    }

    fn mock_state(dir: &Path, ctx: &Ctx) -> serde_json::Map<String, Value> {
        std::fs::read_to_string(dir.join("account.json")).ok()
            .and_then(|s| serde_json::from_str::<Value>(&s).ok())
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_else(|| json!({"realName": gecos_name(&ctx.user), "icon": ""}).as_object().cloned().unwrap())
    }

    fn mock_save(dir: &Path, st: &serde_json::Map<String, Value>) -> Result<(), Refused> {
        std::fs::write(dir.join("account.json"), py_json(&Value::Object(st.clone())))
            .map_err(|e| Refused(e.to_string()))
    }

    /// (realName, icon); values the mock file holds are passed on as they are.
    fn info(&self, ctx: &Ctx) -> (Value, Value) {
        let faces = || vec![ctx.home.join(".face"), ctx.home.join(".face.icon")];
        match self {
            Backend::Mock { dir } => {
                let st = Self::mock_state(dir, ctx);
                (st.get("realName").cloned().unwrap_or("".into()), st.get("icon").cloned().unwrap_or("".into()))
            }
            Backend::Accounts { conn: Some(conn), path: Some(path), .. } => {
                let get = |prop: &str| -> String {
                    hearth_common::proxy(conn, "org.freedesktop.Accounts", path.as_str(), USER_IFACE)
                        .and_then(|p| p.get_property::<String>(prop)).unwrap_or_default()
                };
                let name = get("RealName");
                let icon = get("IconFile");
                // AccountsService reports its icons path even before any picture exists.
                let mut paths = vec![PathBuf::from(icon)];
                paths.extend(faces());
                let icon = first_readable(&paths);
                let name = if name.is_empty() { gecos_name(&ctx.user) } else { name };
                (name.into(), icon.into())
            }
            Backend::Accounts { .. } => {
                let mut paths = vec![Path::new(ICON_DIR).join(&ctx.user)];
                paths.extend(faces());
                (gecos_name(&ctx.user).into(), first_readable(&paths).into())
            }
        }
    }

    fn mock_fail() -> Result<(), Refused> {
        match env("HEARTH_USER_MOCK_FAIL") { Some(r) => Err(Refused(r)), None => Ok(()) }
    }

    fn call(&self, method: &str, arg: &str) -> Result<(), Refused> {
        let Backend::Accounts { conn, path, error } = self else { unreachable!() };
        let (Some(_), Some(path)) = (conn, path) else { return Err(Refused(error.clone())) };
        // polkit may ask for a password: a long timeout.
        let r = (|| -> zbus::Result<()> {
            let conn = bus::system_timeout(Duration::from_secs(120))?;
            let user = hearth_common::proxy(&conn, "org.freedesktop.Accounts", path.as_str(), USER_IFACE)?;
            user.call::<_, _, ()>(method, &(arg))
        })();
        r.map_err(|e| Refused(explain(&e)))
    }

    fn set_icon(&self, ctx: &Ctx, src: &Path) -> Result<(), Refused> {
        match self {
            Backend::Mock { dir } => {
                Self::mock_fail()?;
                let dest = dir.join("icons").join(&ctx.user);
                std::fs::copy(src, &dest).map_err(|e| Refused(e.to_string()))?;
                let mut st = Self::mock_state(dir, ctx);
                st.insert("icon".into(), Value::from(dest.to_string_lossy().into_owned()));
                Self::mock_save(dir, &st)
            }
            _ => self.call("SetIconFile", &src.to_string_lossy()),
        }
    }

    fn set_name(&self, ctx: &Ctx, name: &str) -> Result<(), Refused> {
        match self {
            Backend::Mock { dir } => {
                Self::mock_fail()?;
                let mut st = Self::mock_state(dir, ctx);
                st.insert("realName".into(), Value::from(name));
                Self::mock_save(dir, &st)
            }
            _ => self.call("SetRealName", name),
        }
    }
}

/// json.dump's spacing (the mock file is written the way the Python helper did).
fn py_json(v: &Value) -> String {
    let mut buf = Vec::new();
    let fmt = PyFormatter;
    let mut ser = serde_json::Serializer::with_formatter(&mut buf, fmt);
    serde::Serialize::serialize(v, &mut ser).ok();
    String::from_utf8(buf).unwrap_or_default()
}

struct PyFormatter;
impl serde_json::ser::Formatter for PyFormatter {
    fn begin_array_value<W: ?Sized + std::io::Write>(&mut self, w: &mut W, first: bool) -> std::io::Result<()> {
        if first { Ok(()) } else { w.write_all(b", ") }
    }
    fn begin_object_key<W: ?Sized + std::io::Write>(&mut self, w: &mut W, first: bool) -> std::io::Result<()> {
        if first { Ok(()) } else { w.write_all(b", ") }
    }
    fn begin_object_value<W: ?Sized + std::io::Write>(&mut self, w: &mut W) -> std::io::Result<()> {
        w.write_all(b": ")
    }
}

/// A D-Bus failure in plain language.
fn explain(e: &zbus::Error) -> String {
    let (name, msg) = match e {
        zbus::Error::MethodError(name, msg, _) => (name.to_string(), msg.clone().unwrap_or_default()),
        zbus::Error::FDO(f) => {
            let s = f.to_string();
            match s.split_once(": ") {
                Some((n, m)) => (n.to_owned(), m.to_owned()),
                None => (s, String::new()),
            }
        }
        zbus::Error::InputOutput(io) if io.kind() == std::io::ErrorKind::TimedOut =>
            ("org.freedesktop.DBus.Error.NoReply".to_owned(), String::new()),
        other => (String::new(), other.to_string()),
    };
    if name.ends_with("ServiceUnknown") || name.ends_with("NameHasNoOwner") || name.ends_with("SpawnFailed") {
        return "The accounts service (accounts-daemon) isn't running, so the login screen can't be told.".into();
    }
    if name.contains("PermissionDenied") || name.contains("AccessDenied") || name.contains("NotAuthorized")
        || msg.to_lowercase().contains("not authorized") {
        return "The system didn't allow the change (permission was refused or the password prompt was cancelled).".into();
    }
    if name.ends_with("NoReply") || name.ends_with("Timeout") {
        return "The accounts service didn't answer in time. Try again.".into();
    }
    format!("The accounts service refused: {}", if msg.is_empty() { name } else { msg })
}

// ------------------------------------------------------------------ actions

/// io::Error's strerror text, without Rust's " (os error N)".
fn strerror(e: &std::io::Error) -> String {
    let s = e.to_string();
    match s.rfind(" (os error ") { Some(i) => s[..i].to_owned(), None => s }
}

/// ~/.face (and an existing ~/.face.icon) for apps that read those.
fn write_face(ctx: &Ctx, src: &Path, face_dir: &Path) -> std::io::Result<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    let is_home = face_dir == ctx.home;
    let face = face_dir.join(if is_home { ".face" } else { "face" });
    let tmp = tempfile_in(face_dir)?;
    let r = (|| {
        std::fs::copy(src, &tmp)?;
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o644))?;
        std::fs::rename(&tmp, &face)
    })();
    if r.is_err() { let _ = std::fs::remove_file(&tmp); }
    r?;
    if is_home {
        let icon = ctx.home.join(".face.icon");
        if std::fs::symlink_metadata(&icon).is_ok() {
            let ok_link = std::fs::read_link(&icon).ok()
                .is_some_and(|t| t == Path::new(".face") || t == face);
            if !ok_link {
                std::fs::remove_file(&icon)?;
                std::os::unix::fs::symlink(".face", &icon)?;
            }
        }
    }
    Ok(face)
}

/// A new empty file `.face.XXXXXXXX` in `dir` (like mkstemp).
fn tempfile_in(dir: &Path) -> std::io::Result<PathBuf> {
    for _ in 0..100 {
        let mut b = [0u8; 4];
        if let Ok(mut f) = std::fs::File::open("/dev/urandom") {
            use std::io::Read;
            let _ = f.read_exact(&mut b);
        }
        let p = dir.join(format!(".face.{}", b.iter().map(|x| format!("{x:02x}")).collect::<String>()));
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&p) {
            Ok(_) => return Ok(p),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(std::io::Error::from(std::io::ErrorKind::AlreadyExists))
}

/// Python's os.path.abspath: absolute and normalised, symlinks kept.
fn abspath(p: &str) -> PathBuf {
    let p = Path::new(p);
    let full = if p.is_absolute() { p.to_path_buf() }
               else { std::env::current_dir().unwrap_or_else(|_| "/".into()).join(p) };
    let mut out = PathBuf::from("/");
    for c in full.components() {
        match c {
            Component::ParentDir => { out.pop(); }
            Component::Normal(n) => out.push(n),
            _ => {}
        }
    }
    out
}

fn fail(msg: &str) -> anyhow::Result<i32> {
    emit(&json!({"ok": false, "error": msg}));
    Ok(1)
}

pub fn main(args: Vec<String>) -> anyhow::Result<i32> {
    const USAGE: &str = "usage: hearth-user info | set-icon FILE | set-name NAME";
    let user = passwd::by_uid(passwd::uid()).map(|p| p.name).unwrap_or_default();
    let home = match env("HOME") {
        Some(h) => PathBuf::from(h),
        None => passwd::by_uid(passwd::uid()).map(|p| PathBuf::from(p.dir)).unwrap_or_else(|| "/".into()),
    };
    let mock = env("HEARTH_USER_MOCK_DIR").map(PathBuf::from);
    let ctx = Ctx { user, home, mock };
    let args = &args[1..];
    if args.is_empty() { return fail(USAGE); }
    let backend = match &ctx.mock { Some(d) => Backend::mock(d), None => Backend::accounts(&ctx) };
    match (args[0].as_str(), args.len()) {
        ("info", _) => {
            let (name, icon) = backend.info(&ctx);
            emit(&json!({"ok": true, "user": ctx.user, "realName": name, "icon": icon, "mock": ctx.mock.is_some()}));
            Ok(0)
        }
        ("set-icon", 2) => {
            let src = abspath(&args[1]);
            if !src.is_file() { return fail("That picture file doesn't exist any more."); }
            if std::fs::metadata(&src).map(|m| m.len()).unwrap_or(0) > 1024 * 1024 {
                // AccountsService refuses icons over 1 MB.
                return fail("That picture is too large to use (over 1 MB). Crop it smaller first.");
            }
            let (face, face_err) = match write_face(&ctx, &src, &backend.face_dir(&ctx)) {
                Ok(f) => (Some(f), String::new()),
                Err(e) => (None, format!("couldn't write ~/.face ({})", strerror(&e))),
            };
            if let Err(Refused(e)) = backend.set_icon(&ctx, &src) {
                if face.is_some() {
                    // ~/.face still changed: say what did work.
                    return fail(&format!("{e} Your picture was saved for apps that read ~/.face."));
                }
                return fail(&e);
            }
            let (_, icon) = backend.info(&ctx);
            let truthy = match &icon { Value::Null => false, Value::Bool(b) => *b,
                Value::Number(n) => n.as_f64() != Some(0.0), Value::String(s) => !s.is_empty(),
                Value::Array(a) => !a.is_empty(), Value::Object(o) => !o.is_empty() };
            // `icon or face`
            let icon = if truthy { icon } else { Value::from(face.map(|f| f.to_string_lossy().into_owned()).unwrap_or_default()) };
            emit(&json!({"ok": true, "icon": icon, "warning": face_err}));
            Ok(0)
        }
        ("set-name", 2) => {
            let name = args[1].trim();
            if name.is_empty() { return fail("The name can't be empty."); }
            if name.contains([':', '\n', ',']) {
                return fail("The name can't contain a colon, comma or line break.");
            }
            if let Err(Refused(e)) = backend.set_name(&ctx, name) { return fail(&e); }
            emit(&json!({"ok": true, "realName": backend.info(&ctx).0}));
            Ok(0)
        }
        _ => fail(USAGE),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explains() {
        let err = |n: &str, m: &str| zbus::Error::MethodError(
            zbus::names::OwnedErrorName::try_from(n.to_owned()).unwrap(), Some(m.to_owned()),
            zbus::message::Message::method_call("/", "x").unwrap().build(&()).unwrap());
        assert!(explain(&err("org.freedesktop.DBus.Error.ServiceUnknown", "")).contains("isn't running"));
        assert!(explain(&err("org.freedesktop.Accounts.Error.PermissionDenied", "")).contains("didn't allow"));
        assert!(explain(&err("org.x.Error.Failed", "Not authorized for action")).contains("didn't allow"));
        assert!(explain(&err("org.freedesktop.DBus.Error.NoReply", "")).contains("in time"));
        assert_eq!(explain(&err("org.x.Error.Failed", "disk full")), "The accounts service refused: disk full");
        assert_eq!(explain(&err("org.x.Error.Failed", "")), "The accounts service refused: org.x.Error.Failed");
    }

    #[test]
    fn paths() {
        assert_eq!(abspath("/a/./b/../c"), PathBuf::from("/a/c"));
        assert_eq!(abspath("/.."), PathBuf::from("/"));
        assert_eq!(py_json(&json!({"realName": "B", "icon": ""})), r#"{"realName": "B", "icon": ""}"#);
        assert_eq!(strerror(&std::io::Error::from_raw_os_error(13)), "Permission denied");
    }
}
