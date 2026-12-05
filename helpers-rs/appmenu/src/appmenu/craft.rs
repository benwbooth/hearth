//! storytold's ArtCraft apps (nix/apps/craftapps.nix): egui windows with no
//! menu bar on Linux, but a localhost JSON-lines control server that lists
//! the menu their macOS menu bar is built from and runs its items. hearth's
//! launcher starts each app with its control port on (127.0.0.1 only) and
//! records port and token in $XDG_RUNTIME_DIR/hearth/craft/<pid>.json (0600,
//! in a 0700 folder). Exposure: on 127.0.0.1 any local process of any user
//! can connect; seven of these servers (deckcraft, designcraft, effectcraft,
//! figcraft, lightcraft, soundcraft, vectorcraft) have no token, so such a process could run
//! their menu commands. They reject HTTP, so web pages can't. Ben's choice
//! (2026-11-26); a Unix socket in the runtime folder (preloaded bind shim)
//! would close it.

use super::extras::send_keys_later;
use super::rt;
use crate::util::{as_int, err, item, out, separator, set, spawn_quiet, submenu, truthy};
use anyhow::{Result, anyhow, bail};
use regex::Regex;
use serde_json::{Map, Value as J, json};
use std::cell::RefCell;
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::LazyLock;
use std::time::Duration;

// (File › Open in cadcraft/gridcraft holds their UI thread: don't wait.)
const CRAFT_TIMEOUT: Duration = Duration::from_secs(4);

