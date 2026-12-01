//! hearth-keyring: saved passwords for Settings > Passwords & Keys: talks to
//! the keyring (oo7-daemon, or any org.freedesktop.secrets service) and the
//! SSH agent.
//!
//! One command per run; the answer is one JSON line on stdout:
//!
//!   list                 {"ok", "service", "locked", "items": [...], "ssh": [...]}
//!                        (no secret values)
//!   secret PATH          {"ok", "secret"} (or "binary": true, "size")
//!   copy PATH            copies the secret (marked sensitive, so clipboard
//!                        history skips it) and clears it after 45 s if it's
//!                        still there
//!   set-secret PATH...   new value on stdin (one line), for each PATH
//!   rename PATH LABEL
//!   add LABEL SERVER USER   a new password, value on stdin (one line)
//!   delete PATH...
//!   lock | unlock        unlock asks through the keyring's prompt (hearth's)
//!   ssh-forget KEYPATH   forget a key's saved passphrase
//!   ssh-lock KEYPATH     take the key out of the agent (asked for again on
//!                        next use)
//!
//! Secret values are only ever written for `secret`, and never logged.

use hearth_common::{bus, emit, json, run_timeout, Value};
use serde_json::Map;
use std::collections::HashMap;
use std::io::{BufRead, Write};
use std::process::{Command, Stdio};
use std::time::Duration;
use zbus::blocking::Connection;
use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue};

const SS: &str = "org.freedesktop.secrets";
const SVC_PATH: &str = "/org/freedesktop/secrets";
const SVC: &str = "org.freedesktop.Secret.Service";
const COL: &str = "org.freedesktop.Secret.Collection";
const ITEM: &str = "org.freedesktop.Secret.Item";
const PROMPT: &str = "org.freedesktop.Secret.Prompt";
const CHROME: &str = "chrome_libsecret_os_crypt_password_v2";

type Secret = (OwnedObjectPath, Vec<u8>, Vec<u8>, String);

/// The answer: `fields` then "ok": true (Python's `kw.setdefault("ok", True)`
/// puts it last).
fn out(fields: Value) {
    let mut m = match fields { Value::Object(m) => m, _ => Map::new() };
    if !m.contains_key("ok") { m.insert("ok".into(), Value::Bool(true)); }
    emit(&Value::Object(m));
}

fn fail(msg: &str) -> ! {
    emit(&json!({"ok": false, "error": msg}));
    std::process::exit(0);
}

/// What the service said went wrong (its message, like dbus-python's
/// `get_dbus_message()`).
fn message(e: &zbus::Error) -> String {
    match e {
        zbus::Error::MethodError(_, Some(m), _) if !m.is_empty() => m.clone(),
        zbus::Error::MethodError(name, _, _) => name.to_string(),
        zbus::Error::FDO(f) => match f.as_ref() {
            zbus::fdo::Error::ZBus(z) => message(z),
            other => { use zbus::DBusError; other.description().map(str::to_owned).unwrap_or_else(|| other.to_string()) }
        },
        other => other.to_string(),
    }
}

struct Ss { conn: Connection }

