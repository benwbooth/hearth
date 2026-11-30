//! The app API.
//!
//! Any app can use the desktop's models through an OpenAI-compatible server
//! on 127.0.0.1 (README "AI > Apps"), with the same models, cloud rule and
//! memory manager as the assistant. Requests need the bearer token; apps find
//! both in $XDG_RUNTIME_DIR/hearth/ai-api.json (readable only by you):
//!
//!   {"url": "http://127.0.0.1:18380/v1", "token": "...", "pid": 1234, "version": 1}
//!
//!   GET  /v1/models            "default" and "fast" (Settings > AI > Apps), then
//!                              every language model as "<provider>/<model>";
//!                              each entry's "hearth" says what it runs on.
//!                              An app may also name a model its own way
//!                              ("qwen3.5:4b", "lmstudio/x"): whatever runs a
//!                              model by that name answers
//!   POST /v1/chat/completions  OpenAI chat, streamed or not; tools pass through
//!                              to local servers.
//!   POST /v1/completions       plain text continuation (autocomplete with a base
//!                              coder model; "suffix" for fill-in-the-middle
//!                              where the server takes it), local models only.
//!                              Cloud CLIs answer only with ai.allowCloud, as
//!                              one non-streamed reply.

use crate::arbiter::{caller_app, key_of, make_room_for, note_user, ARB};
use crate::config::*;
use crate::providers::*;
use crate::util::*;
use anyhow::{anyhow, Result};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::unix::fs::OpenOptionsExt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

pub const API_PORT: u16 = 18380;

pub fn api_file() -> String {
    hearth_common::env("HEARTH_AI_API_FILE").unwrap_or_else(|| {
        format!("{}/hearth/ai-api.json", hearth_common::env("XDG_RUNTIME_DIR").unwrap_or_else(|| "/tmp".into()))
    })
}

fn token_file() -> String { format!("{}/hearth/ai-api-token", crate::models::state_home()) }

fn write_private(path: &str, text: &str) -> std::io::Result<()> {
    let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(path)?;
    f.write_all(text.as_bytes())
}

/// Kept across restarts, so an app configured by hand keeps working.
pub fn api_token() -> String {
    let t = read(token_file()).trim().to_string();
    if !t.is_empty() { return t; }
    let t = token_urlsafe(32);
    let f = token_file();
    let _ = std::fs::create_dir_all(dirname(&f));
    let _ = write_private(&f, &format!("{t}\n"));
    t
}

/// providers() looks at every process: reuse it for a while, so typing in an
/// app (a request per keystroke pause) stays quick.
static API_PROVS: LazyLock<Mutex<(f64, String, Option<Arc<Providers>>)>> = LazyLock::new(|| Mutex::new((0.0, String::new(), None)));

fn api_providers(cfg: &Value, fresh: bool) -> Arc<Providers> {
    let sig = dumps(cfg, &SORTED);
    let mut c = API_PROVS.lock().unwrap();
    if fresh || c.2.is_none() || c.1 != sig || now() - c.0 > 20.0 {
        *c = (now(), sig, Some(Arc::new(providers(cfg))));
    }
    c.2.clone().unwrap()
}

/// (provider, model) behind "default" / "fast": Settings > AI > Apps, else the assistant's.
fn api_alias(cfg: &Value, name: &str) -> (String, String) {
    let mut f = Value::Null;
    if name == "fast" { f = cfg.g("appsFast").clone(); }
    if !f.t("provider") { f = cfg.g("apps").clone(); }
    if !f.t("provider") { f = cfg.g("assistant").clone(); }
    (gs(&f, "provider", ""), gs(&f, "model", ""))
}

fn api_resolve(cfg: &Value, name: &str) -> (String, String) {
    if ["", "default", "hearth", "fast"].contains(&name) { return api_alias(cfg, name); }
    if let Some((a, b)) = name.split_once('/') { return (a.into(), b.into()); }
    (String::new(), name.into())
}

fn api_label(p: Option<&Provider>, pid: &str, model: &str) -> String {
    let Some(p) = p else { return format!("{} (turned off)", if model.is_empty() { pid } else { model }) };
    if pid.starts_with("service:") { return p.label.clone(); }
    let name = if pid == "gguf" { basename(&crate::util::stem(model)) } else { model.to_string() };
    format!("{name} ({})", p.label)
}

