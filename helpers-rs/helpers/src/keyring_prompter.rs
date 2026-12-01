//! hearth-keyring-prompter: keyring password prompter for hearth (the keyring
//! has nothing else to ask with).
//!
//! The keyring (oo7-daemon; gnome-keyring speaks the same protocol) asks for its
//! password through GNOME's "system prompter": whoever owns
//! org.gnome.keyring.SystemPrompter on the session bus and serves
//! org.gnome.keyring.internal.Prompter at /org/gnome/keyring/Prompter. Outside
//! GNOME Shell nobody does, so a locked keyring just fails. This helper owns
//! that name and relays each prompt to the shell as JSON lines on stdout:
//!
//!   {"id": 1, "type": "password", "title": "Unlock Keyring",
//!    "message": "Authentication required", "description": "...",
//!    "warning": "", "passwordNew": false, "choiceLabel": "",
//!    "choiceChosen": false, "continueLabel": "Unlock", "cancelLabel": "Cancel"}
//!   {"id": 1, "type": "close"}       # the keyring is done with this prompt
//!
//! The same id comes again (with "warning" set, e.g. "The unlock password was
//! incorrect") when the keyring wants another try. "type" is "password" or
//! "confirm". Answers come back on stdin, one JSON object per line:
//!
//!   {"id": 1, "accept": true, "password": "...", "choice": false}
//!   {"id": 1, "accept": false}
//!
//! The password never crosses the bus in the clear: it is AES-encrypted with a
//! key from a Diffie-Hellman exchange with the keyring ("sx-aes-1", as GCR's
//! GcrSecretExchange does).
//!
//! Options: --name NAME owns another bus name (tests).
//!
//! Method calls are answered by hand (no zbus ObjectServer): BeginPrompting's
//! PromptReady must go out after BeginPrompting's reply, which only a
//! hand-written dispatcher can promise.

use base64::Engine;
use hearth_common::{bus, json, Value};
use num_bigint::BigUint;
use std::collections::{HashMap, HashSet};
use std::io::{BufRead, Write};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use zbus::blocking::Connection;
use zbus::message::Type as MsgType;
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value as ZValue};

const BUS_NAME: &str = "org.gnome.keyring.SystemPrompter";
const PROMPTER_PATH: &str = "/org/gnome/keyring/Prompter";
const PROMPTER_IFACE: &str = "org.gnome.keyring.internal.Prompter";
const CALLBACK_IFACE: &str = "org.gnome.keyring.internal.Prompter.Callback";

// RFC 2409 / 3526 1536-bit MODP group, generator 2 (what GCR and oo7 use).
const DH_PRIME_HEX: &str = concat!(
    "FFFFFFFFFFFFFFFFC90FDAA22168C234C4C6628B80DC1CD129024E088A67CC74",
    "020BBEA63B139B22514A08798E3404DDEF9519B3CD3A431B302B0A6DF25F1437",
    "4FE1356D6D51C245E485B576625E7EC6F44C42E9A637ED6B0BFF5CB6F406B7ED",
    "EE386BFB5A899FA5AE9F24117C4B1FE649286651ECE45B3DC2007CB8A163BF05",
    "98DA48361C55D39A69163FA8FD24CF5F83655D23DCA3AD961C62F356208552BB",
    "9ED529077096966D670C354E4ABC9804F1746C08CA237327FFFFFFFFFFFFFFFF");
const DH_BYTES: usize = 192;
const PROTOCOL: &str = "[sx-aes-1]\n";

const INTROSPECT: &str = r#"<!DOCTYPE node PUBLIC "-//freedesktop//DTD D-BUS Object Introspection 1.0//EN"
"http://www.freedesktop.org/standards/dbus/1.0/introspect.dtd">
<node>
  <interface name="org.gnome.keyring.internal.Prompter">
    <method name="BeginPrompting"><arg name="callback" type="o" direction="in"/></method>
    <method name="PerformPrompt">
      <arg name="callback" type="o" direction="in"/><arg name="type" type="s" direction="in"/>
      <arg name="properties" type="a{sv}" direction="in"/><arg name="exchange" type="s" direction="in"/>
    </method>
    <method name="StopPrompting"><arg name="callback" type="o" direction="in"/></method>
  </interface>
  <interface name="org.freedesktop.DBus.Introspectable">
    <method name="Introspect"><arg name="data" type="s" direction="out"/></method>
  </interface>