fn craft_dir() -> PathBuf {
    hearth_common::env("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(|| "/tmp".into()).join("hearth").join("craft")
}

#[derive(Clone, Copy, PartialEq)]
enum Auth {
    None,
    Handshake,
    KeyHandshake,
    PerRequest,
}

fn auth_of(app: &str) -> Option<Auth> {
    Some(match app {
        "deckcraft" | "figcraft" | "designcraft" | "effectcraft" | "lightcraft" | "soundcraft" | "vectorcraft" => Auth::None,
        "pdfcraft" | "gridcraft" | "photocraft" => Auth::Handshake,
        "wordcraft" => Auth::KeyHandshake,
        "cadcraft" | "filmcraft" => Auth::PerRequest,
        _ => return None,
    })
}

fn info_ok(info: &Map<String, J>) -> bool {
    info.get("app").and_then(J::as_str).and_then(auth_of).is_some()
        && (as_int(info.get("port")).unwrap_or(0) > 0 || truthy(info.get("control_file")))
}

/// The control endpoint hearth's launcher recorded for this process.
pub fn control_for_pid(pid: i64) -> Option<Map<String, J>> {
    if pid == 0 {
        return None;
    }
    let text = std::fs::read_to_string(craft_dir().join(format!("{pid}.json"))).ok()?;
    let J::Object(mut info) = serde_json::from_str::<J>(&text).ok()? else { return None };
    if info.get("port").is_some_and(|p| !p.is_null() && as_int(Some(p)).is_none() && truthy(Some(p))) {
        return None; // (int() of it would fail)
    }
    if !info_ok(&info) {
        return None;
    }
    info.insert("pid".into(), json!(pid));
    Some(info)
}

/// "Cmd+Shift+S" as shown off the Mac: Ctrl+Shift+S.
fn craft_shortcut(s: Option<&J>) -> String {
    let s = match s { Some(J::String(s)) => s.clone(), Some(J::Null) | None => return String::new(), Some(v) => v.to_string() };
    if s.is_empty() {
        return s;
    }
    s.split('+').map(|p| if matches!(p, "Cmd" | "Command" | "Super") { "Ctrl" } else { p }).collect::<Vec<_>>().join("+")
}

/// One app's control server: a request per connection, on a worker
/// thread (the helper's loop never waits on an app).
#[derive(Clone)]
pub struct CraftConn {
    app: String,
    port: u16,
    token: String,
}

impl CraftConn {
    pub fn new(info: &Map<String, J>) -> Result<CraftConn> {
        let app = info.get("app").and_then(J::as_str).unwrap_or("").to_owned();
        let mut port = as_int(info.get("port")).unwrap_or(0);
        let mut token = info.get("token").and_then(J::as_str).unwrap_or("").to_owned();
        if let Some(cf) = info.get("control_file").and_then(J::as_str).filter(|s| !s.is_empty()) {
            // pdfcraft (--control FILE): it writes its own port and token there.
            let c: J = serde_json::from_str(&std::fs::read_to_string(cf)?)?;
            port = as_int(c.get("port")).ok_or_else(|| anyhow!("'port'"))?;
            token = c.get("token").and_then(J::as_str).ok_or_else(|| anyhow!("'token'"))?.to_owned();
        }
        if app == "wordcraft" && token.is_empty() {
            // wordcraft writes its key to <settings>/control-key.local-<port>
            // (0600), its settings folder by the app's own environment.
            let pid = as_int(info.get("pid")).unwrap_or(0);
            let env: HashMap<String, String> = std::fs::read(format!("/proc/{pid}/environ")).ok()
                .map(|b| b.split(|c| *c == 0).filter_map(|x| {
                    let s = String::from_utf8_lossy(x);
                    s.split_once('=').map(|(k, v)| (k.to_owned(), v.to_owned()))
                }).collect()).unwrap_or_default();
            let cfg = env.get("XDG_CONFIG_HOME").filter(|s| !s.is_empty()).cloned()
                .or_else(|| env.get("HOME").filter(|s| !s.is_empty()).map(|h| format!("{h}/.config")))
                .unwrap_or_else(|| hearth_common::config_home().to_string_lossy().into_owned());
            if let Ok(t) = std::fs::read_to_string(PathBuf::from(cfg).join("wordcraft").join(format!("control-key.local-{port}"))) {
                token = t.trim().to_owned();
            }
        }
        if app == "cadcraft" && token.is_empty() {
            // cadcraft makes its own token per launch, in a 0600 file.
            let rd = std::env::var("XDG_RUNTIME_DIR").unwrap_or_default();
            if let Ok(t) = std::fs::read_to_string(PathBuf::from(rd).join(format!("cadcraft-control-{port}.token"))) {
                token = t.trim().to_owned();
            }
        }
        Ok(CraftConn { app, port: port as u16, token })
    }

    pub fn call(&self, method: &str, params: J) -> Result<J> {
        let style = auth_of(&self.app).ok_or_else(|| anyhow!("unknown craft app"))?;
        let addr = std::net::SocketAddr::from(([127, 0, 0, 1], self.port));
        let sock = TcpStream::connect_timeout(&addr, CRAFT_TIMEOUT)?;
        sock.set_read_timeout(Some(CRAFT_TIMEOUT))?;
        sock.set_write_timeout(Some(CRAFT_TIMEOUT))?;
        let mut w = sock.try_clone()?;
        let mut r = BufReader::new(sock);
        let mut send = |mut obj: J| -> Result<J> {
            if self.app == "pdfcraft" {
                obj["jsonrpc"] = json!("2.0");
            }
            w.write_all(format!("{obj}\n").as_bytes())?;
            w.flush()?;
            let mut line = String::new();
            if r.read_line(&mut line)? == 0 {
                bail!("{}: connection closed", self.app);
            }
            Ok(serde_json::from_str(&line)?)
        };
        let failed = |r: &J| r.get("ok") == Some(&J::Bool(false)) || r.get("error").is_some();
        if matches!(style, Auth::Handshake | Auth::KeyHandshake) {
            let field = if style == Auth::KeyHandshake { "key" } else { "token" };
            let r = send(json!({"id": 1, "method": "auth", "params": {field: self.token}}))?;
            if failed(&r) {
                bail!("{}: {}", self.app, r.get("error").map(J::to_string).unwrap_or("None".into()));
            }
        }
        let mut req = json!({"id": 2, "method": method, "params": if params.is_null() { json!({}) } else { params }});
        if style == Auth::PerRequest {
            req["token"] = json!(self.token);
        }
        let r = send(req)?;
        // ({"ok": …} replies, or JSON-RPC's result / error: pdfcraft.)
        if failed(&r) {
            bail!("{} {method}: {}", self.app, r.get("error").map(J::to_string).unwrap_or("None".into()));
        }
        Ok(r.get("result").cloned().unwrap_or(J::Null))
    }
}

/// How an item runs.
#[derive(Clone, Debug, PartialEq)]
pub enum Run {
    Method(String, J),
    Keys(String),
    Url(String),
}

/// A node: a separator, a submenu, or an item.
#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    Sep,
    Sub { label: String, children: Vec<Node> },
    Item { label: String, shortcut: String, enabled: bool, checked: Option<bool>, run: Option<Run> },
}

fn s(r: &J, k: &str) -> String {
    r.get(k).and_then(J::as_str).unwrap_or("").to_owned()
}

fn rows(v: J) -> Vec<J> {
    match v { J::Array(a) => a, _ => vec![] }
}