pub fn api_models(cfg: &Value) -> Vec<Value> {
    let provs = api_providers(cfg, false);
    let cloud = gb(cfg, "allowCloud", false);
    let usable = |p: Option<&Provider>| p.is_some_and(|p| cloud || !p.is_cli());
    let mut out = Vec::new();
    for alias in ["default", "fast"] {
        let (pid, model) = api_alias(cfg, alias);
        let p = provs.get(&pid);
        out.push(json!({"id": alias, "object": "model", "owned_by": "hearth",
                        "hearth": {"provider": pid, "model": model, "label": api_label(p, &pid, &model),
                                   "available": usable(p), "cloud": p.is_some_and(|p| p.is_cli())}}));
    }
    let inv = { let i = ARB.inv_items(); if i.is_empty() { ARB.last_or_snapshot().arr("installed").to_vec() } else { i } };
    let mut seen = std::collections::HashSet::new();
    for it in &inv {
        if it.s("category") != "llm" { continue; }
        for r in it.arr("runners") {
            let p = provs.get(r.s("provider"));
            let mid = format!("{}/{}", r.s("provider"), r.s("model"));
            if usable(p) && seen.insert(mid.clone()) {
                out.push(json!({"id": mid, "object": "model", "owned_by": r.s("provider"),
                                "hearth": {"provider": r.s("provider"), "model": r.s("model"),
                                           "label": api_label(p, r.s("provider"), r.s("model")), "available": true}}));
            }
        }
    }
    for p in provs.iter() {
        if p.is_cli() && cloud && p.cli_bin().is_some() {
            for m in p.cli_models() {
                out.push(json!({"id": format!("{}/{m}", p.id), "object": "model", "owned_by": p.id,
                                "hearth": {"provider": p.id, "model": m, "label": format!("{} {m}", p.label),
                                           "available": true, "cloud": true}}));
            }
        }
    }
    out
}

/// (provider, model) of a runner whose model or file is called `name` (one
/// already loaded first), else ("", name).
fn api_find(cfg: &Value, name: &str) -> (String, String) {
    let provs = api_providers(cfg, false);
    let st = ARB.last_or_snapshot();
    let loaded: std::collections::HashSet<String> = st.arr("loaded").iter().map(|e| e.s("key").to_string()).collect();
    let mut hits: Vec<(bool, String, String)> = Vec::new();
    let inv = { let i = ARB.inv_items(); if i.is_empty() { st.arr("installed").to_vec() } else { i } };
    for it in &inv {
        for r in it.arr("runners") {
            if provs.get(r.s("provider")).is_some() && (name == r.s("model") || name == it.s("name")) {
                let key = key_of(r.s("provider"), r.s("model"));
                hits.push((!loaded.contains(&key), r.s("provider").into(), r.s("model").into()));
            }
        }
    }
    if hits.is_empty() { return (String::new(), name.into()); }
    hits.sort_by_key(|h| h.0);
    (hits[0].1.clone(), hits[0].2.clone())
}

/// A cloud CLI: the conversation as one prompt, its answer as the reply.
fn api_cli_reply(p: &Provider, model: &str, messages: &[Value]) -> Result<String> {
    let text = |c: &Value| -> String {
        match c {
            Value::Array(a) => a.iter().filter(|x| x.is_object()).map(|x| x.s("text").to_string()).collect::<Vec<_>>().join(" "),
            Value::Null => String::new(),
            v => py_str(v),
        }
    };
    let convo = messages.iter().map(|m| format!("{}: {}", gs(m, "role", "user").to_uppercase(), text(m.g("content"))))
        .collect::<Vec<_>>().join("\n\n");
    let prompt = format!("Answer the last USER message for the app that sent this conversation. Do not use any tools of \
                          your own and do not edit files. Reply with the answer only.\n\n{convo}");
    let h = home();
    let r = run_opts(&p.cli_command(model, &prompt), Opts { timeout: 240.0, cwd: Some(&h), new_session: false })?;
    let out = r.stdout.trim().to_string();
    if r.timed_out { anyhow::bail!("{} timed out after 240 seconds", p.label); }
    if r.code != 0 && out.is_empty() { anyhow::bail!("{}", last_line(&r.stderr, &format!("{} failed", p.label))); }
    Ok(out)
}

/// Where the model's server takes OpenAI chat, starting it when hearth starts it.
fn api_chat_url(p: &Provider, model: &str) -> Result<String> {
    match p.kind {
        Kind::Ollama => Ok(format!("{}/v1/chat/completions", p.url)),
        Kind::Gguf { .. } => {
            let mut r = gguf_running().into_iter().find(|x| x.path == model);
            if r.is_none() {
                p.load(model, 60)?;
                r = gguf_running().into_iter().find(|x| x.path == model);
            }
            let r = r.ok_or_else(|| anyhow!("couldn't start a server for {model}"))?;
            Ok(format!("http://127.0.0.1:{}/v1/chat/completions", r.port))
        }
        _ => p.chat_url(),
    }
}

