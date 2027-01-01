//! MCP tool servers the assistant uses: Arbor-native computer use
//! (`ben-computer-use serve --live`, with `codex-computer-use-linux` as
//! fallback) and the Turbine editor's (`turbine mcp`), plus trimming of
//! legacy results and schemas (each tool's description and each result is
//! part of the next prompt, and a local model reads prompts at a few hundred
//! tokens a second).

use crate::util::*;
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc, LazyLock, Mutex};
use std::time::Duration;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Flavor {
    /// The computer-use MCP server Codex uses (codex-computer-use-linux,
    /// /etc/nixos packages): it reads windows through AT-SPI, takes
    /// screenshots, and clicks and types through the portal or ydotool.
    Computer,
    /// The Turbine editor's MCP server (`turbine mcp`, ~/src/turbine): it
    /// drives a running Turbine through its automation socket and widget
    /// tree, visibly, so edits are exact instead of screenshot clicks. Only
    /// while a Turbine runs; a newer Turbine replaces the server's
    /// connection.
    Turbine,
}

/// System setup, and window geometry the assistant has no use for when using
/// the legacy codex-computer-use-linux backend. Each tool's description is
/// part of every prompt, and a local model reads prompts at a few hundred
/// tokens a second, so fewer tools answer sooner.
/// list_windows needs a GNOME Shell backend (arbor has none): list_apps.
pub const COMPUTER_HIDDEN: &[&str] = &["doctor", "setup_accessibility", "setup_window_targeting", "move_window",
                                        "resize_window", "drag", "focused_window", "list_windows"];
pub const BEN_COMPUTER_BIN: &str = "ben-computer-use";
pub const COMPUTER_BIN: &str = "codex-computer-use-linux";
/// Read-only tools on ben-computer-use (Arbor native).
const BEN_COMPUTER_READONLY: &[&str] = &[
    "list_apps", "list_windows", "list_outputs", "focused_window",
    "screenshot", "diff_screenshots", "session_status", "clipboard_get", "set_thought",
];
/// turbine mcp sends no annotations
const TURBINE_READONLY: &[&str] = &["look", "read", "wait"];

/// Resolve `ben-computer-use` on PATH or at `$HOME/.local/bin/ben-computer-use`.
pub fn ben_computer_bin() -> Option<String> {
    if let Some(p) = which(BEN_COMPUTER_BIN) {
        return Some(p);
    }
    let local = format!("{}/.local/bin/{BEN_COMPUTER_BIN}", home());
    if is_file(&local) && executable(&local) {
        return Some(local);
    }
    None
}

type Waiting = Arc<Mutex<HashMap<u64, mpsc::Sender<Value>>>>;

#[derive(Default)]
struct Inner {
    child: Option<Child>,
    stdin: Option<ChildStdin>,
    defs: Vec<Value>,             // MCP tool definitions
    readonly: HashSet<String>,    // their names (unprefixed)
    sock: Option<String>,         // Turbine's socket the server talks to
    is_ben_computer: bool,        // true when running ben-computer-use
}

/// Client for a stdio MCP tool server: one process, started on first use.
/// The flavor names the command; the prefix namespaces the tools the model
/// sees (turbine_look), so two servers' tools never clash.
pub struct Mcp {
    pub flavor: Flavor,
    inner: Mutex<Inner>,
    starting: Mutex<()>,
    waiting: Waiting,
    nid: AtomicU64,
}

pub static COMPUTER: LazyLock<Mcp> = LazyLock::new(|| Mcp::new(Flavor::Computer));
pub static TURBINE: LazyLock<Mcp> = LazyLock::new(|| Mcp::new(Flavor::Turbine));

impl Mcp {
    fn new(flavor: Flavor) -> Mcp {
        Mcp { flavor, inner: Mutex::new(Inner::default()), starting: Mutex::new(()), waiting: Default::default(),
              nid: AtomicU64::new(0) }
    }

