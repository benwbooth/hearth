//! Who holds graphics memory, and the memory manager.
//!
//! Each snapshot lists every loaded model (server models and models other
//! apps hold) with its VRAM, GTT spill, when it last used the GPU (GPU time
//! of its processes from fdinfo; Ollama's expiry moving forward) and how long
//! it takes to load (measured: our own loads, systemd start to ready; else
//! estimated from size and disk speed). manage() then unloads idle models and
//! evicts under memory pressure: a model that hasn't used the GPU for a while
//! unloads (later for models that take long to load), and when the card
//! fills up the models idle longest and quickest to load again are evicted
//! first, so a new request finds room.

use crate::config::*;
use crate::models::{self as hm, Memory};
use crate::providers::*;
use crate::runtimes as rt;
use crate::util::*;
use crate::re;
use anyhow::{bail, Result};
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

// --- GPUs and VRAM -------------------------------------------------------------

static GPU_NAMES: LazyLock<Mutex<HashMap<String, String>>> = LazyLock::new(Default::default);
static BUSY_AVG: LazyLock<Mutex<HashMap<String, i64>>> = LazyLock::new(Default::default);

fn gpu_name(dev: &str) -> String {
    if let Some(n) = GPU_NAMES.lock().unwrap().get(dev) { return n.clone(); }
    let mut name = String::new();
    let slot = read(join(dev, "uevent")).lines().find_map(|l| l.strip_prefix("PCI_SLOT_NAME=").map(|s| s.trim().to_string()))
        .unwrap_or_default();
    if !slot.is_empty() && which("lspci").is_some() {
        let out = output(&["lspci", "-s", &slot, "-mm"], 3.0);
        let parts: Vec<String> = re!(r#""([^"]*)""#).captures_iter(&out).map(|c| c[1].to_string()).collect();
        if parts.len() >= 3 {
            name = parts[2].clone();
            if let Some(b) = re!(r"\[(.+)\]").captures(&name) { name = b[1].to_string(); }
        }
    }
    if name.is_empty() { name = basename(&dirname(dev)); }
    GPU_NAMES.lock().unwrap().insert(dev.into(), name.clone());
    name
}

fn read_int(p: &str) -> Option<i64> { read(p).trim().parse().ok() }

pub fn gpus() -> Vec<Value> {
    let mut out = Vec::new();
    for card in glob_names("/sys/class/drm", "card*").into_iter().filter(|c| re!(r"/card\d[^/]*$").is_match(c)) {
        if basename(&card).contains('-') { continue; }
        let dev = join(&card, "device");
        let (Some(total), Some(used)) = (read_int(&join(&dev, "mem_info_vram_total")), read_int(&join(&dev, "mem_info_vram_used")))
            else { continue };
        // gpu_busy_percent is an instant reading that asks the SMU firmware:
        // read it once per poll and smooth across polls (never a burst; a
        // wedged SMU blocks every reader).
        let mut busy = Value::Null;
        if let Some(cur) = read_int(&join(&dev, "gpu_busy_percent")) {
            let mut avg = BUSY_AVG.lock().unwrap();
            let b = match avg.get(&card) { None => cur, Some(prev) => py_round_half_even(0.5 * *prev as f64 + 0.5 * cur as f64) as i64 };
            avg.insert(card.clone(), b);
            busy = b.into();
        }
        let (gtt_used, gtt_total) = match (read_int(&join(&dev, "mem_info_gtt_used")), read_int(&join(&dev, "mem_info_gtt_total"))) {
            (Some(u), Some(t)) => (u, t),
            (Some(u), None) => (u, 0),
            _ => (0, 0),
        };
        let pci = basename(&realpath(&dev));
        let free = (total - used).max(0);
        // A small "VRAM" carve-out is an integrated GPU.
        out.push(json!({"card": basename(&card), "pci": pci, "name": gpu_name(&dev), "total": total,
                        "used": used, "totalText": human_bytes(total as f64), "usedText": human_bytes(used as f64),
                        "free": free, "freeText": human_bytes(free as f64),
                        "percent": if total != 0 { py_round_half_even(100.0 * used as f64 / total as f64) as i64 } else { 0 },
                        "gttUsed": gtt_used, "gttTotal": gtt_total, "gttText": human_bytes(gtt_used as f64),
                        "busy": busy, "integrated": total < 4 << 30}));
    }
    out
}

pub fn main_gpu(gs: &[Value]) -> Option<Value> {
    let d: Vec<&Value> = { let x: Vec<&Value> = gs.iter().filter(|g| !g.t("integrated")).collect(); if x.is_empty() { gs.iter().collect() } else { x } };
    let mut best: Option<&Value> = None;
    for g in d { if best.is_none_or(|b| g.i("total") > b.i("total")) { best = Some(g); } }
    best.cloned()
}

pub fn unit_active(unit: &str) -> String {
    match run(&["systemctl", "--user", "is-active", unit], 5.0) {
        Ok(r) if !r.timed_out => r.stdout.trim().to_string(),
        _ => "unknown".into(),
    }
}

const HIDDEN_APPS: &[&str] = &["hearth", "arbor (compositor)", "Xwayland"];

// --- which app uses which model ---------------------------------------------
//
// Apps reach a model through the app API (the caller is the process on the
// other end of the request's TCP connection) or straight at its server (a
// snapshot sees their open connections to its port). The assistant notes
// itself. The AI menu shows the names on each loaded model.

/// model key -> {app name: last time}
static USERS: LazyLock<Mutex<HashMap<String, Vec<(String, f64)>>>> = LazyLock::new(Default::default);
/// an app counts as using a model for this long after its last request
const USED_WITHIN: f64 = 3600.0;
const GENERIC_EXES: &[&str] = &["python", "python3", "node", "bash", "sh", "zsh", "env", "perl", "ruby", "java", "deno",
                                "bun", "uv", "npx", "systemd-run", "timeout", "nice", "ionice"];

pub fn note_user(key: &str, app: &str) {
    if key.is_empty() || app.is_empty() { return; }
    let mut u = USERS.lock().unwrap();
    let e = u.entry(key.into()).or_default();
    let t = now();
    if let Some(x) = e.iter_mut().find(|(a, _)| a == app) { x.1 = t; } else { e.push((app.into(), t)); }
}

/// Apps that used a model lately, most recent first.
pub fn users_of(key: &str, since: f64) -> Vec<String> {
    let cut = since.max(now() - USED_WITHIN);
    let u = USERS.lock().unwrap();
    let mut got: Vec<(f64, String)> = u.get(key).map(|v| v.iter().filter(|(_, t)| *t >= cut).map(|(a, t)| (*t, a.clone())).collect())
        .unwrap_or_default();
    got.sort_by(|a, b| b.partial_cmp(a).unwrap());
    got.into_iter().map(|(_, a)| a).collect()
}

fn is_generic(name: &str) -> bool { GENERIC_EXES.contains(&name.trim_end_matches('.')) }

/// A process's app name: its executable ("tessera" -> "Tessera"), or for an
/// interpreter its script, walking up from helpers to their app.
pub fn app_of(mut pid: i64) -> String {
    for _ in 0..6 {
        let Some(exe) = readlink(&format!("/proc/{pid}/exe")).map(|e| basename(&e)) else { return String::new() };
        let Ok(argv) = std::fs::read(format!("/proc/{pid}/cmdline")) else { return String::new() };
        let stat = read(format!("/proc/{pid}/stat"));
        let Some(ppid) = stat.rsplit_once(')').and_then(|(_, r)| r.split_whitespace().nth(1)).and_then(|x| x.parse::<i64>().ok())
            else { return String::new() };
        let mut name = re!(r"^\.|-wrapped$|\d+(\.\d+)*$").replace_all(&exe, "").to_string();
        if is_generic(&name) {
            let script = argv.split(|b| *b == 0).skip(1).find(|a| !a.is_empty() && !a.starts_with(b"-"))
                .map(|a| String::from_utf8_lossy(a).into_owned()).unwrap_or_default();
            name = if script.is_empty() { String::new() } else { re!(r"\.(py|js|mjs|ts|sh)$").replace(&basename(&script), "").to_string() };
        }
        if !name.is_empty() && !is_generic(&name) {
            let mut c = name.chars();
            let first = c.next().unwrap().to_uppercase().collect::<String>();
            return first + c.as_str();
        }
        if ppid <= 1 { return String::new(); }
        pid = ppid;
    }
    String::new()
}

/// {inode: (local port, remote port)} of established loopback TCP sockets
/// for which match(local, remote) is true.
pub fn tcp_sockets(m: &dyn Fn(u32, u32) -> bool) -> HashMap<String, (u32, u32)> {
    let mut out = HashMap::new();
    for f in ["/proc/net/tcp", "/proc/net/tcp6"] {
        for ln in read(f).lines().skip(1) {
            let p: Vec<&str> = ln.split_whitespace().collect();
            if p.len() < 10 || p[3] != "01" { continue; }   // ESTABLISHED
            let port = |s: &str| s.rsplit_once(':').and_then(|(_, x)| u32::from_str_radix(x, 16).ok()).unwrap_or(0);
            let (lp, rp) = (port(p[1]), port(p[2]));
            if m(lp, rp) { out.insert(p[9].to_string(), (lp, rp)); }
        }
    }
    out
}

/// {inode: pid} for these socket inodes (this user's processes).
pub fn socket_owners(inodes: &HashSet<String>) -> HashMap<String, i64> {
    let mut found = HashMap::new();
    if inodes.is_empty() { return found; }
    for pid in hm::pids() {
        for fd in listdir(&format!("/proc/{pid}/fd")) {
            let Some(t) = readlink(&format!("/proc/{pid}/fd/{fd}")) else { continue };
            if let Some(i) = t.strip_prefix("socket:[").and_then(|x| x.strip_suffix(']')) {
                if inodes.contains(i) {
                    found.insert(i.to_string(), pid);
                    if found.len() == inodes.len() { return found; }
                }
            }
        }
    }
    found
}

/// The app behind a request to our server from client_port.
pub fn caller_app(client_port: u32, server_port: u32) -> String {
    let socks = tcp_sockets(&|lp, rp| lp == client_port && rp == server_port);
    let pid = socket_owners(&socks.keys().cloned().collect()).values().next().copied().unwrap_or(0);
    if pid != 0 { app_of(pid) } else { String::new() }
}

/// Note the apps connected right now to a model server's port ({port: model
/// key}), other than hearth-ai and socket proxies.
fn direct_users(port_keys: &HashMap<u32, String>) {
    let mut socks = tcp_sockets(&|_, rp| port_keys.contains_key(&rp));
    if !socks.is_empty() {
        // our own requests (the assistant, the app API's relay) need no search
        for fd in listdir("/proc/self/fd") {
            if let Some(t) = readlink(&format!("/proc/self/fd/{fd}")) {
                if t.len() > 9 { socks.remove(&t[8..t.len() - 1]); }
            }
        }
    }
    if socks.is_empty() { return; }
    let me = std::process::id() as i64;
    for (inode, pid) in socket_owners(&socks.keys().cloned().collect()) {
        if pid == me { continue; }
        let app = app_of(pid);
        if !app.is_empty() && !["systemd-socket-proxyd", "hearth-ai"].contains(&app.to_lowercase().as_str()) {
            note_user(&port_keys[&socks[&inode].1], &app);
        }
    }
}

// --- the arbiter -------------------------------------------------------------------

#[derive(Default)]
struct Snap {
    prev_engine: HashMap<i64, (i64, f64)>,   // pid -> (engine ns, time)
    ollama_exp: HashMap<String, String>,     // model -> expires_at
    present: HashSet<String>,                // loaded keys in the last snapshot
    last_evict: f64,
}

pub struct Arbiter {
    pub mem: Mutex<Memory>,
    snap: Mutex<Snap>,
    pub unloading: Mutex<HashMap<String, f64>>,   // key -> time an unload was sent
    pub inv: Mutex<(f64, Vec<Value>)>,
    pub last: Mutex<Option<Arc<Value>>>,          // last snapshot
    pub notices: Mutex<Vec<Value>>,               // [{"type": "evicted", ...}] to emit
}

pub static ARB: LazyLock<Arbiter> = LazyLock::new(|| Arbiter {
    mem: Mutex::new(Memory::load()),
    snap: Mutex::new(Snap::default()),
    unloading: Mutex::new(HashMap::new()),
    inv: Mutex::new((0.0, Vec::new())),
    last: Mutex::new(None),
    notices: Mutex::new(Vec::new()),
});

fn runner_key(r: &Value) -> String { format!("{}:{}", r.s("provider"), r.s("model")) }

impl Arbiter {
    pub fn last(&self) -> Option<Arc<Value>> { self.last.lock().unwrap().clone() }

    /// ARB.last or ARB.snapshot(False)
    pub fn last_or_snapshot(&self) -> Arc<Value> {
        match self.last() { Some(s) => s, None => Arc::new(self.snapshot(false, false)) }
    }

    /// The cached inventory (empty when there is none).
    pub fn inv_items(&self) -> Vec<Value> { self.inv.lock().unwrap().1.clone() }

    pub fn reset_inventory(&self) { *self.inv.lock().unwrap() = (0.0, Vec::new()); }

    // --- installed models ---
    fn inventory(&self, cfg: &Value, pstates: &[(String, Value)], force: bool) -> Vec<Value> {
        let now = now();
        {
            let inv = self.inv.lock().unwrap();
            if !force && now - inv.0 < 30.0 && !inv.1.is_empty() { return inv.1.clone(); }
        }
        let h = home();
        let mut items: Vec<Value> = Vec::new();
        let mut by_path: HashMap<String, usize> = HashMap::new();
        let mut dirs: Vec<String> = cfg.arr("modelDirs").iter().map(py_str).collect();
        let pget = |id: &str| pstates.iter().find(|(k, _)| k == id).map(|(_, v)| v);
        if let Some(l) = pget("llamacpp") { if l.t("modelsDir") { dirs.push(l.s("modelsDir").into()); } }
        for (_, s) in pstates {
            if s.t("service") {
                for m in s.arr("installed") {
                    if m.t("path") { dirs.push(dirname(&dirname(m.s("path")))); }
                }
            }
        }
        let mcfg = read_json(format!("{h}/.magnitude/config.json")).unwrap_or(Value::Null);
        dirs.extend(mcfg.g("models").arr("paths").iter().map(py_str));
        dirs.push(format!("{h}/.magnitude/models"));
        let mut seen: Vec<String> = Vec::new();
        for d in dirs {
            let d = realpath(&expanduser(&d));
            if !seen.contains(&d) && !seen.iter().any(|s| d.starts_with(&format!("{s}/"))) && d != h && d != "/" {
                seen.push(d);
            }
        }
        for mut it in hm::scan_gguf(&seen, "Folder") {
            if it.s("path").contains("/.magnitude/models") { set(&mut it, "source", "Magnitude"); }
            by_path.insert(it.s("path").into(), items.len());
            items.push(it);
        }
        // Every runtime's own model folders (runtimes::RUNTIMES: LM Studio,
        // Jan, GPT4All, text-generation-webui, TabbyAPI, LocalAI ...), whether
        // it's running or not, and llama.cpp's download cache.
        let found: Vec<Value> = pstates.iter().filter(|(_, s)| s.t("found")).map(|(_, s)| s["found"].clone()).collect();
        let mut extra = vec![(format!("{}/llama.cpp", hm::cache_home()), "llama.cpp cache".to_string())];
        extra.extend(rt::model_dirs(&found));
        for (d, label) in extra {
            let mut got = hm::scan_gguf(std::slice::from_ref(&d), &label);
            got.extend(hm::scan_weight_dirs(std::slice::from_ref(&d), &label));
            for it in got {
                if !by_path.contains_key(it.s("path")) {
                    by_path.insert(it.s("path").into(), items.len());
                    items.push(it);
                }
            }
        }
        items.extend(hm::scan_hf());
        items.extend(hm::scan_misc());
        // Server models.
        for (pid, s) in pstates {
            if s.s("kind") == "cloud" { continue; }
            for m in s.arr("installed") {
                let mut runner = json!({"provider": pid, "model": m.s("name"), "label": if s.has("label") { s["label"].clone() } else { pid.as_str().into() }});
                let path = m.s("path").to_string();
                if pid == "magnitude" {
                    // A GGUF Magnitude found in a folder: same architecture and
                    // quant, closest size (Magnitude counts the projector too).
                    let msize = m.f("size");
                    let quant = m.s("quant").to_lowercase();
                    let mut cands: Vec<usize> = (0..items.len()).filter(|&i| {
                        let it = &items[i];
                        it.s("path").ends_with(".gguf") && it.t("size")
                            && (!m.t("arch") || !it.t("arch") || it.s("arch") == m.s("arch"))
                            && (it.f("size") - msize).abs() < 0.12 * msize
                    }).collect();
                    let q: Vec<usize> = cands.iter().copied().filter(|&i| !quant.is_empty() && items[i].s("name").to_lowercase().contains(&quant)).collect();
                    if !q.is_empty() { cands = q; }
                    let best = cands.iter().copied().fold(None::<usize>, |b, i| match b {
                        Some(j) if (items[j].f("size") - msize).abs() <= (items[i].f("size") - msize).abs() => Some(j),
                        _ => Some(i),
                    });
                    set(&mut runner, "fits", if m.has("fits") { m["fits"].clone() } else { "".into() });
                    set(&mut runner, "note", m.s("note"));
                    set(&mut runner, "context", if m.has("context") { m["context"].clone() } else { 0.into() });
                    if let Some(i) = best {
                        items[i]["runners"].as_array_mut().unwrap().push(runner);
                        continue;
                    }
                    items.push(json!({"key": format!("magnitude:{}", m.s("name")), "name": if m.t("label") { m.s("label") } else { m.s("name") },
                        "family": "", "category": "llm", "source": "Magnitude", "size": m.g("size").as_i64().unwrap_or(0),
                        "sizeText": m.s("sizeText"), "quant": m.s("quant"),
                        "context": if m.has("context") { m["context"].clone() } else { 0.into() }, "arch": m.s("arch"), "deletable": true,
                        "deleteVia": runner, "runners": [runner], "note": m.s("note")}));
                    continue;
                }
                if !path.is_empty() {
                    let rp = realpath(&path);
                    if let Some(&i) = by_path.get(&rp) {
                        items[i]["runners"].as_array_mut().unwrap().push(runner);
                        if s.t("service") { set(&mut items[i], "serviceLabel", s.g("label").clone()); }
                        continue;
                    }
                    if let Some(&i) = by_path.get(&path) {
                        items[i]["runners"].as_array_mut().unwrap().push(runner);
                        continue;
                    }
                }
                if path.is_empty() && s.t("runtime") {
                    // A runtime names models by id ("publisher/file.gguf",
                    // "Qwen3-8B-Q4_K_M"): the same model found on disk runs there.
                    let low = m.s("name").to_lowercase();
                    let n = low.rsplit('/').next().unwrap_or("");
                    let n = re!(r"\.(gguf|safetensors)$").replace(n, "").to_string();
                    let same = items.iter().position(|i| !n.is_empty() && (i.s("name").to_lowercase() == n
                        || basename(&stem(i.s("path"))).to_lowercase() == n
                        || i.s("repo").to_lowercase().ends_with(&format!("/{n}"))));
                    if let Some(i) = same {
                        items[i]["runners"].as_array_mut().unwrap().push(runner);
                        continue;
                    }
                }
                let caps = m.arr("capabilities").to_vec();
                items.push(json!({
                    "key": format!("{pid}:{}", m.s("name")), "name": if m.t("label") { m.s("label") } else { m.s("name") },
                    "family": m.s("family"),
                    "category": model_category(m.s("name"), &caps, m.s("family")),
                    "source": if s.has("label") { s["label"].clone() } else { pid.as_str().into() },
                    "size": if m.has("size") { m["size"].clone() } else { 0.into() }, "sizeText": m.s("sizeText"),
                    "params": m.s("params"), "quant": m.s("quant"), "path": path,
                    "deletable": pid == "ollama", "deleteVia": if pid == "ollama" { runner.clone() } else { Value::Null },
                    "runners": [runner], "capabilities": caps}));
            }
        }
        // A GGUF nothing runs gets its own llama-server (GgufRunner).
        if pget("gguf").is_some() {
            for it in items.iter_mut() {
                let p = it.s("path").to_string();
                if it.arr("runners").is_empty() && p.ends_with(".gguf") && ["llm", "embedding", "vision"].contains(&it.s("category"))
                    && !re!(r"mmproj|-0000[2-9]-of-").is_match(&basename(&p).to_lowercase()) {
                    it["runners"].as_array_mut().unwrap().push(json!({"provider": "gguf", "model": p, "label": "llama.cpp"}));
                }
            }
        }
        for it in items.iter_mut() {
            let label = hm::category_label(it.s("category"));
            set(it, "categoryLabel", label);
            let l = !it.arr("runners").is_empty();
            set(it, "loadable", l);
        }
        items.sort_by(|a, b| {
            let ka = (a.s("category") != "llm", a.s("category").to_string(), a.s("name").to_lowercase());
            let kb = (b.s("category") != "llm", b.s("category").to_string(), b.s("name").to_lowercase());
            ka.cmp(&kb)
        });
        *self.inv.lock().unwrap() = (now, items.clone());
        items
    }

    // --- snapshot ---
    pub fn snapshot(&self, with_procs: bool, manage: bool) -> Value {
        let mut snap = self.snap.lock().unwrap();
        self.do_snapshot(&mut snap, with_procs, manage)
    }

    fn do_snapshot(&self, snap: &mut Snap, with_procs: bool, manage: bool) -> Value {
        let cfg = settings();
        let provs = providers(&cfg);
        let gs = gpus();
        let g = main_gpu(&gs);
        let now = now();
        // The main GPU's clients only: a process with a context on both the
        // card and the integrated GPU has an entry for each, and by_pid kept
        // whichever came last (Inkling's 19.8 GB showed as the iGPU's 12 KB).
        let mut clients: Vec<Value> = hm::gpu_clients().into_iter()
            .filter(|c| g.is_none() || !c.t("pci") || c.s("pci") == g.as_ref().unwrap().s("pci")).collect();
        let mut active_pids = HashSet::new();
        let mut alive = HashSet::new();
        for c in clients.iter_mut() {
            let pid = c.i("pid");
            alive.insert(pid);
            let prev = snap.prev_engine.get(&pid).copied();
            set(c, "gpuPercent", 0);
            if let Some((ns, t)) = prev {
                if now > t {
                    let frac = (c.i("engineNs") - ns) as f64 / 1e9 / (now - t);
                    set(c, "gpuPercent", py_round_half_even(frac.clamp(0.0, 1.0) * 100.0) as i64);
                    if frac > 0.02 { active_pids.insert(pid); }
                }
            }
            snap.prev_engine.insert(pid, (c.i("engineNs"), now));
        }
        snap.prev_engine.retain(|p, _| alive.contains(p));
        let mut pstates: Vec<(String, Value)> = Vec::new();
        for p in provs.iter() {
            let mut s = match p.state() {
                Ok(s) => s,
                Err(e) => json!({"id": p.id, "label": p.label, "installed": [], "loaded": [], "error": e.to_string()}),
            };
            if p.id == "llamacpp" { set(&mut s, "unit", unit_active(LLAMA_UNIT)); }
            pstates.push((p.id.clone(), s));
        }
        let by_pid: HashMap<i64, Value> = clients.iter().map(|c| (c.i("pid"), c.clone())).collect();
        let mut covered: HashSet<i64> = HashSet::new();
        let mut loaded: Vec<Value> = Vec::new();
        let pinned: HashSet<String> = cfg.arr("pinned").iter().map(py_str).collect();

        let mut cx = EntryCtx { by_pid: &by_pid, active: &active_pids, covered: &mut covered };
        for (pid_, s) in &pstates {
            let names: Vec<String> = s.arr("loaded").iter().map(|x| x.s("name").to_string()).collect();
            for m in s.arr("loaded") {
                let name = m.s("name").to_string();
                if pid_ == "ollama" {
                    let inst = s.arr("installed").iter().find(|i| i.s("name") == name).cloned().unwrap_or_else(obj);
                    let cat = model_category(&name, inst.arr("capabilities"), inst.s("family"));
                    let mut e = entry(&mut cx, format!("ollama:{name}"), &name, &cat, pid_, s, &[], Some(m.i("vram")),
                                  json!({"size": m.g("size").as_i64().unwrap_or(0), "context": m.g("context").as_i64().unwrap_or(0)}));
                    let partial = m.t("size") && (m.i("vram") as f64) < 0.97 * m.f("size");
                    let exp = m.s("expires").to_string();
                    let moved = snap.ollama_exp.get(&name).is_some_and(|old| *old != exp);
                    set(&mut e, "partial", partial);
                    if moved { set(&mut e, "active", true); }   // a request moved its expiry
                    snap.ollama_exp.insert(name.clone(), exp);
                    loaded.push(e);
                } else if pid_ == "magnitude" {
                    let mp: Vec<i64> = clients.iter().filter(|c| c.s("name") == "Magnitude").map(|c| c.i("pid")).collect();
                    let label = if m.t("label") { py_str(&m["label"]) } else { name.clone() };
                    // "model": its id, not the label (unload stops it by id).
                    loaded.push(entry(&mut cx, format!("magnitude:{name}"), &label, "llm", pid_, s, &mp, None,
                          json!({"context": if m.has("context") { m["context"].clone() } else { 0.into() }, "model": name})));
                } else if s.t("service") {
                    let unit = s.s("unit").to_string();
                    let sp: Vec<i64> = clients.iter().filter(|c| c.s("unit") == unit).map(|c| c.i("pid")).collect();
                    let inst = s.arr("installed").first().cloned().unwrap_or_else(obj);
                    let label = if s.t("label") { s.s("label").to_string() } else { name.clone() };
                    let cat = model_category(if inst.has("path") { inst.s("path") } else { &name }, &[], "");
                    let e = entry(&mut cx, format!("service:{unit}"), &label, &cat, pid_, s, &sp, None,
                                  json!({"unit": unit, "unloadLabel": "Stop", "size": inst.g("size").as_i64().unwrap_or(0),
                                         "path": inst.s("path"), "socket": s.s("socket")}));
                    let info = s.g("unitInfo");
                    let t0: i64 = info.s("InactiveExitTimestampMonotonic").parse().unwrap_or(0);
                    let t1: i64 = info.s("ActiveEnterTimestampMonotonic").parse().unwrap_or(0);
                    if t1 > t0 && t0 > 0 {
                        let k = e.s("key").to_string();
                        self.mem.lock().unwrap().note(&k, &[("loadSec", fl(round1((t1 - t0) as f64 / 1e6))), ("loadMeasured", true.into())]);
                    }
                    loaded.push(e);
                } else if s.t("gguf") {
                    let sp: Vec<i64> = clients.iter().filter(|c| c.s("unit") == m.s("unit")).map(|c| c.i("pid")).collect();
                    let size = file_size(&name).unwrap_or(0);
                    let label = if m.t("label") { m.s("label").to_string() } else { name.clone() };
                    loaded.push(entry(&mut cx, format!("gguf:{name}"), &label, &model_category(&name, &[], ""), pid_, s, &sp, None,
                          json!({"unit": m.s("unit"), "path": name, "size": size, "model": name,
                                 "context": if m.has("context") { m["context"].clone() } else { 0.into() }})));
                } else if s.t("runtime") {
                    // Its processes (the server and its model workers), split
                    // between its loaded models by the model each has open or
                    // names on its command line; the rest go to the first.
                    let spids: Vec<i64> = s.arr("pids").iter().map(num_i).collect();
                    let tree: Vec<&Value> = clients.iter().filter(|c| spids.contains(&c.i("pid"))).collect();
                    let holds = |c: &Value, n: &str| -> bool {
                        let ms: Vec<String> = c.arr("models").iter().map(py_str).collect();
                        let t = format!("{} {}", c.s("cmd"), ms.join(" ")).to_lowercase();
                        let low = n.to_lowercase();
                        t.contains(&low.rsplit('/').next().unwrap_or("").replace(".gguf", ""))
                    };
                    let mut mine: Vec<i64> = tree.iter().filter(|c| names.len() == 1 || holds(c, &name)).map(|c| c.i("pid")).collect();
                    if mine.is_empty() && names.first() == Some(&name) {
                        mine = tree.iter().filter(|c| !names.iter().any(|n| holds(c, n))).map(|c| c.i("pid")).collect();
                    }
                    let comfy = s.s("runtime") == "comfyui";
                    let single = !s.t("multi") && !comfy;
                    let label = if m.t("label") { m.s("label").to_string() } else { name.clone() };
                    let cat = if comfy { "image".to_string() } else { model_category(&name, &[], "") };
                    loaded.push(entry(&mut cx, format!("{pid_}:{name}"), &label, &cat, pid_, s, &mine, None,
                          json!({"unloadLabel": if single { "Stop" } else { "Unload" }, "pid": s.i("pid"),
                                 "external": s.t("external"), "unit": s.s("runtimeUnit"),
                                 // Never automatically: a server someone started by
                                 // hand, or an app that manages its own models.
                                 "auto": !s.t("external") && !s.t("app"),
                                 "canUnload": !s.t("app")})));
                } else if s.t("external") {
                    loaded.push(entry(&mut cx, format!("{pid_}:{name}"), &name, &model_category(&name, &[], ""), pid_, s, &[s.i("pid")], None,
                          json!({"unloadLabel": "Stop", "external": true, "pid": s.g("pid")})));
                } else {
                    loaded.push(entry(&mut cx, format!("{pid_}:{name}"), &name, &model_category(&name, &[], ""), pid_, s, &[], None, json!({})));
                }
            }
        }
        // Models other apps hold (found by the model files they have open).
        let mut apps: Vec<Value> = Vec::new();
        for c in &clients {
            if cx.covered.contains(&c.i("pid")) { continue; }
            let cname = c.s("name").to_string();
            if !c.arr("models").is_empty() && !HIDDEN_APPS.contains(&cname.as_str()) {
                let models: Vec<String> = c.arr("models").iter().map(py_str).collect();
                let first = &models[0];
                let mname = if first.starts_with("hf:") { first.split_once('/').map(|x| x.1.to_string()).unwrap_or(first.clone()) }
                            else { basename(&stem(first)) };
                let cat = hm::classify(&format!("{} {}", models.join(" "), c.s("cmd")), "", "", "other");
                let unit = c.s("unit").to_string();
                let more = models.len() - 1;
                let shown = if more > 0 { format!("{mname} +{more}") } else { mname };
                loaded.push(entry(&mut cx, format!("process:{}", c.i("pid")), &shown, &cat, "process", &json!({"label": cname}), &[c.i("pid")], None,
                      json!({"kind": "process", "auto": false, "canUnload": !unit.is_empty(), "unit": unit,
                             "unloadLabel": "Stop", "models": models, "app": cname, "pid": c.i("pid")})));
                continue;
            }
            let a = match apps.iter_mut().position(|a| a.s("name") == cname) {
                Some(i) => &mut apps[i],
                None => { apps.push(json!({"name": cname, "vram": 0, "gtt": 0, "count": 0, "gpuPercent": 0})); apps.last_mut().unwrap() }
            };
            let (v, gt, n, gp) = (a.i("vram") + c.i("vram"), a.i("gtt") + c.i("gtt"), a.i("count") + 1, a.i("gpuPercent").max(c.i("gpuPercent")));
            set(a, "vram", v); set(a, "gtt", gt); set(a, "count", n); set(a, "gpuPercent", gp);
        }
        // History: last use, load time, idle limit.
        let idle_min = { let v = cfg.g("idleMinutes"); if truthy(v) { num_f(v) } else { 5.0 } };
        let factor = { let v = cfg.g("loadTimeFactor"); if truthy(v) { num_f(v) } else { 10.0 } };
        let auto_unload = gb(&cfg, "autoUnload", true);
        let mut keys = HashSet::new();
        let unloading = self.unloading.lock().unwrap().clone();
        {
            let mut mem = self.mem.lock().unwrap();
            for e in loaded.iter_mut() {
                let k = e.s("key").to_string();
                keys.insert(k.clone());
                if !snap.present.contains(&k) {
                    mem.note(&k, &[("firstSeen", fl(now))]);
                    let h = mem.get(&k);
                    let la = h.f("lastActive").max(now);
                    set(h, "lastActive", fl(la));
                }
                if e.t("active") {
                    set(mem.get(&k), "lastActive", fl(now));
                    mem.dirty = true;
                }
                if e.i("vram") > mem.get(&k).i("peakVram") { mem.note(&k, &[("peakVram", e["vram"].clone())]); }
                if e.t("path") && mem.get(&k).s("path") != e.s("path") {
                    mem.note(&k, &[("path", e["path"].clone())]);   // ties any runner's use to the installed file
                }
                if !mem.get(&k).t("loadSec") {
                    let size = if e.t("size") { e.f("size") } else { e.f("vram") };
                    let est = round1(2.0 + size / hm::load_speed(e.s("path")));
                    set(mem.get(&k), "loadSec", fl(est));
                }
                let h = mem.get(&k).clone();
                let load_sec = h.f("loadSec");
                set(e, "loadSec", h["loadSec"].clone());
                set(e, "loadMeasured", h.t("loadMeasured"));
                let last_active = if h.has("lastActive") { h.f("lastActive") } else { now };
                set(e, "lastActive", h.get("lastActive").cloned().unwrap_or(fl(now)));
                let idle = ((now - last_active) as i64).max(0);
                set(e, "idleSec", idle);
                set(e, "firstSeen", h.get("firstSeen").cloned().unwrap_or(fl(now)));
                let pin = pinned.contains(&k);
                set(e, "pinned", pin);
                let limit = 3600f64.min((idle_min * 60.0).max(load_sec * factor)) as i64;
                set(e, "idleLimit", limit);
                // Seconds until it unloads by itself; -1: never (pinned, not managed).
                let unload_in = if e.t("auto") && auto_unload && !pin { (limit - idle).max(0) } else { -1 };
                set(e, "unloadIn", unload_in);
                let vt = if e.i("vram") != 0 { human_bytes(e.f("vram")) } else { String::new() };
                set(e, "vramText", vt);
                let gt = if e.i("gtt") >= 256 << 20 { human_bytes(e.f("gtt")) } else { String::new() };
                set(e, "gttText", gt);
                set(e, "unloading", now - unloading.get(&k).copied().unwrap_or(0.0) < 30.0);
            }
            mem.save(false);
        }
        self.unloading.lock().unwrap().retain(|k, t| keys.contains(k) && now - *t <= 120.0);
        snap.present = keys;
        let mut ports: HashMap<u32, String> = HashMap::new();
        for e in &loaded {
            let u = pstates.iter().find(|(k, _)| k == e.s("provider")).map(|(_, s)| s.s("url").to_string()).unwrap_or_default();
            if let Some(m) = re!(r"^https?://(?:127\.0\.0\.1|localhost|\[::1\]):(\d+)").captures(&u) {
                if e.s("kind") == "server" { ports.entry(m[1].parse().unwrap_or(0)).or_insert(e.s("key").to_string()); }
            }
        }
        direct_users(&ports);
        for e in loaded.iter_mut() {
            let u = users_of(e.s("key"), e.f("firstSeen"));
            set(e, "usedBy", u);
        }
        loaded.sort_by_key(|e| -(e.i("vram") + e.i("gtt")));
        let mut inv = self.inventory(&cfg, &pstates, false);
        let mut held: HashSet<String> = HashSet::new();
        for e in &loaded {
            held.insert(e.s("key").into());
            held.extend(e.arr("models").iter().map(py_str));
            if e.t("path") { held.insert(format!("file:{}", e.s("path"))); }
        }
        {
            let mem = self.mem.lock().unwrap();
            let mut by_path: HashMap<String, f64> = HashMap::new();
            for h in mem.models().values() {
                if h.t("path") {
                    let x = by_path.entry(h.s("path").into()).or_insert(0.0);
                    *x = x.max(h.f("lastActive"));
                }
            }
            for it in inv.iter_mut() {
                let runners = it.arr("runners").to_vec();
                let is_loaded = held.contains(it.s("key")) || runners.iter().any(|r| held.contains(&runner_key(r))
                    || (r.s("provider").starts_with("service:") && held.contains(r.s("provider"))));
                set(it, "loaded", is_loaded);
                // When it last did work, whatever ran it (0 = never seen loaded):
                // the lists show the models you use first.
                let mut used = by_path.get(it.s("path")).copied().unwrap_or(0.0);
                let mut ks = vec![it.s("key").to_string()];
                ks.extend(runners.iter().map(|r| if r.s("provider").starts_with("service:") { r.s("provider").to_string() } else { runner_key(r) }));
                for k in ks {
                    if let Some(h) = mem.models().get(&k) { used = used.max(h.f("lastActive")); }
                }
                if is_loaded { used = now; }
                set(it, "lastUsed", used as i64);
            }
        }
        // Most recently used first; never-used ones keep their order
        // (language models first, then by category and name).
        inv.sort_by_key(|i| -i.i("lastUsed"));
        {
            let mut c = self.inv.lock().unwrap();
            if c.0 != 0.0 { c.1 = inv.clone(); }
        }
        let model_vram: i64 = loaded.iter().map(|e| e.i("vram")).sum();
        // What no process here accounts for: buffers apps share with the
        // compositor (counted in no one's own memory), the kernel's, and
        // processes of other users (Ollama's runner, as root, is counted from
        // Ollama's API instead).
        let own: i64 = clients.iter().map(|c| c.i("vram")).sum::<i64>()
            + loaded.iter().filter(|e| e.s("provider") == "ollama").map(|e| e.i("vram")).sum::<i64>();
        let other_vram = (g.as_ref().map(|g| g.i("used")).unwrap_or(0) - own).max(0);
        for (_, ps) in pstates.iter_mut() {
            // The user unit that runs this server, when there is one: Settings
            // lists every server with Start / Stop from this, so a new one (a
            // model unit, Magnitude's service) needs no code.
            if ps.s("kind") == "local" {
                let u = provider_unit(ps.s("id"));
                let u = if u.is_empty() { ps.s("runtimeUnit").to_string() } else { u };
                set(ps, "controlUnit", u);
            }
        }
        let mut apps: Vec<Value> = apps.into_iter().filter(|a| a.i("vram") >= 16 << 20).collect();
        apps.sort_by_key(|a| -a.i("vram"));
        for a in apps.iter_mut() { let t = human_bytes(a.f("vram")); set(a, "vramText", t); }
        let clis: Vec<Value> = CLI.iter().map(|(k, v)| json!({"id": k, "label": v.label, "installed": which(v.bin).is_some()})).collect();
        let mut st = json!({"type": "state", "time": now as i64, "providers": pstates.into_iter().map(|(_, s)| s).collect::<Vec<_>>(),
            "gpus": gs, "gpu": g, "allowCloud": gb(&cfg, "allowCloud", false),
            "clis": clis, "loaded": loaded, "installed": inv, "apps": apps,
            "modelVram": model_vram, "otherVram": other_vram, "otherVramText": human_bytes(other_vram as f64),
            "categories": hm::CATEGORIES.iter().map(|(k, v)| json!({"id": k, "label": v})).collect::<Vec<_>>(),
            "policy": {"autoUnload": auto_unload, "idleMinutes": fl(idle_min), "evictOnPressure": gb(&cfg, "evictOnPressure", true)}});
        if with_procs {
            let procs: Vec<Value> = clients.iter().filter(|c| c.i("vram") >= 32 << 20).take(20)
                .map(|c| { let mut c = c.clone(); set(&mut c, "cmd", ""); c }).collect();
            set(&mut st, "processes", procs);
        }
        *self.last.lock().unwrap() = Some(Arc::new(st.clone()));
        if manage { self.manage(snap, &cfg, &st); }
        st
    }

    // --- memory manager ---

    /// Models that may be evicted, best first. Never the newest one (the
    /// request that needs the room) nor one using the GPU right now.
    pub fn victims(&self, st: &Value, exclude: &[String]) -> Vec<Value> {
        let loaded = st.arr("loaded");
        let mut cands: Vec<Value> = loaded.iter().filter(|e| e.t("auto") && !e.t("pinned") && !e.t("active")
            && e.i("idleSec") >= 20 && !e.t("unloading") && !exclude.iter().any(|x| x == e.s("key"))).cloned().collect();
        let newest = loaded.iter().map(|e| e.f("firstSeen")).fold(0.0, f64::max);
        cands.retain(|e| e.f("firstSeen") < newest);
        // Idle longest and quickest to load again go first.
        cands.sort_by(|a, b| {
            let ka = a.f("loadSec") / (a.f("idleSec") + 30.0);
            let kb = b.f("loadSec") / (b.f("idleSec") + 30.0);
            ka.partial_cmp(&kb).unwrap_or(std::cmp::Ordering::Equal)
        });
        cands
    }

    fn manage(&self, snap: &mut Snap, cfg: &Value, st: &Value) {
        let now = now();
        if gb(cfg, "autoUnload", true) {
            for e in st.arr("loaded") {
                if e.t("auto") && !e.t("pinned") && !e.t("active") && !e.t("unloading") && e.i("unloadIn") == 0 {
                    let idle = e.i("idleSec");
                    let why = if idle >= 60 { format!("{} min", idle / 60) } else { format!("{idle} s") };
                    self.unload(e, &format!("unused for {why}"), false);
                }
            }
        }
        let g = st.g("gpu");
        if !gb(cfg, "evictOnPressure", true) || !g.is_object() || now - snap.last_evict < 8.0 { return; }
        let spill = st.arr("loaded").iter().any(|e| e.i("gtt") >= 1 << 30);
        let partial = st.arr("loaded").iter().any(|e| e.t("partial"));
        if g.i("total") != 0 && (g.f("used") / g.f("total") > 0.94 || spill || partial) {
            let vs = self.victims(st, &[]);
            if let Some(v) = vs.first() {
                snap.last_evict = now;
                self.unload(v, "make room", false);
            }
        }
    }

    pub fn unload(&self, e: &Value, reason: &str, wait: bool) {
        let key = e.s("key").to_string();
        self.unloading.lock().unwrap().insert(key.clone(), now());
        // Test shells (HEARTH_SESSION_DRYRUN=1) only report, never unload.
        let dry = hearth_common::env("HEARTH_AI_MANAGE_DRYRUN").is_some() || std::env::var("HEARTH_SESSION_DRYRUN").as_deref() == Ok("1");
        self.notices.lock().unwrap().push(json!({"type": "evicted", "key": key, "name": e.s("name"), "reason": reason,
                                                 "vramText": e.s("vramText"), "dryRun": dry}));
        log(&format!("{}unloading {key} ({reason})", if dry { "[dry run] " } else { "" }));
        if dry { return; }
        let e = e.clone();
        let go = move || {
            if let Err(ex) = unload_entry(&e) {
                log(&format!("unload {}: {ex:#}", e.s("key")));
                ARB.unloading.lock().unwrap().remove(e.s("key"));
            }
        };
        if wait { go(); } else { std::thread::spawn(go); }
    }

    /// Evict idle models (best victims first) until `need` bytes of VRAM are
    /// free. Returns the free bytes.
    pub fn make_room(&self, need: i64, exclude: &[String], timeout: f64) -> i64 {
        if self.snap.lock().unwrap().prev_engine.is_empty() {
            // GPU time needs two samples to tell a busy model from an idle one.
            self.snapshot(false, false);
            std::thread::sleep(Duration::from_secs(1));
        }
        let mut st = self.snapshot(false, false);
        if !st.g("gpu").is_object() { return 0; }
        // Keep room for the desktop's own buffers on top of the model.
        let need = need + (desktop_reserve(&settings()) << 20);
        let deadline = now() + timeout;
        let mut tried: Vec<String> = exclude.to_vec();
        while st["gpu"].i("free") < need && now() < deadline {
            let mut vs: Vec<Value> = self.victims(&st, &[]).into_iter().filter(|v| !tried.iter().any(|t| t == v.s("key"))).collect();
            if vs.is_empty() {
                vs = st.arr("loaded").iter().filter(|v| v.t("auto") && !v.t("pinned") && !v.t("active")
                    && !tried.iter().any(|t| t == v.s("key"))).cloned().collect();
            }
            let Some(v) = vs.into_iter().next() else { break };
            tried.push(v.s("key").into());
            self.unload(&v, "make room for a new model", true);
            for _ in 0..30 {
                std::thread::sleep(Duration::from_millis(500));
                st = self.snapshot(false, false);
                if !st.g("gpu").is_object() { return 0; }
                if st["gpu"].i("free") >= need || !st.arr("loaded").iter().any(|e| e.s("key") == v.s("key")) { break; }
            }
        }
        st["gpu"].i("free")
    }

    /// VRAM a model is expected to take: its peak last time, else its size
    /// plus some room for context.
    pub fn need_for(&self, key: &str, size: i64) -> i64 {
        let h = self.mem.lock().unwrap().peek(key);
        // The larger of the two: a peak noted while the model was still
        // loading (or misattributed) once read 24 KB for Inkling, and nothing
        // was unloaded to make room for its 19 GB.
        let est = if size != 0 { (size as f64 * 1.1) as i64 + (768 << 20) } else { 0 };
        let n = h.i("peakVram").max(est);
        if n != 0 { n } else { 1 << 30 }
    }

    pub fn note(&self, key: &str, kv: &[(&str, Value)]) { self.mem.lock().unwrap().note(key, kv); }
    pub fn save(&self, force: bool) { self.mem.lock().unwrap().save(force); }
}

pub fn desktop_reserve(cfg: &Value) -> i64 {
    match cfg.get("desktopReserveMB") {
        None => 2048,
        Some(Value::Number(n)) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)).unwrap_or(2048).max(0),
        Some(Value::String(s)) => s.trim().parse::<i64>().map(|x| x.max(0)).unwrap_or(2048),
        Some(Value::Bool(b)) => *b as i64,
        Some(_) => 2048,
    }
}