/// Flat rows with a path of menu titles into nested nodes, in order.
fn tree_from_paths(rows: &[J], key_path: impl Fn(&J) -> Vec<String>, make: impl Fn(&J) -> Option<Node>) -> Vec<Node> {
    // Built as an arena, then folded: nodes keep the order they appeared.
    struct A { label: String, kids: Vec<Result<usize, Node>> }
    let mut arena: Vec<A> = vec![A { label: String::new(), kids: vec![] }];
    let mut index: HashMap<Vec<String>, usize> = HashMap::new();
    for r in rows {
        let path = key_path(r);
        if path.is_empty() {
            continue;
        }
        let (mut parent, mut sofar) = (0usize, Vec::new());
        for t in path {
            sofar.push(t.clone());
            let node = match index.get(&sofar) {
                Some(&n) => n,
                None => {
                    arena.push(A { label: t, kids: vec![] });
                    let n = arena.len() - 1;
                    index.insert(sofar.clone(), n);
                    arena[parent].kids.push(Ok(n));
                    n
                }
            };
            parent = node;
        }
        if let Some(n) = make(r) {
            arena[parent].kids.push(Err(n));
        }
    }
    fn fold(arena: &mut Vec<A>, i: usize) -> Vec<Node> {
        let kids = std::mem::take(&mut arena[i].kids);
        kids.into_iter().map(|k| match k {
            Ok(n) => { let children = fold(arena, n); Node::Sub { label: arena[n].label.clone(), children } }
            Err(node) => node,
        }).collect()
    }
    fold(&mut arena, 0)
}

fn checked_of(r: &J) -> Option<bool> {
    r.get("checked").and_then(J::as_bool)
}

fn flat(rows: &[J], run: impl Fn(&J) -> Option<Run>, sep_id: Option<&str>) -> Vec<Node> {
    tree_from_paths(rows, |r| {
        let p = r.get("path").filter(|p| truthy(Some(p))).or_else(|| r.get("menu"));
        p.and_then(J::as_array).map(|a| a.iter().map(|x| x.as_str().map(str::to_owned).unwrap_or_else(|| x.to_string())).collect()).unwrap_or_default()
    }, |r| {
        if sep_id.is_some() && r.get("id").and_then(J::as_str) == sep_id {
            return Some(Node::Sep);
        }
        Some(Node::Item { label: s(r, "label"), shortcut: craft_shortcut(r.get("shortcut")),
                          enabled: r.get("enabled").map(|e| truthy(Some(e))).unwrap_or(true), checked: checked_of(r), run: run(r) })
    })
}

fn id_with_params(r: &J, mut base: Map<String, J>) -> J {
    if truthy(r.get("params")) {
        base.insert("params".into(), r["params"].clone());
    }
    J::Object(base)
}

fn photocraft(c: &CraftConn) -> Result<Vec<Node>> {
    let rows = rows(c.call("ui.menu.list", J::Null)?);
    Ok(flat(&rows, |r| {
        let mut m = Map::new();
        m.insert("id".into(), r.get("id").cloned().unwrap_or(J::Null));
        m.insert("wait".into(), J::Bool(false));
        Some(Run::Method("ui.menu.invoke".into(), id_with_params(r, m)))
    }, Some("---")))
}

fn idparams(c: &CraftConn) -> Result<Vec<Node>> {
    // effectcraft, filmcraft
    let rows = rows(c.call("ui.menu.list", J::Null)?);
    Ok(flat(&rows, |r| {
        let mut m = Map::new();
        m.insert("id".into(), r.get("id").cloned().unwrap_or(J::Null));
        Some(Run::Method("ui.menu.invoke".into(), id_with_params(r, m)))
    }, None))
}

fn vectorcraft(c: &CraftConn) -> Result<Vec<Node>> {
    let rows = rows(c.call("ui.menu.list", J::Null)?);
    let mut tree = flat(&rows, |r| {
        let cmd = r.get("command").filter(|c| truthy(Some(c)))?.clone();
        let params = r.get("params").cloned().unwrap_or(J::Null);
        let label = s(r, "label");
        if label.ends_with('…') && truthy(Some(&params)) {
            // A click on a "…" item asks for its parameters first (menus/invoke.rs).
            return Some(Run::Method("ui.menu.invoke".into(), json!({"command": "ui.paramDialog",
                "params": {"command": cmd, "label": label.trim_end_matches('…'), "params": params}})));
        }
        Some(Run::Method("ui.menu.invoke".into(), json!({"command": cmd, "params": if truthy(Some(&params)) { params } else { json!({}) }})))
    }, None);
    disable_unrunnable(&mut tree);
    Ok(tree)
}

