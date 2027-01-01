//! hearth's AI hub (shell/services/Ai.qml, README "AI").
//!
//! One place for every model the desktop uses: local servers (Ollama,
//! llama.cpp's llama-server in router mode, Magnitude, systemd user units
//! that serve one model such as inkling-2-mini.service), models other apps
//! keep in graphics memory (found by the model files they have open), every
//! model installed anywhere (models.rs: Hugging Face cache, model folders, LM
//! Studio, ComfyUI, Piper...) sorted by category, and coding-agent CLIs
//! (Claude Code, Codex, Gemini). It loads and unloads models, installs and
//! deletes them, reports GPU load and VRAM per GPU, per process and per
//! model, and runs the assistant (voice and Search's "Ask") with tools.
//!
//! Graphics memory is managed (arbiter.rs): a model that hasn't used the GPU
//! for a while unloads (later for models that take long to load), and when
//! the card fills up the models idle longest and quickest to load again are
//! evicted first, so a new request finds room. `hearth-ai --make-room
//! UNIT|BYTES` does the same on demand (model units call it in
//! ExecStartPre).
//!
//! JSON lines on stdin/stdout, so the shell never waits:
//!
//!   {"cmd": "refresh"}                      -> {"type": "state", ...}
//!   {"cmd": "watch", "on": true}            poll every 2 s while a UI shows it
//!   {"cmd": "load"|"unload", "provider": "ollama", "model": "qwen3.5:4b"}
//!   {"cmd": "unloadAll"}
//!   {"cmd": "pull", "provider": "ollama", "model": "..."}   -> {"type": "pull", ...}
//!   {"cmd": "delete", "provider": "ollama", "model": "..."}
//!   {"cmd": "server", "provider": "llamacpp", "on": true}   (systemd user unit)
//!   {"cmd": "warm", "feature": "assistant", "context": {...}}   load the model, read its prompt (voice: on listen)
//!   {"cmd": "ask", "id": 3, "feature": "assistant", "text": "...", "context": {...}}
//!       -> {"type": "tool", "id": 3, "call": 1, "name": "launch_app", "args": {...}}
//!       -> {"type": "approve", "id": 3, "call": 2, "kind": "command"|"computer"|"turbine", "title": ..., "detail": ...}
//!          (the shell shows Allow/Deny and answers toolResult with "allow" or "deny";
//!          {"type": "approved", ...} follows when the question is gone)
//!          (the shell runs it and answers {"cmd": "toolResult", "id": 3, "call": 1, "result": "..."})
//!       -> {"type": "reply", "id": 3, "text": "...", "done": true}
//!   {"cmd": "cancel", "id": 3}
//!   {"cmd": "catalog", "category": "tts", "query": ""}  -> {"type": "catalog", ...}
//!   {"cmd": "install", "provider": "hf"|"ollama"|"magnitude"|"lmstudio"|"runtime:localai:<port>", "model": "..."}
//!       -> {"type": "pull", ...}
//!   {"cmd": "remove", "key": "<installed key>"}          (provider delete, or files to the trash)
//!   {"cmd": "loadKey"|"unloadKey", "key": "<installed or loaded key>"}
//!   {"cmd": "pin", "key": "...", "on": true}              never unload it automatically
//!   {"cmd": "computerUseHud", "enabled": true|false}      start/stop ben-computer-use Skydive HUD
//!   {"cmd": "stressTest", "app": "all"|"<name>", "mode": "window"|"headless"|"live"}  run ben-computer-use stress suite
//!
//! Settings come from settings.json `ai` (Settings > AI). Cloud CLIs are used
//! only when `ai.allowCloud` is on.
//!
//! Apps get the same models through an OpenAI-compatible server on
//! 127.0.0.1 (api.rs, README "AI" > Apps): its address and token are in
//! $XDG_RUNTIME_DIR/hearth/ai-api.json while this runs.

use crate::api::API;
use crate::arbiter::*;
use crate::assistant::Assistant;
use crate::config::*;
use crate::models as hm;
use crate::providers::*;
use crate::runtimes as rt;
use crate::util::*;
use anyhow::{anyhow, bail, Result};
use serde_json::{json, Value};
use std::io::BufRead;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::Duration;

static WATCHING: AtomicBool = AtomicBool::new(false);
static ASST: LazyLock<Assistant> = LazyLock::new(Assistant::default);

