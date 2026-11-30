//! hearth-badges: Unity LauncherEntry badge updates as JSON lines.
//!
//! Apps (Chrome, Thunderbird, Telegram, Electron apps, KDE apps...) broadcast
//! `com.canonical.Unity.LauncherEntry.Update(app_uri, properties)` on the
//! session bus to show unread counts and progress on their taskbar icon.
//! Quickshell has no generic DBus access, so this relays them to the shell
//! (services/Badges.qml) over stdout.
//!
//! Each line: {"app": "<desktop id>", "count": n, "countVisible": b,
//!             "progress": f, "progressVisible": b, "urgent": b}
//! (the app's whole state so far: an update may carry only some keys).

use hearth_common::{bus, emit, json, Value};
use std::collections::HashMap;
use std::time::Duration;
use zbus::zvariant::{OwnedValue, Value as V};

pub fn main(_args: Vec<String>) -> anyhow::Result<i32> {
    let conn = bus::session_timeout(Duration::from_secs(25))?;
    let rule = zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .interface("com.canonical.Unity.LauncherEntry")?
        .member("Update")?
        .build();
    let iter = zbus::blocking::MessageIterator::for_match_rule(rule, &conn, Some(256))?;
    let mut state: HashMap<String, Value> = HashMap::new();
    for msg in iter {
        let Ok(msg) = msg else { continue };
        let Ok((uri, props)) = msg.body().deserialize::<(String, HashMap<String, OwnedValue>)>() else {
            continue;
        };
        let props: Vec<(String, OwnedValue)> = props.into_iter().collect();
        if let Some(cur) = update(&mut state, &uri, &props) {
            emit(&cur);
        }
    }
    Ok(0)
}

/// "application://firefox.desktop" -> "firefox".
pub fn desktop_id(uri: &str) -> String {
    let s = uri.strip_prefix("application://").unwrap_or(uri);
    s.strip_suffix(".desktop").unwrap_or(s).to_owned()
}

/// Apply one Update to the app's state; the new state, or None when a value
/// doesn't convert (the Python helper dropped that update with an error).
fn update(state: &mut HashMap<String, Value>, uri: &str, props: &[(String, OwnedValue)]) -> Option<Value> {
    let app = desktop_id(uri);
    let cur = state.entry(app.clone()).or_insert_with(|| json!({
        "app": app, "count": 0, "countVisible": false,
        "progress": 0.0, "progressVisible": false, "urgent": false,
    }));
    let mut next = cur.clone();
    for (k, v) in props {
        let (name, val) = match k.as_str() {
            "count" => ("count", Value::from(as_int(v)?)),
            "count-visible" => ("countVisible", Value::from(as_bool(v))),
            "progress" => ("progress", Value::from(as_float(v)?)),
            "progress-visible" => ("progressVisible", Value::from(as_bool(v))),
            "urgent" => ("urgent", Value::from(as_bool(v))),
            _ => continue,
        };
        next[name] = val;
    }
    *cur = next.clone();
    Some(next)
}

fn inner<'a>(v: &'a V<'a>) -> &'a V<'a> {
    match v { V::Value(b) => inner(b), other => other }
}

fn num(v: &V) -> Option<f64> {
    Some(match inner(v) {
        V::U8(n) => *n as f64, V::Bool(b) => *b as u8 as f64,
        V::I16(n) => *n as f64, V::U16(n) => *n as f64,
        V::I32(n) => *n as f64, V::U32(n) => *n as f64,
        V::I64(n) => *n as f64, V::U64(n) => *n as f64,
        V::F64(n) => *n,
        V::Str(s) => s.trim().parse().ok()?,
        _ => return None,
    })
}

/// Python's int(): integers as they are, floats truncated, numeric strings parsed.
fn as_int(v: &V) -> Option<i64> {
    match inner(v) {
        V::I64(n) => Some(*n),
        V::U64(n) => Some(*n as i64),
        V::Str(s) => s.trim().parse().ok(),
        other => num(other).map(|f| f.trunc() as i64),
    }
}

fn as_float(v: &V) -> Option<f64> { num(v) }

/// Python's bool(): zero, empty strings and empty containers are false.
fn as_bool(v: &V) -> bool {
    match inner(v) {
        V::Str(s) => !s.is_empty(),
        V::Array(a) => !a.is_empty(),
        V::Dict(d) => d.iter().next().is_some(),
        other => num(other).map(|f| f != 0.0).unwrap_or(true),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ov(v: V<'static>) -> OwnedValue { OwnedValue::try_from(v).unwrap() }

    #[test]
    fn ids() {
        assert_eq!(desktop_id("application://org.telegram.desktop.desktop"), "org.telegram.desktop");
        assert_eq!(desktop_id("firefox"), "firefox");
    }

    #[test]
    fn merges_updates() {
        let mut st = HashMap::new();
        let a = update(&mut st, "application://chromium.desktop",
            &[("count".into(), ov(V::I64(3))), ("count-visible".into(), ov(V::Bool(true)))]).unwrap();
        assert_eq!(serde_json::to_string(&a).unwrap(),
            r#"{"app":"chromium","count":3,"countVisible":true,"progress":0.0,"progressVisible":false,"urgent":false}"#);
        let b = update(&mut st, "application://chromium.desktop",
            &[("progress".into(), ov(V::F64(0.5))), ("urgent".into(), ov(V::Bool(true))),
              ("other".into(), ov(V::I32(1)))]).unwrap();
        assert_eq!(b["count"], 3);
        assert_eq!(b["progress"], 0.5);
        assert_eq!(b["urgent"], true);
    }

    #[test]
    fn python_conversions() {
        assert_eq!(as_int(&V::F64(2.9)), Some(2));
        assert_eq!(as_int(&V::U32(7)), Some(7));
        assert!(!as_bool(&V::I32(0)));
        assert!(as_bool(&V::U8(2)));
        assert_eq!(as_float(&V::I64(1)), Some(1.0));
    }
}