fn disable_unrunnable(nodes: &mut [Node]) {
    for n in nodes {
        match n {
            Node::Sub { children, .. } => disable_unrunnable(children),
            Node::Item { run: None, enabled, .. } => *enabled = false,
            _ => {}
        }
    }
}

fn nested(c: &CraftConn, method: &str) -> Result<Vec<Node>> {
    // cadcraft, lightcraft
    fn conv(nodes: &[J]) -> Vec<Node> {
        nodes.iter().map(|n| {
            let kind = n.get("kind").and_then(J::as_str);
            if kind == Some("separator") {
                Node::Sep
            } else if n.get("children").is_some() || kind == Some("submenu") {
                Node::Sub { label: s(n, "label"), children: conv(n.get("children").and_then(J::as_array).map(Vec::as_slice).unwrap_or(&[])) }
            } else {
                let cmd = n.get("command").filter(|c| truthy(Some(c))).or_else(|| n.get("id")).cloned().unwrap_or(J::Null);
                let mut params = Map::new();
                params.insert("command".into(), cmd.clone());
                if truthy(n.get("params")) {
                    params.insert("params".into(), n["params"].clone());
                }
                let has = truthy(Some(&cmd));
                Node::Item { label: s(n, "label"), shortcut: craft_shortcut(n.get("shortcut")),
                             enabled: n.get("enabled").map(|e| truthy(Some(e))).unwrap_or(true) && has,
                             checked: checked_of(n), run: has.then(|| Run::Method("ui.menu.invoke".into(), J::Object(params))) }
            }
        }).collect()
    }
    Ok(conv(&rows(c.call(method, J::Null)?)))
}

fn soundcraft(c: &CraftConn) -> Result<Vec<Node>> {
    let rows = rows(c.call("ui.menu.list", J::Null)?);
    for r in &rows {
        if r.get("path").and_then(J::as_str).is_none() {
            bail!("'path'");
        }
    }
    Ok(tree_from_paths(&rows, |r| {
        let p: Vec<String> = s(r, "path").split(" > ").map(str::to_owned).collect();
        p[..p.len() - 1].to_vec()
    }, |r| {
        let path = s(r, "path");
        let label = path.split(" > ").last().unwrap_or("").to_owned();
        let cmd = r.get("command").filter(|c| truthy(Some(c))).cloned();
        let run = cmd.as_ref().map(|cmd| {
            let mut m = Map::new();
            m.insert("path".into(), json!(path));
            m.insert("id".into(), cmd.clone());
            Run::Method("ui.menu.invoke".into(), J::Object(m))
        });
        Some(Node::Item { label, shortcut: String::new(), enabled: cmd.is_some(), checked: None, run })
    }))
}

/// ui.menu.list is the static table (ids only, "-" separators, ">Name"
/// … "<" submenus); labels and enabled from engine.commands, as its Mac
/// menu takes them.
fn designcraft(c: &CraftConn) -> Result<Vec<Node>> {
    let table = rows(c.call("ui.menu.list", J::Null)?);
    let mut labels: HashMap<String, J> = HashMap::new();
    for cmd in rows(c.call("engine.commands", J::Null)?) {
        let Some(cid) = cmd.get("id").and_then(J::as_str).filter(|s| !s.is_empty()).map(str::to_owned) else { continue };
        if truthy(cmd.get("ui")) || !labels.contains_key(&cid) {
            labels.insert(cid, cmd);
        }
    }
    let mut out = Vec::new();
    for entry in table {
        let (title, entries) = match &entry {
            J::Array(a) if a.len() == 2 => (a[0].as_str().unwrap_or("").to_owned(), rows(a[1].clone())),
            _ => bail!("bad menu table"),
        };
        // A stack of (label, children) for the submenus open while reading.
        let mut stack: Vec<(String, Vec<Node>)> = vec![(title, vec![])];
        for e in entries {
            let e = e.as_str().unwrap_or("").to_owned();
            if e == "-" {
                stack.last_mut().unwrap().1.push(Node::Sep);
            } else if let Some(name) = e.strip_prefix('>') {
                stack.push((name.to_owned(), vec![]));
            } else if e == "<" {
                if stack.len() > 1 {
                    let (l, kids) = stack.pop().unwrap();
                    stack.last_mut().unwrap().1.push(Node::Sub { label: l, children: kids });
                }
            } else {
                let ident = match e.split_once(':') { Some((_, r)) => r.split('|').next().unwrap_or("").to_owned(), None => e.clone() };
                let parts: Vec<&str> = e.split('|').collect();
                let fixed = parts.get(1).copied().unwrap_or("");
                let params: Option<J> = match parts.get(2) { Some(p) => Some(serde_json::from_str(p)?), None => None };
                if matches!(ident.as_str(), "window.panel" | "window.workspace" | "window.brightness") {
                    continue; // (submenus the app expands from its own state)
                }
                let info = labels.get(&ident).cloned().unwrap_or(json!({}));
                let mut run = Map::new();
                run.insert("command".into(), json!(ident));
                if let Some(p) = params.filter(|p| truthy(Some(p))) {
                    run.insert("params".into(), p);
                }
                let label = if !fixed.is_empty() { fixed.to_owned() } else {
                    info.get("label").and_then(J::as_str).filter(|s| !s.is_empty()).map(str::to_owned).unwrap_or_else(|| ident.clone())
                };
                stack.last_mut().unwrap().1.push(Node::Item { label, shortcut: craft_shortcut(info.get("shortcut")),
                    enabled: info.get("enabled").map(|e| truthy(Some(e))).unwrap_or(true), checked: None,
                    run: Some(Run::Method("ui.menu.invoke".into(), J::Object(run))) });
            }
        }
        // (Submenus left open: the stack's bottom keeps only what was closed.)
        while stack.len() > 1 {
            let (l, kids) = stack.pop().unwrap();
            stack.last_mut().unwrap().1.push(Node::Sub { label: l, children: kids });
        }
        let (l, kids) = stack.pop().unwrap();
        out.push(Node::Sub { label: l, children: kids });
    }
    Ok(out)
}