impl Ss {
    fn proxy<'a>(&'a self, path: &'a str, iface: &'a str) -> zbus::Result<zbus::blocking::Proxy<'a>> {
        hearth_common::proxy(&self.conn, SS, path, iface)
    }

    fn prop(&self, path: &str, iface: &str, name: &str) -> zbus::Result<OwnedValue> {
        Ok(self.proxy(path, iface)?.get_property::<OwnedValue>(name)?)
    }

    fn call<B, R>(&self, path: &str, iface: &str, method: &str, body: &B) -> zbus::Result<R>
    where B: serde::Serialize + zbus::zvariant::DynamicType, R: for<'d> zbus::zvariant::DynamicDeserialize<'d> {
        self.proxy(path, iface)?.call(method, body)
    }

    /// Show a keyring prompt (hearth's dialog) and wait; true unless dismissed.
    fn run_prompt(&self, path: &str) -> zbus::Result<bool> {
        if path == "/" { return Ok(true); }
        let p = self.proxy(path, PROMPT)?;
        let mut completed = p.receive_signal("Completed")?;
        let (tx, rx) = std::sync::mpsc::channel();
        p.call::<_, _, ()>("Prompt", &(""))?;
        std::thread::spawn(move || {
            if let Some(m) = completed.next() {
                let dismissed = m.body().deserialize::<(bool, OwnedValue)>().map(|(d, _)| d).unwrap_or(true);
                let _ = tx.send(dismissed);
            }
        });
        Ok(matches!(rx.recv_timeout(Duration::from_secs(300)), Ok(false)))
    }

    fn default_collection(&self) -> zbus::Result<String> {
        let path: OwnedObjectPath = self.call(SVC_PATH, SVC, "ReadAlias", &("default"))?;
        if path.as_str() != "/" { return Ok(path.to_string()); }
        let cols: Vec<OwnedObjectPath> = self.prop(SVC_PATH, SVC, "Collections")?.try_into()?;
        match cols.first() {
            Some(c) => Ok(c.to_string()),
            None => fail("The keyring has no collection yet."),
        }
    }

    fn session(&self) -> zbus::Result<OwnedObjectPath> {
        let (_, s): (OwnedValue, OwnedObjectPath) =
            self.call(SVC_PATH, SVC, "OpenSession", &("plain", zbus::zvariant::Value::from("")))?;
        Ok(s)
    }

    fn get_secret(&self, path: &str) -> zbus::Result<Vec<u8>> {
        let s = self.session()?;
        let secret: Secret = self.call(path, ITEM, "GetSecret", &(&s))?;
        Ok(secret.2)
    }

    /// Unlock (with the prompt) when needed; false if the user cancelled.
    fn unlock(&self, path: &str) -> zbus::Result<bool> {
        let target = vec![ObjectPath::try_from(path)?];
        let (unlocked, prompt): (Vec<OwnedObjectPath>, OwnedObjectPath) =
            self.call(SVC_PATH, SVC, "Unlock", &(target))?;
        if !unlocked.is_empty() { return Ok(true); }
        self.run_prompt(prompt.as_str())
    }

    fn set_secret(&self, path: &str, session: &OwnedObjectPath, value: &str) -> zbus::Result<()> {
        let secret = (session, Vec::<u8>::new(), value.as_bytes().to_vec(), "text/plain");
        self.call(path, ITEM, "SetSecret", &(secret,))
    }

    fn delete(&self, path: &str) -> zbus::Result<bool> {
        let prompt: OwnedObjectPath = self.call(path, ITEM, "Delete", &())?;
        self.run_prompt(prompt.as_str())
    }

    fn list_items(&self) -> zbus::Result<(String, bool, Vec<Value>)> {
        let col = self.default_collection()?;
        let locked: bool = self.prop(&col, COL, "Locked")?.try_into()?;
        let mut items = Vec::new();
        if !locked {
            let paths: Vec<OwnedObjectPath> = self.prop(&col, COL, "Items")?.try_into()?;
            for path in paths {
                let props = zbus::blocking::fdo::PropertiesProxy::builder(&self.conn)
                    .destination(SS)?.path(path.as_str())?
                    .cache_properties(zbus::proxy::CacheProperties::No).build()?;
                let all = props.get_all(zbus::names::InterfaceName::from_static_str_unchecked(ITEM))?;
                let attrs: Vec<(String, String)> = all.get("Attributes")
                    .and_then(|v| HashMap::<String, String>::try_from(v.clone()).ok())
                    .map(|m| { let mut v: Vec<_> = m.into_iter().collect(); v.sort(); v })
                    .unwrap_or_default();
                let label = all.get("Label").and_then(|v| String::try_from(v.clone()).ok()).unwrap_or_default();
                let num = |k: &str| all.get(k).and_then(|v| u64::try_from(v.clone()).ok()).unwrap_or(0);
                items.push(item_json(path.as_str(), &label, &attrs, num("Created"), num("Modified")));
            }
        }
        sort_items(&mut items);
        Ok((col, locked, items))
    }
}

/// An attribute that is set and not empty (Python's `a.get(k) or ...`).
fn nonempty<'a>(a: &'a [(String, String)], k: &str) -> Option<&'a str> {
    get(a, k).filter(|s| !s.is_empty())
}

