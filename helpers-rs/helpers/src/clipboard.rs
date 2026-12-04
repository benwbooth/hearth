//! hearth-clipboard: hearth's clipboard history (shell/services/Clipboard.qml),
//! all in process (CLAUDE.md: no wl-paste, wl-copy, cliphist): the watcher
//! speaks wlr-data-control itself, copies go through wl-clipboard-rs, and the
//! items live in two stores of our own: the history (trimmed to the last N)
//! and the pinned items (never trimmed).
//!
//!   hearth-clipboard watch [--primary] [--text-only]   record each new clipboard
//!                                       (or selection); prints "stored" each time
//!   hearth-clipboard list               pinned, then history (TSV)
//!   hearth-clipboard copy  h|p ID       put an item on the clipboard
//!   hearth-clipboard copy-text [--sensitive] TEXT|-   put text (or stdin) on the clipboard
//!   hearth-clipboard copy-file PATH [MIME]   put a file's bytes on the clipboard (image/png)
//!   hearth-clipboard copy-uri PATH...   put files on the clipboard (text/uri-list)
//!   hearth-clipboard paste [--primary]  print the clipboard's (or selection's) text
//!   hearth-clipboard decode h|p ID      print an item's full content
//!   hearth-clipboard delete h|p ID
//!   hearth-clipboard pin ID | unpin ID  move between history and pins
//!   hearth-clipboard wipe               clear the history (pins stay)
//!
//! Environment (set by Clipboard.qml): HEARTH_CLIP_DB, HEARTH_CLIP_PINS (each
//! store is the folder <path>.d; an old cliphist database at <path> is
//! imported once), HEARTH_CLIP_THUMBS (image cache dir), HEARTH_CLIP_MAX
//! (history size), HEARTH_CLIP_SECRETS (1 = skip what password managers mark
//! secret), HEARTH_CLIP_IGNORE (app ids, one per line: skip copies made while
//! one of them is focused).

use hearth_common::env;
use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::os::fd::{AsFd, FromRawFd, OwnedFd};
use std::path::{Path, PathBuf};
use std::time::Duration;

use wayland_client::protocol::{wl_registry, wl_seat};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle, event_created_child};
use wayland_protocols_wlr::data_control::v1::client::{
    zwlr_data_control_device_v1::{self as device, ZwlrDataControlDeviceV1},
    zwlr_data_control_manager_v1::ZwlrDataControlManagerV1,
    zwlr_data_control_offer_v1::{self as offer, ZwlrDataControlOfferV1},
};

const USAGE: &str = "usage: hearth-clipboard watch [--primary] [--text-only] | list | copy h|p ID |
  copy-text TEXT | copy-uri PATH... | paste [--primary] | decode h|p ID | delete h|p ID |
  pin ID | unpin ID | wipe   (see helpers/src/clipboard.rs)
";

const TEXT_TYPES: &[&str] = &["text/plain;charset=utf-8", "UTF8_STRING", "text/plain", "STRING", "TEXT"];
const SECRET_HINT: &str = "x-kde-passwordManagerHint";

// ------------------------------------------------------------------ the stores

/// One store: <db>.d/ with an item per id (newest = highest): <id>.data and
/// <id>.json ({mime, preview, sha}).
struct Store { dir: PathBuf }

#[derive(serde::Serialize, serde::Deserialize, Clone)]
struct Meta { mime: String, preview: String, sha: String }

impl Store {
    fn new(db: &Path) -> Store {
        let dir = PathBuf::from(format!("{}.d", db.display()));
        let fresh = !dir.exists();
        let _ = std::fs::create_dir_all(&dir);
        let s = Store { dir };
        // A cliphist (bbolt) database from before: bring its items over once.
        if fresh && db.is_file() {
            if let Some(items) = bolt::read_bucket(db, b"b") {
                for (_, data) in items { let _ = s.add_item(&data, &sniff_mime(&data), usize::MAX, false); }
            }
        }
        s
    }

