//! hearth-clipboard: hearth's clipboard history (shell/services/Clipboard.qml),
//! kept by cliphist in two databases: the history (trimmed to the last N
//! items) and the pinned items (never trimmed).
//!
//!   wl-paste --watch hearth-clipboard store   store the new clipboard
//!   hearth-clipboard list                     pinned, then history (TSV)
//!   hearth-clipboard copy  h|p ID [FMT]       put an item on the clipboard
//!   hearth-clipboard decode h|p ID            print an item's full content
//!   hearth-clipboard delete h|p ID
//!   hearth-clipboard pin ID | unpin ID        move between history and pins
//!   hearth-clipboard wipe                     clear the history (pins stay)
//!
//! Environment (set by Clipboard.qml): HEARTH_CLIP_DB, HEARTH_CLIP_PINS,
//! HEARTH_CLIP_THUMBS (image cache dir), HEARTH_CLIP_MAX (history size),
//! HEARTH_CLIP_SECRETS (1 = skip what password managers mark secret),
//! HEARTH_CLIP_IGNORE (app ids, one per line: skip copies made while one of
//! them is focused), HEARTH_CLIP_PRIMARY (1 = this watcher is the selection).

use hearth_common::env;
use regex::Regex;
use std::collections::HashSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const USAGE: &str = "hearth's clipboard history (shell/services/Clipboard.qml), kept by
cliphist in two databases: the history (trimmed to the last N items) and
the pinned items (never trimmed).

  wl-paste --watch hearth-clipboard store   store the new clipboard
  hearth-clipboard list                     pinned, then history (TSV)
  hearth-clipboard copy  h|p ID [FMT]       put an item on the clipboard
  hearth-clipboard decode h|p ID            print an item's full content
  hearth-clipboard delete h|p ID
  hearth-clipboard pin ID | unpin ID        move between history and pins
  hearth-clipboard wipe                     clear the history (pins stay)

Environment (set by Clipboard.qml): HEARTH_CLIP_DB, HEARTH_CLIP_PINS,
HEARTH_CLIP_THUMBS (image cache dir), HEARTH_CLIP_MAX (history size),
HEARTH_CLIP_SECRETS (1 = skip what password managers mark secret),
HEARTH_CLIP_IGNORE (app ids, one per line: skip copies made while one of
them is focused), HEARTH_CLIP_PRIMARY (1 = this watcher is the selection).
";

struct Dbs { hist: PathBuf, pins: PathBuf, thumbs: PathBuf }

impl Dbs {
    fn of(&self, kind: &str) -> &Path { if kind == "p" { &self.pins } else { &self.hist } }
}

/// cliphist on one database. -config-path /dev/null: never pick up
/// ~/.config/cliphist/config.
fn ch(db: &Path, args: &[&str]) -> Command {
    let mut c = Command::new("cliphist");
    c.arg("-config-path").arg("/dev/null").arg("-db-path").arg(db).args(args);
    c
}

/// bash's `${N}` under `set -u`: a missing argument ends the script.
fn arg<'a>(args: &'a [String], i: usize) -> &'a str {
    match args.get(i) {
        Some(a) => a,
        None => {
            eprintln!("hearth-clipboard: ${i}: unbound variable");
            std::process::exit(1)
        }
    }
}

fn required(name: &str) -> PathBuf {
    match env(name) {
        Some(v) => PathBuf::from(v),
        None => {
            eprintln!("hearth-clipboard: {name}: parameter null or not set");
            std::process::exit(1)
        }
    }
}

fn code(st: std::io::Result<std::process::ExitStatus>) -> i32 {
    match st {
        Ok(s) => s.code().unwrap_or(1),
        Err(_) => 127,
    }
}