    pub fn prefix(&self) -> &'static str { match self.flavor { Flavor::Computer => "", Flavor::Turbine => "turbine_" } }
    pub fn label(&self) -> &'static str { match self.flavor { Flavor::Computer => "computer use", Flavor::Turbine => "Turbine" } }
    fn hidden(&self) -> &'static [&'static str] { match self.flavor { Flavor::Computer => COMPUTER_HIDDEN, Flavor::Turbine => &[] } }

    /// argv of the server, or None when it can't run now.
    pub fn command(&self) -> Option<Vec<String>> {
        match self.flavor {
            Flavor::Computer => {
                if let Some(e) = ben_computer_bin() {
                    Some(vec![e, "serve".into(), "--live".into()])
                } else {
                    which(COMPUTER_BIN).map(|e| vec![e, "mcp".into()])
                }
            }
            Flavor::Turbine => {
                let exe = which("turbine")?;
                let sock = self.inner.lock().unwrap().sock.clone()?;
                Some(vec![exe, "mcp".into(), "--socket".into(), sock])
            }
        }
    }

    pub fn available(&self) -> bool {
        match self.flavor {
            Flavor::Computer => self.command().is_some(),
            Flavor::Turbine => which("turbine").is_some() && turbine_socket().is_some(),
        }
    }

    fn is_readonly(&self, t: &Value) -> bool {
        match self.flavor {
            // A screenshot or ben-computer-use query changes nothing, whatever its annotation says.
            Flavor::Computer => {
                t.g("annotations").t("readOnlyHint")
                    || t.s("name") == "screenshot"
                    || BEN_COMPUTER_READONLY.contains(&t.s("name"))
            }
            Flavor::Turbine => TURBINE_READONLY.contains(&t.s("name")),
        }
    }

    pub fn running(&self) -> bool {
        let mut i = self.inner.lock().unwrap();
        match i.child.as_mut() { Some(c) => matches!(c.try_wait(), Ok(None)), None => false }
    }

    pub fn stop(&self) {
        let mut i = self.inner.lock().unwrap();
        i.stdin = None;   // closing stdin ends it
        if let Some(mut c) = i.child.take() {
            let end = std::time::Instant::now() + Duration::from_secs(2);
            loop {
                match c.try_wait() {
                    Ok(Some(_)) => break,
                    Ok(None) if std::time::Instant::now() < end => std::thread::sleep(Duration::from_millis(20)),
                    _ => { let _ = c.kill(); let _ = c.wait(); break; }
                }
            }
        }
    }

    fn write(&self, msg: &Value) -> anyhow::Result<()> {
        let mut i = self.inner.lock().unwrap();
        let s = i.stdin.as_mut().ok_or_else(|| anyhow::anyhow!("the {} server isn't running", self.label()))?;
        writeln!(s, "{}", dumps(msg, &PY))?;
        s.flush()?;
        Ok(())
    }

    fn rpc(&self, method: &str, params: Value, timeout: f64) -> anyhow::Result<Value> {
        let rid = self.nid.fetch_add(1, Ordering::SeqCst) + 1;
        let (tx, rx) = mpsc::channel();
        self.waiting.lock().unwrap().insert(rid, tx);
        let params = if params.is_null() { json!({}) } else { params };
        let sent = self.write(&json!({"jsonrpc": "2.0", "id": rid, "method": method, "params": params}));
        let got = sent.and_then(|_| rx.recv_timeout(Duration::from_secs_f64(timeout))
            .map_err(|_| anyhow::anyhow!("the {} server didn't answer {method}", self.label())));
        self.waiting.lock().unwrap().remove(&rid);
        let m = got?;
        if truthy(m.g("error")) {
            let e = m.g("error");
            anyhow::bail!("{}", if e.t("message") { e.s("message").to_string() } else { py_str(e) });
        }
        Ok(if truthy(m.g("result")) { m["result"].clone() } else { json!({}) })
    }

    /// Start the server and read its tools (true), or false when it can't run.
    pub fn start(&self) -> anyhow::Result<bool> {
        let _g = self.starting.lock().unwrap();
        if self.flavor == Flavor::Turbine {
            // Turbine gone, or a newer one started: reconnect (or report none).
            let sock = if which("turbine").is_some() { turbine_socket() } else { None };
            let old = self.inner.lock().unwrap().sock.clone();
            if sock != old {
                self.stop();
                let mut i = self.inner.lock().unwrap();
                i.sock = sock.clone();
                i.defs.clear();
            }
            if sock.is_none() { return Ok(false); }
        }
        if self.running() { return Ok(true); }
        let Some(argv) = self.command() else { return Ok(false) };
        let is_ben = self.flavor == Flavor::Computer && basename(&argv[0]) == BEN_COMPUTER_BIN;
        let mut cmd = Command::new(&argv[0]);
        cmd.args(&argv[1..]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
        new_session(&mut cmd);
        let mut child = cmd.spawn()?;
        let stdout = child.stdout.take().unwrap();
        let stdin = child.stdin.take();
        {
            let mut i = self.inner.lock().unwrap();
            i.child = Some(child);
            i.stdin = stdin;
            i.is_ben_computer = is_ben;
        }
        let waiting = self.waiting.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                let Ok(m) = serde_json::from_str::<Value>(&line) else { continue };
                let Some(id) = m.get("id").and_then(|v| v.as_u64()) else { continue };
                if let Some(tx) = waiting.lock().unwrap().get(&id) { let _ = tx.send(m); }
            }
        });
        self.rpc("initialize", json!({"protocolVersion": "2025-06-18", "capabilities": {},
                                      "clientInfo": {"name": "hearth", "version": "1"}}), 20.0)?;
        self.write(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}))?;
        let tools = self.rpc("tools/list", Value::Null, 20.0)?;
        let hidden = if is_ben { &[] } else { self.hidden() };
        let defs: Vec<Value> = tools.arr("tools").iter().filter(|t| !hidden.contains(&t.s("name")))
            .map(|t| if is_ben { t.clone() } else { hide_fixed_params(t) }).collect();
        let ro: HashSet<String> = defs.iter().filter(|t| self.is_readonly(t)).map(|t| t.s("name").to_string()).collect();
        let mut i = self.inner.lock().unwrap();
        i.defs = defs;
        i.readonly = ro;
        Ok(true)
    }

    /// The tools as the model sees them ([] when the server can't run).
    pub fn tools(&self, vision: bool) -> Vec<Value> {
        match self.start() {
            Ok(true) => {}
            Ok(false) => return vec![],
            Err(e) => {
                log(&format!("{}: {e:#}", self.label()));
                self.stop();
                return vec![];
            }
        }
        let defs = self.inner.lock().unwrap().defs.clone();
        defs.iter().filter(|t| vision || t.s("name") != "screenshot").map(|t| {
            let schema = if truthy(t.g("inputSchema")) { t["inputSchema"].clone() } else { json!({"type": "object", "properties": {}}) };
            json!({"type": "function", "function": {"name": format!("{}{}", self.prefix(), t.s("name")),
                   "description": brief(t.s("description"), 240), "parameters": slim_schema(&schema)}})
        }).collect()
    }

    pub fn names(&self) -> HashSet<String> {
        self.inner.lock().unwrap().defs.iter().map(|t| format!("{}{}", self.prefix(), t.s("name"))).collect()
    }

    pub fn readonly(&self) -> Vec<String> {
        let mut v: Vec<String> = self.inner.lock().unwrap().readonly.iter().cloned().collect();
        v.sort();
        v
    }

    pub fn unprefixed<'a>(&self, name: &'a str) -> &'a str {
        let p = self.prefix();
        if !p.is_empty() { name.strip_prefix(p).unwrap_or(name) } else { name }
    }

    /// Whether a (prefixed) tool changes something.
    pub fn acts(&self, name: &str) -> bool {
        !self.inner.lock().unwrap().readonly.contains(self.unprefixed(name))
    }

    /// -> (text, [(mime, base64)...])
    pub fn call(&self, name: &str, args: &Value) -> anyhow::Result<(String, Vec<(String, String)>)> {
        let name = self.unprefixed(name).to_string();
        self.start()?;
        let mut args = if args.is_object() { args.clone() } else { json!({}) };
        let is_codex_computer = self.flavor == Flavor::Computer && !self.inner.lock().unwrap().is_ben_computer;
        if is_codex_computer && name == "get_app_state" { args = app_state_args(&args); }
        let mut r: Option<Value> = None;
        if is_codex_computer {
            if let Some(act) = click_as_action(&name, &args) {
                let got = self.rpc("tools/call", json!({"name": "perform_action", "arguments": act}), 90.0)?;
                if !action_failed(&got) { r = Some(got); }
            }
        }
        let r = match r { Some(r) => r, None => self.rpc("tools/call", json!({"name": name, "arguments": args}), 90.0)? };
        let (mut texts, mut images) = (Vec::new(), Vec::new());
        for c in r.arr("content") {
            if c.s("type") == "text" { texts.push(c.s("text").to_string()); }
            else if c.s("type") == "image" && c.t("data") {
                images.push((if c.t("mimeType") { c.s("mimeType") } else { "image/png" }.to_string(), c.s("data").to_string()));
            }
        }
        if truthy(r.g("structuredContent")) && texts.is_empty() { texts.push(dumps(&r["structuredContent"], &PY)); }
        let joined = texts.join("\n");
        let mut text = if is_codex_computer {
            compact_result(joined.trim(), &name, 4000)
        } else {
            joined.trim().to_string()
        };
        if text.is_empty() { text = if r.t("isError") { "Error.".into() } else { "Done.".into() }; }
        let n = text.chars().count();
        if n > 6000 {
            text = format!("{}\n[cut: {} more characters]", text.chars().take(6000).collect::<String>(), n - 6000);
        }
        if r.t("isError") && !text.to_lowercase().starts_with("error") { text = format!("Error: {text}"); }
        Ok((text, images))
    }
}

