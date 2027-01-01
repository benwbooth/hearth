//! The model servers (providers): local servers (Ollama, llama.cpp's
//! llama-server in router mode, Magnitude, systemd user units that serve one
//! model such as inkling-2-mini.service, llama-servers started by hand or by
//! hearth for a lone GGUF, every other runtime found listening) and
//! coding-agent CLIs (Claude Code, Codex, Gemini, OpenCode). Each reads its state,
//! loads and unloads, and chats (the assistant's tool loop).

use crate::config::*;
use crate::models::{self as hm, Svc};
use crate::runtimes as rt;
use crate::util::*;
use crate::re;
use anyhow::{anyhow, bail, Result};
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::sync::{LazyLock, Mutex};
use std::time::Duration;

pub struct Cli { pub label: &'static str, pub bin: &'static str }

pub const CLI: &[(&str, Cli)] = &[
    ("claude", Cli { label: "Claude Code", bin: "claude" }),
    ("codex", Cli { label: "Codex", bin: "codex" }),
    ("gemini", Cli { label: "Gemini CLI", bin: "gemini" }),
    ("opencode", Cli { label: "OpenCode", bin: "opencode" }),
];

/// A tool call the model asked for.
#[derive(Clone, Debug)]
pub struct Call {
    pub name: String,
    pub args: Value,
    pub id: Option<String>,
}

pub struct RtInfo {
    pub rt: &'static Value,
    pub port: u16,
    pub pid: i64,
    pub proc_: Value,
    pub root: String,
    pub unit: String,
    pub flavor: String,
}

pub enum Kind {
    Ollama,
    /// llama-server in router mode (--models-dir): GET /models lists every
    /// GGUF with its status, POST /models/load and /models/unload switch them.
    LlamaCpp,
    /// Claude Code / Codex / Gemini CLI, one non-interactive prompt per turn.
    /// They get no tools of their own here: hearth describes its tools in the
    /// prompt and the CLI answers with a JSON line choosing one.
    Cli { bin: Option<String> },
    /// A llama-server hearth didn't start (found by its process): one model,
    /// used through its OpenAI API; "unload" stops the process.
    Instance { pid: i64, alias: String, model_path: String },
    /// Magnitude (magnitude.dev): its own engine that spreads a model over
    /// VRAM, RAM and SSD. `magnitude serve` on :10100; models are listed,
    /// loaded and stopped with its CLI, chat goes through its OpenAI API.
    Magnitude,
    /// A systemd user unit that serves one model (inkling-2-mini.service):
    /// loaded while the unit runs, Load starts it, Unload stops it. Units
    /// behind a socket (inkling-2-mini-proxy.socket) start on demand anyway.
    Service { svc: Svc, model_path: String, alias: String },
    /// Runs a GGUF nothing else is set up to run (a model file in a folder,
    /// an older quant beside a model unit's): its own llama-server in a
    /// transient user unit, hearth-gguf-<n>.service, on a free local port,
    /// with the llama.cpp build models::pick_llama_server chooses. Load
    /// starts it, Unload stops it; the memory manager treats it like a model
    /// unit.
    Gguf { cfg: Value },
    /// Any other model server found listening here (runtimes.rs): LM Studio,
    /// vLLM, SGLang, KoboldCpp, text-generation-webui, TabbyAPI, LocalAI,
    /// llamafile, Lemonade, Jan, GPT4All, Docker Model Runner, ComfyUI, or an
    /// unknown OpenAI-compatible one. Models come from its OpenAI-style
    /// /models (and its own API where that says more: which are loaded);
    /// load and unload use its own API or CLI; a one-model server unloads by
    /// stopping (its user unit, else the process: only on request, never
    /// automatically). Chat goes through its /chat/completions.
    Runtime(RtInfo),
}

pub struct Provider {
    pub id: String,
    pub label: String,
    pub url: String,
    pub models_dir: String,
    pub kind: Kind,
}

pub const GGUF_PREFIX: &str = "hearth-gguf-";

/// Model units seen by providers(): a llama-server or proxy in one of them
/// is shown as its unit.
pub static SERVICE_UNITS: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Default::default);

pub fn model_category(name: &str, caps: &[Value], arch: &str) -> String {
    if caps.iter().any(|c| c.as_str() == Some("embedding")) { return "embedding".into(); }
    hm::classify(name, "", arch, "llm")
}

fn http_err(e: HttpError) -> anyhow::Error { anyhow::Error::new(e) }

impl Provider {
    pub fn ollama(cfg: &Value) -> Provider {
        Provider { id: "ollama".into(), label: "Ollama".into(), kind: Kind::Ollama, models_dir: String::new(),
                   url: gs(cfg, "url", "http://127.0.0.1:11434").trim_end_matches('/').to_string() }
    }

    pub fn llamacpp(cfg: &Value) -> Provider {
        Provider { id: "llamacpp".into(), label: "llama.cpp".into(), kind: Kind::LlamaCpp,
                   url: gs(cfg, "url", "http://127.0.0.1:8181").trim_end_matches('/').to_string(),
                   models_dir: expanduser(&gs(cfg, "modelsDir", "~/models")) }
    }

    pub fn cli(pid: &str) -> Provider {
        let c = &CLI.iter().find(|(k, _)| *k == pid).unwrap().1;
        Provider { id: pid.into(), label: c.label.into(), url: String::new(), models_dir: String::new(),
                   kind: Kind::Cli { bin: which(c.bin) } }
    }

    pub fn instance(pid: i64, port: u16, alias: &str, model_path: &str) -> Provider {
        let alias = if alias.is_empty() { basename(&stem(model_path)) } else { alias.to_string() };
        Provider { id: format!("llamacpp:{port}"), label: format!("llama.cpp :{port}"),
                   url: format!("http://127.0.0.1:{port}"), models_dir: dirname(model_path),
                   kind: Kind::Instance { pid, alias, model_path: model_path.into() } }
    }

    pub fn magnitude() -> Provider {
        Provider { id: "magnitude".into(), label: "Magnitude".into(), url: "http://127.0.0.1:10100/inference".into(),
                   models_dir: String::new(), kind: Kind::Magnitude }
    }

    pub fn service(svc: Svc) -> Provider {
        let unit = svc.unit.clone();
        let base = unit.strip_suffix(".service").unwrap_or(&unit).to_string();
        let mut label = re!(r"(?i)\s*local inference server.*$|\s*inference server.*$").replace(&svc.desc, "").to_string();
        if label.is_empty() { label = base.clone(); }
        let model_path = hm::service_model_path(&svc);
        let port = service_port(&svc);
        Provider { id: format!("service:{unit}"), label, url: format!("http://127.0.0.1:{port}"),
                   models_dir: dirname(&model_path), kind: Kind::Service { svc, model_path, alias: base } }
    }

    pub fn gguf(cfg: &Value) -> Provider {
        Provider { id: "gguf".into(), label: "llama.cpp".into(), url: String::new(), models_dir: String::new(),
                   kind: Kind::Gguf { cfg: cfg.clone() } }
    }

