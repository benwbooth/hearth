//! The local AI runtimes hearth knows how to talk to, and finding them.
//!
//! The hub lists Ollama, llama.cpp and Magnitude itself. Everything else
//! that serves models on this computer is found here, by what listens on a
//! local port:
//!
//! - a known runtime (RUNTIMES below: LM Studio, vLLM, SGLang, KoboldCpp,
//!   text-generation-webui, TabbyAPI, LocalAI, llamafile, Lemonade, Jan,
//!   GPT4All, Docker Model Runner, ComfyUI), recognised by its process (and,
//!   for one in a container or run as another user, by its usual port and
//!   how its API answers), gets its own model list, load and unload;
//! - any other server answering the OpenAI-style GET /v1/models is listed as
//!   well ("OpenAI-compatible server"), so a runtime that doesn't exist yet
//!   still shows up.
//!
//! Never probed: ports systemd holds for on-demand units (probing
//! inkling-2-mini-proxy.socket would start a 20 GB model), unrecognised
//! listeners on a kernel-picked (ephemeral) port (an OAuth login's one-shot
//! redirect listener takes the probe as its answer and exits), and ports the
//! caller already covers (Ollama, hearth's llama.cpp, Magnitude, model units).
//!
//! Each runtime is data, not code: a new one is an entry in RUNTIMES (how to
//! recognise it, where its API is, how it loads and unloads, where its
//! models live).

use crate::re;
use crate::util::*;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::{LazyLock, Mutex};

/// id, label, process pattern (argv / exe / cwd, lower case), usual ports,
/// api: OpenAI base path, multi: serves several models (load/unload per
/// model) or one, flavor: its own load/unload/list API (see Runtime in
/// providers.rs), app: a desktop app that manages its models itself (hearth
/// doesn't stop or unload them), dirs: where its models live, fingerprint: a
/// GET that only this runtime answers (for one found by port alone).
pub static RUNTIMES: LazyLock<Vec<Value>> = LazyLock::new(|| {
    let v = json!([
        {"id": "lmstudio", "label": "LM Studio", "pattern": r"lm[ -]?studio|/\.lmstudio/|\bllmster\b|(^|/)lms(\s|$)",
         "ports": [1234], "api": "/v1", "multi": true, "flavor": "lmstudio",
         "dirs": ["~/.lmstudio/models", "~/.cache/lm-studio/models"], "fingerprint": "/api/v0/models"},
        {"id": "vllm", "label": "vLLM", "pattern": r"\bvllm\b", "ports": [8000], "api": "/v1", "multi": false,
         "fingerprint": "/version"},
        {"id": "sglang", "label": "SGLang", "pattern": r"\bsglang\b", "ports": [30000], "api": "/v1", "multi": false,
         "fingerprint": "/get_model_info"},
        {"id": "koboldcpp", "label": "KoboldCpp", "pattern": r"koboldcpp", "ports": [5001], "api": "/v1",
         "multi": false, "fingerprint": "/api/extra/version"},
        {"id": "textgen", "label": "text-generation-webui", "pattern": r"text-generation-webui|oobabooga|textgen",
         "ports": [5000], "api": "/v1", "multi": true, "flavor": "textgen",
         "dirs": ["~/text-generation-webui/user_data/models", "~/text-generation-webui/models",
                  "~/src/text-generation-webui/user_data/models", "~/src/text-generation-webui/models"],
         "cwdDirs": ["user_data/models", "models"], "fingerprint": "/v1/internal/model/info"},
        {"id": "tabbyapi", "label": "TabbyAPI", "pattern": r"tabbyapi", "ports": [5000], "api": "/v1", "multi": true,
         "flavor": "tabby", "dirs": ["~/tabbyAPI/models", "~/src/tabbyAPI/models"], "cwdDirs": ["models"],
         "fingerprint": "/v1/model/list"},
        {"id": "localai", "label": "LocalAI", "pattern": r"local-ai|localai", "ports": [8080], "api": "/v1",
         "multi": true, "flavor": "localai", "cwdDirs": ["models"], "argDirs": ["--models-path"],
         "envDirs": ["LOCALAI_MODELS_PATH", "MODELS_PATH"], "fingerprint": "/system"},
        {"id": "llamafile", "label": "llamafile", "pattern": r"llamafile", "ports": [8080], "api": "/v1",
         "multi": false},
        {"id": "lemonade", "label": "Lemonade", "pattern": r"lemonade", "ports": [8000], "api": "/api/v1",
         "multi": true, "flavor": "lemonade", "fingerprint": "/api/v1/health"},
        {"id": "jan", "label": "Jan", "pattern": r"(^|/)jan(\s|$)|/jan/|\.jan\b", "ports": [1337], "api": "/v1",
         "multi": true, "app": true,
         "dirs": ["~/.local/share/Jan/data/llamacpp/models", "~/.local/share/Jan/data/models", "~/jan/models"]},
        {"id": "gpt4all", "label": "GPT4All", "pattern": r"gpt4all|nomic\.ai", "ports": [4891], "api": "/v1",
         "multi": true, "app": true, "dirs": ["~/.local/share/nomic.ai/GPT4All"]},
        {"id": "docker", "label": "Docker Model Runner", "pattern": r"model-runner|docker-model",
         "ports": [12434], "api": "/engines/v1", "multi": true, "flavor": "docker",
         "fingerprint": "/engines/v1/models"},
        {"id": "comfyui", "label": "ComfyUI", "pattern": r"comfyui|comfy", "ports": [8188], "api": "",
         "multi": false, "flavor": "comfyui", "fingerprint": "/system_stats"}
    ]);
    v.as_array().unwrap().clone()
});