fn get<'a>(a: &'a [(String, String)], k: &str) -> Option<&'a str> {
    a.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str())
}

fn basename(p: &str) -> &str { p.rsplit('/').next().unwrap_or(p) }

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    match c.next() { Some(f) => f.to_uppercase().chain(c).collect(), None => String::new() }
}

/// (kind, title, subtitle) for the list.
fn classify(label: &str, a: &[(String, String)]) -> (&'static str, String, String) {
    let schema = get(a, "xdg:schema").unwrap_or("");
    if schema == CHROME {
        let app = get(a, "application").unwrap_or("");
        let title = if app.is_empty() { label.to_owned() } else { capitalize(app) };
        return ("appkeys", title, "Encrypts this app's saved sign-ins and cookies".into());
    }
    let uniq = get(a, "unique").unwrap_or("");
    if let Some(key) = uniq.strip_prefix("ssh-store:") {
        return ("sshpass", basename(key).into(), key.into());
    }
    if get(a, "server") == Some("ksshaskpass") {
        let user = get(a, "user").unwrap_or("");
        let b = basename(user);
        return ("sshpass", if b.is_empty() { user.into() } else { b.into() }, user.into());
    }
    if let Some(app_id) = get(a, "app_id") {
        if a.len() <= 3 {
            return ("appkeys", app_id.into(), "This app's own storage key (Flatpak)".into());
        }
    }
    let server = ["server", "host", "domain", "url", "origin_url"].iter().find_map(|k| nonempty(a, k));
    let user = ["user", "username", "account", "username_value"].iter().find_map(|k| nonempty(a, k));
    if let Some(server) = server {
        return ("passwords", server.into(), user.unwrap_or("").into());
    }
    let app = ["application", "service"].iter().find_map(|k| nonempty(a, k)).unwrap_or(schema);
    let title = if label.is_empty() { app } else { label };
    ("other", title.into(), if app != label { app.into() } else { String::new() })
}

fn item_json(path: &str, label: &str, attrs: &[(String, String)], created: u64, modified: u64) -> Value {
    let (kind, title, sub) = classify(label, attrs);
    let shown: Map<String, Value> = attrs.iter().filter(|(k, _)| !k.starts_with("xdg:"))
        .map(|(k, v)| (k.clone(), Value::from(v.as_str()))).collect();
    json!({
        "path": path, "label": label, "kind": kind, "title": title, "subtitle": sub,
        "attributes": shown, "created": created, "modified": modified,
    })
}

fn sort_items(items: &mut [Value]) {
    let key = |i: &Value| (i["kind"].as_str().unwrap_or("").to_owned(),
                           i["title"].as_str().unwrap_or("").to_lowercase());
    items.sort_by_key(key);
}

fn ssh_dir() -> std::path::PathBuf { hearth_common::home().join(".ssh") }

/// The fingerprints `ssh-add -l` lists.
fn agent_fingerprints(text: &str) -> Vec<String> {
    text.lines().filter_map(|l| {
        let parts: Vec<&str> = l.split_whitespace().collect();
        (parts.len() >= 2).then(|| parts[1].to_owned())
    }).collect()
}

/// `ssh-keygen -lf` output -> (bits, fingerprint, comment, type).
fn parse_keygen(text: &str) -> (String, String, String, String) {
    let mut it = text.trim_start().splitn(3, char::is_whitespace);
    let bits = it.next().unwrap_or("").to_owned();
    let rest_all = it.collect::<Vec<_>>();
    // Python's split(None, 2): runs of whitespace separate fields.
    let fp_rest = rest_all.join(" ");
    let fp_rest = fp_rest.trim_start();
    let (fp, rest) = match fp_rest.split_once(char::is_whitespace) {
        Some((f, r)) => (f.to_owned(), r.trim_start().to_owned()),
        None => (fp_rest.to_owned(), String::new()),
    };
    let rest = rest.trim();
    let (comment, ktype) = match rest.rsplit_once(' ') { Some((c, t)) => (c, t), None => ("", rest) };
    (bits, fp, comment.to_owned(), ktype.trim().trim_matches(|c| c == '(' || c == ')').to_owned())
}

