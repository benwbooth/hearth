//! SUDO_ASKPASS and SSH_ASKPASS for hearth: asks in hearth's own password
//! dialog (popups/KeyringDialog, through hearth-keyring-prompter).
//!
//! It is a client of the "system prompter" (org.gnome.keyring.SystemPrompter):
//! the same D-Bus prompt protocol the keyring and gcr-ssh-agent use, so the
//! password comes back AES-encrypted over a Diffie-Hellman key, never in the
//! clear on the bus.
//!
//!   sudo -A CMD           "Administrator password", naming the command and
//!                         what started sudo; nothing is remembered.
//!   ssh / ssh-add         a key's passphrase: "SSH key passphrase" with the
//!                         key's name. A passphrase saved in the keyring (where
//!                         gcr-ssh-agent keeps them: Generic schema,
//!                         unique=ssh-store:<key>, or the older askpass's
//!                         server=ksshaskpass user=<key>) answers without
//!                         asking; "Remember in my keyring" saves it there.
//!                         "Bad passphrase" forgets the saved one and asks.
//!   SSH_ASKPASS_PROMPT=confirm (ssh-add -c, host keys): Allow / Deny.
//!   anything else         the prompt's own words, e.g. a host's password.
//!
//! With no prompter on the session bus (hearth not running, a text console)
//! it asks on the terminal instead. Prints the answer on stdout; exit 1 when
//! cancelled. Never logs a password.

use base64::Engine;
use num_bigint::BigUint;
use regex::Regex;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::sync::{LazyLock, Mutex, mpsc};
use std::time::Duration;
use zbus::blocking::Connection;
use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value};
use zeroize::Zeroizing;

const PROMPTER: &str = "org.gnome.keyring.SystemPrompter";
const PROMPTER_PATH: &str = "/org/gnome/keyring/Prompter";
const PROMPTER_IFACE: &str = "org.gnome.keyring.internal.Prompter";
const SS: &str = "org.freedesktop.secrets";
const SS_PATH: &str = "/org/freedesktop/secrets";
const GENERIC: &str = "org.freedesktop.Secret.Generic";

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

static DH_PRIME: LazyLock<BigUint> = LazyLock::new(|| BigUint::parse_bytes(DH_PRIME_HEX.as_bytes(), 16).unwrap());
static KEY_PROMPT: LazyLock<Regex> = LazyLock::new(||
    Regex::new(r"^(Bad passphrase, try again for|Enter passphrase for)( key)? '?([^']+?)'?: *$").unwrap());

type Secret = Zeroizing<String>;

fn exit(code: i32) -> ! {
    let _ = std::io::stdout().flush();
    std::process::exit(code)
}

// ---------------------------------------------------------------- terminal

/// The terminal's settings before we turned echo off, for a signal handler
/// that must put them back (Ctrl-C at the prompt).
static TTY_RESTORE: Mutex<Option<(i32, libc::termios)>> = Mutex::new(None);

extern "C" fn on_interrupt(sig: libc::c_int) {
    if let Ok(g) = TTY_RESTORE.try_lock() {
        if let Some((fd, old)) = *g {
            unsafe {
                libc::tcsetattr(fd, libc::TCSAFLUSH, &old);
                libc::write(fd, b"\n".as_ptr().cast(), 1);
            }
        }
    }
    unsafe {
        libc::signal(sig, libc::SIG_DFL);
        libc::raise(sig);
    }
}