static PATTERNS: LazyLock<Vec<regex::Regex>> =
    LazyLock::new(|| RUNTIMES.iter().map(|r| regex::Regex::new(r.s("pattern")).unwrap()).collect());

pub static GENERIC: LazyLock<Value> = LazyLock::new(|| json!({
    "id": "openai", "label": "OpenAI-compatible server", "pattern": "", "ports": [], "api": "/v1", "multi": true}));

/// A runtime by id, else the generic OpenAI-compatible one.
pub fn by_id(id: &str) -> &'static Value {
    RUNTIMES.iter().find(|r| r.s("id") == id).unwrap_or(&GENERIC)
}

// --- listening sockets ---------------------------------------------------------------

/// {port: inode} for TCP sockets listening on loopback or every address, by port.
pub fn listening() -> Vec<(u16, String)> {
    let mut out: Vec<(u16, String)> = Vec::new();
    for (f, v6) in [("/proc/net/tcp", false), ("/proc/net/tcp6", true)] {
        for line in read(f).lines().skip(1) {
            let p: Vec<&str> = line.split_whitespace().collect();
            if p.len() < 10 || p[3] != "0A" { continue; }
            let Some((addr, port)) = p[1].split_once(':') else { continue };
            let Ok(port) = u16::from_str_radix(port, 16) else { continue };
            let ok = if v6 {
                addr == "0".repeat(32) || addr == format!("{}1", "0".repeat(31))
                    || addr == "0000000000000000FFFF00000100007F" || addr == "0000000000000000FFFF000000000000"
            } else {
                addr == "00000000" || addr == "0100007F"
            };
            if ok && !out.iter().any(|(q, _)| *q == port) { out.push((port, p[9].to_string())); }
        }
    }
    out.sort_by_key(|(p, _)| *p);
    out
}

/// The range the kernel hands out for port 0 (ip_local_port_range).
pub fn ephemeral_range(text: &str) -> (u32, u32) {
    let v: Vec<u32> = text.split_whitespace().filter_map(|x| x.parse().ok()).collect();
    if v.len() == 2 { (v[0], v[1]) } else { (32768, 60999) }
}

/// Whether port is in the range the kernel hands out for port 0.
pub fn ephemeral(port: u16) -> bool {
    let (lo, hi) = ephemeral_range(&read("/proc/sys/net/ipv4/ip_local_port_range"));
    lo <= port as u32 && port as u32 <= hi
}

/// socket inode -> pid, for this user's processes (others' fds aren't readable).
fn inode_pids() -> HashMap<String, i64> {
    let mut out = HashMap::new();
    for pid in crate::models::pids() {
        for fd in listdir(&format!("/proc/{pid}/fd")) {
            if let Some(t) = readlink(&format!("/proc/{pid}/fd/{fd}")) {
                if let Some(i) = t.strip_prefix("socket:[").and_then(|x| x.strip_suffix(']')) {
                    out.entry(i.to_string()).or_insert(pid);
                }
            }
        }
    }
    out
}