struct EntryCtx<'a> {
    by_pid: &'a HashMap<i64, Value>,
    active: &'a HashSet<i64>,
    covered: &'a mut HashSet<i64>,
}

/// One loaded model's entry: its processes' memory and GPU use.
#[allow(clippy::too_many_arguments)]
fn entry(cx: &mut EntryCtx, key: String, name: &str, cat: &str, pid_: &str, s: &Value, pids: &[i64], vram: Option<i64>,
         extra: Value) -> Value {
    let cs: Vec<&Value> = pids.iter().filter_map(|x| cx.by_pid.get(x)).collect();
    cx.covered.extend(cs.iter().map(|c| c.i("pid")));
    let mut e = json!({"key": key, "name": name, "category": cat, "categoryLabel": hm::category_label(cat),
        "provider": pid_, "providerLabel": if s.has("label") { s["label"].clone() } else { pid_.into() }, "kind": "server",
        "vram": vram.unwrap_or_else(|| cs.iter().map(|c| c.i("vram")).sum()),
        "gtt": cs.iter().map(|c| c.i("gtt")).sum::<i64>(), "pids": cs.iter().map(|c| c.i("pid")).collect::<Vec<_>>(),
        "active": cs.iter().any(|c| cx.active.contains(&c.i("pid"))),
        "gpuPercent": cs.iter().map(|c| c.i("gpuPercent")).max().unwrap_or(0), "auto": true, "canUnload": true,
        "unloadLabel": "Unload", "unit": "", "model": name, "partial": false});
    if let Value::Object(x) = extra { for (k, v) in x { set(&mut e, &k, v); } }
    e
}