/// TURBINE_SOCKET, else the newest $XDG_RUNTIME_DIR/turbine-*.sock that
/// answers (a crashed Turbine leaves its file behind).
pub fn turbine_socket() -> Option<String> {
    let cands: Vec<String> = match hearth_common::env("TURBINE_SOCKET") {
        Some(e) => vec![e],
        None => {
            let dir = hearth_common::env("XDG_RUNTIME_DIR").unwrap_or_else(|| "/tmp".into());
            let mut v = glob_names(&dir, "turbine-*.sock");
            v.sort_by(|a, b| mtime(b).unwrap_or(0.0).partial_cmp(&mtime(a).unwrap_or(0.0)).unwrap());
            v
        }
    };
    for p in cands {
        if let Ok(s) = std::os::unix::net::UnixStream::connect(&p) { drop(s); return Some(p); }
    }
    None
}

/// The first sentences of a description, up to `limit` characters.
pub fn brief(text: &str, limit: usize) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= limit { return text; }
    let cut: String = chars[..limit].iter().collect();
    match cut.rfind(". ") {
        Some(end) if cut[..end].chars().count() > limit / 3 => cut[..end + 1].to_string(),
        _ => format!("{}…", cut.trim_end()),
    }
}

/// The same parameters with shorter descriptions (they repeat in every prompt).
pub fn slim_schema(schema: &Value) -> Value {
    match schema {
        Value::Object(m) => {
            let mut out = Map::new();
            for (k, v) in m {
                if k == "description" && v.is_string() {
                    out.insert(k.clone(), Value::from(brief(v.as_str().unwrap(), 90)));
                } else if ["examples", "default", "title", "$schema", "format"].contains(&k.as_str()) {
                    continue;
                } else {
                    out.insert(k.clone(), slim_schema(v));
                }
            }
            Value::Object(out)
        }
        Value::Array(a) => Value::Array(a.iter().map(slim_schema).collect()),
        v => v.clone(),
    }
}