/// {pid, argv, exe, cwd, comm, ppid, start} of a process ({} when gone).
pub fn proc_info(pid: i64) -> Value {
    if pid == 0 { return obj(); }
    let argv: Vec<String> = read(format!("/proc/{pid}/cmdline")).split('\0').filter(|a| !a.is_empty()).map(String::from).collect();
    if argv.is_empty() && !exists(&format!("/proc/{pid}")) { return obj(); }
    let exe = readlink(&format!("/proc/{pid}/exe")).unwrap_or_default();
    let cwd = readlink(&format!("/proc/{pid}/cwd")).unwrap_or_default();
    let stat = read(format!("/proc/{pid}/stat"));
    let rest: Vec<String> = match stat.rfind(')') {
        Some(i) if stat.len() > i + 2 => stat[i + 2..].split_whitespace().map(String::from).collect(),
        _ => Vec::new(),
    };
    json!({"pid": pid, "argv": argv, "exe": exe, "cwd": cwd, "comm": read(format!("/proc/{pid}/comm")).trim(),
           "ppid": rest.get(1).and_then(|x| x.parse::<i64>().ok()).unwrap_or(0),
           "start": rest.get(19).cloned().unwrap_or_default()})
}

/// The runtime a process belongs to, from it or its two nearest parents
/// (LM Studio's server is a child of the app; Jan's too).
pub fn identify(info: &Value) -> Option<&'static Value> {
    let mut p = info.clone();
    let mut hops = 0;
    while p.as_object().is_some_and(|m| !m.is_empty()) && hops < 3 {
        let mut parts: Vec<String> = p.arr("argv").iter().take(6).map(|a| a.as_str().unwrap_or("").to_string()).collect();
        parts.push(p.s("exe").into());
        parts.push(p.s("cwd").into());
        parts.push(p.s("comm").into());
        let text = parts.join(" ").to_lowercase();
        for (i, rx) in PATTERNS.iter().enumerate() {
            if rx.is_match(&text) { return Some(&RUNTIMES[i]); }
        }
        p = if p.i("ppid") > 1 { proc_info(p.i("ppid")) } else { obj() };
        hops += 1;
    }
    None
}

/// pid and its descendants (a runtime's model workers: LocalAI backends,
/// vLLM's engine core, LM Studio's model processes).
pub fn children(pid: i64) -> Vec<i64> {
    let mut kids: HashMap<i64, Vec<i64>> = HashMap::new();
    for p in crate::models::pids() {
        let s = read(format!("/proc/{p}/stat"));
        let Some(i) = s.rfind(')') else { continue };
        if s.len() <= i + 2 { continue; }
        let rest: Vec<&str> = s[i + 2..].split_whitespace().collect();
        if let Some(pp) = rest.get(1).and_then(|x| x.parse::<i64>().ok()) { kids.entry(pp).or_default().push(p); }
    }
    let (mut out, mut todo) = (Vec::new(), vec![pid]);
    while let Some(p) = todo.pop() {
        if out.len() >= 256 { break; }
        out.push(p);
        todo.extend(kids.get(&p).cloned().unwrap_or_default());
    }
    out
}

// --- discovery -------------------------------------------------------------------------

/// (port, pid, start) -> (when, result or None)
static PROBE: LazyLock<Mutex<HashMap<(u16, i64, String), (f64, Option<Value>)>>> = LazyLock::new(Default::default);
/// [listening inodes, inode -> pid]
static OWNERS: LazyLock<Mutex<(Option<Vec<String>>, HashMap<String, i64>)>> = LazyLock::new(Default::default);

/// An OpenAI-style /models list: its entries, or None when it isn't one.
pub fn models(base: &str, timeout: f64) -> Result<Option<Vec<Value>>, HttpError> {
    let r = get_json(&format!("{base}/models"), timeout, &[])?;
    if let Some(d) = r.get("data").and_then(|d| d.as_array()) { return Ok(Some(d.clone())); }
    if let Some(d) = r.get("models").and_then(|d| d.as_array()) { return Ok(Some(d.clone())); }   // Lemonade's older shape
    Ok(None)
}