fn watching() -> bool { WATCHING.load(Ordering::SeqCst) }

fn full_state(with_procs: bool) -> Value { ARB.snapshot(with_procs, false) }

pub fn parse_bytes(s: &str) -> Option<i64> {
    let c = crate::re!(r"(?i)^\s*([\d.]+)\s*([KMGT]?)i?B?\s*$").captures(s)?;
    let n: f64 = c[1].parse().ok()?;
    let unit = c.get(2).map(|m| m.as_str().to_uppercase()).unwrap_or_default();
    let pow = "BKMGT".find(if unit.is_empty() { "B" } else { &unit }).unwrap_or(0) as i32;
    Some((n * 1024f64.powi(pow)) as i64)
}

/// hearth-ai --make-room inkling-2-mini.service | 20G: evict idle models
/// until that much VRAM is free (a unit's need is its peak VRAM last time,
/// else its model file plus room for context). Always exits 0: a unit must
/// still start when nothing can be freed.
fn make_room_cli(arg: &str) {
    let mut key = String::new();
    let need = match parse_bytes(arg) {
        Some(n) => n,
        None => {
            let unit = if arg.ends_with(".service") { arg.to_string() } else { format!("{arg}.service") };
            key = format!("service:{unit}");
            let mut size = 0i64;
            for svc in hm::services() {
                if svc.unit == unit {
                    for f in hm::model_parts(&hm::service_model_path(&svc)) { size += file_size(&f).unwrap_or(0) as i64; }
                }
            }
            ARB.need_for(&key, size)
        }
    };
    let free = ARB.make_room(need, &[key], 45.0);
    let reserve = desktop_reserve(&settings()) << 20;
    eprintln!("hearth-ai: {} free of {} needed ({} for the model, {} kept for the desktop)",
              human_bytes(free as f64), human_bytes((need + reserve) as f64), human_bytes(need as f64), human_bytes(reserve as f64));
    ARB.save(true);
}

fn bg<F: FnOnce() + Send + 'static>(f: F) { std::thread::spawn(f); }

fn find_key(key: &str) -> (Option<&'static str>, Option<Value>) {
    for fresh in [false, true] {
        let st: Arc<Value> = match ARB.last() { Some(l) if !fresh => l, _ => Arc::new(ARB.snapshot(false, false)) };
        if let Some(e) = st.arr("loaded").iter().find(|e| e.s("key") == key) { return (Some("loaded"), Some(e.clone())); }
        if let Some(i) = st.arr("installed").iter().find(|i| i.s("key") == key) { return (Some("installed"), Some(i.clone())); }
    }
    (None, None)
}

/// Load a model, making room first, and remember how long it took.
fn timed_load(p: &Provider, pid: &str, model: &str, key: &str, size: i64, cfg: &Value) -> Result<()> {
    let need = ARB.need_for(key, size);
    let g = ARB.last().map(|l| l.g("gpu").clone()).unwrap_or(Value::Null);
    if g.is_object() && g.i("free") < need {
        emit(&json!({"type": "busy", "provider": pid, "model": model, "what": "making room"}));
        ARB.make_room(need, &[key.to_string()], 45.0);
    }
    emit(&json!({"type": "busy", "provider": pid, "model": model, "what": "loading"}));
    let t0 = now();
    p.load(model, keep_minutes(cfg))?;
    ARB.note(key, &[("loadSec", fl(round1(now() - t0))), ("loadMeasured", true.into()), ("lastActive", fl(now()))]);
    ARB.save(true);
    Ok(())
}