    fn ids(&self) -> Vec<u64> {
        let mut v: Vec<u64> = std::fs::read_dir(&self.dir).into_iter().flatten().flatten()
            .filter_map(|e| e.file_name().to_str()?.strip_suffix(".json")?.parse().ok()).collect();
        v.sort_unstable();
        v
    }
    fn data_path(&self, id: u64) -> PathBuf { self.dir.join(format!("{id}.data")) }
    fn meta(&self, id: u64) -> Option<Meta> {
        serde_json::from_slice(&std::fs::read(self.dir.join(format!("{id}.json"))).ok()?).ok()
    }
    fn data(&self, id: u64) -> Option<Vec<u8>> { std::fs::read(self.data_path(id)).ok() }
    fn remove(&self, id: u64) {
        let _ = std::fs::remove_file(self.dir.join(format!("{id}.json")));
        let _ = std::fs::remove_file(self.data_path(id));
    }

    /// Adds an item as the newest (an identical older one goes, as with
    /// cliphist) and keeps at most `max`. Returns its id.
    fn add(&self, data: &[u8], mime: &str, max: usize) -> std::io::Result<u64> { self.add_item(data, mime, max, true) }

    fn add_item(&self, data: &[u8], mime: &str, max: usize, dedup: bool) -> std::io::Result<u64> {
        let sha = sha1_hex(data);
        let ids = self.ids();
        if dedup {
            for &id in &ids {
                if self.meta(id).is_some_and(|m| m.sha == sha) { self.remove(id); }
            }
        }
        let id = ids.last().map_or(1, |l| l + 1);
        let tmp = self.dir.join(format!(".{id}.tmp"));
        std::fs::write(&tmp, data)?;
        std::fs::rename(&tmp, self.data_path(id))?;
        let preview = preview(data, mime, &self.data_path(id));
        let meta = serde_json::to_vec(&Meta { mime: mime.into(), preview, sha }).unwrap_or_default();
        std::fs::write(self.dir.join(format!("{id}.json")), meta)?;
        let ids = self.ids();
        if ids.len() > max {
            for &old in &ids[..ids.len() - max] { self.remove(old); }
        }
        Ok(id)
    }

    fn wipe(&self) { for id in self.ids() { self.remove(id); } }
}

fn sha1_hex(data: &[u8]) -> String {
    use sha1::Digest;
    sha1::Sha1::digest(data).iter().map(|b| format!("{b:02x}")).collect()
}

/// An image's type from its first bytes, else text.
fn sniff_mime(d: &[u8]) -> String {
    let m = if d.starts_with(b"\x89PNG\r\n\x1a\n") { "image/png" }
        else if d.starts_with(&[0xff, 0xd8, 0xff]) { "image/jpeg" }
        else if d.starts_with(b"GIF8") { "image/gif" }
        else if d.len() > 12 && &d[..4] == b"RIFF" && &d[8..12] == b"WEBP" { "image/webp" }
        else if d.starts_with(b"BM") { "image/bmp" }
        else { "text/plain;charset=utf-8" };
    m.into()
}

/// Sizes as cliphist showed them: "12 KiB", "4 MiB".
fn ibytes(n: usize) -> String {
    if n < 1024 { return format!("{n} B"); }
    let units = ["KiB", "MiB", "GiB", "TiB"];
    let mut v = n as f64 / 1024.0;
    let mut i = 0;
    while v >= 1024.0 && i < units.len() - 1 { v /= 1024.0; i += 1; }
    format!("{v:.0} {}", units[i])
}

/// The list line's preview, as cliphist made it: whitespace runs as one
/// space, at most 400 characters ("…" when cut); pictures as
/// "[[ binary data 12 KiB png 640x480 ]]".
fn preview(data: &[u8], mime: &str, file: &Path) -> String {
    if let Some(fmt) = mime.strip_prefix("image/") {
        let (w, h) = crate::vips::size(&file.to_string_lossy()).unwrap_or((0, 0));
        return format!("[[ binary data {} {fmt} {w}x{h} ]]", ibytes(data.len()));
    }
    let text = String::from_utf8_lossy(data);
    let one: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() > 400 { one.chars().take(399).collect::<String>() + "…" } else { one }
}

// ------------------------------------------------------------------ watching

/// The data-control client: the offers' types as they come, and the
/// selection waiting to be read.
#[derive(Default)]
struct Watch {
    primary: bool,
    types: HashMap<wayland_client::backend::ObjectId, Vec<String>>,
    pending: Option<Option<ZwlrDataControlOfferV1>>,
    finished: bool,
}