/// [{runtime, port, pid, proc}] for model servers listening here.
///
/// skip_ports: ports the caller covers itself. skip_pid(pid): processes it
/// covers (llama-server instances, model units).
pub fn discover(skip_ports: &HashSet<u16>, skip_pid: &dyn Fn(i64) -> bool) -> Vec<Value> {
    let listening = listening();
    if listening.is_empty() { return Vec::new(); }
    // Every process's fds are read only when the listening sockets change.
    let mut inodes: Vec<String> = listening.iter().map(|(_, i)| i.clone()).collect();
    inodes.sort();
    inodes.dedup();
    let owners = {
        let mut o = OWNERS.lock().unwrap();
        if o.0.as_ref() != Some(&inodes) { *o = (Some(inodes), inode_pids()); }
        o.1.clone()
    };
    let mut found = Vec::new();
    let now = now();
    for (port, inode) in listening {
        if skip_ports.contains(&port) { continue; }
        let pid = owners.get(&inode).copied().unwrap_or(0);
        let info = if pid != 0 { proc_info(pid) } else { obj() };
        if info.s("comm") == "systemd" { continue; }   // a socket-activated unit: connecting would start it
        if pid != 0 && skip_pid(pid) { continue; }
        let rt = if info.as_object().is_some_and(|m| !m.is_empty()) { identify(&info) } else { None };
        let rts: Vec<&'static Value> = if pid == 0 {
            // Another user's or a container's port: only a runtime's usual
            // one, told apart by how its API answers.
            let r: Vec<&Value> = RUNTIMES.iter().filter(|r| r.arr("ports").iter().any(|p| p.as_u64() == Some(port as u64))).collect();
            if r.is_empty() { continue; }
            r
        } else if let Some(rt) = rt {
            vec![rt]
        } else {
            if ephemeral(port) {
                // A port the kernel picked (bind to port 0): a one-shot server
                // such as an OAuth login's redirect listener, which takes the
                // first request as its answer and exits. Model servers listen
                // on a port someone configured.
                continue;
            }
            vec![&*GENERIC]
        };
        let generic_only = rts.len() == 1 && rts[0].s("id") == "openai";
        let key = (port, pid, info.s("start").to_string());
        let hit = PROBE.lock().unwrap().get(&key).cloned();
        if let Some((t, res)) = &hit {
            let ttl = if res.is_none() && generic_only { 600.0 } else if res.is_none() { 120.0 } else { 0.0 };
            if res.is_some() || now - t < ttl {
                if let Some(r) = res {
                    let mut r = r.clone();
                    set(&mut r, "proc", info.clone());
                    found.push(r);
                }
                continue;
            }
        }
        let mut result = None;
        let base = format!("http://127.0.0.1:{port}");
        for r in &rts {
            if pid == 0 && rts.len() > 1 && r.t("fingerprint") {
                match get_json(&format!("{base}{}", r.s("fingerprint")), 0.5, &[]) {
                    Ok(v) if !v.is_null() => {}
                    _ => continue,   // not HTTP, not JSON, refused: not a model server
                }
            }
            let ok = if r.s("flavor") == "comfyui" {
                matches!(get_json(&format!("{base}/system_stats"), 0.6, &[]), Ok(v) if !v.is_null())
            } else {
                matches!(models(&format!("{base}{}", r.s("api")), 0.6), Ok(Some(_)))
            };
            if ok {
                result = Some(json!({"runtime": r.s("id"), "port": port, "pid": pid}));
                break;
            }
        }
        PROBE.lock().unwrap().insert(key, (now, result.clone()));
        if let Some(mut r) = result {
            set(&mut r, "proc", info);
            found.push(r);
        }
    }
    PROBE.lock().unwrap().retain(|_, v| now - v.0 <= 3600.0);
    found
}

// --- model folders -----------------------------------------------------------------------