fn ssh_keys(items: &[Value]) -> Vec<Value> {
    let agent: Vec<String> = run_timeout(Command::new("ssh-add").arg("-l"), Duration::from_secs(10))
        .map(|o| agent_fingerprints(&String::from_utf8_lossy(&o))).unwrap_or_default();
    let mut saved: Vec<String> = Vec::new();
    for i in items {
        let a = &i["attributes"];
        if let Some(k) = a["unique"].as_str().and_then(|u| u.strip_prefix("ssh-store:")) { saved.push(k.into()); }
        if a["server"].as_str() == Some("ksshaskpass") { saved.push(a["user"].as_str().unwrap_or("").into()); }
    }
    let dir = ssh_dir();
    let mut names: Vec<String> = std::fs::read_dir(&dir).map(|rd| {
        rd.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().into_owned()).collect()
    }).unwrap_or_default();
    names.sort();
    let mut keys = Vec::new();
    for n in names {
        let Some(stem) = n.strip_suffix(".pub") else { continue };
        let priv_path = dir.join(stem);
        if !priv_path.is_file() { continue; }
        let priv_s = priv_path.to_string_lossy().into_owned();
        let (bits, fp, comment, ktype) = run_timeout(Command::new("ssh-keygen").arg("-lf").arg(dir.join(&n)),
                                                     Duration::from_secs(10))
            .map(|o| parse_keygen(&String::from_utf8_lossy(&o))).unwrap_or_default();
        keys.push(json!({"name": stem, "path": priv_s, "fingerprint": fp, "comment": comment,
                         "type": ktype, "bits": bits, "loaded": agent.contains(&fp),
                         "saved": saved.contains(&priv_s)}));
    }
    keys
}

fn stdin_line() -> String {
    let mut s = String::new();
    let _ = std::io::stdin().lock().read_line(&mut s);
    s.strip_suffix('\n').map(str::to_owned).unwrap_or(s)
}

fn sha256_hex(data: &[u8]) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(data).iter().map(|b| format!("{b:02x}")).collect()
}

/// Copy to the clipboard, then clear it in 45 s if nothing else was copied since.
fn copy(text: &str, data: &[u8]) {
    let ok = (|| -> std::io::Result<bool> {
        let mut c = Command::new("wl-copy").arg("--sensitive")
            .stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
        c.stdin.take().expect("piped").write_all(text.as_bytes())?;
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(st) = c.try_wait()? { return Ok(st.success()); }
            if std::time::Instant::now() > deadline { let _ = c.kill(); return Ok(false); }
            std::thread::sleep(Duration::from_millis(10));
        }
    })().unwrap_or(false);
    if !ok { fail("Couldn't copy (wl-copy)."); }
    let clearer = "sleep 45; [ \"$(wl-paste --no-newline 2>/dev/null | sha256sum)\" = \"$1\" ] && wl-copy --clear";
    let digest = sha256_hex(data) + "  -";
    let mut cmd = Command::new("sh");
    cmd.args(["-c", clearer, "sh", &digest]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    use std::os::unix::process::CommandExt;
    unsafe { cmd.pre_exec(|| { libc::setsid(); Ok(()) }); }
    let _ = cmd.spawn();
}

fn arg(args: &[String], i: usize) -> anyhow::Result<&str> {
    args.get(i).map(String::as_str).ok_or_else(|| anyhow::anyhow!("missing argument"))
}

fn service() -> Ss {
    let conn = bus::session().unwrap_or_else(|_| fail("The keyring isn't running."));
    // dbus-python's get_object: the owner, else start it (D-Bus activation).
    let up = zbus::blocking::fdo::DBusProxy::new(&conn).ok().is_some_and(|d| {
        let name = zbus::names::BusName::from_static_str(SS).expect("valid name");
        d.name_has_owner(name.clone()).unwrap_or(false)
            || d.start_service_by_name(SS.try_into().expect("valid name"), 0).is_ok()
    });
    if !up { fail("The keyring isn't running."); }
    Ss { conn }
}