pub fn unload_entry(e: &Value) -> Result<()> {
    if e.s("kind") == "process" {
        if !e.t("unit") {
            bail!("{} isn't a service hearth can stop", if e.has("app") { e.s("app") } else { "That app" });
        }
        return stop_unit(e.s("unit"));
    }
    let cfg = settings();
    let provs = providers(&cfg);
    let Some(p) = provs.get(e.s("provider")) else { bail!("{} is turned off", e.s("provider")) };
    p.unload(e.s("model"))
}

/// The key a (provider, model) runs under: a model unit is the unit.
pub fn key_of(pid: &str, model: &str) -> String {
    if pid.starts_with("service:") { pid.to_string() } else { format!("{pid}:{model}") }
}

/// A new request evicts idle models when its model needs the room. Returns
/// true when the model was already loaded.
pub fn make_room_for(pid: &str, model: &str) -> bool {
    let key = key_of(pid, model);
    let st = ARB.last_or_snapshot();
    if let Some(unit) = pid.strip_prefix("service:") {
        // Asked fresh: ARB.last can be minutes old, and a unit it still lists
        // after an unload made the warm-up skip the saved prompt (the 1-token
        // request then socket-started the server and read all 4,700 tokens,
        // ~9 s).
        if ["active", "reloading"].contains(&unit_active(unit).as_str()) { return true; }
    } else if st.arr("loaded").iter().any(|e| e.s("key") == key) {
        return true;
    }
    let size = st.arr("installed").iter()
        .find(|i| i.arr("runners").iter().any(|r| r.s("provider") == pid && r.s("model") == model))
        .map(|i| i.i("size")).unwrap_or(0);
    let need = ARB.need_for(&key, size);
    if st.g("gpu").is_object() && st["gpu"].i("free") < need {
        ARB.make_room(need, &[key], 45.0);
    }
    false
}