</node>
"#;

fn log(msg: &str) { eprintln!("hearth-keyring-prompter: {msg}"); }

// ------------------------------------------------------------------ secret exchange

fn dh_prime() -> BigUint { BigUint::parse_bytes(DH_PRIME_HEX.as_bytes(), 16).expect("prime") }

/// Python's `n.to_bytes(max(1, len), "big")`: no leading zeros, at least one byte.
fn to_bytes(n: &BigUint) -> Vec<u8> { n.to_bytes_be() }

fn b64() -> base64::engine::GeneralPurpose { base64::engine::general_purpose::STANDARD }

/// Python's `base64.b64decode`: characters outside the alphabet are skipped.
fn b64decode(s: &str) -> Option<Vec<u8>> {
    let clean: String = s.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '=')).collect();
    b64().decode(clean).ok()
}

fn parse_exchange(text: &str) -> HashMap<String, Vec<u8>> {
    let mut out = HashMap::new();
    let Some(rest) = text.strip_prefix(PROTOCOL) else { return out };
    for line in rest.split('\n') {
        if let Some((key, value)) = line.split_once('=') {
            if value.is_empty() { continue; }
            if let Some(v) = b64decode(value.trim()) { out.insert(key.trim().to_owned(), v); }
        }
    }
    out
}

fn build_exchange(fields: &[(&str, Vec<u8>)]) -> String {
    let lines: Vec<String> = fields.iter().map(|(k, v)| format!("{k}={}", b64().encode(v))).collect();
    format!("{PROTOCOL}{}", lines.join("\n"))
}

/// The AES key both sides derive: HKDF-SHA256 (no salt, no info) of the shared
/// secret padded to the group's size.
fn derive_key(private: &BigUint, peer_public: &[u8]) -> [u8; 16] {
    let shared = BigUint::from_bytes_be(peer_public).modpow(private, &dh_prime());
    let mut bytes = shared.to_bytes_be();
    if bytes.len() < DH_BYTES {
        let mut padded = vec![0u8; DH_BYTES - bytes.len()];
        padded.extend(bytes);
        bytes = padded;
    }
    let mut key = [0u8; 16];
    hkdf::Hkdf::<sha2::Sha256>::new(None, &bytes).expand(&[], &mut key).expect("16 bytes");
    key
}

fn encrypt(key: &[u8; 16], iv: &[u8; 16], data: &[u8]) -> Vec<u8> {
    use cbc::cipher::{BlockEncryptMut, KeyIvInit, block_padding::Pkcs7};
    cbc::Encryptor::<aes::Aes128>::new(key.into(), iv.into()).encrypt_padded_vec_mut::<Pkcs7>(data)
}

fn random_bytes<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    getrandom::fill(&mut b).expect("random bytes");
    b
}

// ------------------------------------------------------------------ prompts

struct Prompt {
    id: u64,
    sender: String,
    callback: String,
    private: BigUint,
    public: BigUint,
    aes_key: Option<[u8; 16]>,
    kind: String,
    choice: bool,
}

impl Prompt {
    fn new(id: u64, sender: String, callback: String) -> Prompt {
        let prime = dh_prime();
        let private = BigUint::from_bytes_be(&random_bytes::<192>()) % (&prime - 2u32) + 1u32;
        let public = BigUint::from(2u32).modpow(&private, &prime);
        Prompt { id, sender, callback, private, public, aes_key: None, kind: "password".into(), choice: false }
    }

    fn our_exchange(&self, secret: Option<&[u8]>) -> String {
        self.our_exchange_iv(secret, random_bytes::<16>())
    }

    fn our_exchange_iv(&self, secret: Option<&[u8]>, iv: [u8; 16]) -> String {
        let mut fields = vec![("public", to_bytes(&self.public))];
        if let (Some(secret), Some(key)) = (secret, self.aes_key.as_ref()) {
            fields.push(("secret", encrypt(key, &iv, secret)));
            fields.push(("iv", iv.to_vec()));
        }
        build_exchange(&fields)
    }