const QUIET_STATES: &[&str] = &["enabled", "sensitive", "showing", "visible", "focusable", "selectable", "opaque",
                                 "single line", "multi line", "horizontal", "vertical", "transient", "editable"];

fn ws(s: &str) -> String { s.split_whitespace().collect::<Vec<_>>().join(" ") }

/// %g of a number, as Python formats it.
fn g_fmt(x: f64) -> String {
    if x == x.trunc() && x.abs() < 1e16 { return format!("{}", x as i64); }
    let s = format!("{:.6}", x);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    // %g keeps 6 significant digits
    let digits = s.chars().filter(|c| c.is_ascii_digit()).count();
    if digits <= 6 { s.to_string() } else { format!("{:.*}", 6usize.saturating_sub(x.abs().log10().floor() as usize + 1), x) }
}

/// get_app_state as one short line per control the model can use. The
/// server's JSON (bounds, object paths, action descriptions, every state, a
/// base64 screenshot) came to ~3,000 tokens per call after the 6,000
/// character cut: each step that read a window waited ~6 s for the prompt
/// alone. Element indexes stay the server's, so clicks still match.
pub fn app_state_outline(data: &Value, limit: usize) -> String {
    let nodes = data.arr("accessibility_tree");
    let mut lines: Vec<String> = Vec::new();
    // names already listed: a browser engine repeats each link's words as text under it
    let mut said: HashSet<String> = HashSet::new();
    for n in nodes {
        let role = if n.t("role") { py_str(&n["role"]) } else { "?".into() };
        let name = ws(&if truthy(n.g("name")) { py_str(&n["name"]) } else { String::new() });
        let mut desc = ws(&if truthy(n.g("description")) { py_str(&n["description"]) } else { String::new() });
        if desc.starts_with('/') || desc == name { desc.clear(); }   // an app's executable path, or a repeat
        let states: HashSet<String> = n.arr("states").iter().map(py_str).collect();
        let text = if n.g("text").is_object() { n["text"].clone() } else { obj() };
        let content = ws(&if truthy(text.g("content")) { py_str(&text["content"]) } else { String::new() }.replace('\u{fffc}', ""));
        let value = n.g("value");
        let mut acts: Vec<String> = Vec::new();
        for a in n.arr("actions") {
            let an = if a.is_object() { a.s("name").to_string() } else { py_str(a) };
            if !an.is_empty() && an != "SetFocus" && !acts.contains(&an) { acts.push(an); }
        }
        let editable = n.t("supports_editable_text") || states.contains("editable");
        let r = role.as_str();
        if !states.is_empty() && !states.contains("showing") && !["frame", "window", "dialog", "application"].contains(&r) {
            continue;   // not on screen (a browser engine's hidden tabs and address bar, scrolled-off rows)
        }
        if !(!name.is_empty() || !desc.is_empty() || !content.is_empty() || truthy(value) || !acts.is_empty() || editable
             || ["frame", "window", "dialog"].contains(&r)) {
            continue;   // layout fillers, empty list items
        }
        if ["static", "label", "text", "section", "paragraph", "generic"].contains(&r) && !editable
            && said.contains(if !name.is_empty() { &name } else { &content }) {
            continue;
        }
        for x in [&name, &content] { if !x.is_empty() { said.insert(x.clone()); } }
        let idx = match n.get("index") { Some(v) if !v.is_null() => py_str(v), _ => "None".into() };
        let mut parts = vec![format!("[{idx}] {role}")];
        if !name.is_empty() { parts.push(format!("\"{}\"", brief(&name, 80))); }
        if !desc.is_empty() { parts.push(format!("({})", brief(&desc, 60))); }
        if editable { parts.push(format!("editable{}", if content.is_empty() { ", empty" } else { "" })); }
        if !content.is_empty() && content != name { parts.push(format!("text \"{}\"", brief(&content, 100))); }
        if value.is_object() && value.get("current").is_some_and(|c| !c.is_null()) {
            let lo = if truthy(value.g("minimum")) { value.f("minimum") } else { 0.0 };
            let cur = round1(value.f("current"));
            let mut s = format!("value {}", g_fmt(cur));
            if value.get("maximum").is_some_and(|h| !h.is_null()) {
                s += &format!(" of {}–{}", g_fmt(lo), g_fmt(value.f("maximum")));
            }
            parts.push(s);
        }
        let mut flags: Vec<String> = states.iter().filter(|s| !QUIET_STATES.contains(&s.as_str())).cloned().collect();
        flags.sort();
        if !states.is_empty() && !states.contains("enabled") { flags.push("disabled".into()); }
        if !states.is_empty() && !states.contains("showing") && ["frame", "window", "dialog"].contains(&r) { flags.push("hidden".into()); }
        if !flags.is_empty() { parts.push(flags.join(", ")); }
        if !acts.is_empty() && acts != ["Press"] { parts.push(format!("actions {}", acts.join("/"))); }
        lines.push(parts.join(" "));
    }
    let app = if data.t("app_name_or_bundle_identifier") { py_str(&data["app_name_or_bundle_identifier"]) } else { "App".into() };
    let head = format!("{app}: {} controls", nodes.len());
    let mut errs: Vec<String> = ["accessibility_error", "window_error"].iter().filter(|k| data.t(k)).map(|k| py_str(&data[*k])).collect();
    if nodes.is_empty() && data.t("message") { errs.push(py_str(&data["message"])); }
    let mut all = vec![head];
    all.extend(errs);
    all.extend(lines);
    let out = all.join("\n");
    if out.chars().count() > limit {
        let pre: String = out.chars().take(limit).collect();
        let cut = match pre.rfind('\n') { Some(i) => pre[..i].to_string(), None => pre.clone() };
        let rest = &out[cut.len()..];
        return format!("{cut}\n[{} more controls not shown]", rest.matches('\n').count());
    }
    out
}