/// The fallback: no hearth to ask through.
fn ask_tty(prompt: &str, echo: bool) -> Secret {
    use std::os::fd::AsRawFd;
    let Ok(mut tty) = std::fs::OpenOptions::new().read(true).write(true).open("/dev/tty") else { exit(1) };
    let _ = tty.write_all(prompt.as_bytes());
    let _ = tty.flush();
    let fd = tty.as_raw_fd();
    let mut old: libc::termios = unsafe { std::mem::zeroed() };
    if unsafe { libc::tcgetattr(fd, &mut old) } != 0 { exit(1) }
    if !echo {
        let mut new = old;
        new.c_lflag &= !libc::ECHO;
        *TTY_RESTORE.lock().unwrap() = Some((fd, old));
        unsafe {
            libc::signal(libc::SIGINT, on_interrupt as *const () as libc::sighandler_t);
            libc::tcsetattr(fd, libc::TCSAFLUSH, &new);
        }
    }
    let mut line = Zeroizing::new(Vec::new());
    let mut b = [0u8; 1];
    loop {
        match tty.read(&mut b) {
            Ok(1) => { line.push(b[0]); if b[0] == b'\n' { break } }
            Ok(_) => break,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
    unsafe { libc::tcsetattr(fd, libc::TCSAFLUSH, &old); }
    if !echo {
        *TTY_RESTORE.lock().unwrap() = None;
        let _ = tty.write_all(b"\n");
    }
    zeroize::Zeroize::zeroize(&mut b);
    if line.is_empty() { exit(1) }
    let mut s = Zeroizing::new(String::from_utf8_lossy(&line).into_owned());
    while s.ends_with('\n') { s.pop(); }
    s
}

// ---------------------------------------------------------------- the bus

fn session_bus() -> Option<Connection> {
    let builder = if hearth_common::env("DBUS_SESSION_BUS_ADDRESS").is_some() {
        zbus::blocking::connection::Builder::session().ok()?
    } else {
        let run = hearth_common::env("XDG_RUNTIME_DIR").unwrap_or_else(|| format!("/run/user/{}", unsafe { libc::getuid() }));
        let sock = format!("{run}/bus");
        if !std::path::Path::new(&sock).exists() { return None }
        zbus::blocking::connection::Builder::address(format!("unix:path={sock}").as_str()).ok()?
    };
    let conn = builder.method_timeout(hearth_common::bus::DEFAULT_TIMEOUT).build().ok()?;
    let dbus = zbus::blocking::fdo::DBusProxy::new(&conn).ok()?;
    let name = zbus::names::BusName::try_from(PROMPTER).ok()?;
    if dbus.name_has_owner(name).unwrap_or(false) { Some(conn) } else { None }
}

fn to_bytes(n: &BigUint) -> Vec<u8> { n.to_bytes_be() }

fn hkdf_sha256(ikm: &[u8], length: usize) -> Zeroizing<Vec<u8>> {
    // (No salt: HKDF's zeros, as GCR's secret exchange.)
    let mut okm = Zeroizing::new(vec![0u8; length]);
    hkdf::Hkdf::<sha2::Sha256>::new(None, ikm).expand(&[], &mut okm).expect("hkdf length");
    okm
}

/// "[sx-aes-1]\nkey=base64..." lines, decoded.
fn parse_exchange(text: &str) -> HashMap<String, Vec<u8>> {
    let mut out = HashMap::new();
    let Some(rest) = text.strip_prefix(PROTOCOL) else { return out };
    for line in rest.split('\n') {
        let Some((key, value)) = line.split_once('=') else { continue };
        if value.is_empty() { continue }
        // (As Python's b64decode: characters outside base64 are skipped.)
        let clean: String = value.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '=')).collect();
        if let Ok(v) = base64::engine::general_purpose::STANDARD.decode(clean) {
            out.insert(key.trim().to_string(), v);
        }
    }
    out
}

/// Our half of the key exchange: (private, public).
fn dh_keypair() -> (BigUint, BigUint) {
    let mut bits = Zeroizing::new([0u8; 192]);
    getrandom::fill(&mut bits[..]).expect("no randomness");
    let p = &*DH_PRIME;
    let private = BigUint::from_bytes_be(&bits[..]) % (p - 2u32) + 1u32;
    let public = BigUint::from(2u32).modpow(&private, p);
    (private, public)
}

/// The AES key both sides derive from the peer's public number.
fn shared_key(private: &BigUint, peer: &[u8]) -> Zeroizing<Vec<u8>> {
    let shared = BigUint::from_bytes_be(peer).modpow(private, &DH_PRIME);
    let mut bytes = Zeroizing::new(vec![0u8; DH_BYTES]);
    let raw = Zeroizing::new(shared.to_bytes_be());
    bytes[DH_BYTES - raw.len()..].copy_from_slice(&raw);
    hkdf_sha256(&bytes, 16)
}

fn decrypt(key: &[u8], iv: &[u8], data: &[u8]) -> anyhow::Result<Secret> {
    use aes::cipher::{BlockDecryptMut, KeyIvInit, block_padding::Pkcs7};
    let dec = cbc::Decryptor::<aes::Aes128>::new_from_slices(key, iv).map_err(|_| anyhow::anyhow!("bad key or iv"))?;
    let mut buf = Zeroizing::new(data.to_vec());
    let plain = dec.decrypt_padded_mut::<Pkcs7>(&mut buf).map_err(|_| anyhow::anyhow!("Invalid padding bytes."))?;
    Ok(Zeroizing::new(String::from_utf8_lossy(plain).into_owned()))
}

