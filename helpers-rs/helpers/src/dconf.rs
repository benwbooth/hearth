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

fn u32_at(b: &[u8], off: usize, swap: bool) -> Option<u32> {
    let w: [u8; 4] = b.get(off..off + 4)?.try_into().ok()?;
    Some(if swap { u32::from_be_bytes(w) } else { u32::from_le_bytes(w) })
}

fn u16_at(b: &[u8], off: usize, swap: bool) -> Option<u16> {
    let w: [u8; 2] = b.get(off..off + 2)?.try_into().ok()?;
    Some(if swap { u16::from_be_bytes(w) } else { u16::from_le_bytes(w) })
}

/// The values ('v' items) of a GVDB file's root hash table, by full name
/// (glib's gvdb-format.h: header, then the table's bloom filter, buckets
/// and 24-byte items; names are relative to their parent item).
fn gvdb_values(b: &[u8]) -> HashMap<String, OwnedValue> {
    let mut out = HashMap::new();
    let swap = match b.get(0..8) {
        Some(b"GVariant") => false,
        Some(b"raVGtnai") => true,
        _ => return out,
    };
    let (Some(start), Some(end)) = (u32_at(b, 16, swap), u32_at(b, 20, swap)) else { return out };
    let (start, end) = (start as usize, end as usize);
    if end > b.len() || start + 8 > end { return out; }
    let n_bloom = (u32_at(b, start, swap).unwrap_or(0) & ((1 << 27) - 1)) as usize;
    let n_buckets = u32_at(b, start + 4, swap).unwrap_or(0) as usize;
    let items = start + 8 + 4 * n_bloom + 4 * n_buckets;
    if items > end { return out; }
    let n = (end - items) / 24;
    struct Item { parent: u32, name: String, kind: u8, vs: usize, ve: usize }
    let mut list = Vec::with_capacity(n);
    for i in 0..n {
        let o = items + i * 24;
        let parent = u32_at(b, o + 4, swap).unwrap_or(u32::MAX);
        let ks = u32_at(b, o + 8, swap).unwrap_or(0) as usize;
        let kl = u16_at(b, o + 12, swap).unwrap_or(0) as usize;
        let name = b.get(ks..ks + kl).map(|s| String::from_utf8_lossy(s).into_owned()).unwrap_or_default();
        let kind = b.get(o + 14).copied().unwrap_or(0);
        let vs = u32_at(b, o + 16, swap).unwrap_or(0) as usize;
        let ve = u32_at(b, o + 20, swap).unwrap_or(0) as usize;
        list.push(Item { parent, name, kind, vs, ve });
    }
    let full = |mut i: usize| -> String {
        let mut parts = Vec::new();
        for _ in 0..64 {
            parts.push(list[i].name.as_str());
            let p = list[i].parent as usize;
            if list[i].parent == u32::MAX || p >= list.len() { break; }
            i = p;
        }
        parts.reverse();
        parts.concat()
    };
    let endian = if swap { zvariant::BE } else { zvariant::LE };
    for (i, it) in list.iter().enumerate() {
        if it.kind != b'v' || it.ve > b.len() || it.vs > it.ve { continue; }
        let ctxt = zvariant::serialized::Context::new_gvariant(endian, 0);
        let data = zvariant::serialized::Data::new(&b[it.vs..it.ve], ctxt);
        let Ok((v, _)) = data.deserialize::<Value>() else { continue };
        let v = match v { Value::Value(inner) => *inner, other => other };
        if let Ok(owned) = v.try_to_owned() { out.insert(full(i), owned); }
    }
    out
}