fn run(cmd: &str, args: &[String], svc: &Ss) -> anyhow::Result<i32> {
    match cmd {
        "list" => {
            let (col, locked, items) = match svc.list_items() {
                Ok(r) => r,
                Err(e) => fail(&format!("Couldn't read the keyring: {}", message(&e))),
            };
            let label: String = svc.prop(&col, COL, "Label")?.try_into()?;
            let ssh = ssh_keys(&items);
            out(json!({"service": true, "collection": label, "locked": locked, "items": items, "ssh": ssh}));
        }
        "lock" | "unlock" => {
            let col = svc.default_collection()?;
            if cmd == "lock" {
                let (_, prompt): (Vec<OwnedObjectPath>, OwnedObjectPath) =
                    svc.call(SVC_PATH, SVC, "Lock", &(vec![ObjectPath::try_from(col.as_str())?]))?;
                svc.run_prompt(prompt.as_str())?;
                out(json!({}));
            } else if svc.unlock(&col)? {
                out(json!({}));
            } else {
                fail("Not unlocked.");
            }
        }
        "secret" | "copy" => {
            let path = arg(args, 1)?;
            svc.unlock(path)?;
            let data = svc.get_secret(path)?;
            match std::str::from_utf8(&data) {
                Err(_) => {
                    if cmd == "copy" { fail("This one isn't text, so it can't be copied."); }
                    out(json!({"binary": true, "size": data.len()}));
                }
                Ok(text) if cmd == "secret" => out(json!({"secret": text})),
                Ok(text) => { copy(text, &data); out(json!({})); }
            }
        }
        "set-secret" => {
            let value = stdin_line();
            svc.unlock(arg(args, 1)?)?;
            let s = svc.session()?;
            for path in &args[1..] { svc.set_secret(path, &s, &value)?; }
            out(json!({}));
        }
        "rename" => {
            let (path, label) = (arg(args, 1)?, arg(args, 2)?);
            svc.proxy(path, ITEM)?.set_property("Label", label).map_err(zbus::Error::from)?;
            out(json!({}));
        }
        "add" => {
            let (label, server, user) = (arg(args, 1)?, arg(args, 2)?, arg(args, 3)?);
            let value = stdin_line();
            let col = svc.default_collection()?;
            svc.unlock(&col)?;
            let s = svc.session()?;
            let mut attrs: HashMap<&str, &str> = HashMap::new();
            attrs.insert("xdg:schema", "org.gnome.keyring.NetworkPassword");
            attrs.insert("server", server);
            if !user.is_empty() { attrs.insert("user", user); }
            let mut props: HashMap<String, zbus::zvariant::Value> = HashMap::new();
            props.insert(format!("{ITEM}.Label"), (if label.is_empty() { server } else { label }).into());
            props.insert(format!("{ITEM}.Attributes"), attrs.into());
            let secret = (&s, Vec::<u8>::new(), value.as_bytes().to_vec(), "text/plain");
            let (item, prompt): (OwnedObjectPath, OwnedObjectPath) =
                svc.call(&col, COL, "CreateItem", &(props, secret, false))?;
            if item.as_str() == "/" && !svc.run_prompt(prompt.as_str())? { fail("Not saved."); }
            out(json!({}));
        }
        "delete" => {
            for path in &args[1..] {
                if !svc.delete(path)? { fail("Not deleted."); }
            }
            out(json!({}));
        }
        "ssh-forget" => {
            let key = arg(args, 1)?;
            let col = svc.default_collection()?;
            svc.unlock(&col)?;
            let store = format!("ssh-store:{key}");
            let mut gone = 0;
            let searches: [Vec<(&str, &str)>; 2] = [vec![("unique", &store)], vec![("server", "ksshaskpass"), ("user", key)]];
            for attrs in searches {
                let attrs: HashMap<&str, &str> = attrs.into_iter().collect();
                let found: Vec<OwnedObjectPath> = svc.call(&col, COL, "SearchItems", &(attrs))?;
                for path in found {
                    svc.delete(path.as_str())?;
                    gone += 1;
                }
            }
            out(json!({"removed": gone}));
        }
        "ssh-lock" => {
            let pub_key = format!("{}.pub", arg(args, 1)?);
            let child = Command::new("ssh-add").arg("-d").arg(&pub_key)
                .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
            let o = child.wait_with_output()?;
            if o.status.success() {
                out(json!({}));
            } else {
                let err = String::from_utf8_lossy(&o.stderr).into_owned();
                fail(if err.is_empty() { "ssh-add failed" } else { err.trim() });
            }
        }
        other => fail(&format!("unknown command {other}")),
    }
    Ok(0)
}