impl Dispatch<wl_registry::WlRegistry, wayland_client::globals::GlobalListContents> for Watch {
    fn event(_: &mut Self, _: &wl_registry::WlRegistry, _: wl_registry::Event,
             _: &wayland_client::globals::GlobalListContents, _: &Connection, _: &QueueHandle<Self>) {}
}
impl Dispatch<wl_seat::WlSeat, ()> for Watch {
    fn event(_: &mut Self, _: &wl_seat::WlSeat, _: wl_seat::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}
impl Dispatch<ZwlrDataControlManagerV1, ()> for Watch {
    fn event(_: &mut Self, _: &ZwlrDataControlManagerV1, _: <ZwlrDataControlManagerV1 as Proxy>::Event,
             _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}
impl Dispatch<ZwlrDataControlDeviceV1, ()> for Watch {
    fn event(st: &mut Self, _: &ZwlrDataControlDeviceV1, event: device::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match event {
            device::Event::DataOffer { id } => { st.types.insert(id.id(), Vec::new()); }
            device::Event::Selection { id } => {
                if st.primary { if let Some(o) = id { st.types.remove(&o.id()); o.destroy(); } } else { st.replace(id); }
            }
            device::Event::PrimarySelection { id } => {
                if st.primary { st.replace(id); } else if let Some(o) = id { st.types.remove(&o.id()); o.destroy(); }
            }
            device::Event::Finished => st.finished = true,
            _ => {}
        }
    }
    event_created_child!(Watch, ZwlrDataControlDeviceV1, [
        device::EVT_DATA_OFFER_OPCODE => (ZwlrDataControlOfferV1, ()),
    ]);
}
impl Dispatch<ZwlrDataControlOfferV1, ()> for Watch {
    fn event(st: &mut Self, o: &ZwlrDataControlOfferV1, event: offer::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let offer::Event::Offer { mime_type } = event { st.types.entry(o.id()).or_default().push(mime_type); }
    }
}

impl Watch {
    fn replace(&mut self, id: Option<ZwlrDataControlOfferV1>) {
        // A selection not read yet is superseded.
        if let Some(Some(old)) = self.pending.take() { self.types.remove(&old.id()); old.destroy(); }
        self.pending = Some(id);
    }
}

/// Reads what the source writes for `mime` (it may never close: 5 s at most).
fn receive(conn: &Connection, o: &ZwlrDataControlOfferV1, mime: &str) -> Option<Vec<u8>> {
    let mut fds = [0i32; 2];
    if unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC) } != 0 { return None; }
    let (r, w) = unsafe { (OwnedFd::from_raw_fd(fds[0]), OwnedFd::from_raw_fd(fds[1])) };
    o.receive(mime.to_string(), w.as_fd());
    drop(w);
    let _ = conn.flush();
    let mut file = std::fs::File::from(r);
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut buf = Vec::new();
        let ok = file.read_to_end(&mut buf).is_ok();
        let _ = tx.send(ok.then_some(buf));
    });
    rx.recv_timeout(Duration::from_secs(5)).ok().flatten()
}

/// The type to keep: text first (what wl-paste picked), then a picture.
fn pick(types: &[String], text_only: bool) -> Option<String> {
    if let Some(t) = TEXT_TYPES.iter().find(|t| types.iter().any(|x| x == *t)) { return Some(t.to_string()); }
    if text_only { return types.iter().find(|t| t.starts_with("text/plain")).cloned(); }
    for want in ["image/png", "image/jpeg", "image/webp", "image/gif", "image/bmp"] {
        if types.iter().any(|t| t == want) { return Some(want.into()); }
    }
    types.iter().find(|t| t.starts_with("text/plain")).cloned()
}