/// gridcraft lists no menu: its Mac menu's static table, generated from
/// its source (menus/craft/gridcraft.json, gen-craft-mac-menu.py).
fn gridcraft(_c: &CraftConn) -> Result<Vec<Node>> {
    let data: J = serde_json::from_str(&std::fs::read_to_string(super::extras::catalog_dir().join("craft").join("gridcraft.json"))?)?;
    fn conv(items: &[J]) -> Result<Vec<Node>> {
        items.iter().map(|it| {
            Ok(if truthy(it.get("separator")) {
                Node::Sep
            } else if let Some(sub) = it.get("items") {
                Node::Sub { label: s(it, "label"), children: conv(sub.as_array().map(Vec::as_slice).unwrap_or(&[]))? }
            } else {
                let r = it.get("run").ok_or_else(|| anyhow!("'run'"))?;
                let run = if let Some(k) = r.get("keys") {
                    Run::Keys(k.as_str().unwrap_or("").into())
                } else if let Some(u) = r.get("url") {
                    Run::Url(u.as_str().unwrap_or("").into())
                } else {
                    Run::Method(r.get("method").and_then(J::as_str).ok_or_else(|| anyhow!("'method'"))?.into(),
                                r.get("params").cloned().ok_or_else(|| anyhow!("'params'"))?)
                };
                Node::Item { label: s(it, "label"), shortcut: s(it, "shortcut"), enabled: true, checked: None, run: Some(run) }
            })
        }).collect()
    }
    data.get("menus").and_then(J::as_array).ok_or_else(|| anyhow!("'menus'"))?.iter().map(|m| {
        Ok(Node::Sub { label: s(m, "title"), children: conv(m.get("items").and_then(J::as_array).map(Vec::as_slice).unwrap_or(&[]))? })
    }).collect()
}

// Apps with no macOS menu: their ribbon (or in-app menu) from their command
// catalog, each command's place in it as "Tab › Group" (deckcraft `menu`,
// wordcraft `location`) or a menu name (figcraft, pdfcraft). Tabs become
// menus, groups submenus, in the order the catalog lists them.
const ORDER_FIRST: &[&str] = &["File", "Edit"];
const ORDER_LAST: &[&str] = &["Window", "Help"];

/// Whether a catalog command's params description ("{theme?: name,
/// size?: [w,h]}", '{"text": string, "raw"?: bool}') names a required
/// one: such a command can't run from a menu click (deckcraft and
/// wordcraft run commands as scripts do, with no dialog asking).
pub fn required_params(desc: Option<&J>) -> bool {
    static PARAM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"^\s*"?([A-Za-z_][\w.]*)"?\s*(\?)?\s*:"#).unwrap());
    let Some(desc) = desc.and_then(J::as_str).filter(|d| !d.is_empty()) else { return false };
    let Some(start) = desc.find('{') else { return false };
    let mut depth = 0;
    let mut part = String::new();
    let mut parts = Vec::new();
    for ch in desc[start + 1..].chars() {
        if "{[(".contains(ch) {
            depth += 1;
        } else if "}])".contains(ch) {
            if depth == 0 {
                break;
            }
            depth -= 1;
        }
        if ch == ',' && depth == 0 {
            parts.push(std::mem::take(&mut part));
        } else {
            part.push(ch);
        }
    }
    parts.push(part);
    parts.iter().any(|p| PARAM.captures(p).is_some_and(|m| m.get(2).is_none()))
}