// --- a small HTTP/1.0 server: one request per connection, the reply ends
// when it closes (what Python's BaseHTTPRequestHandler did here).

pub struct Request {
    pub method: String,
    pub path: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Request {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }
}

pub fn read_request(stream: &TcpStream) -> std::io::Result<Request> {
    let mut r = BufReader::new(stream.try_clone()?);
    let mut line = String::new();
    r.read_line(&mut line)?;
    let mut parts = line.split_whitespace();
    let method = parts.next().unwrap_or("").to_string();
    let path = parts.next().unwrap_or("").to_string();
    let mut headers = Vec::new();
    loop {
        let mut h = String::new();
        if r.read_line(&mut h)? == 0 { break; }
        let h = h.trim_end_matches(['\r', '\n']);
        if h.is_empty() { break; }
        if let Some((k, v)) = h.split_once(':') { headers.push((k.trim().to_string(), v.trim().to_string())); }
    }
    let n: usize = headers.iter().find(|(k, _)| k.eq_ignore_ascii_case("content-length"))
        .and_then(|(_, v)| v.parse().ok()).unwrap_or(0);
    let mut body = vec![0u8; n];
    r.read_exact(&mut body)?;
    Ok(Request { method, path, headers, body })
}

pub fn http_date() -> String {
    chrono::Utc::now().format("%a, %d %b %Y %H:%M:%S GMT").to_string()
}

/// The status line and headers (Python's send_response + end_headers).
pub fn head(w: &mut dyn Write, code: u16, headers: &[(&str, String)]) -> std::io::Result<()> {
    let mut s = format!("HTTP/1.0 {code} {}\r\nServer: hearth-ai\r\nDate: {}\r\n", reason_phrase(code), http_date());
    for (k, v) in headers { s += &format!("{k}: {v}\r\n"); }
    s += "\r\n";
    w.write_all(s.as_bytes())
}

pub fn reply(w: &mut dyn Write, code: u16, obj: &Value) -> std::io::Result<()> {
    let data = dumps(obj, &PY);
    head(w, code, &[("Content-Type", "application/json".into()), ("Content-Length", data.len().to_string())])?;
    w.write_all(data.as_bytes())?;
    w.flush()
}

fn error(w: &mut dyn Write, code: u16, msg: &str, kind: &str) -> std::io::Result<()> {
    reply(w, code, &json!({"error": {"message": msg, "type": kind, "code": code}}))
}

fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    let mut d: usize = a.len() ^ b.len();
    for i in 0..a.len().max(b.len()) { d |= (a.get(i).copied().unwrap_or(0) ^ b.get(i).copied().unwrap_or(1)) as usize; }
    d == 0
}

fn handle(mut s: TcpStream, token: &str, server_port: u16) {
    let _ = s.set_read_timeout(Some(Duration::from_secs(60)));
    let Ok(req) = read_request(&s) else { return };
    let got = req.header("Authorization").unwrap_or("");
    if !ct_eq(got.as_bytes(), format!("Bearer {token}").as_bytes()) {
        let _ = error(&mut s, 401, &format!("Missing or wrong token: read it from {}", api_file()), "authentication_error");
        return;
    }
    let path = req.path.split('?').next().unwrap_or("").trim_end_matches('/').to_string();
    let cfg = settings();
    match req.method.as_str() {
        "GET" => {
            if path == "/v1/models" || path == "/models" {
                let _ = reply(&mut s, 200, &json!({"object": "list", "data": api_models(&cfg)}));
            } else {
                let _ = error(&mut s, 404, &format!("Not found: GET {path}"), "hearth_error");
            }
        }
        "POST" => {
            let client_port = s.peer_addr().map(|a| a.port()).unwrap_or(0);
            post(&mut s, &req, &path, &cfg, client_port, server_port);
        }
        m => {
            let _ = s.write_all(format!("HTTP/1.0 501 Unsupported method ('{m}')\r\nServer: hearth-ai\r\nContent-Type: text/html;charset=utf-8\r\n\r\n").as_bytes());
        }
    }
}