    fn take_exchange(&mut self, text: &str) {
        match parse_exchange(text).get("public") {
            Some(peer) if !peer.is_empty() => self.aes_key = Some(derive_key(&self.private, peer)),
            _ => {}
        }
    }

    /// What PromptReady carries for an answer: (reply, properties, exchange).
    fn answer(&self, accept: bool, password: Option<&str>, choice: bool) -> (String, bool, String) {
        if !accept {
            ("no".into(), choice, self.our_exchange(None))
        } else if self.kind == "password" {
            ("yes".into(), choice, self.our_exchange(Some(password.unwrap_or("").as_bytes())))
        } else {
            ("yes".into(), choice, self.our_exchange(None))
        }
    }
}

#[derive(Default)]
struct State {
    next_id: u64,
    prompts: HashMap<(String, String), Prompt>,
    by_id: HashMap<u64, (String, String)>,
    watched: HashSet<String>,
}

struct Prompter {
    conn: Connection,
    state: Mutex<State>,
    out: Mutex<()>,
}

type Shared = Arc<Prompter>;

/// One JSON line to the shell; false when stdout is gone.
fn emit_line(p: &Prompter, v: &Value) -> bool {
    let _g = p.out.lock().unwrap();
    let mut out = std::io::stdout().lock();
    writeln!(out, "{v}").and_then(|_| out.flush()).is_ok()
}

fn emit(p: &Shared, v: Value) {
    if !emit_line(p, &v) { shutdown(p); }
}

/// The keyring's callback, without waiting for it in the caller's thread.
fn ready(p: &Shared, sender: &str, callback: &str, reply: String, choice: Option<bool>, exchange: String) {
    let conn = p.conn.clone();
    let (sender, callback) = (sender.to_owned(), callback.to_owned());
    std::thread::spawn(move || {
        if let Err(e) = send_ready(&conn, &sender, &callback, &reply, choice, &exchange) {
            log(&format!("PromptReady failed: {e}"));
        }
    });
}

fn send_ready(conn: &Connection, sender: &str, callback: &str, reply: &str, choice: Option<bool>,
              exchange: &str) -> zbus::Result<()> {
    let mut props: HashMap<&str, ZValue> = HashMap::new();
    if let Some(c) = choice {
        // A variant in the a{sv}'s variant, as GCR's own prompter sends
        // it: GCR (gcr-ssh-agent's "unlock automatically") unwraps twice
        // and drops a singly-wrapped value.
        props.insert("choice-chosen", ZValue::Value(Box::new(ZValue::Bool(c))));
    }
    conn.call_method(Some(sender), callback, Some(CALLBACK_IFACE), "PromptReady", &(reply, props, exchange))?;
    Ok(())
}

fn answer(p: &Shared, key: &(String, String), accept: bool, password: Option<&str>, choice: bool) {
    let st = p.state.lock().unwrap();
    let Some(pr) = st.prompts.get(key) else { return };
    let (reply, choice, exchange) = pr.answer(accept, password, choice);
    let choice = pr.choice.then_some(choice);
    ready(p, &pr.sender, &pr.callback, reply, choice, exchange);
}

/// The keyring is done with a prompt (or it was replaced).
fn done(p: &Shared, key: &(String, String)) {
    let removed = {
        let mut st = p.state.lock().unwrap();
        let r = st.prompts.remove(key);
        if let Some(pr) = &r { st.by_id.remove(&pr.id); }
        r
    };
    let Some(pr) = removed else { return };
    emit(p, json!({"id": pr.id, "type": "close"}));
    let conn = p.conn.clone();
    std::thread::spawn(move || {
        let _ = conn.call_method(Some(pr.sender.as_str()), pr.callback.as_str(), Some(CALLBACK_IFACE),
                                 "PromptDone", &());
    });
}

/// Python truthiness of a JSON value.
fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false, Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64() != Some(0.0),
        Value::String(s) => !s.is_empty(), Value::Array(a) => !a.is_empty(), Value::Object(o) => !o.is_empty(),
    }
}

/// The prompt's properties as JSON (variants in variants unwrapped: GCR's old bug).
fn props_json(props: &HashMap<String, OwnedValue>) -> serde_json::Map<String, Value> {
    props.iter().map(|(k, v)| (k.clone(), bus::to_json(v))).collect()
}

