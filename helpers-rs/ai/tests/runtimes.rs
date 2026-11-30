//! Checks runtimes.rs + the Runtime provider against small stand-ins for each
//! runtime's API (no runtime or model needed, nothing touches the GPU):
//!
//!     cargo test -p hearth-ai --test runtimes
//!
//! Each stand-in runs as a process whose command line names its runtime (this
//! test binary, symlinked as `<runtime>-server`, so discovery recognises it
//! the way it would the real one), answers that runtime's model list / loaded
//! / load / unload calls, and records what it was asked. The test then finds
//! them all, reads their state, loads and unloads through the provider, and
//! checks each call reached the right endpoint. A one-model server's Stop
//! ends its process.

use hearth_ai::providers::Provider;
use hearth_ai::runtimes as rt;
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashSet};
use std::io::Write;
use std::net::TcpListener;
use std::process::{Child, Command};
use std::sync::Mutex;
use std::time::Duration;

// --- the stand-in ------------------------------------------------------------------

fn mock(flavor: &str, port: u16, log: &str) {
    let models = ["alpha-7b-Q4_K_M", "beta-embed"];
    let loaded: Mutex<BTreeSet<String>> = Mutex::new(["alpha-7b-Q4_K_M".to_string()].into());
    let polls = Mutex::new(0);
    let note = |a: Value| {
        let mut f = std::fs::OpenOptions::new().create(true).append(true).open(log).unwrap();
        writeln!(f, "{a}").unwrap();
    };
    let listener = TcpListener::bind(("127.0.0.1", port)).unwrap();
    for conn in listener.incoming() {
        let Ok(mut s) = conn else { continue };
        let Ok(req) = hearth_ai::api::read_request(&s) else { continue };
        let p = req.path.split('?').next().unwrap_or("").to_string();
        let first = || loaded.lock().unwrap().iter().next().cloned();
        let (code, body): (u16, Value) = if req.method == "GET" {
            let api = match flavor { "lemonade" => "/api/v1", "docker" => "/engines/v1", _ => "/v1" };
            let l = loaded.lock().unwrap().clone();
            if p == format!("{api}/models") {
                let ms: Vec<&str> = if flavor == "vllm" || flavor == "koboldcpp" { models[..1].to_vec() } else { models.to_vec() };
                (200, json!({"object": "list", "data": ms.iter().map(|m| json!({"id": m, "object": "model"})).collect::<Vec<_>>()}))
            } else if flavor == "lmstudio" && p == "/api/v1/models" {
                (200, json!({"models": models.iter().map(|m| json!({"key": m, "type": if m.contains("embed") { "embedding" } else { "llm" },
                    "publisher": "lmstudio-community", "size_bytes": 4u64 << 30,
                    "quantization": {"name": "Q4_K_M", "bits_per_weight": 4},
                    "loaded_instances": if l.contains(*m) { json!([{"id": format!("{m}:1")}]) } else { json!([]) },
                    "max_context_length": 32768})).collect::<Vec<_>>()}))
            } else if flavor == "localai" && p == "/api/models" {
                (200, json!({"models": [{"name": "whisper-base", "tags": ["stt", "whisper"], "description": "Speech"},
                                        {"name": "qwen3-8b", "tags": ["llm", "gguf"], "description": "Chat model"}]}))
            } else if flavor == "localai" && p.starts_with("/models/jobs/") {
                let mut n = polls.lock().unwrap();
                *n += 1;
                (200, json!({"error": null, "processed": *n >= 2, "message": "downloading", "progress": 50}))
            } else if flavor == "textgen" && p == "/v1/internal/model/info" {
                (200, json!({"model_name": first().unwrap_or("None".into())}))
            } else if flavor == "textgen" && p == "/v1/internal/model/list" {
                (200, json!({"model_names": models}))
            } else if flavor == "tabby" && p == "/v1/model" {
                (200, json!({"id": first().unwrap_or_default()}))
            } else if flavor == "tabby" && p == "/v1/model/list" {
                (200, json!({"data": models.iter().map(|m| json!({"id": m})).collect::<Vec<_>>()}))
            } else if flavor == "localai" && p == "/system" {
                (200, json!({"loaded_models": l.iter().map(|m| json!({"id": m})).collect::<Vec<_>>()}))
            } else if flavor == "lemonade" && p == "/api/v1/health" {
                (200, json!({"status": "ok", "model_loaded": first()}))
            } else {
                (404, json!({"error": "no"}))
            }
        } else {
            let body: Value = serde_json::from_slice(if req.body.is_empty() { b"{}" } else { &req.body }).unwrap_or(json!({}));
            note(json!(["POST", req.path, body, req.header("x-admin-key").unwrap_or("")]));
            if req.path == "/models/apply" {
                (200, json!({"uuid": "job-1", "status": "http://x/models/jobs/job-1"}))
            } else {
                if req.path.contains("unload") || req.path.contains("shutdown") { loaded.lock().unwrap().clear(); }
                if req.path.ends_with("/load") {
                    let m = body.get("model_name").or(body.get("model")).and_then(|v| v.as_str()).unwrap_or("").to_string();
                    loaded.lock().unwrap().insert(m);
                }
                if req.path.ends_with("/chat/completions") {
                    loaded.lock().unwrap().insert(body["model"].as_str().unwrap_or("").to_string());
                    (200, json!({"choices": [{"message": {"role": "assistant", "content": "hi"}}]}))
                } else {
                    (200, json!({"ok": true}))
                }
            }
        };
        let _ = hearth_ai::api::reply(&mut s, code, &body);
    }
}