fn from_catalog(rows: &[J], path_of: impl Fn(&J) -> Vec<String>, run_of: impl Fn(&J) -> Option<Run>, tabs: Option<&[&str]>) -> Vec<Node> {
    // Arena again: menus and their groups in catalog order.
    struct A { label: String, kids: Vec<Result<usize, Node>> }
    let mut arena: Vec<A> = Vec::new();
    let mut tops: Vec<usize> = Vec::new();
    let mut index: HashMap<Vec<String>, usize> = HashMap::new();
    for r in rows {
        let path = path_of(r);
        if path.is_empty() {
            continue;
        }
        let Some(run) = run_of(r) else { continue };
        let mut parent: Option<usize> = None;
        let mut sofar = Vec::new();
        for t in path {
            sofar.push(t.clone());
            let node = match index.get(&sofar) {
                Some(&n) => n,
                None => {
                    arena.push(A { label: t, kids: vec![] });
                    let n = arena.len() - 1;
                    index.insert(sofar.clone(), n);
                    match parent { None => tops.push(n), Some(p) => arena[p].kids.push(Ok(n)) }
                    n
                }
            };
            parent = Some(node);
        }
        let label = r.get("label").filter(|l| truthy(Some(l))).or_else(|| r.get("id")).map(|l| l.as_str().map(str::to_owned).unwrap_or_else(|| l.to_string())).unwrap_or_default();
        arena[parent.unwrap()].kids.push(Err(Node::Item { label, shortcut: craft_shortcut(r.get("shortcut")),
            enabled: r.get("enabled").map(|e| truthy(Some(e))).unwrap_or(true), checked: None, run: Some(run) }));
    }
    fn fold(arena: &mut Vec<A>, i: usize) -> Node {
        let kids = std::mem::take(&mut arena[i].kids);
        let children = kids.into_iter().map(|k| match k { Ok(n) => fold(arena, n), Err(n) => n }).collect();
        Node::Sub { label: arena[i].label.clone(), children }
    }
    let mut menus: Vec<Node> = tops.into_iter().map(|t| fold(&mut arena, t)).collect();
    let label = |m: &Node| match m { Node::Sub { label, .. } => label.clone(), _ => String::new() };
    let rank = |m: &Node| {
        let t = label(m);
        if let Some(i) = ORDER_FIRST.iter().position(|x| *x == t) { (0, i) } else if let Some(i) = ORDER_LAST.iter().position(|x| *x == t) { (2, i) } else { (1, 0) }
    };
    menus.sort_by_key(rank); // (stable: ribbon order in between)
    if let Some(tabs) = tabs {
        // A ribbon has a tab for every selection (Picture Format, Table
        // Design...): its main tabs are the menus, in ribbon order, and the
        // rest go under More, before Window and Help.
        let main: Vec<Node> = tabs.iter().filter_map(|t| menus.iter().find(|m| label(m) == *t).cloned()).collect();
        let tail: Vec<Node> = menus.iter().filter(|m| ORDER_LAST.contains(&label(m).as_str()) && !tabs.contains(&label(m).as_str())).cloned().collect();
        let more: Vec<Node> = menus.iter().filter(|m| !tabs.contains(&label(m).as_str()) && !tail.contains(m)).cloned().collect();
        menus = main;
        if !more.is_empty() {
            menus.push(Node::Sub { label: "More".into(), children: more });
        }
        menus.extend(tail);
    }
    menus
}

/// A menu path as a list: "Home › Font" (sep "›"), "Text/Alignment"
/// (sep "/") or a list.
fn split_path(p: Option<&J>, sep: &str) -> Vec<String> {
    match p {
        Some(J::String(s)) => s.split(sep).map(str::trim).filter(|x| !x.is_empty()).map(str::to_owned).collect(),
        Some(J::Array(a)) => a.iter().map(|x| x.as_str().map(str::to_owned).unwrap_or_else(|| x.to_string())).collect(),
        _ => vec![],
    }
}