type Ready = Option<(String, HashMap<String, OwnedValue>, String)>;

struct Callback(Mutex<mpsc::Sender<Ready>>);

#[zbus::interface(name = "org.gnome.keyring.internal.Prompter.Callback")]
impl Callback {
    fn prompt_ready(&self, reply: String, properties: HashMap<String, OwnedValue>, exchange: String) {
        let _ = self.0.lock().unwrap().send(Some((reply, properties, exchange)));
    }
    fn prompt_done(&self) {
        let _ = self.0.lock().unwrap().send(None);
    }
}

enum Prop { S(String), B(bool) }

/// One prompt in hearth's dialog. Returns (accepted, secret or None, choice).
fn system_prompt(bus: &Connection, kind: &str, ptype: &str, props: Vec<(&str, Prop)>) -> anyhow::Result<(bool, Option<Secret>, bool)> {
    let (tx, rx) = mpsc::channel::<Ready>();
    let path = format!("/org/hearth/askpass/p{}", std::process::id());
    bus.object_server().at(path.as_str(), Callback(Mutex::new(tx)))?;
    let prompter = hearth_common::proxy(bus, PROMPTER, PROMPTER_PATH, PROMPTER_IFACE)?;
    let opath = ObjectPath::try_from(path.as_str())?;
    let wait = || rx.recv_timeout(Duration::from_secs(600)).ok().flatten();

    prompter.call_method("BeginPrompting", &(&opath,))?;
    let Some(first) = wait() else { return Ok((false, None, false)) };
    let Some(peer) = parse_exchange(&first.2).remove("public").filter(|p| !p.is_empty()) else { return Ok((false, None, false)) };
    let (private, public) = dh_keypair();
    let key = shared_key(&private, &peer);
    drop(private);
    let ours = format!("{PROTOCOL}public={}", base64::engine::general_purpose::STANDARD.encode(to_bytes(&public)));

    let mut variant: HashMap<&str, Value> = HashMap::new();
    for (k, v) in props {
        variant.insert(k, match v { Prop::S(s) => Value::from(s), Prop::B(b) => Value::from(b) });
    }
    variant.insert("x-hearth-kind", Value::from(kind));
    let sent = prompter.call_method("PerformPrompt", &(&opath, ptype, &variant, ours.as_str()));
    let answer = if sent.is_ok() { wait() } else { None };
    let _ = prompter.call_method("StopPrompting", &(&opath,));
    sent?;
    let Some((reply, reply_props, exchange)) = answer else { return Ok((false, None, false)) };
    if reply != "yes" { return Ok((false, None, false)) }
    // (GCR's prompter sends it as a variant in the a{sv}'s variant.)
    let choice = reply_props.get("choice-chosen").map(|v| variant_truth(v)).unwrap_or(false);
    if ptype != "password" { return Ok((true, None, choice)) }
    let fields = parse_exchange(&exchange);
    let (Some(secret), Some(iv)) = (fields.get("secret"), fields.get("iv")) else {
        return Ok((true, Some(Zeroizing::new(String::new())), choice));
    };
    Ok((true, Some(decrypt(&key, iv, secret)?), choice))
}

/// Python's bool() of a D-Bus value, through any variant wrapping.
fn variant_truth(v: &Value) -> bool {
    match v {
        Value::Value(inner) => variant_truth(inner),
        Value::Bool(b) => *b,
        Value::Str(s) => !s.is_empty(),
        Value::U8(n) => *n != 0, Value::I16(n) => *n != 0, Value::U16(n) => *n != 0,
        Value::I32(n) => *n != 0, Value::U32(n) => *n != 0, Value::I64(n) => *n != 0, Value::U64(n) => *n != 0,
        Value::F64(n) => *n != 0.0,
        _ => true,
    }
}

// ---------------------------------------------------------------- keyring

fn secret_service(bus: &Connection) -> zbus::Result<zbus::blocking::Proxy<'static>> {
    hearth_common::proxy(bus, SS, SS_PATH, "org.freedesktop.Secret.Service")
}