fn keyed(req: Value) {
    let cmd = req.s("cmd").to_string();
    let key = req.s("key").to_string();
    let cfg = settings();
    let mut name = key.clone();
    let res = (|| -> Result<()> {
        let (kind, item) = find_key(&key);
        let item = item.ok_or_else(|| anyhow!("that model is gone"))?;
        name = if item.has("name") { py_str(&item["name"]) } else { key.clone() };
        match cmd.as_str() {
            "unloadKey" => {
                if kind != Some("loaded") { bail!("{name} isn't loaded"); }
                ARB.unloading.lock().unwrap().insert(key.clone(), now());
                unload_entry(&item)?;
            }
            "loadKey" => {
                let runners = item.arr("runners");
                let want = req.get("provider").and_then(|v| v.as_str());
                let r = runners.iter().find(|x| want == Some(x.s("provider")))
                    .or(runners.first()).ok_or_else(|| anyhow!("nothing here can load {name}"))?;
                let provs = providers(&cfg);
                let p = provs.get(r.s("provider")).ok_or_else(|| anyhow!("{} is turned off", r.s("provider")))?;
                let lkey = key_of(r.s("provider"), r.s("model"));
                timed_load(p, r.s("provider"), r.s("model"), &lkey, item.i("size"), &cfg)?;
            }
            "remove" => {
                if kind != Some("installed") || !item.t("deletable") { bail!("{name} can't be removed from here"); }
                let via = item.g("deleteVia");
                if truthy(via) {
                    let provs = providers(&cfg);
                    let p = provs.get(via.s("provider")).filter(|p| p.can_delete())
                        .ok_or_else(|| anyhow!("{} can't delete models", via.s("provider")))?;
                    p.delete(via.s("model"))?;
                } else {
                    let paths: Vec<String> = item.arr("deletePaths").iter().map(py_str).collect();
                    hm::trash(&paths)?;
                }
                ARB.reset_inventory();
            }
            _ => {}
        }
        Ok(())
    })();
    match res {
        Ok(()) => emit(&json!({"type": "done", "cmd": cmd, "key": key, "model": name})),
        Err(e) => emit(&json!({"type": "done", "cmd": cmd, "key": key, "model": name, "error": format!("{e:#}")})),
    }
    emit(&ARB.snapshot(watching(), false));
}

fn pin(req: &Value) {
    let cfg = settings();
    let k = req.g("key");
    let mut pins: Vec<Value> = cfg.arr("pinned").iter().filter(|x| *x != k).cloned().collect();
    if req.t("on") { pins.push(k.clone()); }
    // The shell owns settings.json: ask it to write.
    emit(&json!({"type": "setting", "path": "ai.pinned", "value": pins}));
}