/// [(dir, label)] where each runtime keeps its models: its usual folders, and
/// for a running one its working directory's models folder, a --models-path
/// argument, or a MODELS_PATH-style variable.
pub fn model_dirs(found: &[Value]) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for r in RUNTIMES.iter() {
        for d in r.arr("dirs") {
            let d = expanduser(d.as_str().unwrap_or(""));
            if is_dir(&d) { out.push((d, r.s("label").into())); }
        }
    }
    for f in found {
        let r = by_id(f.s("runtime"));
        let info = f.g("proc");
        if r.s("id") == "openai" || !info.as_object().is_some_and(|m| !m.is_empty()) { continue; }
        for sub in r.arr("cwdDirs") {
            let d = join(info.s("cwd"), sub.as_str().unwrap_or(""));
            if !info.s("cwd").is_empty() && is_dir(&d) { out.push((d, r.s("label").into())); }
        }
        let argv: Vec<&str> = info.arr("argv").iter().map(|a| a.as_str().unwrap_or("")).collect();
        for a in r.arr("argDirs") {
            let a = a.as_str().unwrap_or("");
            for (i, x) in argv.iter().enumerate() {
                let v = if *x == a && i + 1 < argv.len() { argv[i + 1].to_string() }
                        else if let Some(v) = x.strip_prefix(&format!("{a}=")) { v.to_string() } else { String::new() };
                if !v.is_empty() && is_dir(&v) { out.push((v, r.s("label").into())); }
            }
        }
        if f.i("pid") != 0 {
            let env = read(format!("/proc/{}/environ", f.i("pid")));
            for e in env.split('\0') {
                let (k, v) = e.split_once('=').unwrap_or((e, ""));
                if r.arr("envDirs").iter().any(|x| x.as_str() == Some(k)) && is_dir(v) { out.push((v.into(), r.s("label").into())); }
            }
        }
    }
    let mut seen = HashSet::new();
    let mut uniq = Vec::new();
    for (d, label) in out {
        let d = realpath(&d);
        if seen.insert(d.clone()) { uniq.push((d, label)); }
    }
    uniq
}

pub fn lms_bin() -> String {
    let h = home();
    for b in [format!("{h}/.lmstudio/bin/lms"), format!("{h}/.cache/lm-studio/bin/lms")] {
        if executable(&b) { return b; }
    }
    which("lms").unwrap_or_default()
}