fn search(svc: &zbus::blocking::Proxy, attrs: &HashMap<&str, &str>) -> zbus::Result<Vec<OwnedObjectPath>> {
    let (unlocked, _locked): (Vec<OwnedObjectPath>, Vec<OwnedObjectPath>) = svc.call("SearchItems", &(attrs,))?;
    Ok(unlocked)
}

fn plain_session(svc: &zbus::blocking::Proxy) -> zbus::Result<OwnedObjectPath> {
    let (_, session): (OwnedValue, OwnedObjectPath) = svc.call("OpenSession", &("plain", Value::from("")))?;
    Ok(session)
}

/// Saved passphrase for attrs, or None (never asks to unlock).
fn keyring_find(bus: &Connection, attrs: &HashMap<&str, &str>) -> Option<Secret> {
    let svc = secret_service(bus).ok()?;
    let unlocked = search(&svc, attrs).ok()?;
    if unlocked.is_empty() { return None }
    let session = plain_session(&svc).ok()?;
    let secrets: HashMap<OwnedObjectPath, (OwnedObjectPath, Vec<u8>, Vec<u8>, String)> =
        svc.call("GetSecrets", &(&unlocked[..1], &session)).ok()?;
    let (_, (_, _, value, _)) = secrets.into_iter().next()?;
    let value = Zeroizing::new(value);
    std::str::from_utf8(&value).ok().map(|s| Zeroizing::new(s.to_string()))
}

fn keyring_forget(bus: &Connection, attrs: &HashMap<&str, &str>) {
    let _ = (|| -> zbus::Result<()> {
        let svc = secret_service(bus)?;
        for path in search(&svc, attrs)? {
            let item = hearth_common::proxy(bus, SS, path.as_str(), "org.freedesktop.Secret.Item")?;
            let _: OwnedObjectPath = item.call("Delete", &())?;
        }
        Ok(())
    })();
}

fn keyring_save(bus: &Connection, label: &str, attrs: &HashMap<&str, &str>, value: &str) {
    let _ = (|| -> zbus::Result<()> {
        let svc = secret_service(bus)?;
        let col: OwnedObjectPath = svc.call("ReadAlias", &("default",))?;
        if col.as_str() == "/" { return Ok(()) }
        let session = plain_session(&svc)?;
        let attrs: HashMap<String, String> = attrs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        let mut props: HashMap<&str, Value> = HashMap::new();
        props.insert("org.freedesktop.Secret.Item.Label", Value::from(label));
        props.insert("org.freedesktop.Secret.Item.Attributes", Value::from(attrs));
        let secret = Zeroizing::new(value.as_bytes().to_vec());
        let collection = hearth_common::proxy(bus, SS, col.as_str(), "org.freedesktop.Secret.Collection")?;
        let _: (OwnedObjectPath, OwnedObjectPath) = collection.call("CreateItem",
            &(props, (&session, Vec::<u8>::new(), &secret[..], "text/plain"), true))?;
        Ok(())
    })();
}

// ---------------------------------------------------------------- sudo

fn proc_cmdline(pid: i32) -> Vec<String> {
    std::fs::read(format!("/proc/{pid}/cmdline")).map(|b| {
        b.split(|c| *c == 0).filter(|a| !a.is_empty()).map(|a| String::from_utf8_lossy(a).into_owned()).collect()
    }).unwrap_or_default()
}

fn proc_comm(pid: i32) -> String {
    std::fs::read(format!("/proc/{pid}/comm")).map(|b| String::from_utf8_lossy(&b).trim().to_string()).unwrap_or_default()
}

fn proc_ppid(pid: i32) -> i32 {
    std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()
        .and_then(|s| s.rsplit_once(')').map(|(_, r)| r.to_string()))
        .and_then(|r| r.split_whitespace().nth(1).and_then(|p| p.parse().ok()))
        .unwrap_or(0)
}

/// What sudo was asked to run (its arguments), without sudo's own options.
fn sudo_command(args: &[String]) -> String {
    const WITH_VALUE: &[&str] = &["-u", "-g", "-C", "-D", "-h", "-p", "-r", "-t", "-T", "-U", "--user", "--group",
        "--chdir", "--host", "--prompt", "--role", "--type", "--command-timeout", "--other-user"];
    let mut i = 0;
    while i < args.len() && args[i].starts_with('-') && args[i] != "--" {
        i += if WITH_VALUE.contains(&args[i].as_str()) { 2 } else { 1 };
    }
    if i < args.len() && args[i] == "--" { i += 1 }
    let cmd = args.get(i..).unwrap_or(&[]).join(" ");
    if cmd.chars().count() <= 300 { cmd } else { cmd.chars().take(297).collect::<String>() + "…" }
}