fn post(s: &mut TcpStream, req: &Request, path: &str, cfg: &Value, client_port: u16, server_port: u16) {
    let chat = path == "/v1/chat/completions" || path == "/chat/completions";
    if !chat && path != "/v1/completions" && path != "/completions" {
        let _ = error(s, 404, &format!("Not found: POST {path}"), "hearth_error");
        return;
    }
    let body: Value = match serde_json::from_slice(if req.body.is_empty() { b"{}" } else { &req.body }) {
        Ok(v) => v,
        Err(_) => { let _ = error(s, 400, "The body isn't JSON", "hearth_error"); return; }
    };
    let app = { let a = caller_app(client_port as u32, server_port as u32); if a.is_empty() { "An app".to_string() } else { a } };
    let asked = if truthy(body.g("model")) { py_str(&body["model"]) } else { String::new() };
    let (mut pid, mut model) = api_resolve(cfg, &asked);
    let mut provs = api_providers(cfg, false);
    if provs.get(&pid).is_none() { provs = api_providers(cfg, true); }
    if provs.get(&pid).is_none() {
        // An app's own name for it ("lmstudio/qwen3-4b", "qwen3.5:4b"):
        // whatever here runs a model by that name.
        (pid, model) = api_find(cfg, &model);
        provs = api_providers(cfg, false);
    }
    let Some(p) = provs.get(&pid) else {
        let _ = error(s, 404, &format!("{} isn't available: its server is off or gone. Choose a model in Settings > AI.",
                                       if asked.is_empty() { "The model" } else { &asked }), "model_not_found");
        return;
    };
    let stream = body.t("stream");
    let res = (|| -> Result<()> {
        if p.is_cli() {
            if !chat {
                error(s, 400, &format!("{} can't continue text (no /completions): use a local model", p.label), "hearth_error")?;
                return Ok(());
            }
            if !gb(cfg, "allowCloud", false) {
                error(s, 403, &format!("{} sends what you type to the cloud. Allow cloud AI in Settings > AI first.", p.label),
                      "permission_error")?;
                return Ok(());
            }
            note_user(&format!("{pid}:{model}"), &app);
            let text = api_cli_reply(p, &model, body.arr("messages"))?;
            send_text(s, &text, &asked, stream)?;
            return Ok(());
        }
        let key = key_of(&pid, &model);
        note_user(&key, &app);
        let loaded = make_room_for(&pid, &model);
        if !loaded && matches!(p.kind, Kind::Service { .. } | Kind::Magnitude) {
            let t0 = now();
            p.load(&model, keep_minutes(cfg))?;
            ARB.note(&key, &[("loadSec", fl(round1(now() - t0))), ("loadMeasured", true.into())]);
        }
        let mut url = api_chat_url(p, &model)?;
        if !chat {   // plain text continuation (autocomplete, fill-in-the-middle with "suffix")
            url = format!("{}/completions", url.strip_suffix("/chat/completions").unwrap_or(&url));
        }
        let mut fwd = body.clone();
        set(&mut fwd, "model", model.clone());
        if chat && matches!(p.kind, Kind::Ollama) && !fwd.has("reasoning_effort") {
            set(&mut fwd, "reasoning_effort", "none");   // as the assistant: no thinking out loud
        }
        ARB.note(&key, &[("lastActive", fl(now()))]);
        relay(s, &url, &fwd)?;
        ARB.note(&key, &[("lastActive", fl(now()))]);
        Ok(())
    })();
    if let Err(e) = res {
        if let Some(io) = e.downcast_ref::<std::io::Error>() {
            if matches!(io.kind(), std::io::ErrorKind::BrokenPipe | std::io::ErrorKind::ConnectionReset) {
                return;   // the app gave up (a newer keystroke): drop the upstream reply too
            }
        }
        if let Some(h) = e.downcast_ref::<HttpError>().filter(|h| h.is_url_error()) {
            let _ = error(s, 502, &format!("Can't reach {} ({}). Is it running? See Settings > AI.", p.label, h.reason()), "hearth_error");
        } else {
            let _ = error(s, 500, &format!("Something went wrong: {e:#}"), "hearth_error");
        }
    }
}

/// The upstream server's reply as it comes (streamed or not), its status
/// included.
fn relay(s: &mut TcpStream, url: &str, body: &Value) -> Result<()> {
    let data = dumps(body, &PY);
    let mut r = send("POST", url, Some(data.as_bytes()), &[("Content-Type", "application/json")], None)?;
    let status = r.status().as_u16();
    let ct = r.headers().get("content-type").and_then(|v| v.to_str().ok()).unwrap_or("application/json").to_string();
    head(s, status, &[("Content-Type", ct)])?;
    let mut rd = r.body_mut().with_config().limit(u64::MAX).reader();
    let mut buf = vec![0u8; 65536];
    loop {
        let n = rd.read(&mut buf)?;
        if n == 0 { break; }
        s.write_all(&buf[..n])?;
        s.flush()?;
    }
    Ok(())
}