/// A JSON tool result without what the model can't use (nulls, empty values,
/// AT-SPI object paths): list_apps went from ~2,600 tokens to about half, and
/// every token is read at a few hundred a second.
pub fn compact_result(text: &str, tool: &str, limit: usize) -> String {
    let Ok(data) = serde_json::from_str::<Value>(text) else { return text.to_string() };
    if tool == "list_apps" && data.g("accessible_apps").is_array() {
        // Names and pids are all the model acts on; one short line each.
        let mut seen = HashSet::new();
        let mut apps = Vec::new();
        for a in data.arr("accessible_apps") {
            let n = if truthy(a.g("name")) { py_str(&a["name"]).trim().to_string() } else { String::new() };
            let pid = py_str(a.get("pid").unwrap_or(&Value::Null));
            if !n.is_empty() && seen.insert((n.clone(), pid.clone())) { apps.push(format!("{n} (pid {pid})")); }
        }
        return format!("Running apps: {}", apps.join("; "));
    }
    if tool == "get_app_state" && data.g("accessibility_tree").is_array() {
        return app_state_outline(&data, limit);
    }
    fn strip(v: &Value) -> Value {
        match v {
            Value::Object(m) => {
                let mut out = Map::new();
                for (k, x) in m {
                    if ["object_ref", "bus_name", "object_path"].contains(&k.as_str()) { continue; }
                    let x = strip(x);
                    let empty = match &x { Value::Null => true, Value::String(s) => s.is_empty(), Value::Array(a) => a.is_empty(),
                                           Value::Object(o) => o.is_empty(), _ => false };
                    if empty { continue; }
                    out.insert(k.clone(), x);
                }
                Value::Object(out)
            }
            Value::Array(a) => Value::Array(a.iter().map(strip).collect()),
            v => v.clone(),
        }
    }
    dumps(&strip(&data), &COMPACT_UTF8)
}