fn ask_sudo(bus: Option<&Connection>, prompt: &str) -> anyhow::Result<Secret> {
    let sudo = unsafe { libc::getppid() };
    let cmd = if proc_comm(sudo) == "sudo" { sudo_command(proc_cmdline(sudo).get(1..).unwrap_or(&[])) } else { String::new() };
    let starter = if cmd.is_empty() { String::new() } else { proc_comm(proc_ppid(sudo)) };
    // sudo asks again after a wrong password: remember that we were here.
    let run = hearth_common::env("XDG_RUNTIME_DIR").unwrap_or_else(|| "/tmp".into());
    let mark = std::path::Path::new(&run).join(format!("hearth-askpass-sudo-{sudo}"));
    let retry = mark.exists();
    if let Ok(names) = std::fs::read_dir(&run) {
        for f in names.flatten() {  // markers of sudo runs that are over
            let f = f.file_name().to_string_lossy().into_owned();
            if f.starts_with("hearth-askpass-sudo-") && !std::path::Path::new(&format!("/proc/{}", f.rsplit('-').next().unwrap_or(""))).exists() {
                let _ = std::fs::remove_file(std::path::Path::new(&run).join(&f));
            }
        }
    }
    let Some(bus) = bus else { return Ok(ask_tty(if prompt.is_empty() { "Password: " } else { prompt }, false)) };
    let mut desc = if cmd.is_empty() { "A program asks to run something as the administrator (root).".to_string() } else { format!("To run: {cmd}") };
    if !starter.is_empty() && !["bash", "zsh", "fish", "sh", "tessh"].contains(&starter.as_str()) {
        desc += &format!("\nAsked by: {starter}");
    }
    let (ok, secret, _) = system_prompt(bus, "sudo", "password", vec![
        ("title", Prop::S("Administrator password".into())),
        ("message", Prop::S("Type your password to allow this.".into())),
        ("description", Prop::S(desc)),
        ("warning", Prop::S(if retry { "That password didn't work. Try again.".into() } else { String::new() })),
        ("continue-label", Prop::S("Allow".into())),
        ("cancel-label", Prop::S("Cancel".into())),
        // Which sudo asks: the dialog that opened while sudo waited for a
        // fingerprint (popups/FingerprintPrompt) becomes this prompt, and a
        // password typed there answers it. The prompter checks that sudo
        // really is this process's parent.
        ("x-hearth-sudo-pid", Prop::S(if cmd.is_empty() { String::new() } else { sudo.to_string() })),
    ])?;
    if !ok {
        let _ = std::fs::remove_file(&mark);
        exit(1);
    }
    let _ = std::fs::File::create(&mark);
    Ok(secret.unwrap_or_default())
}

// ---------------------------------------------------------------- ssh

fn ask_ssh_key(bus: Option<&Connection>, key: &str, bad: bool) -> anyhow::Result<Secret> {
    let name = key.rsplit('/').next().unwrap_or(key);
    let unique = format!("ssh-store:{key}");
    let gcr: HashMap<&str, &str> = [("xdg:schema", GENERIC), ("unique", unique.as_str())].into_iter().collect();
    let old: HashMap<&str, &str> = [("server", "ksshaskpass"), ("user", key)].into_iter().collect();
    let Some(bus) = bus else { return Ok(ask_tty(&format!("Passphrase for SSH key {name}: "), false)) };
    if bad {
        keyring_forget(bus, &gcr);
        keyring_forget(bus, &old);
    } else {
        for attrs in [&gcr, &old] {
            if let Some(saved) = keyring_find(bus, attrs) {
                if !saved.is_empty() { return Ok(saved) }
            }
        }
    }
    let (ok, secret, remember) = system_prompt(bus, "ssh-key", "password", vec![
        ("title", Prop::S("SSH key passphrase".into())),
        ("message", Prop::S(format!("Type the passphrase of your SSH key “{name}”."))),
        ("description", Prop::S(key.into())),
        ("warning", Prop::S(if bad { "That passphrase didn't work. Try again.".into() } else { String::new() })),
        ("choice-label", Prop::S("Remember in my keyring (unlocks it by itself next time)".into())),
        ("choice-chosen", Prop::B(true)),
        ("continue-label", Prop::S("Unlock".into())),
        ("cancel-label", Prop::S("Cancel".into())),
    ])?;
    if !ok { exit(1) }
    let secret = secret.unwrap_or_default();
    if remember && !secret.is_empty() {
        keyring_save(bus, &format!("Unlock password for: {name}"), &gcr, &secret);
    }
    Ok(secret)
}