    pub fn runtime(found: &Value) -> Provider {
        let r = rt::by_id(found.s("runtime"));
        let port = found.i("port") as u16;
        let pid = found.i("pid");
        let proc_ = if found.g("proc").is_object() { found["proc"].clone() } else { obj() };
        let generic = r.s("id") == "openai";
        let label = if generic && proc_.t("comm") { format!("{} ({})", proc_.s("comm"), r.s("label")) } else { r.s("label").into() };
        let root = format!("http://127.0.0.1:{port}");
        let unit = if pid != 0 { hm::unit_of(pid) } else { String::new() };
        // Its own user service (not an app scope): Stop stops the unit.
        let unit = if unit.ends_with(".service") && !unit.starts_with("app-") { unit } else { String::new() };
        Provider { id: format!("runtime:{}:{port}", r.s("id")), label, url: format!("{root}{}", r.s("api")),
                   models_dir: String::new(),
                   kind: Kind::Runtime(RtInfo { rt: r, port, pid, proc_, root, unit, flavor: r.s("flavor").into() }) }
    }

    /// isinstance(p, AgentCli)
    pub fn is_cli(&self) -> bool { matches!(self.kind, Kind::Cli { .. }) }
    /// isinstance(p, LlamaCpp): every llama.cpp-style OpenAI server.
    pub fn is_llama(&self) -> bool { !matches!(self.kind, Kind::Ollama | Kind::Cli { .. }) }
    pub fn flavor(&self) -> &str { match &self.kind { Kind::Runtime(r) => &r.flavor, _ => "" } }
    pub fn cli_bin(&self) -> Option<&str> { match &self.kind { Kind::Cli { bin } => bin.as_deref(), _ => None } }
    /// The unit a runtime runs in (`getattr(p, "unit", "")`).
    pub fn unit(&self) -> String {
        match &self.kind { Kind::Runtime(r) => r.unit.clone(), Kind::Service { svc, .. } => svc.unit.clone(), _ => String::new() }
    }
    pub fn can_delete(&self) -> bool { matches!(self.kind, Kind::Ollama | Kind::Magnitude) }
    pub fn can_pull(&self) -> bool { matches!(self.kind, Kind::Ollama | Kind::Magnitude) }