/// Get More: one section per source, each [{provider, ref, name, ...,
/// installed}]. The menu draws whatever sections come back, so a new catalog
/// is a section here and nothing in QML.
fn catalog(req: Value) {
    let cat = req.s("category").to_string();
    let query = req.s("query").trim().to_string();
    let browse = !query.is_empty() || req.t("browse");
    let mut sections: Vec<Value> = Vec::new();
    if ARB.inv_items().is_empty() {
        ARB.snapshot(false, false);   // the inventory, to mark what's installed already
    }
    let inv = ARB.inv_items();
    let keys: std::collections::HashSet<String> = inv.iter().map(|i| i.s("key").to_string()).collect();
    let runs: std::collections::HashSet<(String, String)> = inv.iter()
        .flat_map(|i| i.arr("runners").iter().map(|r| (r.s("provider").to_string(), r.s("model").to_string())).collect::<Vec<_>>()).collect();
    let mut section = |sid: &str, t: &str, items: Vec<Value>| {
        if !items.is_empty() { sections.push(json!({"id": sid, "title": t, "items": items})); }
    };
    let res = (|| -> Result<()> {
        if (cat.is_empty() || cat == "llm") && hm::magnitude_installed() && hm::magnitude_running(1.0).is_some() {
            let mut mags = Vec::new();
            match hm::magnitude(&["models", "recommend", "--json"], 20.0).and_then(|t| Ok(serde_json::from_str::<Value>(&t)?)) {
                Ok(rec) => {
                    for r in rec.arr("models") {
                        let m = r.g("model");
                        let pres = m.g("presentation");
                        let a = m.g("servingState").g("assessment");
                        if !query.is_empty() && !format!("{}{}", pres.s("displayName"), pres.s("description")).to_lowercase().contains(&query.to_lowercase()) {
                            continue;
                        }
                        let rf = m.s("modelId").to_string();
                        let ctx = a.g("served").g("contextLength");
                        mags.push(json!({"provider": "magnitude", "source": "Magnitude", "ref": rf, "category": "llm",
                            "name": format!("{} {}", pres.s("displayName"), pres.s("variantLabel")),
                            "desc": pres.s("description"), "size": m.g("storageBytes").as_i64().unwrap_or(0),
                            "sizeText": human_bytes(m.f("storageBytes")),
                            "context": if truthy(ctx) { ctx.clone() } else { 0.into() },
                            "fits": a.s("_tag"), "installed": runs.contains(&("magnitude".to_string(), rf.clone()))}));
                    }
                }
                Err(e) => log(&format!("magnitude recommend: {e:#}")),
            }
            section("magnitude", "Recommended by Magnitude for this computer", mags);
        }
        let sizes = hm::catalog_sizes();
        let mut picks = Vec::new();
        for p in hm::PICKS.iter() {
            if !cat.is_empty() && p.s("category") != cat { continue; }
            if !query.is_empty() && !format!("{} {}", p.s("ref"), p.s("desc")).to_lowercase().contains(&query.to_lowercase()) { continue; }
            let sz = sizes.get(&format!("{}:{}", p.s("provider"), p.s("ref"))).cloned().unwrap_or_else(obj);
            let have = if p.s("provider") == "hf" { keys.contains(&format!("hf:{}", p.s("ref"))) }
                       else { keys.contains(&format!("ollama:{}", p.s("ref"))) || keys.contains(&format!("ollama:{}:latest", p.s("ref"))) };
            let mut it = p.clone();
            set(&mut it, "name", p.s("ref").split_once('/').map(|x| x.1).unwrap_or(p.s("ref")));
            set(&mut it, "size", if sz.has("size") { sz["size"].clone() } else { 0.into() });
            set(&mut it, "source", match p.s("provider") { "ollama" => "Ollama", "hf" => "Hugging Face", x => x });
            set(&mut it, "sizeText", if sz.t("size") { human_bytes(sz.f("size")) } else { String::new() });
            set(&mut it, "gated", if sz.has("gated") { sz["gated"].clone() } else { false.into() });
            set(&mut it, "installed", have);
            picks.push(it);
        }
        section("picks", "hearth's picks", picks);
        if browse && rt::lmstudio_present() {
            let base = rt::lmstudio_models_dir();
            let cls = |n: &str, t: &str| hm::classify(n, t, "", "llm");
            let lms: Vec<Value> = rt::lmstudio_catalog(&query, &cat, &cls, 20).into_iter().map(|m| {
                let dest = join(&base, m.s("ref"));
                json!({"provider": "lmstudio", "source": "LM Studio", "ref": m["ref"], "name": m["name"],
                       "category": m["category"], "downloads": m["downloads"], "desc": "",
                       "installed": !glob_names(&dest, "*.gguf").is_empty()})
            }).collect();
            section("lmstudio", "LM Studio catalog", lms);
        }
        if browse {
            let cfg = settings();
            for pv in providers(&cfg).iter() {
                if pv.flavor() != "localai" { continue; }
                let cls = |n: &str| hm::classify(n, "", "", "llm");
                match rt::localai_catalog(&pv.root(), &query, &cat, &cls, 25) {
                    Ok(items) => {
                        let title = format!("LocalAI gallery{}", if pv.port() != 8080 { format!(" (:{})", pv.port()) } else { String::new() });
                        section(&format!("localai:{}", pv.id), &title, items.into_iter().map(|mut m| {
                            set(&mut m, "provider", pv.id.clone());
                            set(&mut m, "source", "LocalAI");
                            m
                        }).collect());
                    }
                    Err(e) => log(&format!("localai gallery: {e:#}")),
                }
            }
            let mut search = hm::hf_search(&query, &cat, 25);
            for m in search.iter_mut() {
                set(m, "source", "Hugging Face");
                let inst = keys.contains(&format!("hf:{}", m.s("ref")));
                set(m, "installed", inst);
            }
            section("hf", if query.is_empty() { "Most downloaded on Hugging Face" } else { "Hugging Face results" }, search);
        }
        Ok(())
    })();
    let mut out = json!({"type": "catalog", "category": cat, "query": query, "sections": sections});
    if let Err(e) = res { set(&mut out, "error", format!("{e:#}")); }
    emit(&out);
}