fn ask_confirm(bus: Option<&Connection>, prompt: &str) -> anyhow::Result<bool> {
    let Some(bus) = bus else {
        let a = ask_tty(&format!("{} [yes/no] ", if prompt.is_empty() { "Allow?" } else { prompt }), true);
        let a = a.trim().to_lowercase();
        return Ok(a == "y" || a == "yes");
    };
    let (ok, _, _) = system_prompt(bus, "ssh", "confirm", vec![
        ("title", Prop::S("SSH".into())),
        ("message", Prop::S(prompt.into())),
        ("description", Prop::S(String::new())),
        ("continue-label", Prop::S("Allow".into())),
        ("cancel-label", Prop::S("Deny".into())),
    ])?;
    Ok(ok)
}

fn ask_ssh_other(bus: Option<&Connection>, prompt: &str) -> anyhow::Result<Secret> {
    static HOST_KEY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\(yes/no(/\[fingerprint\])?\)\?").unwrap());
    if HOST_KEY.is_match(prompt) {
        // ssh wants "yes" typed (an unknown host key).
        let Some(bus) = bus else { return Ok(ask_tty(&format!("{prompt} "), true)) };
        let (ok, _, _) = system_prompt(bus, "ssh", "confirm", vec![
            ("title", Prop::S("Connect to this computer?".into())),
            ("message", Prop::S("It's the first time you connect to it, or its key changed.".into())),
            ("description", Prop::S(prompt.into())),
            ("continue-label", Prop::S("Connect".into())),
            ("cancel-label", Prop::S("Don't Connect".into())),
        ])?;
        return Ok(Zeroizing::new((if ok { "yes" } else { "no" }).into()));
    }
    let Some(bus) = bus else { return Ok(ask_tty(if prompt.is_empty() { "Password: " } else { prompt }, false)) };
    let message = prompt.trim().trim_end_matches(':');
    let (ok, secret, _) = system_prompt(bus, "ssh", "password", vec![
        ("title", Prop::S("SSH password".into())),
        ("message", Prop::S((if message.is_empty() { "Password" } else { message }).into())),
        ("description", Prop::S(String::new())),
        ("continue-label", Prop::S("OK".into())),
        ("cancel-label", Prop::S("Cancel".into())),
    ])?;
    if !ok { exit(1) }
    Ok(secret.unwrap_or_default())
}

/// `os.path.expanduser`: a leading ~ or ~user.
fn expanduser(p: &str) -> String {
    let Some(rest) = p.strip_prefix('~') else { return p.to_string() };
    let (user, tail) = match rest.find('/') { Some(i) => (&rest[..i], &rest[i..]), None => (rest, "") };
    let home = if user.is_empty() {
        match std::env::var("HOME") {
            Ok(h) => h,
            Err(_) => match passwd_home(None) { Some(h) => h, None => return p.to_string() },
        }
    } else {
        match passwd_home(Some(user)) { Some(h) => h, None => return p.to_string() }
    };
    let home = home.trim_end_matches('/');
    let out = format!("{home}{tail}");
    if out.is_empty() { "/".into() } else { out }
}

fn passwd_home(user: Option<&str>) -> Option<String> {
    let pw = unsafe {
        match user {
            Some(u) => { let c = std::ffi::CString::new(u).ok()?; libc::getpwnam(c.as_ptr()) }
            None => libc::getpwuid(libc::getuid()),
        }
    };
    if pw.is_null() { return None }
    let dir = unsafe { std::ffi::CStr::from_ptr((*pw).pw_dir) };
    Some(dir.to_string_lossy().into_owned())
}

