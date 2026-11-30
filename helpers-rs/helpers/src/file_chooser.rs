//! hearth-file-chooser: ask the desktop's file chooser (the
//! xdg-desktop-portal FileChooser, which arbor routes to grove) for a file,
//! and print the chosen path.
//!
//!     hearth-file-chooser save --title T [--name N] [--folder DIR]
//!                              [--filter "PNG image:*.png" ...]
//!     hearth-file-chooser open --title T [--folder DIR] [--filter ...]
//!
//! Prints one JSON line: {"path": "/chosen/file", "filter": "PNG image"} or
//! {"cancelled": true} ({"error": "..."} and exit 1 when the portal can't be
//! asked). Run from QML with Process (never on the UI thread): Qt's own
//! FileDialog falls back to its unthemed built-in dialog when Qt has no
//! platform theme with native dialogs, which is the case for hearth.

use hearth_common::{bus, emit, json, Value};
use std::collections::HashMap;
use zbus::zvariant::{OwnedValue, Value as V};

const USAGE: &str = "usage: hearth-file-chooser [-h] [--title TITLE] [--name NAME] [--folder FOLDER] [--filter FILTER] {save,open}";

#[derive(Debug, Default, PartialEq)]
struct Args {
    mode: String,
    title: String,
    name: String,
    folder: String,
    filters: Vec<String>,
}

/// argparse's rules for these options: `--opt V` or `--opt=V`, a unique
/// prefix of an option name works too; bad usage exits 2.
fn parse_args(argv: &[String]) -> Result<Args, String> {
    let mut a = Args::default();
    let mut mode = None;
    let names = ["--title", "--name", "--folder", "--filter"];
    let mut i = 0;
    while i < argv.len() {
        let arg = &argv[i];
        if arg.starts_with("--") && arg.len() > 2 {
            let (key, inline) = match arg.split_once('=') {
                Some((k, v)) => (k, Some(v.to_owned())),
                None => (arg.as_str(), None),
            };
            let hits: Vec<&str> = names.iter().copied().filter(|n| *n == key || n.starts_with(key)).collect();
            let opt = match hits.as_slice() {
                [one] => *one,
                _ if names.contains(&key) => key,
                [] => return Err(format!("unrecognized arguments: {arg}")),
                _ => return Err(format!("ambiguous option: {key} could match {}", hits.join(", "))),
            };
            let val = match inline {
                Some(v) => v,
                None => {
                    i += 1;
                    match argv.get(i) {
                        Some(v) if !(v.starts_with('-') && v.len() > 1) => v.clone(),
                        _ => return Err(format!("argument {opt}: expected one argument")),
                    }
                }
            };
            match opt {
                "--title" => a.title = val,
                "--name" => a.name = val,
                "--folder" => a.folder = val,
                _ => a.filters.push(val),
            }
        } else if mode.is_none() && arg != "--" {
            if arg != "save" && arg != "open" {
                return Err(format!("argument mode: invalid choice: '{arg}' (choose from 'save', 'open')"));
            }
            mode = Some(arg.clone());
        } else if arg != "--" {
            return Err(format!("unrecognized arguments: {arg}"));
        }
        i += 1;
    }
    a.mode = mode.ok_or("the following arguments are required: mode")?;
    Ok(a)
}

type Filter = (String, Vec<(u32, String)>);

/// "Label:*.ext;*.ext2" -> ("Label", [(0, "*.ext"), (0, "*.ext2")]); none
/// without patterns.
fn parse_filter(f: &str) -> Option<Filter> {
    let (label, pats) = f.split_once(':').unwrap_or((f, ""));
    let globs: Vec<(u32, String)> = pats.split(';').map(str::trim).filter(|p| !p.is_empty())
        .map(|p| (0u32, p.to_owned())).collect();
    (!globs.is_empty()).then(|| (label.to_owned(), globs))
}