fn deckcraft(c: &CraftConn) -> Result<Vec<Node>> {
    let rows = rows(c.call("engine.commands", J::Null)?);
    Ok(from_catalog(&rows, |r| split_path(r.get("menu"), "›"),
        |r| (!required_params(r.get("params"))).then(|| Run::Method("engine.execute".into(), json!({"command": r.get("id")}))),
        Some(&["File", "Edit", "Home", "Insert", "Draw", "Design", "Transitions", "Animations", "Slide Show", "Review", "View", "Arrange"])))
}

fn wordcraft(c: &CraftConn) -> Result<Vec<Node>> {
    let rows = rows(c.call("engine.commands", J::Null)?);
    Ok(from_catalog(&rows, |r| split_path(r.get("location"), "›"),
        |r| (!required_params(r.get("params"))).then(|| Run::Method("engine.execute".into(), json!({"command": r.get("id")}))),
        Some(&["File", "Editing", "Home", "Insert", "Draw", "Design", "Layout", "References", "Mailings", "Review", "View", "Developer"])))
}

fn figcraft(c: &CraftConn) -> Result<Vec<Node>> {
    let rows = rows(c.call("engine.commands", J::Null)?);
    // (ui.menu.invoke runs an item as its menu does, dialogs included.)
    Ok(from_catalog(&rows, |r| split_path(r.get("menu"), "/"), |r| Some(Run::Method("ui.menu.invoke".into(), json!({"id": r.get("id")}))), None))
}

fn pdfcraft(c: &CraftConn) -> Result<Vec<Node>> {
    let r = c.call("ui.commands", J::Null)?;
    let rows = match r { J::Object(ref m) if m.contains_key("commands") => rows(m["commands"].clone()), r => rows(r) };
    Ok(from_catalog(&rows, |r| split_path(r.get("menu"), "/"), |r| Some(Run::Method("ui.command".into(), json!({"id": r.get("id")}))), None))
}

fn reader(app: &str) -> fn(&CraftConn) -> Result<Vec<Node>> {
    match app {
        "deckcraft" => deckcraft,
        "figcraft" => figcraft,
        "pdfcraft" => pdfcraft,
        "wordcraft" => wordcraft,
        "cadcraft" => |c| nested(c, "ui.menu.list"),
        "designcraft" => designcraft,
        "effectcraft" | "filmcraft" => idparams,
        "gridcraft" => gridcraft,
        "lightcraft" => |c| nested(c, "ui.menu.tree"),
        "photocraft" => photocraft,
        "soundcraft" => soundcraft,
        _ => vectorcraft,
    }
}

const FIRST_ID: i64 = -7000;

/// A craft app window's menus from its control server: read when the
/// window is focused and again when a menu opens (enabled/checked states
/// are live), items run through the server (keys through arbor for the
/// few its Mac menu sends as keys).
pub struct CraftMenu {
    pub key: String,
    pub info: Map<String, J>,
    window: i64,
    alive: bool,
    conn: CraftConn,
    runs: HashMap<i64, Option<Run>>,
    busy: bool,
    again: bool,
}

impl CraftMenu {
    pub fn new(key: &str, info: Map<String, J>, window: i64) -> Result<Rc<RefCell<CraftMenu>>> {
        let conn = CraftConn::new(&info)?;
        let me = Rc::new(RefCell::new(CraftMenu { key: key.into(), info, window, alive: true, conn, runs: HashMap::new(), busy: false, again: false }));
        CraftMenu::fetch(&me);
        Ok(me)
    }

    pub fn app(&self) -> String {
        self.info.get("app").and_then(J::as_str).unwrap_or("").to_owned()
    }

    pub fn request(&self) -> J {
        json!({"cmd": "watch", "key": self.key, "kind": "craft", "app": self.app()})
    }

    pub fn stop(&mut self) {
        self.alive = false;
    }

    pub fn fetch(me: &Rc<RefCell<CraftMenu>>) {
        let (conn, app) = {
            let mut b = me.borrow_mut();
            if b.busy {
                b.again = true;
                return;
            }
            b.busy = true;
            (b.conn.clone(), b.app())
        };
        let w = Rc::downgrade(me);
        let read = reader(&app);
        rt::spawn(move || read(&conn).map_err(|e| format!("craft menu {app}: {e}")), move |r| {
            let Some(me) = w.upgrade() else { return };
            match r {
                Ok(tree) => CraftMenu::emit(&me, tree),
                Err(msg) => {
                    let mut b = me.borrow_mut();
                    b.busy = false;
                    err(msg);
                    if b.alive && b.runs.is_empty() {
                        out(&json!({"type": "none", "key": b.key}));
                    }
                }
            }
        });
    }