fn watch(hist: &Store, primary: bool, text_only: bool) -> anyhow::Result<i32> {
    let conn = Connection::connect_to_env()?;
    let (globals, mut queue) = wayland_client::globals::registry_queue_init::<Watch>(&conn)?;
    let qh = queue.handle();
    let seat: wl_seat::WlSeat = globals.bind(&qh, 1..=8, ())?;
    let mgr: ZwlrDataControlManagerV1 = globals.bind(&qh, if primary { 2..=2 } else { 1..=2 }, ())
        .map_err(|_| anyhow::anyhow!("the compositor has no wlr-data-control{}", if primary { " v2 (primary selection)" } else { "" }))?;
    let _device = mgr.get_data_device(&seat, &qh, ());
    let mut st = Watch { primary, ..Default::default() };
    let max: usize = env("HEARTH_CLIP_MAX").and_then(|m| m.parse().ok()).unwrap_or(100);
    let secrets = std::env::var("HEARTH_CLIP_SECRETS").map(|v| v.is_empty() || v == "1").unwrap_or(true);
    loop {
        queue.blocking_dispatch(&mut st)?;
        if st.finished { return Ok(0); }
        let Some(sel) = st.pending.take() else { continue };
        // (What was there when we started is stored too, as wl-paste --watch
        // did: the dedup makes that harmless.)
        // Cleared or empty: the history stays as it is.
        let Some(o) = sel else { continue };
        let types = st.types.remove(&o.id()).unwrap_or_default();
        let skip = (secrets && types.iter().any(|t| t == SECRET_HINT))
            || env("HEARTH_CLIP_IGNORE").is_some_and(|list| {
                let app = focused_app();
                !app.is_empty() && list.lines().any(|l| l.eq_ignore_ascii_case(&app))
            });
        let data = if skip { None } else { pick(&types, text_only).and_then(|m| receive(&conn, &o, &m).map(|d| (m, d))) };
        o.destroy();
        let Some((mime, data)) = data else { continue };
        if data.is_empty() || (mime.starts_with("text") && data.iter().all(|b| b.is_ascii_whitespace())) { continue; }
        if hist.add(&data, &mime, max).is_ok() {
            println!("stored");
            let _ = std::io::stdout().flush();
        }
    }
}

/// The app with the keyboard focus (arbor's or Hyprland's id), or "".
fn focused_app() -> String {
    if env("ARBOR_SOCKET").is_some() || env("NIRI_SOCKET").is_some() {
        return hearth_common::arbor::request(&serde_json::json!("FocusedWindow"), Duration::from_secs(2)).ok()
            .and_then(|w| w.get("app_id")?.as_str().map(String::from)).unwrap_or_default();
    }
    if env("HYPRLAND_INSTANCE_SIGNATURE").is_some() {
        // Hyprland only (hearth's own compositor is arbor).
        return std::process::Command::new("hyprctl").args(["activewindow", "-j"]).output().ok()
            .and_then(|o| serde_json::from_slice::<serde_json::Value>(&o.stdout).ok())
            .and_then(|v| v.get("class")?.as_str().map(String::from)).unwrap_or_default();
    }
    String::new()
}

// ------------------------------------------------------------------ copy/paste

fn wl_err(e: impl std::fmt::Display) -> anyhow::Error { anyhow::anyhow!("clipboard: {e}") }

/// Puts `data` on the clipboard as `mime` (text when it starts with
/// "text/plain"), `sensitive` adding KDE's password-manager hint (history
/// keepers, hearth's included, skip it). Like wl-copy: a child process,
/// detached, serves it until something else is copied; this returns once
/// the clipboard holds it. Call only while single-threaded (it forks).
fn copy_bytes(data: Vec<u8>, mime: &str, sensitive: bool) -> anyhow::Result<()> {
    use wl_clipboard_rs::copy::{MimeType, Options, Source};
    let ty = if mime.starts_with("text/plain") { MimeType::Text } else { MimeType::Specific(mime.into()) };
    let mut fds = [0i32; 2];
    if unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC) } != 0 { return Err(std::io::Error::last_os_error().into()); }
    let (r, w) = unsafe { (OwnedFd::from_raw_fd(fds[0]), OwnedFd::from_raw_fd(fds[1])) };
    match unsafe { libc::fork() } {
        -1 => Err(std::io::Error::last_os_error().into()),
        0 => {
            // The server: its own session, out of the way.
            drop(r);
            unsafe { libc::setsid(); }
            let _ = std::env::set_current_dir("/");
            let mut o = Options::new();
            o.foreground(true).sensitive(sensitive);
            let mut w = std::fs::File::from(w);
            match o.prepare_copy(Source::Bytes(data.into_boxed_slice()), ty) {
                Ok(prepared) => {
                    let _ = w.write_all(b"1");
                    drop(w);
                    // Quiet from now on: whoever started us may be gone.
                    let null = std::fs::OpenOptions::new().read(true).write(true).open("/dev/null");
                    if let Ok(n) = null { for fd in 0..3 { unsafe { libc::dup2(std::os::fd::AsRawFd::as_raw_fd(&n), fd); } } }
                    let _ = prepared.serve();
                    std::process::exit(0);
                }
                Err(e) => {
                    let _ = write!(w, "0{e}");
                    std::process::exit(1);
                }
            }
        }
        _ => {
            drop(w);
            let mut msg = String::new();
            let _ = std::fs::File::from(r).read_to_string(&mut msg);
            if msg.starts_with('1') { Ok(()) } else { Err(wl_err(msg.get(1..).unwrap_or("the clipboard server didn't start"))) }
        }
    }
}