fn install(req: Value) {
    let prov = req.s("provider").to_string();
    let model = req.s("model").to_string();
    let prog = |status: &str, done: i64, total: i64, err: &str| {
        emit(&json!({"type": "pull", "provider": prov, "model": model, "status": status,
                     "completed": done, "total": total, "error": err}));
    };
    let res = (|| -> Result<()> {
        if prov == "lmstudio" {
            // One GGUF (Q4_K_M or near it, plus the vision projector) into LM
            // Studio's own publisher/repo folder: LM Studio lists it (`lms get`
            // can't run without asking which file).
            let (files, _total) = rt::pick_gguf(&model)?;
            let dest = join(&rt::lmstudio_models_dir(), &model);
            std::fs::create_dir_all(&dest)?;
            crate::hfdl::download_files(&model, &files, &dest, &prog)?;
        } else if prov == "hf" {
            crate::hfdl::download_repo(&model, &prog)?;
        } else if prov.starts_with("runtime:") {
            let provs = providers(&settings());
            let p = provs.get(&prov).filter(|p| p.flavor() == "localai").ok_or_else(|| anyhow!("{prov} can't download models"))?;
            prog("starting", 0, 0, "");
            rt::localai_install(&p.root(), &model, &prog)?;
        } else {
            let provs = providers(&settings());
            let p = provs.get(&prov).filter(|p| p.can_pull()).ok_or_else(|| anyhow!("{prov} can't download models"))?;
            p.pull(&model, &prog)?;
        }
        Ok(())
    })();
    match res {
        Ok(()) => {
            emit(&json!({"type": "pull", "provider": prov, "model": model, "status": "success", "done": true}));
            ARB.reset_inventory();
        }
        Err(e) => emit(&json!({"type": "pull", "provider": prov, "model": model, "status": "error", "error": format!("{e:#}"), "done": true})),
    }
    emit(&ARB.snapshot(watching(), false));
}

fn act(req: Value) {
    let cfg = settings();
    let provs = providers(&cfg);
    let pid = req.s("provider").to_string();
    let model = req.s("model").to_string();
    let cmd = req.s("cmd").to_string();
    let res = (|| -> Result<()> {
        if cmd == "unloadAll" {
            let st = ARB.snapshot(false, false);
            for e in st.arr("loaded") {
                if e.t("auto") && !e.t("pinned") {
                    if let Err(ex) = unload_entry(e) { log(&format!("unload {} {ex:#}", e.s("key"))); }
                }
            }
            return Ok(());
        }
        let p = provs.get(&pid).ok_or_else(|| anyhow!("{pid} is turned off"))?;
        match cmd.as_str() {
            "load" => {
                let st = p.state()?;
                let size = st.arr("installed").iter().find(|m| m.s("name") == model).map(|m| m.i("size")).unwrap_or(0);
                timed_load(p, &pid, &model, &format!("{pid}:{model}"), size, &cfg)?;
            }
            "unload" => p.unload(&model)?,
            "delete" => {
                if !p.can_delete() { bail!("'{}' object has no attribute 'delete'", p.label); }
                p.delete(&model)?
            }
            "pull" => {
                let prog = |status: &str, done: i64, total: i64, err: &str| {
                    emit(&json!({"type": "pull", "provider": pid, "model": model, "status": status,
                                 "completed": done, "total": total, "error": err}));
                };
                p.pull(&model, &prog)?;
                emit(&json!({"type": "pull", "provider": pid, "model": model, "status": "success", "done": true}));
            }
            _ => {}
        }
        Ok(())
    })();
    match res {
        Ok(()) => emit(&json!({"type": "done", "cmd": cmd, "provider": pid, "model": model})),
        Err(e) => emit(&json!({"type": "done", "cmd": cmd, "provider": pid, "model": model, "error": format!("{e:#}")})),
    }
    emit(&full_state(watching()));
}

fn server(req: Value) {
    let pid = if truthy(req.g("provider")) { py_str(&req["provider"]) } else { "llamacpp".into() };
    let mut unit = provider_unit(&pid);
    if unit.is_empty() { unit = providers(&settings()).get(&pid).map(|p| p.unit()).unwrap_or_default(); }
    if unit.is_empty() {
        emit(&json!({"type": "done", "cmd": "server", "provider": pid, "error": "hearth can't start or stop that server"}));
        return;
    }
    let verb = if req.t("on") { "start" } else { "stop" };
    if verb == "start" { make_room_cli(&unit); }   // free graphics memory first, like the units' own ExecStartPre
    let err = hm::unit_job(verb, &unit, 360.0).err().unwrap_or_default();
    emit(&json!({"type": "done", "cmd": "server", "provider": pid, "error": err}));
    std::thread::sleep(Duration::from_millis(1500));
    emit(&full_state(watching()));
}