/// The JSON line for a prompt.
fn prompt_json(id: u64, kind: &str, props: &serde_json::Map<String, Value>, sudo_pid: i64) -> Value {
    let s = |k: &str| props.get(k).cloned().unwrap_or_else(|| Value::from(""));
    let b = |k: &str| props.get(k).is_some_and(truthy);
    json!({
        "id": id,
        "type": kind,
        "title": s("title"),
        "message": s("message"),
        "description": s("description"),
        "warning": s("warning"),
        "passwordNew": b("password-new"),
        "choiceLabel": s("choice-label"),
        "choiceChosen": b("choice-chosen"),
        // hearth-askpass's prompts ("sudo", "ssh-key", "ssh"): the dialog words them
        // for what they are instead of as a keyring prompt.
        "kind": s("x-hearth-kind"),
        "sudoPid": sudo_pid,
        "continueLabel": s("continue-label"),
        "cancelLabel": s("cancel-label"),
    })
}

/// Python's int() of a JSON value.
fn py_int(v: &Value) -> Option<i64> {
    match v {
        Value::Bool(b) => Some(*b as i64),
        Value::Number(n) => n.as_i64().or_else(|| n.as_f64().filter(|f| f.is_finite()).map(|f| f.trunc() as i64)),
        Value::String(s) => s.trim().replace('_', "").parse().ok(),
        _ => None,
    }
}

/// The parent pid in /proc/PID/stat's text.
fn stat_ppid(stat: &str) -> Option<i64> {
    stat.rsplit_once(')')?.1.split_whitespace().nth(1)?.parse().ok()
}

/// The sudo pid hearth-askpass names, only when it is true: the asking
/// process's parent is that pid and it is sudo. (A password typed into the
/// dialog sudo opened goes only to sudo's own askpass, never to a process
/// that merely claims to be it.)
fn sudo_parent(conn: &Connection, sender: &str, claimed: &Value) -> i64 {
    let Some(pid) = py_int(claimed) else { return 0 };
    let r = (|| -> Option<i64> {
        let dbus = zbus::blocking::fdo::DBusProxy::new(conn).ok()?;
        let name = zbus::names::BusName::try_from(sender).ok()?;
        let dbus_pid = dbus.get_connection_unix_process_id(name).ok()?;
        let ppid = stat_ppid(&std::fs::read_to_string(format!("/proc/{dbus_pid}/stat")).ok()?)?;
        let comm = std::fs::read_to_string(format!("/proc/{pid}/comm")).ok()?;
        (ppid == pid && comm.trim() == "sudo").then_some(pid)
    })();
    r.unwrap_or(0)
}

/// A shell answer, one JSON line.
fn handle_reply(p: &Shared, line: &str) {
    let msg: Value = match serde_json::from_str(line) { Ok(v) => v, Err(_) => { log("bad reply"); return; } };
    let Some(rid) = msg.get("id").and_then(py_int) else { log("bad reply"); return };
    let key = { p.state.lock().unwrap().by_id.get(&(rid as u64)).cloned() };
    let Some(key) = key.filter(|_| rid >= 0) else { return };
    let password = msg.get("password").and_then(|v| v.as_str());
    answer(p, &key, msg.get("accept").is_some_and(truthy), password,
           msg.get("choice").is_some_and(truthy));
}

// ------------------------------------------------------------------ D-Bus

fn error(conn: &Connection, hdr: &zbus::message::Header<'_>, name: &str, text: &str) {
    if let Ok(n) = zbus::names::ErrorName::try_from(name) {
        let _ = conn.reply_error(hdr, n, &text);
    }
}

fn begin_prompting(p: &Shared, sender: String, callback: String) {
    let key = (sender.clone(), callback.clone());
    let had = p.state.lock().unwrap().prompts.contains_key(&key);
    if had { done(p, &key); }
    let watch_needed = {
        let mut st = p.state.lock().unwrap();
        st.next_id += 1;
        let pr = Prompt::new(st.next_id, sender.clone(), callback.clone());
        st.by_id.insert(pr.id, key.clone());
        st.prompts.insert(key.clone(), pr);
        st.watched.insert(sender.clone())
    };
    if watch_needed { watch(p, &sender); }
}