/// Text on the clipboard through `hearth-clipboard copy-text` (our own
/// binary: it forks the server while single-threaded), for helpers that
/// run threads. The text goes over stdin, never the command line.
pub fn copy_text(text: &str, sensitive: bool) -> anyhow::Result<()> {
    let exe = std::env::current_exe()?;
    let mut c = std::process::Command::new(exe);
    c.args(["hearth-clipboard", "copy-text"]);
    if sensitive { c.arg("--sensitive"); }
    c.arg("-").stdin(std::process::Stdio::piped());
    let mut child = c.spawn()?;
    child.stdin.take().expect("piped").write_all(text.as_bytes())?;
    if child.wait()?.success() { Ok(()) } else { Err(anyhow::anyhow!("couldn't copy")) }
}

/// The clipboard's (or selection's) text, if it has any.
pub fn paste_text(primary: bool) -> Option<String> {
    use wl_clipboard_rs::paste::{ClipboardType, MimeType, Seat, get_contents};
    let ty = if primary { ClipboardType::Primary } else { ClipboardType::Regular };
    let (mut pipe, _) = match get_contents(ty, Seat::Unspecified, MimeType::Text) {
        Ok(p) => p,
        Err(e) => { if hearth_common::env("HEARTH_CLIP_DEBUG").is_some() { eprintln!("paste: {e}"); } return None; }
    };
    let mut buf = Vec::new();
    pipe.read_to_end(&mut buf).ok()?;
    Some(String::from_utf8_lossy(&buf).into_owned())
}

// ------------------------------------------------------------------ main

fn arg<'a>(args: &'a [String], i: usize) -> anyhow::Result<&'a str> {
    args.get(i).map(String::as_str).ok_or_else(|| anyhow::anyhow!("missing argument {i}\n{USAGE}"))
}

fn required(name: &str) -> anyhow::Result<PathBuf> {
    env(name).map(PathBuf::from).ok_or_else(|| anyhow::anyhow!("{name} isn't set"))
}

/// A thumbnail of at most 480x480 (a 5120x2160 screenshot decoded for
/// every row stalled scrolling for seconds).
fn thumb(store: &Store, id: u64, dest: &Path) {
    let part = dest.with_extension("part.png");
    if crate::vips::thumbnail(&store.data_path(id).to_string_lossy(), &part.to_string_lossy(), 480, Some(480), false).is_ok() {
        let _ = std::fs::rename(&part, dest);
    } else {
        let _ = std::fs::remove_file(&part);
        let _ = std::fs::copy(store.data_path(id), dest);
    }
}

fn rm_prefix(dir: &Path, prefix: &str) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let n = e.file_name().to_string_lossy().into_owned();
        if n.starts_with(prefix) && !n.starts_with('.') { let _ = std::fs::remove_file(e.path()); }
    }
}