// --- the test --------------------------------------------------------------------

/// flavor, the runtime it stands in for (its name goes on the command line), port
const CASES: &[(&str, &str, u16)] = &[
    ("lmstudio", "lmstudio", 18231),
    ("textgen", "text-generation-webui", 18232),
    ("tabby", "tabbyapi", 18233),
    ("localai", "local-ai", 18234),
    ("lemonade", "lemonade", 18235),
    ("vllm", "vllm", 18236),
    ("koboldcpp", "koboldcpp", 18237),
    ("generic", "some-new-server", 18238),
];

fn calls(log: &str) -> Vec<Value> {
    std::fs::read_to_string(log).unwrap_or_default().lines().filter_map(|l| serde_json::from_str(l).ok()).collect()
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(|s| s.as_str()) == Some("--mock") {
        mock(&args[2], args[3].parse().unwrap(), &args[4]);
        return;
    }
    if args.iter().any(|a| a == "--list") { println!("runtimes: test"); return; }
    let tmp = std::env::var("TMPDIR").unwrap_or("/tmp".into());
    let work = format!("{tmp}/hearth-rt-test-{}", std::process::id());
    std::fs::create_dir_all(&work).unwrap();
    // A tabby api_tokens.yml in the stand-in's working directory.
    let tabby_cwd = format!("{work}/tabbyAPI");
    std::fs::create_dir_all(&tabby_cwd).unwrap();
    std::fs::write(format!("{tabby_cwd}/api_tokens.yml"), "admin_key: secret-admin\n").unwrap();
    let me = std::env::current_exe().unwrap();
    let mut procs: Vec<(&str, Child)> = Vec::new();
    for (flavor, name, port) in CASES {
        let log = format!("{work}/{flavor}.log");
        // The runtime's name in argv[0], as a real one's would be.
        let exe = format!("{work}/{name}-server");
        std::os::unix::fs::symlink(&me, &exe).unwrap();
        let child = Command::new(&exe).args(["--mock", flavor, &port.to_string(), &log])
            .current_dir(if *flavor == "tabby" { &tabby_cwd } else { &work }).spawn().unwrap();
        procs.push((flavor, child));
    }
    std::thread::sleep(Duration::from_millis(800));
    let fails = Mutex::new(Vec::<String>::new());
    let check = |cond: bool, what: String| {
        println!("{}{what}", if cond { "ok   " } else { "FAIL " });
        if !cond { fails.lock().unwrap().push(what); }
    };
    let log_of = |f: &str| format!("{work}/{f}.log");

    let found: Vec<Value> = rt::discover(&HashSet::new(), &|_| false).into_iter()
        .filter(|f| CASES.iter().any(|c| c.2 as i64 == f["port"].as_i64().unwrap())).collect();
    let got = |port: u16| found.iter().find(|f| f["port"] == port).map(|f| f["runtime"].as_str().unwrap().to_string());
    fn want(f: &str) -> &str { match f { "tabby" => "tabbyapi", "generic" => "openai", x => x } }
    for (flavor, name, port) in CASES {
        check(got(*port).as_deref() == Some(want(flavor)), format!("{name} found as {} (got {:?})", want(flavor), got(*port)));
    }
    let provs: Vec<(u16, Provider)> = found.iter().map(|f| (f["port"].as_u64().unwrap() as u16, Provider::runtime(f))).collect();
    let prov = |port: u16| provs.iter().find(|(p, _)| *p == port).map(|(_, p)| p);
    for (flavor, name, port) in CASES {
        let Some(p) = prov(*port) else { continue };
        let st = p.state().unwrap();
        let names = |k: &str| st[k].as_array().unwrap().iter().map(|m| m["name"].as_str().unwrap().to_string()).collect::<Vec<_>>();
        let (inst, ld) = (names("installed"), names("loaded"));
        let single = *flavor == "vllm" || *flavor == "koboldcpp";
        let exp: Vec<String> = if single { vec!["alpha-7b-Q4_K_M".into()] } else { vec!["alpha-7b-Q4_K_M".into(), "beta-embed".into()] };
        check(st["running"] == true && inst == exp, format!("{name} lists its models ({inst:?})"));
        check(ld == ["alpha-7b-Q4_K_M"] || (*flavor == "generic" && ld.is_empty()), format!("{name} shows what's loaded ({ld:?})"));
        if single || *flavor == "generic" {
            check(st["external"] == true, format!("{name} (started by hand, no unload call) is external: never unloaded automatically"));
        }
        if single { continue; }
        if *flavor != "generic" { p.unload("alpha-7b-Q4_K_M").unwrap(); }
        p.load("beta-embed", 5).unwrap();
        let cs = calls(&log_of(flavor));
        let paths: Vec<String> = cs.iter().map(|c| c[1].as_str().unwrap().to_string()).collect();
        let exp: &[&str] = match *flavor {
            "lmstudio" => &["/api/v1/models/unload", "/api/v1/models/load"],
            "textgen" => &["/v1/internal/model/unload", "/v1/internal/model/load"],
            "tabby" => &["/v1/model/unload", "/v1/model/load"],
            "localai" => &["/backend/shutdown", "/v1/chat/completions"],
            "lemonade" => &["/api/v1/unload", "/api/v1/load"],
            // Unknown server, multi-model, no unload API: Unload stops it only
            // on request; here just loading is checked.
            _ => &["/v1/chat/completions"],
        };
        check(paths.len() >= exp.len() && paths[paths.len() - exp.len()..] == *exp, format!("{name} unload/load hit {exp:?} (got {paths:?})"));
        if *flavor == "tabby" {
            check(cs.iter().all(|c| c[3] == "secret-admin"), "tabbyapi sends its admin key".into());
        }
        let st = p.state().unwrap();
        if ["textgen", "tabby", "lemonade", "lmstudio"].contains(flavor) {
            let ld: Vec<&str> = st["loaded"].as_array().unwrap().iter().map(|m| m["name"].as_str().unwrap()).collect();
            check(ld.contains(&"beta-embed"), format!("{name} reports the newly loaded model"));
        }
    }

    // LocalAI's gallery and its install job.
    if let Some(p) = prov(18234) {
        let llm = |_: &str| "llm".to_string();
        let items = rt::localai_catalog(&p.root(), "", "", &llm, 25).unwrap();
        let pairs: Vec<(String, String)> = items.iter().map(|m| (m["ref"].as_str().unwrap().into(), m["category"].as_str().unwrap().into())).collect();
        check(pairs == [("localai@whisper-base".to_string(), "stt".to_string()), ("localai@qwen3-8b".into(), "llm".into())],
              format!("LocalAI gallery listed by category ({pairs:?})"));
        let stt: Vec<String> = rt::localai_catalog(&p.root(), "", "stt", &llm, 25).unwrap().iter().map(|m| m["ref"].as_str().unwrap().into()).collect();
        check(stt == ["localai@whisper-base"], "LocalAI gallery filtered to speech to text".into());
        let seen = Mutex::new(0);
        rt::localai_install(&p.root(), "localai@qwen3-8b", &|_, _, _, _| { *seen.lock().unwrap() += 1; }).unwrap();
        let cs = calls(&log_of("localai"));
        let n = *seen.lock().unwrap();
        check(cs.iter().any(|c| c[1] == "/models/apply" && c[2] == json!({"id": "localai@qwen3-8b"})) && n > 0,
              format!("LocalAI install applied and followed its job ({n} progress updates)"));
    }

    // The assistant talks to a runtime through its own API base (Lemonade's is /api/v1).
    for port in [18231, 18235] {
        if let Some(p) = prov(port) {
            let (text, _, _) = p.chat("alpha-7b-Q4_K_M", &[json!({"role": "user", "content": "hi"})], &[], 5, None, None).unwrap();
            check(text == "hi", format!("assistant chat through {} ({})", p.label, p.chat_url().unwrap()));
        }
    }

    // A one-model server's Stop ends it.
    if let Some(p) = prov(18236) {
        p.unload("alpha-7b-Q4_K_M").unwrap();
        std::thread::sleep(Duration::from_millis(500));
        let vllm = procs.iter_mut().find(|(f, _)| *f == "vllm").unwrap();
        check(matches!(vllm.1.try_wait(), Ok(Some(_))), "vllm stand-in stopped by Unload/Stop".into());
    }

    // A socket-activated port (systemd's) is never probed: covered by
    // discover() skipping comm == "systemd"; and skip_ports works.
    let f2: Vec<Value> = rt::discover(&HashSet::from([18231]), &|_| false).into_iter().filter(|f| f["port"] == 18231).collect();
    check(f2.is_empty(), "skip_ports leaves a covered port alone".into());

    // An unknown listener on a kernel-picked port (an OAuth login's one-shot
    // redirect server, bound to port 0) is never connected to: it would take
    // the probe as Google's answer and exit.
    // Other hubs on this machine (older builds, other test shells) may
    // probe it meanwhile: ours would every time, so one untouched try in
    // three is enough.
    let mut res = Vec::new();
    for _ in 0..3 {
        let oneshot = TcpListener::bind("127.0.0.1:0").unwrap();
        oneshot.set_nonblocking(true).unwrap();
        let oport = oneshot.local_addr().unwrap().port();
        let f3: Vec<Value> = rt::discover(&HashSet::new(), &|_| false).into_iter().filter(|f| f["port"] == oport).collect();
        let touched = oneshot.accept().is_ok();
        res.push((oport, f3.len(), touched));
        if f3.is_empty() && !touched { break; }
    }
    check(res.iter().any(|(_, n, t)| *n == 0 && !t) && res.iter().all(|(_, n, _)| *n == 0),
          format!("one-shot listener on an ephemeral port left alone (port, found, touched: {res:?})"));
    // ...while the same unknown server on a configured port is probed (the
    // generic stand-in above, on 18238, was found).
    check(got(18238).as_deref() == Some("openai"), "an unknown server on a configured port is still found".into());

    for (_, c) in procs.iter_mut() {
        if matches!(c.try_wait(), Ok(None)) { unsafe { libc_kill(c.id() as i32, 15); } }
    }
    for (_, c) in procs.iter_mut() {
        for _ in 0..30 {
            if matches!(c.try_wait(), Ok(Some(_))) { break; }
            std::thread::sleep(Duration::from_millis(100));
        }
        let _ = c.kill();
        let _ = c.wait();
    }
    let _ = std::fs::remove_dir_all(&work);
    let fails = fails.into_inner().unwrap();
    if fails.is_empty() { println!("\nall passed"); } else { println!("\n{} failed", fails.len()); std::process::exit(1); }
}

unsafe extern "C" { #[link_name = "kill"] fn libc_kill(pid: i32, sig: i32) -> i32; }
