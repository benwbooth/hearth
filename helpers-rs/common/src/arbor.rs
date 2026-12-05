//! arbor's IPC socket ($ARBOR_SOCKET) in process, instead of `arbor msg`
//! (CLAUDE.md: no external tools): one JSON request line, one reply line.

use serde_json::Value;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::time::Duration;

/// Sends `request` (`json!("Windows")`, `json!({"Action": {...}})`) and
/// returns the reply's payload: `{"Ok": {"Windows": [...]}}` -> `[...]`,
/// `{"Ok": "Handled"}` -> `"Handled"`; Err(message) for `{"Err": ...}`.
pub fn request(request: &Value, timeout: Duration) -> Result<Value, String> {
    let path = crate::env("ARBOR_SOCKET").or_else(|| crate::env("NIRI_SOCKET")).ok_or("ARBOR_SOCKET isn't set")?;
    let mut s = UnixStream::connect(&path).map_err(|e| format!("{path}: {e}"))?;
    let _ = s.set_read_timeout(Some(timeout));
    let _ = s.set_write_timeout(Some(timeout));
    let mut line = serde_json::to_string(request).map_err(|e| e.to_string())?;
    line.push('\n');
    s.write_all(line.as_bytes()).map_err(|e| e.to_string())?;
    let _ = s.flush();
    let mut reply = String::new();
    BufReader::new(&s).read_line(&mut reply).map_err(|e| e.to_string())?;
    let v: Value = serde_json::from_str(&reply).map_err(|e| format!("arbor's reply: {e}"))?;
    if let Some(err) = v.get("Err") { return Err(err.as_str().map(String::from).unwrap_or_else(|| err.to_string())); }
    match v.get("Ok") {
        Some(Value::Object(m)) if m.len() == 1 => Ok(m.values().next().cloned().unwrap_or(Value::Null)),
        Some(other) => Ok(other.clone()),
        None => Err(format!("arbor's reply: {reply}")),
    }
}

/// An action (`"FocusWindow", json!({"id": 3})`).
pub fn action(name: &str, args: Value) -> Result<(), String> {
    let mut a = serde_json::Map::new();
    a.insert(name.into(), args);
    request(&serde_json::json!({"Action": a}), Duration::from_secs(5)).map(|_| ())
}

/// An action written as `arbor msg action` takes it (`["click-window",
/// "--id", "3", "--x", "10", "--geometry"]`), sent over the socket: the name
/// in CamelCase, `--key value` as fields (numbers and true/false typed), a
/// flag with no value as true.
pub fn action_args(args: &[&str]) -> Result<(), String> {
    let (name, rest) = args.split_first().ok_or("no action")?;
    let camel: String = name.split('-').map(|w| {
        let mut c = w.chars();
        c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
    }).collect();
    let mut fields = serde_json::Map::new();
    let mut i = 0;
    while i < rest.len() {
        let Some(key) = rest[i].strip_prefix("--") else { i += 1; continue };
        let key = key.replace('-', "_");
        let next = rest.get(i + 1).filter(|v| !v.starts_with("--"));
        let value = match next {
            None => Value::Bool(true),
            Some(v) => {
                i += 1;
                match *v {
                    "true" => Value::Bool(true),
                    "false" => Value::Bool(false),
                    _ if key != "keys" && v.parse::<i64>().is_ok() => Value::from(v.parse::<i64>().unwrap()),
                    _ if key != "keys" && v.parse::<f64>().is_ok() => Value::from(v.parse::<f64>().unwrap()),
                    _ => Value::String(v.to_string()),
                }
            }
        };
        fields.insert(key, value);
        i += 1;
    }
    action(&camel, Value::Object(fields))
}