    pub fn cli_models(&self) -> Vec<&'static str> {
        match self.id.as_str() {
            "claude" => vec!["default", "sonnet", "opus", "haiku"],
            "codex" => vec!["default"],
            "opencode" => vec!["default"],
            _ => vec!["default", "gemini-4-neon", "gemini-2.5-flash", "gemini-2.5-pro"],
        }
    }

    // --- state ---------------------------------------------------------------

    pub fn state(&self) -> Result<Value> {
        Ok(match &self.kind {
            Kind::Ollama => self.ollama_state(),
            Kind::LlamaCpp => self.llamacpp_state(),
            Kind::Cli { bin } => {
                let mut st = json!({"id": self.id, "label": self.label, "kind": "cloud", "running": bin.is_some(),
                                    "installed": [], "loaded": [],
                                    "error": if bin.is_some() { String::new() } else { format!("{} isn't installed", self.label) },
                                    "path": bin.clone().unwrap_or_default()});
                if bin.is_some() {
                    let inst: Vec<Value> = self.cli_models().iter().map(|n| json!({"name": n, "size": 0, "sizeText": "",
                        "params": "", "quant": "", "capabilities": ["tools"]})).collect();
                    set(&mut st, "installed", inst);
                }
                st
            }
            Kind::Instance { pid, alias, model_path } => {
                let size = file_size(model_path).unwrap_or(0);
                let m = json!({"name": alias, "size": size, "sizeText": human_bytes(size as f64), "path": model_path,
                               "params": "", "quant": "", "capabilities": []});
                json!({"id": self.id, "label": self.label, "kind": "local", "url": self.url, "running": true,
                       "external": true, "pid": pid, "installed": [m],
                       "loaded": [{"name": alias, "vram": 0, "vramText": "", "pid": pid}], "error": ""})
            }
            Kind::Magnitude => self.magnitude_state(),
            Kind::Service { svc, model_path, alias } => {
                let info = hm::unit_info(&svc.unit);
                let active = info.get("ActiveState").and_then(|v| v.as_str()).unwrap_or("").to_string();
                let parts = hm::model_parts(model_path);
                let files = if parts.is_empty() { vec![model_path.clone()] } else { parts };
                let size: u64 = files.iter().map(|f| file_size(f).unwrap_or(0)).sum();
                let m = json!({"name": alias, "label": self.label, "size": size, "sizeText": human_bytes(size as f64),
                               "path": model_path, "params": "", "quant": "", "capabilities": []});
                let main_pid = info.get("MainPID").map(num_i).unwrap_or(0);
                let mut st = json!({"id": self.id, "label": self.label, "kind": "local", "url": self.url,
                                    "running": active == "active", "service": true, "unit": svc.unit, "socket": svc.socket,
                                    "activeState": active, "installed": [m], "loaded": [], "error": "",
                                    "unitInfo": Value::Object(info)});
                if ["active", "activating", "reloading"].contains(&active.as_str()) {
                    set(&mut st, "loaded", json!([{"name": alias, "label": self.label, "vram": 0, "vramText": "",
                                                   "pid": main_pid, "status": active}]));
                }
                st
            }
            Kind::Gguf { .. } => {
                let mut loaded = Vec::new();
                for r in gguf_running() {
                    loaded.push(json!({"name": r.path, "label": basename(&stem(&r.path)), "unit": r.unit, "port": r.port,
                                       "pid": r.pid, "vram": 0, "vramText": "", "context": served_context(r.port, &r.unit)}));
                }
                json!({"id": self.id, "label": self.label, "kind": "local", "url": "", "running": true,
                       "gguf": true, "installed": [], "loaded": loaded, "error": ""})
            }
            Kind::Runtime(r) => self.runtime_state(r).0,
        })
    }

    fn ollama_state(&self) -> Value {
        let mut st = json!({"id": self.id, "label": self.label, "kind": "local", "url": self.url, "running": false,
                            "installed": [], "loaded": [], "error": ""});
        let got = http(&format!("{}/api/tags", self.url), None, 2.0, None)
            .and_then(|t| http(&format!("{}/api/ps", self.url), None, 2.0, None).map(|p| (t, p)));
        let (tags, ps) = match got {
            Ok(x) => x,
            Err(e) => {
                set(&mut st, "error", if e.is_url_error() { format!("Ollama isn't running at {}", self.url) } else { e.to_string() });
                return st;
            }
        };
        set(&mut st, "running", true);
        let mut inst = Vec::new();
        for m in tags.arr("models") {
            let d = m.g("details");
            inst.push(json!({"name": m.s("name"), "size": m.g("size").as_i64().unwrap_or(0), "sizeText": human_bytes(m.f("size")),
                             "params": d.s("parameter_size"), "quant": d.s("quantization_level"),
                             "family": d.s("family"), "capabilities": if m.t("capabilities") { m["capabilities"].clone() } else { json!([]) },
                             "modified": m.s("modified_at")}));
        }
        let mut loaded = Vec::new();
        for m in ps.arr("models") {
            loaded.push(json!({"name": m.s("name"), "vram": m.g("size_vram").as_i64().unwrap_or(0), "vramText": human_bytes(m.f("size_vram")),
                               "size": m.g("size").as_i64().unwrap_or(0), "expires": m.s("expires_at"),
                               "context": m.g("context_length").as_i64().unwrap_or(0)}));
        }
        set(&mut st, "installed", inst);
        set(&mut st, "loaded", loaded);
        st
    }

    fn llamacpp_state(&self) -> Value {
        let mut st = json!({"id": self.id, "label": self.label, "kind": "local", "url": self.url, "running": false,
                            "installed": [], "loaded": [], "error": "", "modelsDir": self.models_dir,
                            "serverAvailable": which("llama-server").is_some(), "managed": true});
        // GGUFs on disk, even while the server is stopped.
        let mut on_disk = Map::new();
        let mut files = walk_files(&self.models_dir, &|n| n.ends_with(".gguf"));
        files.sort();
        for f in files {
            let low = basename(&f).to_lowercase();
            if low.contains("mmproj") || low.contains("-ngram") { continue; }
            let name = basename(&stem(&f));
            let size = file_size(&f).unwrap_or(0);
            on_disk.insert(name.clone(), json!({"name": name, "size": size, "sizeText": human_bytes(size as f64), "path": f,
                                                "params": "", "quant": "", "capabilities": []}));
        }
        let r = match http(&format!("{}/models", self.url), None, 2.0, None) {
            Ok(r) => r,
            Err(_) => {
                set(&mut st, "installed", on_disk.into_iter().map(|(_, v)| v).collect::<Vec<_>>());
                set(&mut st, "error", "llama-server isn't running");
                return st;
            }
        };
        set(&mut st, "running", true);
        let (mut inst, mut loaded) = (Vec::new(), Vec::new());
        for m in r.arr("data") {
            let name = m.s("id").to_string();
            let status = if m.g("status").is_object() { m["status"].s("value").to_string() }
                         else if m.has("status") { py_str(&m["status"]) } else { String::new() };
            let entry = on_disk.shift_remove(&name).unwrap_or_else(|| json!({"name": name, "size": 0, "sizeText": "",
                "params": "", "quant": "", "capabilities": []}));
            inst.push(entry);
            if status == "loaded" || status == "loading" {
                loaded.push(json!({"name": name, "vram": 0, "vramText": "", "status": status}));
            }
        }
        inst.extend(on_disk.into_iter().map(|(_, v)| v));
        set(&mut st, "installed", inst);
        set(&mut st, "loaded", loaded);
        st
    }

    fn magnitude_state(&self) -> Value {
        let mut st = json!({"id": self.id, "label": self.label, "kind": "local", "url": "http://127.0.0.1:10100",
                            "running": false, "installed": [], "loaded": [], "error": "", "available": hm::magnitude_installed()});
        if !st.t("available") {
            set(&mut st, "error", "Magnitude isn't installed");
            return st;
        }
        let Some(health) = hm::magnitude_running(1.0).filter(truthy) else {
            set(&mut st, "error", "Magnitude isn't running (magnitude serve)");
            return st;
        };
        set(&mut st, "running", true);
        set(&mut st, "backend", health.g("state").g("hardware").s("backend"));
        let (inst, loaded) = hm::magnitude_models();
        let inst: Vec<Value> = inst.iter().map(|m| {
            let label = if m.t("quant") { format!("{} {}", m.s("name"), m.s("quant")) } else { m.s("name").to_string() };
            json!({"name": m.s("id"), "label": label, "size": m["size"], "sizeText": m["sizeText"], "params": "",
                   "quant": m["quant"], "context": m["context"], "maxContext": m["maxContext"], "fits": m["fits"],
                   "note": m["note"], "arch": m["arch"], "capabilities": if m.t("vision") { json!(["vision"]) } else { json!([]) }})
        }).collect();
        let loaded: Vec<Value> = loaded.iter().map(|m| json!({"name": m.s("id"), "label": m["name"], "vram": 0,
            "vramText": "", "context": m["context"]})).collect();
        set(&mut st, "installed", inst);
        set(&mut st, "loaded", loaded);
        st
    }

    fn runtime_ids(&self) -> Result<(Vec<String>, Vec<Value>)> {
        let data = rt::models(&self.url, 2.0).map_err(http_err)?.unwrap_or_default();
        let ids: Vec<String> = data.iter().filter(|m| m.is_object())
            .map(|m| if m.t("id") { py_str(&m["id"]) } else if m.t("name") { py_str(&m["name"]) } else { String::new() })
            .filter(|i| !["", "inactive", "none", "null", "no model"].contains(&i.to_lowercase().as_str()))
            .collect();
        Ok((ids, data))
    }

    /// The runtime's state, and LM Studio's per-model info (load instances).
    fn runtime_state(&self, r: &RtInfo) -> (Value, Map<String, Value>) {
        let multi = r.rt.t("multi");
        let app = r.rt.t("app");
        let generic = r.rt.s("id") == "openai";
        let mut st = json!({"id": self.id, "label": self.label, "kind": "local", "url": r.root, "running": true,
            "runtime": r.rt.s("id"), "found": {"runtime": r.rt.s("id"), "pid": r.pid, "proc": r.proc_},
            "installed": [], "loaded": [], "error": "", "pid": r.pid,
            "pids": if r.pid != 0 { rt::children(r.pid) } else { vec![] }, "app": app,
            "multi": multi, "runtimeUnit": r.unit,
            // Stopped (not unloaded) and only on request: a one-model server,
            // or an unknown one with no unload call, that hearth didn't start.
            "external": r.unit.is_empty() && !app && (!multi || generic)});
        let f = r.flavor.as_str();
        let mut info = Map::new();
        let fail = |st: &mut Value, e: String| {
            set(st, "running", false);
            set(st, "error", format!("{} isn't answering ({})", self.label, e));
        };
        if f == "comfyui" {
            if let Err(e) = get_json(&format!("{}/system_stats", r.root), 2.0, &[]) { fail(&mut st, e.to_string()); return (st, info); }
            set(&mut st, "loaded", json!([{"name": "ComfyUI", "label": "ComfyUI models", "vram": 0, "vramText": ""}]));
            return (st, info);
        }
        let (mut ids, _data) = match self.runtime_ids() {
            Ok(x) => x,
            Err(e) => { fail(&mut st, e.to_string()); return (st, info); }
        };
        let mut loaded: Vec<String> = Vec::new();
        let add = |l: &mut Vec<String>, x: String| if !l.contains(&x) { l.push(x) };
        match f {
            "lmstudio" => {
                // REST v1 (key, loaded_instances, size); older builds: v0 (id, state).
                if let Ok(v) = get_json(&format!("{}/api/v1/models", r.root), 2.0, &[]) {
                    for m in v.arr("models") {
                        let k = m.s("key").to_string();
                        let q = m.g("quantization");
                        let typ = if m.s("type") == "embedding" { "embeddings".to_string() } else { m.s("type").to_string() };
                        let instances: Vec<Value> = m.arr("loaded_instances").iter().map(|i| Value::from(i.s("id"))).collect();
                        if !instances.is_empty() { add(&mut loaded, k.clone()); }
                        info.insert(k, json!({"type": typ,
                            "quantization": if q.is_object() { q.s("name").to_string() } else if q.is_null() { String::new() } else { py_str(q) },
                            "max_context_length": m.g("max_context_length").as_i64().unwrap_or(0),
                            "publisher": m.s("publisher"), "size": m.g("size_bytes").as_i64().unwrap_or(0),
                            "vision": m.g("capabilities").t("vision"), "instances": instances}));
                    }
                }
                if info.is_empty() {
                    if let Ok(v) = get_json(&format!("{}/api/v0/models", r.root), 2.0, &[]) {
                        for m in v.arr("data") {
                            info.insert(m.s("id").to_string(), m.clone());
                            if m.s("state") == "loaded" { add(&mut loaded, m.s("id").to_string()); }
                        }
                    }
                }
                if !info.is_empty() { ids = info.keys().cloned().collect(); }
            }
            "textgen" => {
                let _ = (|| -> Result<(), HttpError> {
                    let cur = get_json(&format!("{}/v1/internal/model/info", r.root), 2.0, &[])?;
                    let cur = cur.s("model_name");
                    if !cur.is_empty() && cur != "None" { add(&mut loaded, cur.to_string()); }
                    let l = get_json(&format!("{}/v1/internal/model/list", r.root), 2.0, &[])?;
                    if let Some(a) = l.get("model_names").and_then(|v| v.as_array()).filter(|a| !a.is_empty()) {
                        ids = a.iter().map(py_str).collect();
                    }
                    Ok(())
                })();
            }
            "tabby" => {
                let _ = (|| -> Result<(), HttpError> {
                    let cur = get_json(&format!("{}/v1/model", r.root), 2.0, &[])?;
                    if cur.t("id") { add(&mut loaded, cur.s("id").to_string()); }
                    let l = get_json(&format!("{}/v1/model/list", r.root), 2.0, &[])?;
                    let lst: Vec<String> = l.arr("data").iter().map(|m| m.s("id").to_string()).collect();
                    if !lst.is_empty() { ids = lst; }
                    Ok(())
                })();
            }
            "localai" => {
                if let Ok(s) = get_json(&format!("{}/system", r.root), 2.0, &[]) {
                    for m in s.arr("loaded_models") {
                        add(&mut loaded, if m.t("id") { m.s("id") } else { m.s("name") }.to_string());
                    }
                }
            }
            "lemonade" => {
                if let Ok(h) = get_json(&format!("{}/api/v1/health", r.root), 2.0, &[]) {
                    for m in h.arr("all_models_loaded") {
                        add(&mut loaded, if m.t("model_name") { m.s("model_name") } else { m.s("id") }.to_string());
                    }
                    if h.t("model_loaded") { add(&mut loaded, py_str(&h["model_loaded"])); }
                }
            }
            _ => {}   // docker: loads on first use; `docker model ps` would say, but needs the CLI
        }
        if !multi {
            loaded = ids.iter().take(1).cloned().collect();   // a one-model server holds its model while it runs
        }
        let mut inst = Vec::new();
        for i in &ids {
            if i.is_empty() { continue; }
            let m = info.get(i).cloned().unwrap_or_else(obj);
            let mut caps = Vec::new();
            let typ = m.s("type");
            if typ == "embeddings" { caps.push("embedding"); }
            if typ == "vlm" || m.t("vision") { caps.push("vision"); }
            let size = m.i("size");
            inst.push(json!({"name": i, "size": size, "sizeText": if size != 0 { human_bytes(size as f64) } else { String::new() },
                             "params": "", "quant": m.s("quantization"), "context": m.g("max_context_length").as_i64().unwrap_or(0),
                             "capabilities": caps, "family": m.s("publisher")}));
        }
        let ld: Vec<Value> = ids.iter().filter(|i| loaded.contains(i)).map(|i| json!({"name": i, "vram": 0, "vramText": ""})).collect();
        set(&mut st, "installed", inst);
        set(&mut st, "loaded", ld);
        (st, info)
    }

    // --- chat ----------------------------------------------------------------

    /// Where the server takes OpenAI chat.
    pub fn chat_url(&self) -> Result<String> {
        match &self.kind {
            Kind::Runtime(_) => Ok(format!("{}/chat/completions", self.url)),   // url already ends in its API base (/v1, /api/v1)
            Kind::Gguf { .. } => Err(anyhow!("'GgufRunner' object has no attribute '_chat'")),
            _ => Ok(format!("{}/v1/chat/completions", self.url)),
        }
    }

    pub fn chat(&self, model: &str, messages: &[Value], tools: &[Value], keep: i64, reasoning: Option<&str>,
                max_tokens: Option<i64>) -> Result<(String, Vec<Call>, Value)> {
        match &self.kind {
            Kind::Ollama => {
                let mut body = json!({"model": model, "messages": messages, "stream": false, "think": false,
                                      "keep_alive": format!("{keep}m"), "options": {"temperature": 0.2}});
                if let Some(n) = max_tokens.filter(|n| *n != 0) { body["options"]["num_predict"] = n.into(); }
                if !tools.is_empty() { set(&mut body, "tools", tools.to_vec()); }
                let r = http(&format!("{}/api/chat", self.url), Some(&body), 180.0, None).map_err(http_err)?;
                let msg = if r.g("message").is_object() { r["message"].clone() } else { obj() };
                let mut calls = Vec::new();
                for c in msg.arr("tool_calls") {
                    let f = c.g("function");
                    let mut args = f.g("arguments").clone();
                    if args.is_null() || (!args.is_object() && !truthy(&args)) { args = obj(); }
                    if let Value::String(s) = &args { args = serde_json::from_str(s).unwrap_or_else(|_| obj()); }
                    calls.push(Call { name: f.s("name").into(), args, id: None });
                }
                Ok((msg.s("content").to_string(), calls, msg))
            }
            Kind::Cli { .. } => self.cli_chat(model, messages, tools),
            Kind::Gguf { .. } => {
                let mut r = gguf_running().into_iter().find(|x| x.path == model);
                if r.is_none() {
                    self.load(model, keep)?;
                    r = gguf_running().into_iter().find(|x| x.path == model);
                }
                let r = r.ok_or_else(|| anyhow!("'NoneType' object is not subscriptable"))?;
                openai_chat(&format!("http://127.0.0.1:{}/v1/chat/completions", r.port), model, messages, tools, reasoning, max_tokens)
            }
            _ => openai_chat(&self.chat_url()?, model, messages, tools, reasoning, max_tokens),
        }
    }

    pub fn cli_command(&self, model: &str, prompt: &str) -> Vec<String> {
        let bin = self.cli_bin().unwrap_or("").to_string();
        let m = model.is_empty() || model == "default";
        let mut v = vec![bin];
        match self.id.as_str() {
            "claude" => {
                v.extend(["-p", "--output-format", "text", "--max-turns", "1"].map(String::from));
                if !m { v.extend(["--model".into(), model.into()]); }
                v.push(prompt.into());
            }
            "codex" => {
                v.extend(["exec", "--skip-git-repo-check", "--sandbox", "read-only"].map(String::from));
                if !m { v.extend(["-m".into(), model.into()]); }
                v.push(prompt.into());
            }
            // (Its read-only "plan" agent: it answers, it doesn't edit.)
            "opencode" => {
                v.extend(["run", "--agent", "plan"].map(String::from));
                if !m { v.extend(["-m".into(), model.into()]); }
                v.push(prompt.into());
            }
            _ => {
                if !m { v.extend(["-m".into(), model.into()]); }
                v.extend(["-p".into(), prompt.into()]);
            }
        }
        v
    }

    fn cli_chat(&self, model: &str, messages: &[Value], tools: &[Value]) -> Result<(String, Vec<Call>, Value)> {
        if self.cli_bin().is_none() { bail!("{} isn't installed", self.label); }
        let tool_text = tools.iter().map(|t| {
            let f = t.g("function");
            let params: Vec<String> = f.g("parameters").g("properties").as_object().map(|m| m.keys().cloned().collect()).unwrap_or_default();
            format!("- {}({}): {}", f.s("name"), params.join(", "), f.s("description"))
        }).collect::<Vec<_>>().join("\n");
        let convo = messages.iter().map(|m| {
            let c = if truthy(m.g("content")) { py_str(&m["content"]) }
                    else { dumps(m.get("tool_calls").unwrap_or(&Value::from("")), &PY) };
            format!("{}: {}", m.s("role").to_uppercase(), c)
        }).collect::<Vec<_>>().join("\n");
        let prompt = format!("You are answering for a desktop assistant. Do not use any tools of your own and do not edit files.\n\
            Available desktop tools:\n{tool_text}\n\n\
            Reply with exactly one JSON object on one line and nothing else: \
            {{\"tool\": \"<name>\", \"args\": {{...}}}} to use a tool, or {{\"answer\": \"<short spoken reply>\"}}.\n\n{convo}");
        let h = home();
        let r = run_opts(&self.cli_command(model, &prompt), Opts { timeout: 240.0, cwd: Some(&h), new_session: false })?;
        if r.timed_out { bail!("{} timed out after 240 seconds", self.label); }
        let text = r.stdout.trim().to_string();
        if let Some(m) = re!(r"(?s)\{.*\}").find(&text) {
            if let Ok(obj) = serde_json::from_str::<Value>(m.as_str()) {
                if obj.has("tool") {
                    let args = if truthy(obj.g("args")) { obj["args"].clone() } else { json!({}) };
                    return Ok((String::new(), vec![Call { name: py_str(&obj["tool"]), args, id: None }],
                               json!({"role": "assistant", "content": text})));
                }
                if obj.has("answer") {
                    let a = py_str(&obj["answer"]);
                    return Ok((a.clone(), vec![], json!({"role": "assistant", "content": a})));
                }
            }
        }
        if r.code != 0 && text.is_empty() {
            bail!("{}", last_line(&r.stderr, &format!("{} failed", self.label)));
        }
        Ok((text.clone(), vec![], json!({"role": "assistant", "content": text})))
    }

    // --- load / unload ----------------------------------------------------------

    pub fn load(&self, model: &str, keep: i64) -> Result<()> {
        match &self.kind {
            Kind::Ollama => {
                http(&format!("{}/api/generate", self.url), Some(&json!({"model": model, "prompt": "", "keep_alive": format!("{keep}m")})),
                     300.0, None).map_err(http_err)?;
            }
            Kind::LlamaCpp => { http(&format!("{}/models/load", self.url), Some(&json!({"model": model})), 300.0, None).map_err(http_err)?; }
            Kind::Cli { .. } | Kind::Instance { .. } => {}
            Kind::Magnitude => { hm::magnitude(&["models", "load", model], 900.0)?; }
            Kind::Service { svc, .. } => {
                hm::unit_job("start", &svc.unit, 600.0).map_err(|e| anyhow!(e))?;
            }
            Kind::Gguf { cfg } => gguf_load(cfg, model)?,
            Kind::Runtime(r) => self.runtime_load(r, model)?,
        }
        Ok(())
    }

    pub fn unload(&self, model: &str) -> Result<()> {
        match &self.kind {
            Kind::Ollama => {
                http(&format!("{}/api/generate", self.url), Some(&json!({"model": model, "prompt": "", "keep_alive": 0})), 60.0, None)
                    .map_err(http_err)?;
            }
            Kind::LlamaCpp => { http(&format!("{}/models/unload", self.url), Some(&json!({"model": model})), 60.0, None).map_err(http_err)?; }
            Kind::Cli { .. } => {}
            Kind::Instance { pid, .. } => kill(*pid, 15)?,
            Kind::Magnitude => { hm::magnitude(&["models", "stop", model], 60.0)?; }
            Kind::Service { svc, .. } => stop_unit(&svc.unit)?,
            Kind::Gguf { .. } => {
                for r in gguf_running() {
                    if r.path == model { let _ = hm::unit_job("stop", &r.unit, 120.0); }
                }
            }
            Kind::Runtime(r) => self.runtime_unload(r, model)?,
        }
        Ok(())
    }

    pub fn delete(&self, model: &str) -> Result<()> {
        match &self.kind {
            Kind::Ollama => {
                http(&format!("{}/api/delete", self.url), Some(&json!({"model": model})), 60.0, Some("DELETE")).map_err(http_err)?;
            }
            Kind::Magnitude => { hm::magnitude(&["models", "rm", model], 120.0)?; }
            _ => bail!("'{}' object has no attribute 'delete'", self.id),
        }
        Ok(())
    }

    pub fn pull(&self, model: &str, progress: &dyn Fn(&str, i64, i64, &str)) -> Result<()> {
        match &self.kind {
            Kind::Ollama => {
                let body = dumps(&json!({"model": model}), &PY);
                let mut resp = send("POST", &format!("{}/api/pull", self.url), Some(body.as_bytes()),
                                    &[("Content-Type", "application/json")], None).map_err(http_err)?;
                let status = resp.status().as_u16();
                if status >= 400 {
                    return Err(http_err(HttpError::Status(status, reason_phrase(status).into(), vec![])));
                }
                use std::io::BufRead;
                let reader = std::io::BufReader::new(resp.body_mut().with_config().limit(u64::MAX).reader());
                for line in reader.lines() {
                    let line = line?;
                    let Ok(ev) = serde_json::from_str::<Value>(&line) else { continue };
                    progress(ev.s("status"), ev.i("completed"), ev.i("total"), ev.s("error"));
                }
            }
            Kind::Magnitude => {
                progress("downloading", 0, 0, "");
                hm::magnitude(&["models", "pull", model], 6.0 * 3600.0)?;
            }
            _ => bail!("{} can't download models", self.id),
        }
        Ok(())
    }

    // --- runtimes -----------------------------------------------------------------

    fn runtime_stop(&self, r: &RtInfo) -> Result<()> {
        if !r.unit.is_empty() {
            stop_unit(&r.unit)
        } else if r.pid != 0 && !r.rt.t("app") {
            Ok(kill(r.pid, 15)?)
        } else {
            bail!("{} manages its own models: unload them there", self.label)
        }
    }

    fn first_request(&self, model: &str) -> Result<()> {
        rt_post(&format!("{}/chat/completions", self.url),
                json!({"model": model, "max_tokens": 1, "messages": [{"role": "user", "content": "hi"}]}), 900.0, &[])
    }

    fn runtime_load(&self, r: &RtInfo, model: &str) -> Result<()> {
        let (f, root) = (r.flavor.as_str(), &r.root);
        if !r.rt.t("multi") || f == "comfyui" {
            return Ok(());   // its model is in memory while it runs
        }
        match f {
            "lmstudio" => {
                if rt_post(&format!("{root}/api/v1/models/load"), json!({"model": model}), 900.0, &[]).is_err() {
                    // older LM Studio: it loads on first request
                    self.first_request(model)?;
                }
            }
            "textgen" => rt_post(&format!("{root}/v1/internal/model/load"), json!({"model_name": model}), 900.0, &[])?,
            "tabby" => {
                let key = rt::tabby_admin_key(r.proc_.s("cwd"));
                rt_post(&format!("{root}/v1/model/load"), json!({"model_name": model}), 900.0, &[("x-admin-key", &key)])?
            }
            "lemonade" => rt_post(&format!("{root}/api/v1/load"), json!({"model_name": model}), 900.0, &[])?,
            // Everything else loads a model on its first request.
            _ => self.first_request(model)?,
        }
        Ok(())
    }

    fn runtime_unload(&self, r: &RtInfo, model: &str) -> Result<()> {
        let (f, root) = (r.flavor.as_str(), &r.root);
        if f == "comfyui" {
            return rt_post(&format!("{root}/free"), json!({"unload_models": true, "free_memory": true}), 60.0, &[]);
        }
        if !r.rt.t("multi") { return self.runtime_stop(r); }
        match f {
            "lmstudio" => {
                // Every loaded instance of it (REST v1), else its CLI.
                let res = (|| -> Result<()> {
                    let (_, info) = self.runtime_state(r);
                    let inst: Vec<String> = info.get(model).map(|m| m.arr("instances").iter().map(py_str).collect()).unwrap_or_default();
                    let ids = if inst.is_empty() { vec![model.to_string()] } else { inst };
                    for iid in ids {
                        rt_post(&format!("{root}/api/v1/models/unload"), json!({"instance_id": iid}), 120.0, &[])?;
                    }
                    Ok(())
                })();
                if let Err(e) = res {
                    let lms = rt::lms_bin();
                    if lms.is_empty() { return Err(e); }
                    rt::run_cmd(&[&lms, "unload", model], 120.0)?;
                }
                Ok(())
            }
            "textgen" => rt_post(&format!("{root}/v1/internal/model/unload"), json!({}), 120.0, &[]),
            "tabby" => {
                let key = rt::tabby_admin_key(r.proc_.s("cwd"));
                rt_post(&format!("{root}/v1/model/unload"), json!({}), 120.0, &[("x-admin-key", &key)])
            }
            "localai" => rt_post(&format!("{root}/backend/shutdown"), json!({"model": model}), 120.0, &[]),
            "lemonade" => rt_post(&format!("{root}/api/v1/unload"), json!({"model_name": model}), 120.0, &[]),
            "docker" if which("docker").is_some() => { rt::run_cmd(&["docker", "model", "unload", model], 120.0)?; Ok(()) }
            _ => self.runtime_stop(r),
        }
    }

    /// The runtime's port (Runtime only).
    pub fn port(&self) -> u16 { match &self.kind { Kind::Runtime(r) => r.port, _ => 0 } }
    pub fn root(&self) -> String { match &self.kind { Kind::Runtime(r) => r.root.clone(), _ => String::new() } }
}