pub fn main(args: Vec<String>) -> anyhow::Result<i32> {
    let sub = args.get(1).map(String::as_str).unwrap_or("");
    // These need no stores.
    match sub {
        "copy-text" => {
            // copy-text [--sensitive] TEXT | -   (- = from stdin)
            let sensitive = args.iter().any(|a| a == "--sensitive");
            let text = args[2..].iter().find(|a| *a != "--sensitive").cloned().unwrap_or_default();
            let data = if text == "-" { let mut b = Vec::new(); std::io::stdin().read_to_end(&mut b)?; b } else { text.into_bytes() };
            copy_bytes(data, "text/plain;charset=utf-8", sensitive)?;
            return Ok(0);
        }
        "copy-file" => {
            // copy-file PATH MIME: a file's bytes (a screenshot) as MIME.
            let data = std::fs::read(arg(&args, 2)?)?;
            copy_bytes(data, args.get(3).map(String::as_str).unwrap_or("image/png"), false)?;
            return Ok(0);
        }
        "copy-uri" => {
            let uris: Vec<String> = args[2..].iter().map(|p| if p.contains("://") { p.clone() } else { format!("file://{p}") }).collect();
            copy_bytes((uris.join("\r\n") + "\r\n").into_bytes(), "text/uri-list", false)?;
            return Ok(0);
        }
        "paste" => {
            let t = paste_text(args.iter().any(|a| a == "--primary")).unwrap_or_default();
            print!("{t}");
            return Ok(if t.is_empty() { 1 } else { 0 });
        }
        "" | "-h" | "--help" => { eprint!("{USAGE}"); return Ok(2); }
        _ => {}
    }
    let (hist_db, pins_db) = (required("HEARTH_CLIP_DB")?, required("HEARTH_CLIP_PINS")?);
    let thumbs = env("HEARTH_CLIP_THUMBS").map(PathBuf::from)
        .unwrap_or_else(|| hearth_common::cache_home().join("hearth/clipboard-thumbs"));
    for d in [hist_db.parent(), pins_db.parent(), Some(thumbs.as_path())].into_iter().flatten() {
        if !d.as_os_str().is_empty() { let _ = std::fs::create_dir_all(d); }
    }
    let (hist, pins) = (Store::new(&hist_db), Store::new(&pins_db));
    let of = |kind: &str| if kind == "p" { &pins } else { &hist };
    let id_arg = |i: usize| -> anyhow::Result<u64> { arg(&args, i)?.parse().map_err(|_| anyhow::anyhow!("not an id")) };
    match sub {
        "watch" => watch(&hist, args.iter().any(|a| a == "--primary"), args.iter().any(|a| a == "--text-only")),
        "list" => {
            // kind \t id \t preview \t thumbnail (images only)
            let mut keep: HashSet<String> = HashSet::new();
            let mut out = std::io::stdout().lock();
            for (kind, store) in [("p", &pins), ("h", &hist)] {
                for id in store.ids().into_iter().rev() {
                    let Some(meta) = store.meta(id) else { continue };
                    let mut t = String::new();
                    if meta.mime.starts_with("image/") {
                        let name = format!("{kind}-{id}.t.png");
                        let path = thumbs.join(&name);
                        if std::fs::metadata(&path).map(|m| m.len() == 0).unwrap_or(true) { thumb(store, id, &path); }
                        t = path.to_string_lossy().into_owned();
                        keep.insert(name);
                    }
                    let _ = writeln!(out, "{kind}\t{id}\t{}\t{t}", meta.preview.replace(['\t', '\n'], " "));
                }
            }
            let _ = out.flush();
            for e in std::fs::read_dir(&thumbs).into_iter().flatten().flatten() {
                let n = e.file_name().to_string_lossy().into_owned();
                if !n.starts_with('.') && !keep.contains(&n) { let _ = std::fs::remove_file(e.path()); }
            }
            Ok(0)
        }
        "copy" => {
            let (store, id) = (of(arg(&args, 2)?), id_arg(3)?);
            let (Some(data), Some(meta)) = (store.data(id), store.meta(id)) else { return Ok(1) };
            copy_bytes(data, &meta.mime, false)?;
            Ok(0)
        }
        "decode" => {
            let Some(data) = of(arg(&args, 2)?).data(id_arg(3)?) else { return Ok(1) };
            std::io::stdout().write_all(&data)?;
            Ok(0)
        }
        "delete" => {
            let kind = arg(&args, 2)?;
            let id = id_arg(3)?;
            of(kind).remove(id);
            rm_prefix(&thumbs, &format!("{kind}-{id}."));
            Ok(0)
        }
        s @ ("pin" | "unpin") => {
            let id = id_arg(2)?;
            let (from, to, kind, max) = if s == "pin" { (&hist, &pins, "h", usize::MAX) }
                else { (&pins, &hist, "p", env("HEARTH_CLIP_MAX").and_then(|m| m.parse().ok()).unwrap_or(100)) };
            if let (Some(data), Some(meta)) = (from.data(id), from.meta(id)) {
                if to.add(&data, &meta.mime, max).is_ok() { from.remove(id); }
            }
            rm_prefix(&thumbs, &format!("{kind}-{id}."));
            Ok(0)
        }
        "wipe" => {
            hist.wipe();
            rm_prefix(&thumbs, "h-");
            Ok(0)
        }
        _ => { eprint!("{USAGE}"); Ok(2) }
    }
}