pub fn main(args: Vec<String>) -> anyhow::Result<i32> {
    let prompt = args.get(1..).unwrap_or(&[]).join(" ").trim().to_string();
    let bus = session_bus();
    let mode = std::env::var("SSH_ASKPASS_PROMPT").unwrap_or_default();
    if mode == "none" { return Ok(0) }  // ssh only tells us something; nothing to ask
    if mode == "confirm" { return Ok(if ask_confirm(bus.as_ref(), &prompt)? { 0 } else { 1 }) }
    let answer = if let Some(m) = KEY_PROMPT.captures(&prompt) {
        ask_ssh_key(bus.as_ref(), &expanduser(&m[3]), m[1].starts_with("Bad"))?
    } else if proc_comm(unsafe { libc::getppid() }) == "sudo" || prompt.starts_with("[sudo]") {
        ask_sudo(bus.as_ref(), &prompt)?
    } else {
        ask_ssh_other(bus.as_ref(), &prompt)?
    };
    let mut line = Zeroizing::new(answer.to_string());
    line.push('\n');
    let mut out = std::io::stdout().lock();
    let _ = out.write_all(line.as_bytes()).and_then(|_| out.flush());
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hkdf_rfc5869_case3() {
        // RFC 5869 A.3: no salt, no info.
        let okm = hkdf_sha256(&[0x0b; 22], 42);
        assert_eq!(okm.iter().map(|b| format!("{b:02x}")).collect::<String>(),
                   "8da4e775a563c18f715f802a063c5a31b8a11f5c5ee1879ec3454e5f3c738d2d9d201395faa4b61a96c8");
    }

    #[test]
    fn exchange_text() {
        let f = parse_exchange("[sx-aes-1]\npublic=AQID\niv= BAUG \nempty=\nbad=@@@\n");
        assert_eq!(f["public"], vec![1, 2, 3]);
        assert_eq!(f["iv"], vec![4, 5, 6]);
        assert!(!f.contains_key("empty"));
        assert!(parse_exchange("public=AQID").is_empty());
    }

    #[test]
    fn dh_and_aes_round_trip() {
        // The prompter's side, as hearth-keyring-prompter does it.
        use aes::cipher::{BlockEncryptMut, KeyIvInit, block_padding::Pkcs7};
        let (a_priv, a_pub) = dh_keypair();
        let (b_priv, b_pub) = dh_keypair();
        let ka = shared_key(&a_priv, &to_bytes(&b_pub));
        let kb = shared_key(&b_priv, &to_bytes(&a_pub));
        assert_eq!(*ka, *kb);
        assert_eq!(ka.len(), 16);
        let iv = [7u8; 16];
        let pw = "pässwörd with spaces";
        let enc = cbc::Encryptor::<aes::Aes128>::new_from_slices(&kb, &iv).unwrap()
            .encrypt_padded_vec_mut::<Pkcs7>(pw.as_bytes());
        assert_eq!(decrypt(&ka, &iv, &enc).unwrap().as_str(), pw);
        assert!(decrypt(&ka, &iv, &enc[..15]).is_err());
        assert!(a_pub < *DH_PRIME && a_priv > BigUint::from(0u32));
    }

    #[test]
    fn sudo_commands() {
        let a = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(sudo_command(&a(&["-A", "-u", "root", "--", "ls", "-la"])), "ls -la");
        assert_eq!(sudo_command(&a(&["-E", "nixos-rebuild", "switch"])), "nixos-rebuild switch");
        assert_eq!(sudo_command(&a(&["-v"])), "");
        let long = a(&["x".repeat(400).as_str()]);
        assert_eq!(sudo_command(&long).chars().count(), 298);
        assert!(sudo_command(&long).ends_with('…'));
    }

    #[test]
    fn choice_in_nested_variants() {
        assert!(variant_truth(&Value::Value(Box::new(Value::Bool(true)))));
        assert!(!variant_truth(&Value::Value(Box::new(Value::Bool(false)))));
        assert!(variant_truth(&Value::Bool(true)));
    }

    #[test]
    fn key_prompts() {
        let m = KEY_PROMPT.captures("Enter passphrase for key '/home/u/.ssh/id_ed25519': ").unwrap();
        assert_eq!((&m[1], &m[3]), ("Enter passphrase for", "/home/u/.ssh/id_ed25519"));
        let m = KEY_PROMPT.captures("Bad passphrase, try again for /home/u/.ssh/id_rsa: ").unwrap();
        assert_eq!(&m[3], "/home/u/.ssh/id_rsa");
        assert!(m[1].starts_with("Bad"));
        assert!(KEY_PROMPT.captures("ben@host's password:").is_none());
        assert_eq!(expanduser("/abs/~x"), "/abs/~x");
        assert_eq!(expanduser("~nosuchuser_zz/x"), "~nosuchuser_zz/x");
    }
}