fn rt_post(url: &str, body: Value, timeout: f64, headers: &[(&str, &str)]) -> Result<()> {
    post_json(url, &body, timeout, headers).map(|_| ()).map_err(http_err)
}

pub fn stop_unit(unit: &str) -> Result<()> {
    hm::unit_job("stop", unit, 120.0).map_err(|e| anyhow!(e))
}

/// A llama.cpp-style OpenAI chat request.
pub fn openai_chat(url: &str, model: &str, messages: &[Value], tools: &[Value], reasoning: Option<&str>,
                   max_tokens: Option<i64>) -> Result<(String, Vec<Call>, Value)> {
    let mut body = json!({"model": model, "messages": messages, "temperature": 0.2, "stream": false});
    if let Some(n) = max_tokens.filter(|n| *n != 0) { set(&mut body, "max_tokens", n); }
    if !tools.is_empty() { set(&mut body, "tools", tools.to_vec()); }
    if let Some(r) = reasoning.filter(|r| !r.is_empty()) {
        // llama.cpp's --jinja templates read reasoning_effort (Inkling,
        // gpt-oss); a request's kwargs override the server's own, so the
        // assistant can think less than a coding session does.
        set(&mut body, "chat_template_kwargs", json!({"reasoning_effort": r}));
    }
    let r = match http(url, Some(&body), 180.0, None) {
        Ok(r) => r,
        Err(HttpError::Status(400 | 500, _, ref raw))
            if body.has("chat_template_kwargs")
                && String::from_utf8_lossy(raw).to_lowercase().contains("reasoning") =>
        {
            // Some Jinja templates (e.g. Qwen4) only accept specific effort names
            // (xhigh/high/low/off) and throw 500 on "minimal" or "medium".
            if reasoning != Some("low") {
                set(&mut body, "chat_template_kwargs", json!({"reasoning_effort": "low"}));
                match http(url, Some(&body), 180.0, None) {
                    Ok(r) => r,
                    Err(_) => {
                        if let Some(m) = body.as_object_mut() { m.remove("chat_template_kwargs"); }
                        http(url, Some(&body), 180.0, None).map_err(http_err)?
                    }
                }
            } else {
                if let Some(m) = body.as_object_mut() { m.remove("chat_template_kwargs"); }
                http(url, Some(&body), 180.0, None).map_err(http_err)?
            }
        }
        Err(e) => return Err(http_err(e)),
    };
    let choice = r.arr("choices").first().cloned().unwrap_or_else(obj);
    let msg = if choice.g("message").is_object() { choice["message"].clone() } else { obj() };
    let mut calls = Vec::new();
    for c in msg.arr("tool_calls") {
        let f = c.g("function");
        let raw = if truthy(f.g("arguments")) { py_str(&f["arguments"]) } else { "{}".into() };
        let args = serde_json::from_str(&raw).unwrap_or_else(|_| obj());
        calls.push(Call { name: f.s("name").into(), args, id: c.get("id").and_then(|v| v.as_str()).map(String::from) });
    }
    Ok((msg.s("content").to_string(), calls, msg))
}