/// Clears the clipboard if it still holds `sha256` (hex) of what we copied.
pub fn clear_if(sha256: &str) {
    use sha2::Digest;
    let now = paste_text(false).unwrap_or_default();
    let digest: String = sha2::Sha256::digest(now.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
    if digest == sha256 {
        let _ = wl_clipboard_rs::copy::clear(wl_clipboard_rs::copy::ClipboardType::Regular, wl_clipboard_rs::copy::Seat::All);
    }
}

// ------------------------------------------------------------------ bbolt

/// Just enough of bbolt (cliphist's database) to read one bucket's
/// key/value pairs, for the one-time import.
mod bolt {
    use std::path::Path;

    fn u16le(b: &[u8], o: usize) -> Option<u16> { Some(u16::from_le_bytes(b.get(o..o + 2)?.try_into().ok()?)) }
    fn u32le(b: &[u8], o: usize) -> Option<u32> { Some(u32::from_le_bytes(b.get(o..o + 4)?.try_into().ok()?)) }
    fn u64le(b: &[u8], o: usize) -> Option<u64> { Some(u64::from_le_bytes(b.get(o..o + 8)?.try_into().ok()?)) }

    const BRANCH: u16 = 0x01;
    const LEAF: u16 = 0x02;
    const BUCKET_LEAF: u32 = 0x01;
    const HEADER: usize = 16;

    struct Db<'a> { b: &'a [u8], page: usize }

    impl Db<'_> {
        /// Walks the B+tree from page bytes `p` (a page, maybe inline),
        /// collecting leaf (key, value, flags).
        fn walk(&self, p: &[u8], out: &mut Vec<(Vec<u8>, Vec<u8>, u32)>, depth: usize) -> Option<()> {
            if depth > 64 { return None; }
            let flags = u16le(p, 8)?;
            let count = u16le(p, 10)? as usize;
            for i in 0..count {
                let e = HEADER + i * 16;
                if flags & LEAF != 0 {
                    let (f, pos, ks, vs) = (u32le(p, e)?, u32le(p, e + 4)? as usize, u32le(p, e + 8)? as usize, u32le(p, e + 12)? as usize);
                    let k = p.get(e + pos..e + pos + ks)?.to_vec();
                    let v = p.get(e + pos + ks..e + pos + ks + vs)?.to_vec();
                    out.push((k, v, f));
                } else if flags & BRANCH != 0 {
                    let child = u64le(p, e + 8)? as usize;
                    self.walk(self.at(child)?, out, depth + 1)?;
                }
            }
            Some(())
        }
        /// Page `id` with its overflow pages.
        fn at(&self, id: usize) -> Option<&[u8]> {
            let start = id.checked_mul(self.page)?;
            let overflow = u32le(self.b, start + 12)? as usize;
            self.b.get(start..start + (overflow + 1) * self.page)
        }
        /// A bucket's entries from its header value (root page, or inline).
        fn bucket(&self, header: &[u8]) -> Option<Vec<(Vec<u8>, Vec<u8>, u32)>> {
            let root = u64le(header, 0)? as usize;
            let mut out = Vec::new();
            if root == 0 { self.walk(header.get(16..)?, &mut out, 0)?; } else { self.walk(self.at(root)?, &mut out, 0)?; }
            Some(out)
        }
    }

    /// (key, value) of bucket `name`, in key order; None if unreadable.
    pub fn read_bucket(path: &Path, name: &[u8]) -> Option<Vec<(Vec<u8>, Vec<u8>)>> {
        let b = std::fs::read(path).ok()?;
        // The meta page with the newest transaction; page size from page 0.
        let page = u32le(&b, HEADER + 8)? as usize;
        if page < 512 { return None; }
        let meta = |off: usize| -> Option<(u64, u64)> {
            (u32le(&b, off + HEADER)? == 0xED0CDAED).then_some(())?;
            Some((u64le(&b, off + HEADER + 16)?, u64le(&b, off + HEADER + 48)?)) // (root bucket page, txid)
        };
        let (root, _) = [meta(0), meta(page)].into_iter().flatten().max_by_key(|m| m.1)?;
        let db = Db { b: &b, page };
        let top = db.bucket(&{ let mut h = root.to_le_bytes().to_vec(); h.extend([0u8; 8]); h })?;
        let (_, header, _) = top.into_iter().find(|(k, _, f)| k == name && f & BUCKET_LEAF != 0)?;
        Some(db.bucket(&header)?.into_iter().filter(|(_, _, f)| f & BUCKET_LEAF == 0).map(|(k, v, _)| (k, v)).collect())
    }
}