/// get_app_state's arguments with hearth's defaults: deep enough for
/// browser-engine apps (the server reads 12 levels and 120 nodes unless
/// asked; Spotify's tracks are 15-27 levels down) and no screenshot (it took
/// one on every call, and the result drops it anyway).
pub fn app_state_args(args: &Value) -> Value {
    let mut a = if args.is_object() { args.clone() } else { json!({}) };
    // Fixed, not the model's choice: Claude asked for 120-900 nodes to be
    // quick, and element indexes only hold for the latest read, so a click
    // on [621] after a 120-node read missed (65 s of retries in Spotify).
    set(&mut a, "max_depth", 40);
    set(&mut a, "max_nodes", 1500);
    set(&mut a, "include_screenshot", false);
    a
}

/// A click on an element by its index, as that element's own action. The
/// server clicks through ydotool at the element's AT-SPI position, and on
/// Wayland a browser engine reports positions inside its window, so
/// Spotify's links and buttons were clicked somewhere else; the action
/// presses them where they are. None when it's a real click (coordinates, a
/// right or double click).
pub fn click_as_action(name: &str, args: &Value) -> Option<Value> {
    if name != "click" { return None; }
    let idx = args.get("element_index").filter(|v| !v.is_null())?;
    for k in ["x", "y", "button", "click_count", "coordinate"] {
        match args.get(k) {
            None | Some(Value::Null) => {}
            Some(Value::String(s)) if s.is_empty() || s == "left" => {}
            Some(Value::Number(n)) if n.as_f64() == Some(1.0) => {}
            Some(Value::Bool(true)) => {}   // Python: True == 1
            _ => return None,
        }
    }
    Some(json!({"element_index": idx}))
}

/// Whether a perform_action result says it didn't press anything.
pub fn action_failed(result: &Value) -> bool {
    if !result.is_object() || result.t("isError") { return true; }
    let text = result.arr("content").iter().filter(|c| c.s("type") == "text").map(|c| c.s("text")).collect::<Vec<_>>().join(" ");
    text.replace(' ', "").contains("\"ok\":false")
}

const APP_STATE_FIXED: &[&str] = &["max_depth", "max_nodes", "include_screenshot", "verbose", "format", "quality",
                                    "max_bytes", "max_width", "max_height", "scale"];