fn send_text(s: &mut TcpStream, text: &str, model: &str, stream: bool) -> std::io::Result<()> {
    let now = now() as i64;
    let rid = format!("chatcmpl-hearth-{now}");
    if !stream {
        return reply(s, 200, &json!({"id": rid, "object": "chat.completion", "created": now, "model": model,
                                     "choices": [{"index": 0, "finish_reason": "stop",
                                                  "message": {"role": "assistant", "content": text}}]}));
    }
    head(s, 200, &[("Content-Type", "text/event-stream".into())])?;
    for (delta, fin) in [(json!({"role": "assistant", "content": text}), Value::Null), (json!({}), Value::from("stop"))] {
        let ev = json!({"id": rid, "object": "chat.completion.chunk", "created": now, "model": model,
                        "choices": [{"index": 0, "delta": delta, "finish_reason": fin}]});
        s.write_all(format!("data: {}\n\n", dumps(&ev, &PY)).as_bytes())?;
    }
    s.write_all(b"data: [DONE]\n\n")?;
    s.flush()
}

/// Runs while ai.api.enabled is on (checked as settings change).
#[derive(Default)]
pub struct ApiServer {
    stop: Option<Arc<AtomicBool>>,
    thread: Option<std::thread::JoinHandle<()>>,
    port: u16,
}

pub static API: LazyLock<Mutex<ApiServer>> = LazyLock::new(Default::default);

impl ApiServer {
    fn wanted(cfg: &Value) -> u16 {
        let api = cfg.g("api");
        if std::env::var("HEARTH_AI_API").as_deref() == Ok("0") || api.get("enabled") == Some(&Value::Bool(false)) { return 0; }
        if let Some(p) = hearth_common::env("HEARTH_AI_API_PORT") { return p.trim().parse().unwrap_or(API_PORT); }
        if api.t("port") { return num_i(&api["port"]) as u16; }
        API_PORT
    }

    pub fn sync(&mut self, cfg: &Value) {
        let port = Self::wanted(cfg);
        if port == self.port && (self.stop.is_some() || port == 0) { return; }
        self.stop();
        if port == 0 { return; }
        let listener = match TcpListener::bind(("127.0.0.1", port)) {
            Ok(l) => l,
            Err(e) => {
                log(&format!("app API: can't listen on 127.0.0.1:{port} ({e})"));
                self.port = port;   // don't retry every 5 s; a port change retries
                return;
            }
        };
        let _ = listener.set_nonblocking(true);
        let token = api_token();
        let stop = Arc::new(AtomicBool::new(false));
        let st = stop.clone();
        let tok = token.clone();
        self.thread = Some(std::thread::spawn(move || {
            while !st.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((conn, _)) => {
                        let _ = conn.set_nonblocking(false);
                        let tok = tok.clone();
                        std::thread::spawn(move || handle(conn, &tok, port));
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(100)),
                    Err(_) => std::thread::sleep(Duration::from_millis(100)),
                }
            }
        }));
        self.stop = Some(stop);
        self.port = port;
        let f = api_file();
        let _ = std::fs::create_dir_all(dirname(&f));
        let tmp = format!("{f}.tmp");
        let info = json!({"url": format!("http://127.0.0.1:{port}/v1"), "token": token, "pid": std::process::id(), "version": 1});
        if write_private(&tmp, &dumps(&info, &PY)).is_ok() { let _ = std::fs::rename(&tmp, &f); }
    }

    pub fn stop(&mut self) {
        if let Some(st) = self.stop.take() {
            st.store(true, Ordering::SeqCst);
            if let Some(t) = self.thread.take() { let _ = t.join(); }
            let f = api_file();
            let mine = read_json(&f).is_some_and(|v| v.i("pid") == std::process::id() as i64);
            if mine { let _ = std::fs::remove_file(&f); }
        }
        self.port = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aliases() {
        let cfg = json!({"assistant": {"provider": "ollama", "model": "a"}, "appsFast": {"provider": "llamacpp", "model": "f"}});
        assert_eq!(api_resolve(&cfg, ""), ("ollama".into(), "a".into()));
        assert_eq!(api_resolve(&cfg, "fast"), ("llamacpp".into(), "f".into()));
        assert_eq!(api_resolve(&cfg, "lmstudio/x/y"), ("lmstudio".into(), "x/y".into()));
        assert_eq!(api_resolve(&cfg, "qwen3.5:4b"), ("".into(), "qwen3.5:4b".into()));
        assert!(ct_eq(b"Bearer x", b"Bearer x") && !ct_eq(b"Bearer x", b"Bearer y") && !ct_eq(b"a", b"ab"));
    }
}