/// The app with the keyboard focus (arbor's or Hyprland's id), or "".
fn focused_app() -> String {
    let (cmd, args, key): (&str, &[&str], &str) = if env("ARBOR_SOCKET").is_some() || env("NIRI_SOCKET").is_some() {
        ("arbor", &["msg", "--json", "focused-window"], "app_id")
    } else if env("HYPRLAND_INSTANCE_SIGNATURE").is_some() {
        ("hyprctl", &["activewindow", "-j"], "class")
    } else {
        return String::new();
    };
    let Ok(out) = Command::new(cmd).args(args).stdin(Stdio::null()).stderr(Stdio::null()).output() else {
        return String::new();
    };
    app_of(&out.stdout, key)
}

/// jq -r '.KEY // empty'
fn app_of(json: &[u8], key: &str) -> String {
    match serde_json::from_slice::<serde_json::Value>(json) {
        Ok(serde_json::Value::Object(m)) => match m.get(key) {
            Some(serde_json::Value::String(s)) => s.clone(),
            Some(serde_json::Value::Null) | Some(serde_json::Value::Bool(false)) | None => String::new(),
            Some(v) => v.to_string(),
        },
        _ => String::new(),
    }
}

/// grep -qixF: a line of `list` equal to `app`, ignoring case.
fn ignored(list: &str, app: &str) -> bool {
    let app = app.to_lowercase();
    list.lines().any(|l| l.to_lowercase() == app)
}

fn drain_stdin() {
    let _ = std::io::copy(&mut std::io::stdin().lock(), &mut std::io::sink());
}

/// The thumbnail's extension of an image item's preview
/// ("[[ binary data 12 KiB png 640x480 ]]").
fn image_ext(preview: &str) -> Option<String> {
    static RE: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(||
        Regex::new(r"^\[\[ binary data .* ([a-z]+) [0-9]+x[0-9]+ \]\]$").unwrap());
    RE.captures(preview).map(|c| c[1].to_string())
}

/// Decode item `id` and write a thumbnail of it to `dest`: vips shrinks it
/// to fit 480x480; without vips (or if it fails) the picture itself.
fn make_thumb(db: &Path, id: &str, ext: &str, dest: &Path) {
    let full = dest.with_extension(format!("full.{ext}"));
    let Ok(f) = std::fs::File::create(&full) else { return };
    let _ = ch(db, &["decode", id]).stdin(Stdio::null()).stdout(f).stderr(Stdio::null()).status();
    let part = dest.with_extension("part.png");
    let ok = Command::new("vips")
        .arg("thumbnail").arg(&full).arg(&part).arg("480").args(["--height", "480"])
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
        .status().map(|s| s.success()).unwrap_or(false);
    if ok && std::fs::rename(&part, dest).is_ok() {
        let _ = std::fs::remove_file(&full);
    } else {
        let _ = std::fs::remove_file(&part);
        let _ = std::fs::rename(&full, dest);
    }
}

/// `rm -f "$thumbs/PREFIX"*SUFFIX` (bash's glob: no hidden files).
fn rm_glob(dir: &Path, prefix: &str) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let n = e.file_name().to_string_lossy().into_owned();
        if n.starts_with(prefix) && !n.starts_with('.') { let _ = std::fs::remove_file(e.path()); }
    }
}

/// `A | B`: B's exit code.
fn pipe(mut a: Command, mut b: Command) -> i32 {
    let Ok(mut first) = a.stdout(Stdio::piped()).stdin(Stdio::null()).spawn() else {
        // (bash still runs B, with nothing on its stdin)
        return code(b.stdin(Stdio::null()).status());
    };
    let out = first.stdout.take().unwrap();
    let st = b.stdin(Stdio::from(out)).status();
    let _ = first.wait();
    code(st)
}

/// `printf '%s\t\n' ID | cliphist delete`
fn delete(db: &Path, id: &str) -> i32 {
    let Ok(mut c) = ch(db, &["delete"]).stdin(Stdio::piped()).spawn() else { return 127 };
    if let Some(mut i) = c.stdin.take() { let _ = write!(i, "{id}\t\n"); }
    code(c.wait())
}