static MAGNITUDE_UNIT: LazyLock<Mutex<(String, f64)>> = LazyLock::new(|| Mutex::new((String::new(), 0.0)));

/// The systemd user unit behind a local server, or "" (Ollama runs as a
/// system service; a llama-server started by hand has no unit).
pub fn provider_unit(pid: &str) -> String {
    if pid == "llamacpp" { return LLAMA_UNIT.into(); }
    if let Some(u) = pid.strip_prefix("service:") { return u.into(); }
    if pid == "magnitude" {
        let now = now();
        let mut m = MAGNITUDE_UNIT.lock().unwrap();
        if now - m.1 > 60.0 {
            let ok = run(&["systemctl", "--user", "cat", "magnitude.service"], 5.0).map(|r| r.code == 0 && !r.timed_out).unwrap_or(false);
            *m = (if ok { "magnitude.service".into() } else { String::new() }, now);
        }
        return m.0.clone();
    }
    String::new()
}

pub fn map_of(v: &Value) -> Map<String, Value> { v.as_object().cloned().unwrap_or_default() }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn victims_order() {
        let st = json!({"loaded": [
            {"key": "a", "auto": true, "pinned": false, "active": false, "idleSec": 600, "unloading": false, "firstSeen": 1.0, "loadSec": 2.0},
            {"key": "b", "auto": true, "pinned": false, "active": false, "idleSec": 600, "unloading": false, "firstSeen": 2.0, "loadSec": 20.0},
            {"key": "c", "auto": true, "pinned": true, "active": false, "idleSec": 600, "unloading": false, "firstSeen": 3.0, "loadSec": 1.0},
            {"key": "new", "auto": true, "pinned": false, "active": false, "idleSec": 600, "unloading": false, "firstSeen": 9.0, "loadSec": 1.0},
        ]});
        let v: Vec<String> = ARB.victims(&st, &[]).iter().map(|e| e.s("key").to_string()).collect();
        assert_eq!(v, ["a", "b"]);   // never the newest, never pinned; quick to reload first
        assert_eq!(key_of("service:x.service", "m"), "service:x.service");
        assert_eq!(key_of("ollama", "m"), "ollama:m");
    }
}