/// Ends prompts whose asker left the bus.
fn watch(p: &Shared, sender: &str) {
    // A sender already gone before the match rule: treat as gone now.
    let dbus = zbus::blocking::fdo::DBusProxy::new(&p.conn);
    let gone = dbus.ok().and_then(|d| zbus::names::BusName::try_from(sender).ok()
        .map(|n| !d.name_has_owner(n).unwrap_or(true))).unwrap_or(false);
    if gone { sender_gone(p, sender); }
}

fn sender_gone(p: &Shared, sender: &str) {
    let ids: Vec<u64> = {
        let mut st = p.state.lock().unwrap();
        let keys: Vec<_> = st.prompts.keys().filter(|(s, _)| s == sender).cloned().collect();
        let mut ids = Vec::new();
        for k in keys {
            if let Some(pr) = st.prompts.remove(&k) { st.by_id.remove(&pr.id); ids.push(pr.id); }
        }
        st.watched.remove(sender);
        ids
    };
    for id in ids { emit(p, json!({"id": id, "type": "close"})); }
}

/// The callback path argument ("o"; a string too, as dbus-python took it).
fn path_arg(msg: &zbus::Message) -> Option<String> {
    let body = msg.body();
    body.deserialize::<(OwnedObjectPath,)>().map(|(c,)| c.to_string())
        .or_else(|_| body.deserialize::<(String,)>().map(|(c,)| c)).ok()
}

fn handle_call(p: &Shared, msg: &zbus::Message) {
    let hdr = msg.header();
    let conn = &p.conn;
    let member = hdr.member().map(|m| m.as_str().to_owned()).unwrap_or_default();
    let iface = hdr.interface().map(|i| i.as_str().to_owned()).unwrap_or_default();
    let path = hdr.path().map(|o| o.as_str().to_owned()).unwrap_or_default();
    let sender = hdr.sender().map(|s| s.as_str().to_owned()).unwrap_or_default();
    match (iface.as_str(), member.as_str()) {
        ("org.freedesktop.DBus.Introspectable" | "", "Introspect") => {
            let xml = if path == PROMPTER_PATH { INTROSPECT.to_owned() } else {
                "<!DOCTYPE node PUBLIC \"-//freedesktop//DTD D-BUS Object Introspection 1.0//EN\"\n\"http://www.freedesktop.org/standards/dbus/1.0/introspect.dtd\">\n<node><node name=\"org\"/></node>\n".to_owned()
            };
            let _ = conn.reply(&hdr, &xml);
        }
        ("org.freedesktop.DBus.Peer" | "", "Ping") => { let _ = conn.reply(&hdr, &()); }
        (PROMPTER_IFACE | "", "BeginPrompting") if path == PROMPTER_PATH => {
            let Some(callback) = path_arg(msg) else {
                return error(conn, &hdr, "org.freedesktop.DBus.Error.InvalidArgs", "expected o");
            };
            begin_prompting(p, sender.clone(), callback.to_string());
            let _ = conn.reply(&hdr, &());
            // The prompter is ready: hand over our half of the key exchange.
            // After this call's reply, not during it: GCR's clients
            // (gcr-ssh-agent) only accept PromptReady once BeginPrompting has
            // returned, and drop an earlier one without answering it.
            let key = (sender, callback.to_string());
            let st = p.state.lock().unwrap();
            if let Some(pr) = st.prompts.get(&key) {
                ready(p, &pr.sender, &pr.callback, String::new(), None, pr.our_exchange(None));
            }
        }
        (PROMPTER_IFACE | "", "PerformPrompt") if path == PROMPTER_PATH => {
            type Args<P> = (P, String, HashMap<String, OwnedValue>, String);
            let body = msg.body();
            let args = body.deserialize::<Args<OwnedObjectPath>>().map(|(c, k, p, e)| (c.to_string(), k, p, e))
                .or_else(|_| body.deserialize::<Args<String>>());
            let Ok((callback, kind, props, exchange)) = args else {
                return error(conn, &hdr, "org.freedesktop.DBus.Error.InvalidArgs", "expected osa{sv}s");
            };
            let key = (sender.clone(), callback.to_string());
            let props = props_json(&props);
            let line = {
                let mut st = p.state.lock().unwrap();
                let Some(pr) = st.prompts.get_mut(&key) else {
                    drop(st);
                    return error(conn, &hdr, "org.freedesktop.DBus.Error.InvalidArgs",
                                 "No such prompt; call BeginPrompting first");
                };
                pr.kind = if kind == "confirm" { "confirm".into() } else { "password".into() };
                pr.take_exchange(&exchange);
                pr.choice = props.get("choice-label").is_some_and(truthy);
                (pr.kind == "password" && pr.aes_key.is_none()).then_some(()).map_or(Ok((pr.id, pr.kind.clone())), Err)
            };
            let _ = conn.reply(&hdr, &());
            match line {
                Err(()) => {
                    log("no usable secret exchange; refusing");
                    answer(p, &key, false, None, false);
                }
                Ok((id, kind)) => {
                    let claimed = props.get("x-hearth-sudo-pid").cloned().unwrap_or_else(|| Value::from(""));
                    let sudo = sudo_parent(conn, &sender, &claimed);
                    emit(p, prompt_json(id, &kind, &props, sudo));
                }
            }
        }
        (PROMPTER_IFACE | "", "StopPrompting") if path == PROMPTER_PATH => {
            let Some(callback) = path_arg(msg) else {
                return error(conn, &hdr, "org.freedesktop.DBus.Error.InvalidArgs", "expected o");
            };
            done(p, &(sender, callback.to_string()));
            let _ = conn.reply(&hdr, &());
        }
        _ => error(conn, &hdr, "org.freedesktop.DBus.Error.UnknownMethod",
                   &format!("Unknown method {member} on {iface} at {path}")),
    }
}

