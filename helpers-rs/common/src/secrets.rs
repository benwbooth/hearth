//! The Secret Service (oo7-daemon, or any org.freedesktop.secrets) over
//! D-Bus, in process: what `secret-tool lookup/store/clear` did (CLAUDE.md:
//! no external tools). Secrets travel in a "plain" session: the bus is
//! private to the user, as with secret-tool's default.

use std::collections::HashMap;
use std::time::Duration;

use zbus::blocking::Connection;
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

const SS: &str = "org.freedesktop.secrets";
const SS_PATH: &str = "/org/freedesktop/secrets";

fn e(err: impl std::fmt::Display) -> String { err.to_string() }

fn service(bus: &Connection) -> zbus::Result<zbus::blocking::Proxy<'static>> {
    crate::proxy(bus, SS, SS_PATH, "org.freedesktop.Secret.Service")
}

fn plain_session(svc: &zbus::blocking::Proxy) -> zbus::Result<OwnedObjectPath> {
    let (_, session): (OwnedValue, OwnedObjectPath) = svc.call("OpenSession", &("plain", Value::from("")))?;
    Ok(session)
}

/// Runs a Secret Service prompt (the keyring asking for its password) and
/// waits for it: true if it completed without being dismissed.
fn run_prompt(bus: &Connection, prompt: &OwnedObjectPath) -> bool {
    if prompt.as_str() == "/" { return true; }
    let Ok(p) = crate::proxy(bus, SS, prompt.as_str(), "org.freedesktop.Secret.Prompt") else { return false };
    let Ok(mut done) = p.receive_signal("Completed") else { return false };
    if p.call_method("Prompt", &("",)).is_err() { return false; }
    // The person types a password: no short timeout, but not forever.
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        if let Some(m) = done.next() {
            let dismissed = m.body().deserialize::<(bool, OwnedValue)>().map(|(d, _)| d).unwrap_or(true);
            let _ = tx.send(!dismissed);
        }
    });
    rx.recv_timeout(Duration::from_secs(300)).unwrap_or(false)
}

/// Unlocks `objects` (items or collections), asking if the keyring wants to.
fn unlock(bus: &Connection, svc: &zbus::blocking::Proxy, objects: &[OwnedObjectPath]) -> bool {
    if objects.is_empty() { return true; }
    match svc.call::<_, _, (Vec<OwnedObjectPath>, OwnedObjectPath)>("Unlock", &(objects,)) {
        Ok((_, prompt)) => run_prompt(bus, &prompt),
        Err(_) => false,
    }
}

/// Items matching `attrs`; with `unlock_locked`, locked ones are unlocked
/// first (the keyring may ask for its password), else left out.
fn search(bus: &Connection, svc: &zbus::blocking::Proxy, attrs: &HashMap<&str, &str>, unlock_locked: bool)
    -> zbus::Result<Vec<OwnedObjectPath>> {
    let (mut unlocked, locked): (Vec<OwnedObjectPath>, Vec<OwnedObjectPath>) = svc.call("SearchItems", &(attrs,))?;
    if unlock_locked && !locked.is_empty() && unlock(bus, svc, &locked) { unlocked.extend(locked); }
    Ok(unlocked)
}

/// The secret saved under `attrs` (the first match), as text.
/// `unlock_locked`: may ask to unlock the keyring (secret-tool does);
/// askpass never does.
pub fn lookup(bus: &Connection, attrs: &HashMap<&str, &str>, unlock_locked: bool) -> Option<String> {
    let svc = service(bus).ok()?;
    let found = search(bus, &svc, attrs, unlock_locked).ok()?;
    let first = found.first()?;
    let session = plain_session(&svc).ok()?;
    let secrets: HashMap<OwnedObjectPath, (OwnedObjectPath, Vec<u8>, Vec<u8>, String)> =
        svc.call("GetSecrets", &(std::slice::from_ref(first), &session)).ok()?;
    let (_, (_, _, value, _)) = secrets.into_iter().next()?;
    String::from_utf8(value).ok()
}

/// Deletes every item matching `attrs`.
pub fn clear(bus: &Connection, attrs: &HashMap<&str, &str>) -> Result<(), String> {
    let svc = service(bus).map_err(e)?;
    for path in search(bus, &svc, attrs, true).map_err(e)? {
        let item = crate::proxy(bus, SS, path.as_str(), "org.freedesktop.Secret.Item").map_err(e)?;
        let prompt: OwnedObjectPath = item.call("Delete", &()).map_err(e)?;
        run_prompt(bus, &prompt);
    }
    Ok(())
}

/// Saves `value` under `attrs` in the default collection, replacing an
/// item with the same attributes. `unlock_locked` as for [`lookup`].
pub fn store(bus: &Connection, label: &str, attrs: &HashMap<&str, &str>, value: &str, unlock_locked: bool) -> Result<(), String> {
    let svc = service(bus).map_err(e)?;
    let col: OwnedObjectPath = svc.call("ReadAlias", &("default",)).map_err(e)?;
    if col.as_str() == "/" { return Err("the keyring has no default collection".into()); }
    let collection = crate::proxy(bus, SS, col.as_str(), "org.freedesktop.Secret.Collection").map_err(e)?;
    if collection.get_property::<bool>("Locked").unwrap_or(false) {
        if !unlock_locked || !unlock(bus, &svc, std::slice::from_ref(&col)) {
            return Err("the keyring is locked".into());
        }
    }
    let session = plain_session(&svc).map_err(e)?;
    let attrs: HashMap<String, String> = attrs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    let mut props: HashMap<&str, Value> = HashMap::new();
    props.insert("org.freedesktop.Secret.Item.Label", Value::from(label));
    props.insert("org.freedesktop.Secret.Item.Attributes", Value::from(attrs));
    let (_, prompt): (OwnedObjectPath, OwnedObjectPath) = collection.call("CreateItem",
        &(props, (&session, Vec::<u8>::new(), value.as_bytes(), "text/plain"), true)).map_err(e)?;
    if run_prompt(bus, &prompt) { Ok(()) } else { Err("the keyring didn't save it".into()) }
}

/// [`lookup`] on the session bus, unlocking if needed (secret-tool lookup).
pub fn get(attrs: &[(&str, &str)]) -> Option<String> {
    let bus = crate::bus::session().ok()?;
    lookup(&bus, &attrs.iter().copied().collect(), true).filter(|s| !s.is_empty())
}

/// [`store`] on the session bus (secret-tool store).
pub fn set(label: &str, attrs: &[(&str, &str)], value: &str) -> Result<(), String> {
    let bus = crate::bus::session().map_err(e)?;
    store(&bus, label, &attrs.iter().copied().collect(), value, true)
}

/// [`clear`] on the session bus (secret-tool clear).
pub fn remove(attrs: &[(&str, &str)]) -> Result<(), String> {
    let bus = crate::bus::session().map_err(e)?;
    clear(&bus, &attrs.iter().copied().collect())
}
