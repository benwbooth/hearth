//! dconf in process (CLAUDE.md: no `dconf dump/read/write/watch`): the
//! user database (~/.config/dconf/user, a GVDB file) read directly, writes
//! through dconf-service's D-Bus writer, changes from its Notify signal.

#![allow(deprecated)] // zvariant's GVariant format: deprecated for zvariant 6, fine on 5.

use std::collections::{BTreeMap, HashMap};

use zbus::zvariant::{self, OwnedValue, Value};

const WRITER: &str = "ca.desrt.dconf";
const WRITER_PATH: &str = "/ca/desrt/dconf/Writer/user";
const WRITER_IFACE: &str = "ca.desrt.dconf.Writer";

fn user_db() -> std::path::PathBuf {
    hearth_common::config_home().join("dconf/user")
}

/// Every key set in the user database under `prefix` ("/org/gnome/"):
/// full key path -> value. Missing or unreadable database: empty.
pub fn dump(prefix: &str) -> BTreeMap<String, OwnedValue> {
    let Ok(bytes) = std::fs::read(user_db()) else { return BTreeMap::new() };
    gvdb_values(&bytes).into_iter().filter(|(k, _)| k.starts_with(prefix)).collect()
}

/// One key's value, if set.
pub fn read(key: &str) -> Option<OwnedValue> {
    let bytes = std::fs::read(user_db()).ok()?;
    gvdb_values(&bytes).remove(key)
}

/// Sets `key` (None resets it), like `dconf write` / `dconf reset`.
pub fn write(key: &str, value: Option<Value<'_>>) -> Result<(), String> {
    let mut change: HashMap<&str, Option<Value<'_>>> = HashMap::new();
    change.insert(key, value);
    let ctxt = zvariant::serialized::Context::new_gvariant(zvariant::LE, 0);
    let blob = zvariant::to_bytes(ctxt, &change).map_err(|e| e.to_string())?;
    let conn = hearth_common::bus::session().map_err(|e| e.to_string())?;
    hearth_common::proxy(&conn, WRITER, WRITER_PATH, WRITER_IFACE).map_err(|e| e.to_string())?
        .call_method("Change", &(blob.bytes(),)).map_err(|e| e.to_string())?;
    Ok(())
}

/// Calls `changed(prefix, keys)` for each change dconf-service announces
/// (`dconf watch`). Blocks; returns when the bus goes away.
pub fn watch(mut changed: impl FnMut(&str, &[String])) -> Result<(), String> {
    let conn = hearth_common::bus::session().map_err(|e| e.to_string())?;
    let rule = zbus::MatchRule::builder().msg_type(zbus::message::Type::Signal)
        .interface(WRITER_IFACE).map_err(|e| e.to_string())?
        .member("Notify").map_err(|e| e.to_string())?
        .build();
    let it = zbus::blocking::MessageIterator::for_match_rule(rule, &conn, None).map_err(|e| e.to_string())?;
    for m in it.flatten() {
        if let Ok((prefix, keys, _tag)) = m.body().deserialize::<(String, Vec<String>, String)>() {
            changed(&prefix, &keys);
        }
    }
    Ok(())
}

// ------------------------------------------------------------------ GVDB

/// The user database's values (hearth_common::gvdb), decoded as GVariant.
fn gvdb_values(b: &[u8]) -> HashMap<String, OwnedValue> {
    let mut out = HashMap::new();
    let Some((swap, items)) = hearth_common::gvdb::values(b) else { return out };
    let endian = if swap { zvariant::BE } else { zvariant::LE };
    for (name, bytes) in items {
        let ctxt = zvariant::serialized::Context::new_gvariant(endian, 0);
        let data = zvariant::serialized::Data::new(bytes, ctxt);
        let Ok((v, _)) = data.deserialize::<Value>() else { continue };
        let v = match v { Value::Value(inner) => *inner, other => other };
        if let Ok(owned) = v.try_to_owned() { out.insert(name, owned); }
    }
    out
}