/// Every message the bus sends us: method calls and NameOwnerChanged.
fn serve(p: Shared, messages: zbus::blocking::MessageIterator) {
    for msg in messages {
        let Ok(msg) = msg else { continue };
        let hdr = msg.header();
        match hdr.message_type() {
            MsgType::MethodCall => {
                // Calls run one at a time, like the GLib main loop did; the
                // replies to our own calls go to the threads that made them.
                handle_call(&p, &msg);
            }
            MsgType::Signal if hdr.member().is_some_and(|m| m.as_str() == "NameOwnerChanged") => {
                if let Ok((name, _old, new)) = msg.body().deserialize::<(String, String, String)>() {
                    let watched = p.state.lock().unwrap().watched.contains(&name);
                    if watched && new.is_empty() { sender_gone(&p, &name); }
                }
            }
            _ => {}
        }
    }
}

/// The shell went away (or we're told to stop): every open prompt is a "no".
fn shutdown(p: &Shared) -> ! {
    let pending: Vec<(String, String, String, Option<bool>, String)> = {
        let st = p.state.lock().unwrap();
        st.prompts.values().map(|pr| {
            let (r, c, e) = pr.answer(false, None, false);
            (pr.sender.clone(), pr.callback.clone(), r, pr.choice.then_some(c), e)
        }).collect()
    };
    let threads: Vec<_> = pending.into_iter().map(|(s, cb, r, c, e)| {
        let conn = p.conn.clone();
        std::thread::spawn(move || { let _ = send_ready(&conn, &s, &cb, &r, c, &e); })
    }).collect();
    let deadline = std::time::Instant::now() + Duration::from_secs(2);
    for t in threads {
        while !t.is_finished() && std::time::Instant::now() < deadline { std::thread::sleep(Duration::from_millis(10)); }
    }
    std::process::exit(0);
}