/// The portal call's options (a{sv}).
fn options(a: &Args, token: &str) -> HashMap<&'static str, V<'static>> {
    let mut o: HashMap<&'static str, V<'static>> = HashMap::new();
    o.insert("handle_token", V::from(token.to_owned()));
    o.insert("modal", V::from(true));
    let filters: Vec<Filter> = a.filters.iter().filter_map(|f| parse_filter(f)).collect();
    if let Some(first) = filters.first() {
        o.insert("current_filter", V::from(first.clone()));
        o.insert("filters", V::from(filters));
    }
    if !a.folder.is_empty() && std::path::Path::new(&a.folder).is_dir() {
        let mut bytes = a.folder.as_bytes().to_vec();
        bytes.push(0);
        o.insert("current_folder", V::from(bytes));
    }
    if a.mode == "save" && !a.name.is_empty() {
        o.insert("current_name", V::from(a.name.clone()));
    }
    o
}

/// The Response signal's (code, results) as what we print.
fn result(code: u32, results: &HashMap<String, OwnedValue>) -> Value {
    let uris: Vec<String> = results.get("uris")
        .and_then(|v| Vec::<String>::try_from(v.clone()).ok()).unwrap_or_default();
    if code != 0 || uris.is_empty() {
        return json!({"cancelled": true});
    }
    let mut out = json!({"path": uri_path(&uris[0])});
    if let Some(cf) = results.get("current_filter") {
        if let Ok((label, _)) = <(String, Vec<(u32, String)>)>::try_from(cf.clone()) {
            out["filter"] = Value::from(label);
        }
    }
    out
}

/// Python's `unquote(urlparse(uri).path)`.
fn uri_path(uri: &str) -> String {
    let rest = match uri.find(':') {
        Some(i) if uri[..i].chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c)) && i > 0 => &uri[i + 1..],
        _ => uri,
    };
    let rest = match rest.strip_prefix("//") {
        Some(r) => &r[r.find('/').unwrap_or(r.len())..],
        None => rest,
    };
    let path = &rest[..rest.find(['?', '#']).unwrap_or(rest.len())];
    percent_decode(path)
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(n) = u8::from_str_radix(std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or("zz"), 16) {
                out.push(n);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn token() -> String {
    let mut bytes = [0u8; 6];
    if let Ok(mut f) = std::fs::File::open("/dev/urandom") {
        use std::io::Read;
        let _ = f.read_exact(&mut bytes);
    }
    let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    format!("hearth{hex}")
}

pub fn main(args: Vec<String>) -> anyhow::Result<i32> {
    let a = match parse_args(&args[1..]) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{USAGE}\nhearth-file-chooser: error: {e}");
            return Ok(2);
        }
    };
    let conn = bus::session()?;
    let token = token();
    let sender = conn.unique_name().map(|n| n.as_str()[1..].replace('.', "_")).unwrap_or_default();
    let handle = format!("/org/freedesktop/portal/desktop/request/{sender}/{token}");
    let rule = zbus::MatchRule::builder().msg_type(zbus::message::Type::Signal)
        .interface("org.freedesktop.portal.Request")?.member("Response")?
        .path(handle.as_str())?.build();
    let mut responses = zbus::blocking::MessageIterator::for_match_rule(rule, &conn, Some(8))?;

    let method = if a.mode == "save" { "SaveFile" } else { "OpenFile" };
    let call = conn.call_method(Some("org.freedesktop.portal.Desktop"), "/org/freedesktop/portal/desktop",
        Some("org.freedesktop.portal.FileChooser"), method, &("", a.title.as_str(), options(&a, &token)));
    if let Err(e) = call {
        emit(&json!({"error": error_text(&e)}));
        return Ok(1);
    }
    let mut out = json!({"cancelled": true});
    for msg in responses.by_ref() {
        let Ok(msg) = msg else { continue };
        if let Ok((code, results)) = msg.body().deserialize::<(u32, HashMap<String, OwnedValue>)>() {
            out = result(code, &results);
        }
        break;
    }
    emit(&out);
    Ok(0)
}