    fn emit(me: &Rc<RefCell<CraftMenu>>, tree: Vec<Node>) {
        let again = {
            let mut b = me.borrow_mut();
            b.busy = false;
            std::mem::take(&mut b.again)
        };
        if again {
            CraftMenu::fetch(me);
        }
        let mut b = me.borrow_mut();
        if !b.alive {
            return;
        }
        b.runs = HashMap::new();
        let mut counter = FIRST_ID;
        fn conv(nodes: Vec<Node>, counter: &mut i64, runs: &mut HashMap<i64, Option<Run>>) -> Vec<J> {
            let mut res = Vec::new();
            for n in nodes {
                let nid = *counter;
                *counter -= 1;
                match n {
                    Node::Sep => res.push(separator(nid)),
                    Node::Sub { label, children } => {
                        let kids = conv(children, counter, runs);
                        if !kids.is_empty() {
                            res.push(submenu(nid, &label, kids));
                        }
                    }
                    Node::Item { label, shortcut, enabled, checked, run } => {
                        let mut it = item(nid, &label);
                        set(&mut it, "shortcut", shortcut);
                        set(&mut it, "enabled", enabled && run.is_some());
                        if let Some(c) = checked {
                            set(&mut it, "toggleType", "checkmark");
                            set(&mut it, "toggleState", if c { 1 } else { 0 });
                        }
                        runs.insert(nid, run);
                        res.push(it);
                    }
                }
            }
            res
        }
        let mut runs = HashMap::new();
        let kids = conv(tree, &mut counter, &mut runs);
        b.runs = runs;
        let mut root = item(0, "");
        set(&mut root, "children", kids);
        out(&json!({"type": "menu", "key": b.key, "source": "craft", "menu": root}));
    }

    pub fn click(me: &Rc<RefCell<CraftMenu>>, nid: i64) {
        let (run, window, conn) = {
            let b = me.borrow();
            let Some(Some(run)) = b.runs.get(&nid) else { return };
            (run.clone(), b.window, b.conn.clone())
        };
        match run {
            Run::Keys(k) => {
                if window != 0 {
                    send_keys_later(window, k);
                }
            }
            Run::Url(u) => {
                if u.starts_with("https://") {
                    let _ = hearth_common::apps::open(&u);
                }
            }
            Run::Method(method, params) => {
                // After hearth's menu has closed and the window has the keyboard.
                let w = Rc::downgrade(me);
                rt::later(120, move || {
                    rt::spawn(move || conn.call(&method, params).map_err(|e| e.to_string()), move |r| match r {
                        Ok(_) => { if let Some(m) = w.upgrade() { CraftMenu::fetch(&m) } }
                        Err(e) => err(e),
                    });
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn required() {
        assert!(!required_params(Some(&json!("{theme?: name, size?: [w,h]}"))));
        assert!(required_params(Some(&json!(r#"{"text": string, "raw"?: bool}"#))));
        assert!(!required_params(None));
    }

    #[test]
    fn shortcuts() {
        assert_eq!(craft_shortcut(Some(&json!("Cmd+Shift+S"))), "Ctrl+Shift+S");
    }

    #[test]
    fn paths_tree() {
        let rows = vec![json!({"path": ["File"], "label": "New", "id": "a"}), json!({"path": ["File", "Recent"], "label": "x", "id": "b"}),
                        json!({"menu": ["Edit"], "label": "Undo", "id": "c", "checked": true}), json!({"path": ["File"], "label": "Quit", "id": "d"})];
        let t = flat(&rows, |r| Some(Run::Method("m".into(), r["id"].clone())), None);
        assert_eq!(t.len(), 2);
        let Node::Sub { label, children } = &t[0] else { panic!() };
        assert_eq!(label, "File");
        assert_eq!(children.len(), 3); // New, Recent, Quit in order
        assert!(matches!(&children[1], Node::Sub { label, .. } if label == "Recent"));
    }

    #[test]
    fn catalog_order() {
        let rows = vec![json!({"id": "a", "menu": "Help › About"}), json!({"id": "b", "menu": "Home › Font"}),
                        json!({"id": "c", "menu": "File"}), json!({"id": "d", "menu": "Picture Format"})];
        let m = from_catalog(&rows, |r| split_path(r.get("menu"), "›"), |r| Some(Run::Method("x".into(), r["id"].clone())), Some(&["File", "Home"]));
        let labels: Vec<String> = m.iter().map(|n| match n { Node::Sub { label, .. } => label.clone(), _ => String::new() }).collect();
        assert_eq!(labels, ["File", "Home", "More", "Help"]);
    }
}