fn computer_use_hud(req: Value) {
    let enabled = req.t("enabled");
    emit(&json!({"type": "setting", "path": "ai.computerUseHud", "value": enabled}));
    let Some(bin) = crate::mcp::ben_computer_bin() else {
        let err = "ben-computer-use isn't installed";
        emit(&json!({"type": "computerUseHud", "enabled": enabled, "ok": false, "error": err}));
        emit(&json!({"type": "done", "cmd": "computerUseHud", "error": err}));
        return;
    };
    let verb = if enabled { "start" } else { "stop" };
    let argv = vec![bin, "hud".into(), verb.into()];
    let (ok, err) = match run_opts(&argv, Opts { timeout: 10.0, new_session: true, ..Default::default() }) {
        Ok(r) if r.code == 0 => (true, String::new()),
        Ok(r) => {
            let msg = last_line(if !r.stderr.trim().is_empty() { &r.stderr } else { &r.stdout }, &format!("exit {}", r.code));
            (false, msg)
        }
        Err(e) => (false, format!("{e:#}")),
    };
    emit(&json!({"type": "computerUseHud", "enabled": enabled, "ok": ok, "error": err}));
    emit(&json!({"type": "done", "cmd": "computerUseHud", "error": err}));
}

fn stress_test(req: Value) {
    let app_raw = req.s("app").trim().to_string();
    let app = if app_raw.is_empty() { "all".to_string() } else { app_raw };
    let mode = match req.s("mode") {
        "window" => "window",
        "live" => "live",
        "headless" => "headless",
        _ => if req.t("live") { "live" } else { "headless" },
    };
    emit(&json!({"type": "stressTest", "status": "running", "app": app, "mode": mode, "done": false}));
    let Some(bin) = crate::mcp::ben_computer_bin() else {
        let err = "ben-computer-use isn't installed";
        emit(&json!({"type": "stressTest", "status": "failed", "ok": false, "app": app, "mode": mode,
                     "summary": err, "error": err, "done": true}));
        return;
    };
    let mut cmd = std::process::Command::new(&bin);
    cmd.arg("stress");
    if app == "all" {
        cmd.arg("--all");
    } else {
        cmd.args(["--apps", &app]);
    }
    match mode {
        "window" => { cmd.arg("--window"); }
        "live" => { cmd.arg("--live"); }
        _ => {}
    }
    cmd.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    new_session(&mut cmd);
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            let err = format!("{e:#}");
            emit(&json!({"type": "stressTest", "status": "failed", "ok": false, "app": app, "mode": mode,
                         "summary": err, "error": err, "done": true}));
            return;
        }
    };
    let stdout = child.stdout.take().unwrap();
    let mut stderr = child.stderr.take().unwrap();
    let err_t = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = std::io::Read::read_to_string(&mut stderr, &mut s);
        s
    });
    let mut last_out = String::new();
    for line in std::io::BufReader::new(stdout).lines() {
        let Ok(line) = line else { break };
        let trimmed = line.trim();
        if trimmed.is_empty() { continue; }
        last_out = trimmed.to_string();
        emit(&json!({"type": "stressTest", "status": "progress", "app": app, "mode": mode,
                     "line": trimmed, "done": false}));
    }
    let code = child.wait().ok().and_then(|s| s.code()).unwrap_or(-1);
    let err_text = err_t.join().unwrap_or_default();
    let ok = code == 0;
    let err = if ok {
        String::new()
    } else {
        last_line(if !err_text.trim().is_empty() { &err_text } else { &last_out }, &format!("exit {code}"))
    };
    let summary = if !last_out.is_empty() {
        last_out
    } else if ok {
        format!("Stress tests passed ({app}, {mode})")
    } else {
        format!("Stress tests failed: {err}")
    };
    emit(&json!({"type": "stressTest", "status": if ok { "passed" } else { "failed" },
                 "ok": ok, "code": code, "app": app, "mode": mode,
                 "summary": summary, "error": err, "done": true}));
}

/// The memory manager looks every 5 s (2 s while a UI watches); the shell
/// gets the state every 30 s unless it watches.
fn poller(serve_apps: bool) {
    let (mut last, mut last_emit) = (0.0, 0.0);
    loop {
        std::thread::sleep(Duration::from_millis(500));
        let now = now();
        let period = if watching() { 2.0 } else { 5.0 };
        if now - last < period { continue; }
        last = now;
        if serve_apps { API.lock().unwrap().sync(&settings()); }
        let st = ARB.snapshot(watching(), true);
        let notices: Vec<Value> = std::mem::take(&mut *ARB.notices.lock().unwrap());
        for n in notices { emit(&n); }
        // The menu bar's GPU % / VRAM % stay current.
        emit(&json!({"type": "gpu", "gpu": st["gpu"], "loadedCount": st.arr("loaded").len()}));
        if watching() || now - last_emit >= 30.0 {
            last_emit = now;
            emit(&st);
        }
    }
}