pub fn main(args: Vec<String>) -> anyhow::Result<i32> {
    let dbs = Dbs {
        hist: required("HEARTH_CLIP_DB"),
        pins: required("HEARTH_CLIP_PINS"),
        thumbs: env("HEARTH_CLIP_THUMBS").map(PathBuf::from)
            .unwrap_or_else(|| hearth_common::cache_home().join("hearth/clipboard-thumbs")),
    };
    for d in [dbs.hist.parent(), dbs.pins.parent(), Some(dbs.thumbs.as_path())].into_iter().flatten() {
        if !d.as_os_str().is_empty() { let _ = std::fs::create_dir_all(d); }
    }
    let max = env("HEARTH_CLIP_MAX").unwrap_or_else(|| "100".into());
    match args.get(1).map(String::as_str).unwrap_or("") {
        "store" => {
            let mut state = env("CLIPBOARD_STATE").unwrap_or_else(|| "data".into());
            let primary = std::env::var("HEARTH_CLIP_PRIMARY").map(|v| v == "1").unwrap_or(false);
            // wl-paste says "sensitive" for x-kde-passwordManagerHint (KeePassXC,
            // KDE apps); also look ourselves in case an older wl-paste doesn't.
            if state == "data" {
                let mut c = Command::new("wl-paste");
                if primary { c.arg("--primary"); }
                c.arg("--list-types").stdin(Stdio::null()).stderr(Stdio::null());
                if let Ok(o) = c.output() {
                    if String::from_utf8_lossy(&o.stdout).lines().any(|l| l == "x-kde-passwordManagerHint") {
                        state = "sensitive".into();
                    }
                }
            }
            // "clear"/"nil" (cleared or empty clipboard) keep the history as it is:
            // cliphist would delete the newest item, which isn't the secret it
            // never stored.
            match state.as_str() {
                "data" => {}
                "sensitive" => {
                    if std::env::var("HEARTH_CLIP_SECRETS").map(|v| v.is_empty() || v == "1").unwrap_or(true) {
                        drain_stdin();
                        return Ok(0);
                    }
                }
                _ => { drain_stdin(); return Ok(0); }
            }
            if let Some(list) = env("HEARTH_CLIP_IGNORE") {
                let app = focused_app();
                if !app.is_empty() && ignored(&list, &app) {
                    drain_stdin();
                    return Ok(0);
                }
            }
            let _ = ch(&dbs.hist, &["-max-items", &max, "store"]).env("CLIPBOARD_STATE", "data").status();
            println!("stored");
            Ok(0)
        }
        "list" => {
            // kind \t id \t preview \t thumbnail (images only)
            let mut keep: HashSet<String> = HashSet::new();
            let stdout = std::io::stdout();
            let mut out = stdout.lock();
            for kind in ["p", "h"] {
                let db = dbs.of(kind);
                if !db.exists() { continue; }
                let Ok(o) = ch(db, &["-preview-width", "400", "list"]).stdin(Stdio::null()).stderr(Stdio::null()).output()
                else { continue };
                let text = String::from_utf8_lossy(&o.stdout);
                // (bash's `read` drops a last line without its newline)
                let complete = text.rfind('\n').map(|i| &text[..i]).unwrap_or("");
                if text.find('\n').is_none() { continue; }
                for line in complete.split('\n') {
                    // IFS=$'\t' read -r id prev: tabs around the fields go.
                    let line = line.trim_matches('\t');
                    let (id, prev) = match line.split_once('\t') {
                        Some((i, p)) => (i, p.trim_start_matches('\t')),
                        None => (line, ""),
                    };
                    let mut thumb = String::new();
                    if let Some(ext) = image_ext(prev) {
                        // A real thumbnail (at most 480 px), not the picture
                        // itself: a row decoding a full 5120x2160 screenshot
                        // (~44 MB each, again every time it scrolled back
                        // into view) stalled scrolling for seconds.
                        let name = format!("{kind}-{id}.t.png");
                        let path = dbs.thumbs.join(&name);
                        if std::fs::metadata(&path).map(|m| m.len() == 0).unwrap_or(true) {
                            make_thumb(db, id, &ext, &path);
                        }
                        thumb = path.to_string_lossy().into_owned();
                        keep.insert(name);
                    }
                    let _ = writeln!(out, "{kind}\t{id}\t{prev}\t{thumb}");
                }
            }
            let _ = out.flush();
            // Drop thumbnails of items that are gone.
            if let Ok(rd) = std::fs::read_dir(&dbs.thumbs) {
                for e in rd.flatten() {
                    let n = e.file_name().to_string_lossy().into_owned();
                    if n.starts_with('.') || keep.contains(&n) { continue; }
                    let _ = std::fs::remove_file(e.path());
                }
            }
            Ok(0)
        }
        "copy" => {
            let db = dbs.of(arg(&args, 2)).to_path_buf();
            // (bash: a missing ID fails only the pipe's first half; wl-copy
            // still runs, with nothing)
            let id = args.get(3).cloned();
            if id.is_none() { eprintln!("hearth-clipboard: $3: unbound variable"); }
            let mut wl = Command::new("wl-copy");
            if let Some(fmt) = args.get(4).filter(|f| !f.is_empty()) { wl.arg("--type").arg(format!("image/{fmt}")); }
            wl.stdout(Stdio::null()).stderr(Stdio::null());
            match id {
                Some(id) => Ok(pipe(ch(&db, &["decode", &id]), wl)),
                None => Ok(code(wl.stdin(Stdio::null()).status())),
            }
        }
        "decode" => {
            let db = dbs.of(arg(&args, 2)).to_path_buf();
            Ok(code(ch(&db, &["decode", arg(&args, 3)]).status()))
        }
        "delete" => {
            let kind = arg(&args, 2);
            let id = arg(&args, 3);
            delete(dbs.of(kind), id);
            rm_glob(&dbs.thumbs, &format!("{kind}-{id}."));
            Ok(0)
        }
        sub @ ("pin" | "unpin") => {
            let id = arg(&args, 2);
            let (from, to, kind, max) = if sub == "pin" {
                (&dbs.hist, &dbs.pins, "h", "100000".to_string())
            } else {
                (&dbs.pins, &dbs.hist, "p", max)
            };
            let mut store = ch(to, &["-max-items", &max, "store"]);
            store.env("CLIPBOARD_STATE", "data");
            if pipe(ch(from, &["decode", id]), store) == 0 {
                delete(from, id);
            }
            rm_glob(&dbs.thumbs, &format!("{kind}-{id}."));
            Ok(0)
        }
        "wipe" => {
            if dbs.hist.exists() { let _ = ch(&dbs.hist, &["wipe"]).status(); }
            rm_glob(&dbs.thumbs, "h-");
            Ok(0)
        }
        _ => {
            eprint!("{USAGE}");
            Ok(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn previews() {
        assert_eq!(image_ext("[[ binary data 12 KiB png 640x480 ]]").as_deref(), Some("png"));
        assert_eq!(image_ext("[[ binary data 1.2 MiB jpeg 10x20 ]]").as_deref(), Some("jpeg"));
        assert_eq!(image_ext("hello [[ binary data 1 KiB png 1x1 ]]"), None);
        assert_eq!(image_ext("some text"), None);
    }
    #[test]
    fn ignore_list() {
        assert!(ignored("org.keepassxc.KeePassXC\nbitwarden", "BITWARDEN"));
        assert!(!ignored("org.keepassxc.KeePassXC", "keepassxc"));
        assert_eq!(app_of(br#"{"app_id": "brave"}"#, "app_id"), "brave");
        assert_eq!(app_of(br#"{"app_id": null}"#, "app_id"), "");
        assert_eq!(app_of(b"null", "app_id"), "");
    }
}