pub fn main(args: Vec<String>) -> anyhow::Result<i32> {
    let name = args.iter().position(|a| a == "--name").and_then(|i| args.get(i + 1)).cloned()
        .unwrap_or_else(|| BUS_NAME.to_owned());
    let conn = bus::session()?;
    let messages = zbus::blocking::MessageIterator::from(&conn);
    let dbus = zbus::blocking::fdo::DBusProxy::new(&conn)?;
    dbus.add_match_rule(zbus::MatchRule::builder().msg_type(MsgType::Signal)
        .sender("org.freedesktop.DBus")?.interface("org.freedesktop.DBus")?.member("NameOwnerChanged")?.build())?;
    // Queue behind GNOME Shell if it's there; let it take over.
    let wk = zbus::names::WellKnownName::try_from(name.as_str())?;
    conn.request_name_with_flags(wk, zbus::fdo::RequestNameFlags::AllowReplacement.into())?;
    log(&format!("serving {name} as {}", conn.unique_name().map(|n| n.to_string()).unwrap_or_default()));
    let p: Shared = Arc::new(Prompter { conn, state: Mutex::default(), out: Mutex::new(()) });
    {
        let p = p.clone();
        std::thread::spawn(move || serve(p, messages));
    }
    // EOF: the shell went away.
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        if !line.trim().is_empty() { handle_reply(&p, &line); }
    }
    shutdown(&p)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// (our private, peer private, AES key, secret, our exchange with iv 0..16),
    /// made by the Python original (python `cryptography`).
    const VECTORS: &[(&str, &str, &str, &str, &str)] = &include!("keyring_prompter_vectors.in");

    fn hex(s: &str) -> Vec<u8> {
        (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
    }

    #[test]
    fn matches_python_exchange() {
        let prime = dh_prime();
        for (a, b, key, secret, ex) in VECTORS {
            let private = BigUint::parse_bytes(a.as_bytes(), 16).unwrap();
            let peer = BigUint::from(2u32).modpow(&BigUint::parse_bytes(b.as_bytes(), 16).unwrap(), &prime);
            let mut p = Prompt { id: 1, sender: String::new(), callback: String::new(),
                public: BigUint::from(2u32).modpow(&private, &prime), private, aes_key: None,
                kind: "password".into(), choice: false };
            p.take_exchange(&build_exchange(&[("public", to_bytes(&peer))]));
            assert_eq!(p.aes_key.unwrap().to_vec(), hex(key));
            let iv: [u8; 16] = std::array::from_fn(|i| i as u8);
            assert_eq!(p.our_exchange_iv(Some(&hex(secret)), iv), *ex);
        }
    }

    #[test]
    fn decrypts_back_and_peer_agrees() {
        use cbc::cipher::{BlockDecryptMut, KeyIvInit, block_padding::Pkcs7};
        let mut ours = Prompt::new(1, "s".into(), "/c".into());
        let theirs = Prompt::new(2, "t".into(), "/d".into());
        ours.take_exchange(&theirs.our_exchange(None));
        let ex = parse_exchange(&ours.answer(true, Some("pässwörd"), false).2);
        let key = derive_key(&theirs.private, &ex["public"]);
        assert_eq!(Some(key), ours.aes_key);
        let iv: [u8; 16] = ex["iv"].clone().try_into().unwrap();
        let plain = cbc::Decryptor::<aes::Aes128>::new(&key.into(), &iv.into())
            .decrypt_padded_vec_mut::<Pkcs7>(&ex["secret"]).unwrap();
        assert_eq!(plain, "pässwörd".as_bytes());
        // A "no" and a confirm carry no secret.
        assert!(!parse_exchange(&ours.answer(false, Some("x"), false).2).contains_key("secret"));
        ours.kind = "confirm".into();
        assert!(!parse_exchange(&ours.answer(true, Some("x"), false).2).contains_key("secret"));
    }

    #[test]
    fn exchange_text() {
        assert_eq!(build_exchange(&[("public", vec![1, 2])]), "[sx-aes-1]\npublic=AQI=");
        let m = parse_exchange("[sx-aes-1]\npublic = AQI=\nempty=\njunk\nbad=AQI");
        assert_eq!(m.get("public"), Some(&vec![1, 2]));
        assert_eq!(m.len(), 1);
        assert!(parse_exchange("[other]\npublic=AQI=").is_empty());
    }

    #[test]
    fn prompt_line() {
        let props: serde_json::Map<String, Value> = serde_json::from_str(
            r#"{"title": "Unlock Keyring", "password-new": true, "choice-label": "Auto", "x-hearth-kind": "sudo"}"#).unwrap();
        assert_eq!(prompt_json(3, "password", &props, 0).to_string(),
            r#"{"id":3,"type":"password","title":"Unlock Keyring","message":"","description":"","warning":"","passwordNew":true,"choiceLabel":"Auto","choiceChosen":false,"kind":"sudo","sudoPid":0,"continueLabel":"","cancelLabel":""}"#);
        assert_eq!(stat_ppid("123 (a) b) S 77 1 1"), Some(77));
    }
}