pub fn main(args: Vec<String>) -> Result<i32> {
    match args.get(1).map(|s| s.as_str()) {
        Some("--state") => {
            println!("{}", dumps(&full_state(true), &Dumps { indent: Some(1), ..PY }));
            return Ok(0);
        }
        Some("--computer-mcp") => {
            crate::mcp::computer_mcp_proxy()?;
            return Ok(0);
        }
        Some("--make-room") if args.len() > 2 => {
            make_room_cli(&args[2]);
            return Ok(0);
        }
        _ => {}
    }
    // A test shell doesn't serve apps (it would take the real one's place),
    // unless the test gives it a port of its own.
    let serve_apps = std::env::var("HEARTH_SESSION_DRYRUN").as_deref() != Ok("1") || hearth_common::env("HEARTH_AI_API_PORT").is_some();
    std::thread::spawn(move || poller(serve_apps));
    // A test shell (smoke tests, the menu survey's rigs: HEARTH_SESSION_DRYRUN=1)
    // never makes the machine load or run a model. The smoke test opens the AI
    // menu, and a test shell's assistant loaded qwen3.5 into the real ollama on
    // the display GPU: ROCm hung starting there and froze the desktop
    // (2026-11-25, fans at full). It still reads state (what's installed).
    let test_shell = std::env::var("HEARTH_SESSION_DRYRUN").as_deref() == Ok("1");
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        let Ok(req) = serde_json::from_str::<Value>(&line) else { continue };
        if !req.is_object() { continue; }
        let cmd = req.s("cmd").to_string();
        if test_shell && ["load", "unload", "unloadAll", "delete", "pull", "server", "loadKey", "unloadKey", "remove", "install", "computerUseHud", "stressTest"].contains(&cmd.as_str()) {
            emit(&json!({"type": "done", "cmd": cmd, "provider": req.g("provider"), "model": req.g("model"),
                         "error": "not in a test session"}));
            continue;
        }
        if test_shell && cmd == "ask" {
            emit(&json!({"type": "reply", "id": num_i(req.g("id")), "done": true,
                         "text": "(Test session: the assistant doesn't run models here.)"}));
            continue;
        }
        match cmd.as_str() {
            "refresh" => bg(|| emit(&full_state(watching()))),
            "watch" => {
                WATCHING.store(req.t("on"), Ordering::SeqCst);
                if watching() { bg(|| emit(&full_state(true))); }
            }
            "load" | "unload" | "unloadAll" | "delete" | "pull" => bg(move || act(req)),
            "loadKey" | "unloadKey" | "remove" => bg(move || keyed(req)),
            "pin" => pin(&req),
            "catalog" => bg(move || catalog(req)),
            "install" => bg(move || install(req)),
            "server" => bg(move || server(req)),
            "computerUseHud" => bg(move || computer_use_hud(req)),
            "stressTest" => bg(move || stress_test(req)),
            "ask" => {
                ASST.cancelled.lock().unwrap().remove(&num_i(req.g("id")));
                bg(move || ASST.ask(&req));
            }
            "warm" => bg(move || ASST.warm(&req)),
            "toolResult" => ASST.tool_result(num_i(req.g("id")), num_i(req.g("call")), py_str(req.get("result").unwrap_or(&Value::from("")))),
            "cancel" => { ASST.cancelled.lock().unwrap().insert(num_i(req.g("id"))); }
            _ => {}
        }
    }
    API.lock().unwrap().stop();   // the shell went away: so does the app API
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes() {
        assert_eq!(parse_bytes("20G"), Some(20 << 30));
        assert_eq!(parse_bytes("1.5GiB"), Some(3 << 29));
        assert_eq!(parse_bytes("512m"), Some(512 << 20));
        assert_eq!(parse_bytes("1000"), Some(1000));
        assert_eq!(parse_bytes("inkling-2-mini.service"), None);
    }
}