/// Like dbus-python's str(DBusException): "org.x.Error.Name: message".
fn error_text(e: &zbus::Error) -> String {
    match e {
        zbus::Error::MethodError(name, Some(msg), _) => format!("{name}: {msg}"),
        zbus::Error::MethodError(name, None, _) => name.to_string(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> { v.iter().map(|x| x.to_string()).collect() }

    #[test]
    fn args_like_argparse() {
        let a = parse_args(&s(&["save", "--title", "Save Screenshot As", "--folder", "/tmp", "--name", "x.png",
            "--filter", "PNG image:*.png", "--filter=JPEG image:*.jpg;*.jpeg"])).unwrap();
        assert_eq!(a.mode, "save");
        assert_eq!(a.title, "Save Screenshot As");
        assert_eq!(a.filters, s(&["PNG image:*.png", "JPEG image:*.jpg;*.jpeg"]));
        assert_eq!(parse_args(&s(&["open", "--ti", "T"])).unwrap().title, "T");
        assert!(parse_args(&s(&["delete"])).is_err());
        assert!(parse_args(&s(&["--title", "x"])).is_err());
        assert!(parse_args(&s(&["open", "--title"])).is_err());
    }

    #[test]
    fn filters() {
        assert_eq!(parse_filter("JPEG image:*.jpg; *.jpeg ;"),
            Some(("JPEG image".into(), vec![(0, "*.jpg".into()), (0, "*.jpeg".into())])));
        assert_eq!(parse_filter("No patterns:"), None);
        assert_eq!(parse_filter("bare"), None);
    }

    #[test]
    fn request_options() {
        let a = Args { mode: "save".into(), title: "T".into(), name: "shot.png".into(), folder: "/".into(),
            filters: s(&["PNG image:*.png", "WebP image:*.webp"]) };
        let o = options(&a, "hearthabc");
        assert_eq!(o["handle_token"], V::from("hearthabc"));
        assert_eq!(o["modal"], V::from(true));
        assert_eq!(o["current_name"], V::from("shot.png"));
        assert_eq!(o["current_folder"], V::from(b"/\0".to_vec()));
        assert_eq!(o["filters"].value_signature().to_string(), "a(sa(us))");
        assert_eq!(o["current_filter"].value_signature().to_string(), "(sa(us))");
        let open = Args { mode: "open".into(), name: "x".into(), folder: "/nonexistent-dir".into(), ..Default::default() };
        let o = options(&open, "t");
        assert!(!o.contains_key("current_name") && !o.contains_key("current_folder") && !o.contains_key("filters"));
    }

    #[test]
    fn responses() {
        let mut r: HashMap<String, OwnedValue> = HashMap::new();
        r.insert("uris".into(), OwnedValue::try_from(V::from(vec!["file:///home/b/My%20Shot.png".to_owned()])).unwrap());
        let cf: Filter = ("PNG image".into(), vec![(0, "*.png".into())]);
        r.insert("current_filter".into(), OwnedValue::try_from(V::from(cf)).unwrap());
        assert_eq!(serde_json::to_string(&result(0, &r)).unwrap(), r#"{"path":"/home/b/My Shot.png","filter":"PNG image"}"#);
        assert_eq!(result(1, &r), json!({"cancelled": true}));
        assert_eq!(result(0, &HashMap::new()), json!({"cancelled": true}));
    }

    #[test]
    fn uris() {
        assert_eq!(uri_path("file:///a/b%C3%A9.png"), "/a/bé.png");
        assert_eq!(uri_path("file://host/x?y#z"), "/x");
        assert_eq!(uri_path("/plain/path"), "/plain/path");
        assert_eq!(uri_path("file:///100%"), "/100%");
    }
}