fn service_port(svc: &Svc) -> u16 {
    let env = read(&svc.env);
    let m = re!(r"(?m)^\w*PORT=(\d+)").captures(&env)
        .or_else(|| re!(r#"port="\$\{\w+:-(\d+)\}""#).captures(&svc.body))
        .or_else(|| re!(r"--port\s+(\d+)").captures(&svc.body));
    m.and_then(|c| c[1].parse().ok()).unwrap_or(8080)
}

/// Tokens of context for a model hearth starts: its own choice in
/// modelContext, else contextSize; 0 = automatic.
pub fn context_for(cfg: &Value, path: &str) -> i64 {
    let per = cfg.g("modelContext");
    let mut v = Value::Null;
    if per.is_object() {
        v = per.get(path).or_else(|| per.get(&realpath(path))).cloned().unwrap_or(Value::Null);
    }
    if v.is_null() { v = cfg.get("contextSize").cloned().unwrap_or(Value::from(0)); }
    match &v {
        Value::Number(_) => num_i(&v).max(0),
        Value::String(s) => s.trim().parse::<i64>().unwrap_or(0).max(0),
        Value::Bool(b) => *b as i64,
        _ => 0,
    }
}

static CTX_CACHE: LazyLock<Mutex<HashMap<(u16, String), i64>>> = LazyLock::new(Default::default);

/// The context a running llama-server actually got (its /props), so an
/// automatic choice shows what it came to.
pub fn served_context(port: u16, unit: &str) -> i64 {
    let k = (port, unit.to_string());
    if let Some(n) = CTX_CACHE.lock().unwrap().get(&k).filter(|n| **n != 0) { return *n; }
    let n = match http(&format!("http://127.0.0.1:{port}/props"), None, 1.0, None) {
        Ok(p) => {
            let d = p.g("default_generation_settings").g("n_ctx");
            if truthy(d) { num_i(d) } else { p.i("n_ctx") }
        }
        Err(_) => 0,
    };
    if n != 0 { CTX_CACHE.lock().unwrap().insert(k, n); }
    n
}

pub struct GgufServer { pub unit: String, pub path: String, pub port: u16, pub pid: i64, pub state: String }

/// The llama-servers GgufRunner started (its units).
pub fn gguf_running() -> Vec<GgufServer> {
    let pat = format!("{GGUF_PREFIX}*.service");
    let Ok(sd) = hearth_common::systemd::Systemd::user() else { return Vec::new() };
    let mut v = Vec::new();
    for (unit, _) in sd.list_units(&[&pat]) {
        let unit = unit.as_str();
        if !unit.starts_with(GGUF_PREFIX) { continue; }
        let info = hm::unit_info(unit);
        let st = info.get("ActiveState").and_then(|x| x.as_str()).unwrap_or("").to_string();
        if st != "active" && st != "activating" { continue; }
        let d = sd.props_text(unit, &["Description"]).get("Description").and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
        if let Some(c) = re!(r"^hearth: (.+) on :(\d+)$").captures(&d) {
            v.push(GgufServer { unit: unit.into(), path: c[1].into(), port: c[2].parse().unwrap_or(0),
                                pid: info.get("MainPID").map(num_i).unwrap_or(0), state: st });
        }
    }
    v
}

fn active_state(unit: &str) -> String {
    hm::unit_info(unit).get("ActiveState").and_then(|x| x.as_str()).unwrap_or("").to_string()
}

/// Start its llama-server with these sizing args; wait until it answers.
/// Returns the unit.
fn gguf_start(exe: &str, path: &str, extra: &[String]) -> Result<String> {
    let used: HashSet<u16> = gguf_running().iter().map(|r| r.port).collect();
    let port = (18400..18500).find(|p| !used.contains(p) && !rt::port_open(*p))
        .ok_or_else(|| anyhow!("no free port for llama-server"))?;
    let mut n = 1;
    while ["active", "activating"].contains(&active_state(&format!("{GGUF_PREFIX}{n}.service")).as_str()) { n += 1; }
    let unit = format!("{GGUF_PREFIX}{n}.service");
    let mut args: Vec<String> = vec![exe.into(), "-m".into(), path.into(), "--host".into(), "127.0.0.1".into(),
                                     "--port".into(), port.to_string(), "--jinja".into()];
    args.extend(extra.iter().cloned());
    if model_category(path, &[], "") == "embedding" { args.push("--embeddings".into()); }
    let started = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_micros() as u64).unwrap_or(0);
    {
        use zbus::zvariant::Value as V;
        let sd = hearth_common::systemd::Systemd::user().map_err(|e| anyhow!(e))?;
        sd.run_transient(&unit, &args, vec![
            ("Description", V::from(format!("hearth: {path} on :{port}"))),
            ("KillMode", V::from("mixed")),
        ]).map_err(|e| anyhow!("couldn't start llama-server: {e}"))?;
    }
    let t0 = now();
    while now() - t0 < 900.0 {
        // Only a definite answer counts (systemctl can time out while the GPU
        // is busy loading, which reads as no state at all).
        let st = active_state(&unit);
        if st == "inactive" || st == "failed" {
            // Its last lines from the journal (libsystemd, no journalctl).
            let tail = journal_tail(&unit, started, 3);
            bail!("llama-server stopped: {}", last_line(&tail, "see its log"));
        }
        if let Ok(h) = http(&format!("http://127.0.0.1:{port}/health"), None, 2.0, None) {
            if h.s("status") == "ok" { return Ok(unit); }
        }
        std::thread::sleep(Duration::from_secs(1));
    }
    let _ = hm::unit_job("stop", &unit, 60.0);
    bail!("llama-server didn't come up in 15 minutes")
}

/// The last `n` messages user unit `unit` logged since `since_usec`.
fn journal_tail(unit: &str, since_usec: u64, n: usize) -> String {
    let Ok(mut j) = systemd::journal::OpenOptions::default().current_user(true).system(false).local_only(true).open() else { return String::new() };
    if j.match_add("_SYSTEMD_USER_UNIT", unit).is_err() || j.seek_tail().is_err() { return String::new(); }
    let mut lines = Vec::new();
    while lines.len() < n {
        let Ok(Some(rec)) = j.previous_entry() else { break };
        if rec.get("__REALTIME_TIMESTAMP").and_then(|t| t.parse::<u64>().ok()).unwrap_or(0) < since_usec { break; }
        if let Some(m) = rec.get("MESSAGE") { lines.push(m.clone()); }
    }
    lines.reverse();
    lines.join("\n")
}

/// Bytes it holds in system RAM through the GPU (GTT): a buffer that didn't
/// fit in graphics memory.
fn gguf_spill(unit: &str) -> i64 {
    std::thread::sleep(Duration::from_secs(2));
    hm::gpu_clients().iter().filter(|c| c.s("unit") == unit).map(|c| c.i("gtt")).sum()
}

fn gguf_load(cfg: &Value, path: &str) -> Result<()> {
    if gguf_running().iter().any(|r| r.path == path) { return Ok(()); }
    let exe = hm::pick_llama_server(path);
    if exe.is_empty() { bail!("no llama-server here can run it"); }
    let ctx = context_for(cfg, path);
    let s = |v: &[&str]| -> Vec<String> { v.iter().map(|x| x.to_string()).collect() };
    if ctx != 0 {   // the user's size: as asked, all on the GPU
        gguf_start(&exe, path, &s(&["-c", &ctx.to_string(), "-ngl", "999"]))?;
        return Ok(());
    }
    // Automatic: llama.cpp's --fit sizes what's left unset (the context first,
    // then layers) to the free graphics memory with a margin. It can still miss
    // a compute buffer that grows with context x micro-batch (Inkling's
    // relative-position bias), which then lands in system RAM and slows
    // everything: so check, and retry with a smaller micro-batch, then half
    // the context. What worked is remembered.
    let fit = s(&["--fit", "on", "--fit-target", "1536", "--fit-ctx", "4096"]);
    let key = format!("gguf:{path}");
    let known: Option<Vec<String>> = crate::arbiter::ARB.mem.lock().unwrap().peek(&key).get("ggufArgs")
        .and_then(|v| v.as_array()).filter(|a| !a.is_empty()).map(|a| a.iter().map(py_str).collect());
    let tries: Vec<Vec<String>> = match &known { Some(k) => vec![k.clone()], None => vec![vec![], s(&["-ub", "128"]), s(&["-ub", "32"])] };
    let limit: i64 = 1 << 30;
    let note = |extra: &[String]| {
        let mut m = crate::arbiter::ARB.mem.lock().unwrap();
        m.note(&key, &[("ggufArgs", Value::from(extra.to_vec()))]);
    };
    for extra in &tries {
        let unit = gguf_start(&exe, path, &[fit.clone(), extra.clone()].concat())?;
        if known.is_some() || gguf_spill(&unit) < limit {
            note(extra);
            return Ok(());
        }
        let _ = hm::unit_job("stop", &unit, 120.0);
    }
    // Still spilling at the smallest micro-batch: halve the context it got.
    let mut ctx: i64 = 0;
    for _ in 0..3 {
        let mut extra = s(&["-ub", "32"]);
        if ctx != 0 { extra.extend(s(&["-c", &ctx.to_string()])); }
        let unit = gguf_start(&exe, path, &[fit.clone(), extra.clone()].concat())?;
        let mut got = 0;
        for r in gguf_running() { if r.unit == unit { got = served_context(r.port, &unit); } }
        if gguf_spill(&unit) < limit {
            note(&extra);
            return Ok(());
        }
        let _ = hm::unit_job("stop", &unit, 120.0);
        ctx = 4096.max((if got != 0 { got } else { 32768 }) / 2);
    }
    gguf_start(&exe, path, &[fit, s(&["-ub", "32", "-c", &ctx.to_string()])].concat())?;
    log(&format!("gguf: {path} still spills into system RAM at {ctx} context"));
    Ok(())
}

// --- finding them --------------------------------------------------------------------

fn llama_instances(managed_url: &str) -> Vec<Provider> {
    let mut out = Vec::new();
    let units = SERVICE_UNITS.lock().unwrap().clone();
    for pid in hm::pids() {
        let argv: Vec<String> = read(format!("/proc/{pid}/cmdline")).split('\0').map(String::from).collect();
        if argv.is_empty() || !argv[0].ends_with("llama-server") { continue; }
        let opt = |names: &[&str]| -> String {
            for n in names {
                if let Some(i) = argv.iter().position(|a| a == n) {
                    if i + 1 < argv.len() { return argv[i + 1].clone(); }
                }
            }
            String::new()
        };
        if !opt(&["--models-dir"]).is_empty() { continue; }   // router mode: the managed server
        let port: u16 = opt(&["--port"]).parse().unwrap_or(8080);
        if managed_url.ends_with(&format!(":{port}")) { continue; }
        let unit = hm::unit_of(pid);
        if units.contains(&unit) || unit.starts_with(GGUF_PREFIX) {
            continue;   // shown as its model service, or one hearth started for a GGUF
        }
        let status = read(format!("/proc/{pid}/status"));
        let ppid = re!(r"(?m)^PPid:\s*(\d+)").captures(&status).map(|c| c[1].to_string()).unwrap_or("0".into());
        if read(format!("/proc/{ppid}/cmdline")).contains("ollama") || opt(&["--model", "-m"]).contains("/ollama/") {
            continue;   // Ollama's own runner: shown as the Ollama model
        }
        out.push(Provider::instance(pid, port, &opt(&["--alias", "-a"]), &opt(&["--model", "-m"])));
    }
    out
}

fn port_of(url: &str) -> u16 {
    re!(r":(\d+)(?:/|$)").captures(url).and_then(|c| c[1].parse().ok()).unwrap_or(0)
}

/// The other runtimes listening here (runtimes::discover), minus what the
/// other providers cover: their ports, llama-server processes
/// (LlamaInstance), model units' processes, and Magnitude.
fn runtime_servers(known: &[Provider]) -> Vec<Provider> {
    let mut skip: HashSet<u16> = known.iter().map(|p| port_of(&p.url)).collect();
    skip.insert(10100);
    skip.remove(&0);
    let units = SERVICE_UNITS.lock().unwrap().clone();
    let covered = move |pid: i64| -> bool {
        let argv0 = read(format!("/proc/{pid}/cmdline")).split('\0').next().unwrap_or("").to_string();
        let unit = hm::unit_of(pid);
        // A model unit's on-demand proxy (inkling-2-mini-proxy.service running
        // systemd-socket-proxyd) forwards to that unit: it is the unit.
        let proxied = unit.ends_with("-proxy.service") && units.contains(&unit.replace("-proxy.service", ".service"));
        let comm = read(format!("/proc/{pid}/comm"));
        argv0.ends_with("llama-server") || units.contains(&unit) || proxied
            || ["ollama", "magnitude"].contains(&comm.trim()) || basename(&argv0) == "systemd-socket-proxyd"
    };
    rt::discover(&skip, &covered).iter().map(Provider::runtime).collect()
}

/// Every provider, by id, in the order Python's dict had them.
pub struct Providers(pub Vec<Provider>);

impl Providers {
    pub fn get(&self, id: &str) -> Option<&Provider> { self.0.iter().find(|p| p.id == id) }
    pub fn iter(&self) -> std::slice::Iter<'_, Provider> { self.0.iter() }
    fn put(&mut self, p: Provider) {
        if let Some(i) = self.0.iter().position(|x| x.id == p.id) { self.0[i] = p; } else { self.0.push(p); }
    }
}

pub fn providers(cfg: &Value) -> Providers {
    let mut out = Providers(Vec::new());
    let pc = cfg.g("providers");
    let on = |k: &str| gb(pc.g(k), "enabled", true);
    if on("ollama") { out.put(Provider::ollama(pc.g("ollama"))); }
    if on("llamacpp") { out.put(Provider::llamacpp(pc.g("llamacpp"))); }
    if on("magnitude") && hm::magnitude_installed() { out.put(Provider::magnitude()); }
    if on("services") {
        for svc in hm::services() {
            let p = Provider::service(svc);
            SERVICE_UNITS.lock().unwrap().insert(p.unit());
            out.put(p);
        }
    }
    out.put(Provider::gguf(cfg));
    for inst in llama_instances(&gs(pc.g("llamacpp"), "url", "")) { out.put(inst); }
    if on("runtimes") {
        for p in runtime_servers(&out.0) { out.put(p); }
    }
    for (pid, _) in CLI {
        if gb(pc.g(pid), "enabled", false) { out.put(Provider::cli(pid)); }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn context_choice() {
        let cfg = json!({"contextSize": 8192, "modelContext": {"/m/a.gguf": 4096}});
        assert_eq!(context_for(&cfg, "/m/a.gguf"), 4096);
        assert_eq!(context_for(&cfg, "/m/b.gguf"), 8192);
        assert_eq!(context_for(&json!({"contextSize": "x"}), "/m"), 0);
    }

    #[test]
    fn cli_commands() {
        let p = Provider { id: "claude".into(), label: "Claude Code".into(), url: String::new(), models_dir: String::new(),
                           kind: Kind::Cli { bin: Some("/bin/claude".into()) } };
        assert_eq!(p.cli_command("default", "hi"), ["/bin/claude", "-p", "--output-format", "text", "--max-turns", "1", "hi"]);
        assert_eq!(p.cli_command("opus", "hi")[6..], ["--model", "opus", "hi"]);
        assert_eq!(port_of("http://127.0.0.1:8181/v1"), 8181);
        assert_eq!(port_of(""), 0);
    }
}

#[cfg(test)]
mod journal_tests {
    /// HEARTH_TEST_UNIT=<a user unit that logged> cargo test -p hearth-ai -- --ignored journal_tail
    #[test]
    #[ignore]
    fn journal_tail() {
        let u = std::env::var("HEARTH_TEST_UNIT").expect("HEARTH_TEST_UNIT");
        let t = super::journal_tail(&u, 0, 3);
        assert!(t.contains("hearth journal test"), "{t:?}");
    }
}