/// TabbyAPI's admin key (its api_tokens.yml), for load and unload.
pub fn tabby_admin_key(cwd: &str) -> String {
    let text = read(join(cwd, "api_tokens.yml"));
    re!(r#"(?m)^admin_key:\s*['"]?([^'"\s]+)"#).captures(&text).map(|c| c[1].to_string()).unwrap_or_default()
}

/// A command whose failure is an error (its last line).
pub fn run_cmd(argv: &[&str], timeout: f64) -> anyhow::Result<String> {
    let r = run(argv, timeout)?;
    if r.timed_out { anyhow::bail!("{} timed out", argv[0]); }
    if r.code != 0 {
        let t = if !r.stderr.trim().is_empty() { &r.stderr } else if !r.stdout.trim().is_empty() { &r.stdout } else { "failed" };
        anyhow::bail!("{}", last_line(t, "failed"));
    }
    Ok(r.stdout)
}

pub fn port_open(port: u16) -> bool {
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    std::net::TcpStream::connect_timeout(&addr, std::time::Duration::from_millis(300)).is_ok()
}

// --- catalogs (Settings > AI and the AI menu's Get More) ---------------------------------

pub const LMSTUDIO_PUBLISHER: &str = "lmstudio-community";   // LM Studio's own GGUF builds of its catalog

pub fn lmstudio_present() -> bool {
    !lms_bin().is_empty() || is_dir(&format!("{}/.lmstudio", home()))
}

pub fn lmstudio_models_dir() -> String {
    let h = home();
    for d in [format!("{h}/.lmstudio/models"), format!("{h}/.cache/lm-studio/models")] {
        if is_dir(&d) { return d; }
    }
    format!("{h}/.lmstudio/models")
}

/// LM Studio's catalog: its lmstudio-community GGUF builds on Hugging Face,
/// most downloaded first ([{ref, name, downloads, tag, category}]). Many
/// have no task tag, so the category comes from classify(name, tag).
pub fn lmstudio_catalog(query: &str, category: &str, classify: &dyn Fn(&str, &str) -> String, limit: usize) -> Vec<Value> {
    let mut q = vec![("author", LMSTUDIO_PUBLISHER), ("filter", "gguf"), ("sort", "downloads"), ("direction", "-1"), ("limit", "100")];
    if !query.is_empty() { q.push(("search", query)); }
    let res = crate::models::http_json(&format!("https://huggingface.co/api/models?{}", urlencode(&q)), 10.0)
        .unwrap_or(Value::Null);
    let mut out = Vec::new();
    for m in res.as_array().cloned().unwrap_or_default() {
        let rid = if m.t("id") { m.s("id") } else { m.s("modelId") }.to_string();
        if rid.is_empty() || rid.to_lowercase().contains("mlx") { continue; }
        let tag = m.s("pipeline_tag").to_string();
        let cat = classify(&rid, &tag);
        if !category.is_empty() && cat != category { continue; }
        out.push(json!({"ref": rid, "name": rid.split_once('/').map(|x| x.1).unwrap_or(&rid), "downloads": m.g("downloads").as_i64().unwrap_or(0),
                        "tag": tag, "category": cat}));
        if out.len() >= limit { break; }
    }
    out
}

/// The GGUF to download from a repo: Q4_K_M (the usual default), else the
/// nearest 4- or 5-bit, else the smallest; a split model's every part.
/// Returns ([filenames], total bytes).
pub fn pick_gguf(repo: &str) -> anyhow::Result<(Vec<String>, i64)> {
    let d = crate::models::http_json(&format!("https://huggingface.co/api/models/{}?blobs=true", quote(repo, "/")), 15.0)?;
    pick_gguf_from(repo, &d)
}

pub fn pick_gguf_from(repo: &str, d: &Value) -> anyhow::Result<(Vec<String>, i64)> {
    let sib = d.arr("siblings");
    let files: Vec<(String, i64)> = sib.iter()
        .filter(|s| s.s("rfilename").ends_with(".gguf") && !s.s("rfilename").to_lowercase().contains("mmproj"))
        .map(|s| (s.s("rfilename").to_string(), s.i("size"))).collect();
    if files.is_empty() { anyhow::bail!("{repo} has no GGUF files"); }
    let mut hit: Vec<(String, i64)> = Vec::new();
    for pat in [r"q4_k_m", r"q4_k_s|iq4_xs|q4_0", r"q5_k_m|q5_k_s", r"q6_k|q8_0"] {
        let rx = regex::Regex::new(pat).unwrap();
        hit = files.iter().filter(|f| rx.is_match(&f.0.to_lowercase())).cloned().collect();
        if !hit.is_empty() { break; }
    }
    if hit.is_empty() {
        let mut best = files[0].clone();
        for f in &files { if f.1 < best.1 { best = f.clone(); } }
        hit = vec![best];
    }
    let first = hit[0].0.clone();
    if let Some(m) = re!(r"-0000\d-of-(\d+)\.gguf$").find(&first) {
        let st = &first[..m.start()];
        hit = files.iter().filter(|f| f.0.starts_with(st)).cloned().collect();   // a split model: all its parts
    } else {
        hit.truncate(1);
    }
    // The vision projector, when the repo has one (LM Studio loads it beside the model).
    let proj: Vec<(String, i64)> = sib.iter()
        .filter(|s| s.s("rfilename").to_lowercase().contains("mmproj") && s.s("rfilename").ends_with(".gguf"))
        .map(|s| (s.s("rfilename").to_string(), s.i("size"))).collect();
    if !proj.is_empty() {
        let mut best = proj[0].clone();
        for f in &proj { if f.1 < best.1 { best = f.clone(); } }
        hit.push(best);
    }
    let total = hit.iter().map(|f| f.1).sum();
    Ok((hit.into_iter().map(|f| f.0).collect(), total))
}

/// A running LocalAI's model gallery ([{ref, name, desc, category, installed}]):
/// GET /api/models (newer, with term/tag) or GET /models/available.
pub fn localai_catalog(root: &str, query: &str, category: &str, classify: &dyn Fn(&str) -> String, limit: usize)
    -> anyhow::Result<Vec<Value>> {
    let items = match get_json(&format!("{root}/api/models?{}", urlencode(&[("term", query), ("collapse_variants", "true")])), 15.0, &[]) {
        Ok(r) => r.get("models").and_then(|m| m.as_array()).cloned(),
        Err(_) => None,
    };
    let items = match items {
        Some(i) => i,
        None => get_json(&format!("{root}/models/available"), 30.0, &[])?.as_array().cloned().unwrap_or_default(),
    };
    let tagcat: [(&str, &str); 8] = [(r"text-to-speech|\btts\b", "tts"), (r"speech|whisper|\bstt\b|transcri", "stt"),
        (r"embedding|rerank", "embedding"), (r"image-gen|stablediffusion|diffusers|flux|text-to-image", "image"),
        (r"video", "video"), (r"music|audio", "audio"), (r"vision|multimodal|vlm", "vision"),
        (r"\bllm\b|gguf|chat|instruct", "llm")];
    let q = query.to_lowercase();
    let mut out = Vec::new();
    for m in items {
        if !m.is_object() { continue; }
        let name = if m.t("name") { m.s("name") } else { m.s("id") }.to_string();
        let tags = m.arr("tags").iter().map(py_str).collect::<Vec<_>>().join(" ").to_lowercase();
        let desc: String = m.s("description").trim().split('\n').next().unwrap_or("").chars().take(200).collect();
        if !q.is_empty() && !format!("{name} {tags} {desc}").to_lowercase().contains(&q) { continue; }
        let mut cat = tagcat.iter().find(|(p, _)| regex::Regex::new(p).unwrap().is_match(&tags)).map(|(_, c)| c.to_string())
            .unwrap_or_default();
        if cat.is_empty() { cat = classify(&name); }
        if !category.is_empty() && cat != category { continue; }
        let gallery = m.g("gallery").get("name").and_then(|v| v.as_str()).filter(|s| !s.is_empty()).unwrap_or("localai");
        let id = py_str(m.g("id"));
        let r = if m.has("id") && id.contains('@') { id } else { format!("{gallery}@{name}") };
        out.push(json!({"ref": r, "name": name, "desc": desc, "category": cat, "installed": m.t("installed")}));
        if out.len() >= limit { break; }
    }
    Ok(out)
}

/// POST /models/apply {"id": "gallery@name"}, then follow /models/jobs/<uuid>.
pub fn localai_install(root: &str, r: &str, progress: &dyn Fn(&str, i64, i64, &str)) -> anyhow::Result<()> {
    let res = post_json(&format!("{root}/models/apply"), &json!({"id": r}), 60.0, &[])?;
    let uid = res.s("uuid").to_string();
    if uid.is_empty() { anyhow::bail!("LocalAI didn't start the install"); }
    loop {
        std::thread::sleep(std::time::Duration::from_millis(1500));
        let j = get_json(&format!("{root}/models/jobs/{uid}"), 15.0, &[])?;
        if j.t("error") { anyhow::bail!("{}", py_str(j.g("error"))); }
        let pct = j.g("progress");
        if pct.is_number() {
            progress("downloading", num_i(pct), 100, "");
        } else if j.t("totalBytes") {
            progress("downloading", j.i("currentBytes"), j.i("totalBytes"), "");
        } else {
            progress(if j.t("message") { j.s("message") } else { "downloading" }, 0, 0, "");
        }
        if j.t("processed") { return Ok(()); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ephemeral_ports_from_the_kernel_range() {
        assert_eq!(ephemeral_range("32768\t60999\n"), (32768, 60999));
        assert_eq!(ephemeral_range("1024 65000"), (1024, 65000));
        // Unreadable: the kernel's default.
        assert_eq!(ephemeral_range(""), (32768, 60999));
        let (lo, hi) = ephemeral_range(&read("/proc/sys/net/ipv4/ip_local_port_range"));
        assert!(ephemeral(lo as u16) && ephemeral(hi as u16));
        assert!(!ephemeral(18380) || lo <= 18380);
        assert!(!ephemeral(1234));
    }

    #[test]
    fn identifies_runtimes_by_process() {
        let p = json!({"argv": ["/home/x/.lmstudio/bin/llmster"], "exe": "", "cwd": "", "comm": "llmster"});
        assert_eq!(identify(&p).unwrap()["id"], "lmstudio");
        let p = json!({"argv": ["python", "-m", "vllm.entrypoints"], "exe": "", "cwd": "", "comm": "python"});
        assert_eq!(identify(&p).unwrap()["id"], "vllm");
        let p = json!({"argv": ["some-new-server"], "exe": "", "cwd": "/tmp", "comm": "x"});
        assert!(identify(&p).is_none());
    }

    #[test]
    fn picks_q4_and_projector() {
        let d = json!({"siblings": [
            {"rfilename": "m-Q8_0.gguf", "size": 8}, {"rfilename": "m-Q4_K_M.gguf", "size": 4},
            {"rfilename": "mmproj-F16.gguf", "size": 2}, {"rfilename": "mmproj-F32.gguf", "size": 3},
            {"rfilename": "README.md", "size": 1}]});
        assert_eq!(pick_gguf_from("r", &d).unwrap(), (vec!["m-Q4_K_M.gguf".to_string(), "mmproj-F16.gguf".to_string()], 6));
        let d = json!({"siblings": [
            {"rfilename": "big-Q4_K_M-00001-of-00002.gguf", "size": 5}, {"rfilename": "big-Q4_K_M-00002-of-00002.gguf", "size": 5}]});
        assert_eq!(pick_gguf_from("r", &d).unwrap().0.len(), 2);
    }
}