/// get_app_state's schema without the knobs app_state_args sets.
pub fn hide_fixed_params(t: &Value) -> Value {
    let mut t = t.clone();
    if t.s("name") == "get_app_state" {
        let mut sch = if t.g("inputSchema").is_object() { t["inputSchema"].clone() } else { json!({}) };
        let props: Map<String, Value> = sch.g("properties").as_object().map(|m| m.iter()
            .filter(|(k, _)| !APP_STATE_FIXED.contains(&k.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect()).unwrap_or_default();
        set(&mut sch, "properties", Value::Object(props));
        set(&mut t, "inputSchema", sch);
    }
    t
}

/// The computer-use MCP server with hearth's trimming, for Claude as the
/// assistant: the same tools minus setup ones (COMPUTER_HIDDEN), results
/// through compact_result (a window's state was 2.3 MB of JSON with a
/// screenshot; Claude saved it to a file and dug through it with jq for
/// 15 s), images only from the screenshot tool.
pub fn computer_mcp_proxy() -> anyhow::Result<()> {
    let argv = COMPUTER.command().ok_or_else(|| anyhow::anyhow!("neither {BEN_COMPUTER_BIN} nor {COMPUTER_BIN} is installed"))?;
    let is_ben = basename(&argv[0]) == BEN_COMPUTER_BIN;
    let mut child = Command::new(&argv[0]).args(&argv[1..]).stdin(Stdio::piped()).stdout(Stdio::piped())
        .stderr(Stdio::null()).spawn()?;
    let stdin = Arc::new(Mutex::new(child.stdin.take().unwrap()));
    let stdout = child.stdout.take().unwrap();
    let calls: Arc<Mutex<HashMap<String, String>>> = Default::default();   // request id -> tool name
    let clicks: Arc<Mutex<HashMap<String, String>>> = Default::default();  // request id -> the original click request
    let send = {
        let stdin = stdin.clone();
        move |line: &str| {
            let mut s = stdin.lock().unwrap();
            let _ = s.write_all(line.as_bytes());
            let _ = s.flush();
        }
    };
    let idkey = |v: &Value| dumps(v.get("id").unwrap_or(&Value::Null), &COMPACT);
    {
        let (calls, clicks, send) = (calls.clone(), clicks.clone(), send.clone());
        std::thread::spawn(move || {
            let mut out = std::io::stdout();
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if is_ben {
                    let _ = writeln!(out, "{line}");
                    let _ = out.flush();
                    continue;
                }
                let Ok(mut m) = serde_json::from_str::<Value>(&line) else { continue };
                let id = idkey(&m);
                if let Some(orig) = clicks.lock().unwrap().remove(&id) {
                    let r = m.get("result").cloned().unwrap_or(json!({"isError": true}));
                    if action_failed(&r) {
                        send(&orig);   // no action there: the real click after all
                        continue;
                    }
                }
                let name = calls.lock().unwrap().remove(&id);
                if let Some(r) = m.get_mut("result").filter(|r| r.is_object()) {
                    if let Some(tools) = r.get("tools").and_then(|t| t.as_array()) {
                        let t: Vec<Value> = tools.iter().filter(|t| !COMPUTER_HIDDEN.contains(&t.s("name"))).map(hide_fixed_params).collect();
                        set(r, "tools", t);
                    }
                    if let Some(name) = name {
                        let mut texts: Vec<String> = r.arr("content").iter().filter(|c| c.s("type") == "text").map(|c| c.s("text").to_string()).collect();
                        if truthy(r.g("structuredContent")) && texts.is_empty() { texts = vec![dumps(&r["structuredContent"], &PY)]; }
                        let mut text = compact_result(texts.join("\n").trim(), &name, 16000);
                        if text.is_empty() { text = if r.t("isError") { "Error.".into() } else { "Done.".into() }; }
                        let n = text.chars().count();
                        if n > 16000 { text = format!("{}\n[cut: {} more characters]", text.chars().take(16000).collect::<String>(), n - 16000); }
                        let mut content = vec![json!({"type": "text", "text": text})];
                        if name == "screenshot" {
                            content.extend(r.arr("content").iter().filter(|c| c.s("type") == "image").take(1).cloned());
                        }
                        set(r, "content", content);
                        if let Value::Object(o) = r { o.shift_remove("structuredContent"); }
                    }
                }
                let _ = writeln!(out, "{}", dumps(&m, &COMPACT_UTF8));
                let _ = out.flush();
            }
        });
    }
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        let mut out = format!("{line}\n");
        if !is_ben {
            if let Ok(mut m) = serde_json::from_str::<Value>(&line) {
                if m.s("method") == "tools/call" {
                    let id = idkey(&m);
                    let mut params = if m.g("params").is_object() { m["params"].clone() } else { json!({}) };
                    calls.lock().unwrap().insert(id.clone(), params.s("name").to_string());
                    if params.s("name") == "get_app_state" {
                        let a = app_state_args(params.g("arguments"));
                        set(&mut params, "arguments", a);
                        set(&mut m, "params", params.clone());
                        out = format!("{}\n", dumps(&m, &PY));
                    }
                    if let Some(act) = click_as_action(params.s("name"), params.g("arguments")) {
                        clicks.lock().unwrap().insert(id, out.clone());
                        let mut p2 = params.clone();
                        set(&mut p2, "name", "perform_action");
                        set(&mut p2, "arguments", act);
                        let mut m2 = m.clone();
                        set(&mut m2, "params", p2);
                        out = format!("{}\n", dumps(&m2, &PY));
                    }
                }
            }
        }
        send(&out);
    }
    drop(stdin);
    let end = std::time::Instant::now() + Duration::from_secs(5);
    while std::time::Instant::now() < end {
        if let Ok(Some(_)) = child.try_wait() { break; }
        std::thread::sleep(Duration::from_millis(20));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn briefs() {
        assert_eq!(brief("a  b\nc", 10), "a b c");
        let long = "First sentence here. Second sentence that runs on and on and on.";
        assert_eq!(brief(long, 30), "First sentence here.");
        assert_eq!(brief("abcdefghij klmnop", 8), "abcdefgh…");
    }

    #[test]
    fn clicks_become_actions() {
        assert_eq!(click_as_action("click", &json!({"element_index": 5})), Some(json!({"element_index": 5})));
        assert_eq!(click_as_action("click", &json!({"element_index": 5, "button": "left", "click_count": 1})), Some(json!({"element_index": 5})));
        assert_eq!(click_as_action("click", &json!({"element_index": 5, "button": "right"})), None);
        assert_eq!(click_as_action("click", &json!({"x": 3, "y": 4})), None);
        assert!(action_failed(&json!({"content": [{"type": "text", "text": "{\"ok\": false}"}]})));
        assert!(!action_failed(&json!({"content": [{"type": "text", "text": "{\"ok\": true}"}]})));
    }

    #[test]
    fn compacts() {
        let r = compact_result(r#"{"accessible_apps": [{"name": "Kog", "pid": 4}, {"name": "Kog", "pid": 4}, {"name": "", "pid": 1}]}"#, "list_apps", 4000);
        assert_eq!(r, "Running apps: Kog (pid 4)");
        let r = compact_result(r#"{"a": null, "b": "", "c": [], "object_path": "/x", "d": {"e": 1, "f": {}}, "g": "é"}"#, "x", 4000);
        assert_eq!(r, r#"{"d":{"e":1},"g":"é"}"#);
        assert_eq!(compact_result("not json", "x", 4000), "not json");
        let tree = json!({"app_name_or_bundle_identifier": "Spotify", "accessibility_tree": [
            {"index": 0, "role": "frame", "name": "Spotify", "states": ["showing"]},
            {"index": 1, "role": "push button", "name": "Play", "states": ["showing", "enabled"], "actions": [{"name": "Press"}]},
            {"index": 2, "role": "label", "name": "Play", "states": ["showing", "enabled"]},
            {"index": 3, "role": "slider", "name": "Volume", "states": ["showing", "enabled"], "value": {"current": 0.5, "minimum": 0, "maximum": 1}},
            {"index": 4, "role": "push button", "name": "Hidden", "states": ["enabled"]},
            {"index": 5, "role": "entry", "states": ["showing", "enabled", "editable", "focused"]}]});
        assert_eq!(app_state_outline(&tree, 4000),
            "Spotify: 6 controls\n[0] frame \"Spotify\" disabled\n[1] push button \"Play\"\n[3] slider \"Volume\" value 0.5 of 0–1\n[5] entry editable, empty focused");
    }

    #[test]
    fn schemas() {
        let s = slim_schema(&json!({"type": "object", "title": "x", "properties": {"a": {"type": "string", "default": 1, "description": "d"}}}));
        assert_eq!(s, json!({"type": "object", "properties": {"a": {"type": "string", "description": "d"}}}));
        let t = hide_fixed_params(&json!({"name": "get_app_state", "inputSchema": {"properties": {"app": {}, "max_depth": {}}}}));
        assert_eq!(t["inputSchema"]["properties"], json!({"app": {}}));
    }

    #[test]
    fn ben_computer_readonly_tools() {
        for name in ["list_apps", "list_windows", "list_outputs", "focused_window",
                     "screenshot", "diff_screenshots", "session_status", "clipboard_get", "set_thought"] {
            assert!(COMPUTER.is_readonly(&json!({"name": name})), "{name} should be readonly");
        }
        assert!(!COMPUTER.is_readonly(&json!({"name": "click_window"})));
        assert!(!COMPUTER.is_readonly(&json!({"name": "type_text"})));
        assert!(!COMPUTER.is_readonly(&json!({"name": "stress_test_app"})));
    }
}