pub fn main(args: Vec<String>) -> anyhow::Result<i32> {
    let args = &args[1..];
    let Some(cmd) = args.first() else { fail("no command") };
    let svc = service();
    match run(cmd, args, &svc) {
        Err(e) => match e.downcast_ref::<zbus::Error>() {
            Some(z) => fail(&message(z)),
            None => match e.downcast_ref::<zbus::zvariant::Error>() {
                Some(z) => fail(&z.to_string()),
                None => Err(e),
            },
        },
        ok => ok,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    #[test]
    fn classifies() {
        assert_eq!(classify("Chromium Safe Storage", &a(&[("xdg:schema", CHROME), ("application", "chromium")])),
                   ("appkeys", "Chromium".into(), "Encrypts this app's saved sign-ins and cookies".into()));
        assert_eq!(classify("L", &a(&[("xdg:schema", CHROME)])).1, "L");
        assert_eq!(classify("x", &a(&[("unique", "ssh-store:/home/u/.ssh/id_ed25519")])),
                   ("sshpass", "id_ed25519".into(), "/home/u/.ssh/id_ed25519".into()));
        assert_eq!(classify("x", &a(&[("server", "ksshaskpass"), ("user", "/k/id")])),
                   ("sshpass", "id".into(), "/k/id".into()));
        assert_eq!(classify("x", &a(&[("app_id", "org.x.Y"), ("xdg:schema", "s")])),
                   ("appkeys", "org.x.Y".into(), "This app's own storage key (Flatpak)".into()));
        assert_eq!(classify("x", &a(&[("server", ""), ("host", "h.com"), ("username", "bob")])),
                   ("passwords", "h.com".into(), "bob".into()));
        assert_eq!(classify("", &a(&[("service", "svc")])), ("other", "svc".into(), "svc".into()));
        assert_eq!(classify("svc", &a(&[("service", "svc")])), ("other", "svc".into(), "".into()));
        assert_eq!(classify("Lbl", &a(&[("xdg:schema", "org.x")])), ("other", "Lbl".into(), "org.x".into()));
    }

    #[test]
    fn item_and_sort() {
        let mut items = vec![
            item_json("/b", "B", &a(&[("server", "zeta.org"), ("xdg:schema", "s")]), 1, 2),
            item_json("/a", "A", &a(&[("server", "Alpha.org")]), 1, 2),
            item_json("/c", "C", &a(&[("service", "x")]), 0, 0),
        ];
        sort_items(&mut items);
        assert_eq!(items.iter().map(|i| i["path"].as_str().unwrap()).collect::<Vec<_>>(), ["/c", "/a", "/b"]);
        assert_eq!(serde_json::to_string(&items[2]).unwrap(),
                   r#"{"path":"/b","label":"B","kind":"passwords","title":"zeta.org","subtitle":"","attributes":{"server":"zeta.org"},"created":1,"modified":2}"#);
    }

    #[test]
    fn keygen_and_agent() {
        assert_eq!(parse_keygen("256 SHA256:abc ben@host (ED25519)\n"),
                   ("256".into(), "SHA256:abc".into(), "ben@host".into(), "ED25519".into()));
        assert_eq!(parse_keygen("3072 SHA256:x my key here (RSA)\n").2, "my key here");
        assert_eq!(parse_keygen(""), Default::default());
        assert_eq!(agent_fingerprints("256 SHA256:a c (ED25519)\nThe agent has no identities.\n"),
                   vec!["SHA256:a".to_string(), "agent".to_string()]);
    }

    #[test]
    fn out_puts_ok_last() {
        let mut m = match json!({"removed": 2}) { Value::Object(m) => m, _ => unreachable!() };
        m.insert("ok".into(), Value::Bool(true));
        assert_eq!(serde_json::to_string(&m).unwrap(), r#"{"removed":2,"ok":true}"#);
        assert_eq!(capitalize("éa"), "Éa");
    }
}
