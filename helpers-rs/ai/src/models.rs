//! Every AI model on this computer, and who holds the graphics memory.
//!
//! - inventory: installed models from every place they live (Ollama,
//!   Magnitude, llama.cpp model folders, the Hugging Face cache, LM Studio,
//!   ComfyUI, Piper, Whisper), each sorted into a category (language, speech
//!   to text, text to speech, image, video, ...).
//! - gpu_clients(): per process graphics memory (VRAM and GTT spill), GPU
//!   time, the systemd user unit it runs in, and which model files it has
//!   open, so a Python app running Whisper shows up as "Whisper large-v3" and
//!   not "python3".
//! - services(): systemd user units that run one model each
//!   (inkling-2-mini.service and the like), found by what they run.
//! - Memory: remembers when each loaded model last used the GPU and how long
//!   it takes to load (the memory manager in arbiter.rs uses it).
//! - catalog: models that can be installed: Magnitude's recommendations,
//!   hearth's picks per category, and a Hugging Face search by category.

use crate::re;
use crate::util::*;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::sync::{LazyLock, Mutex};

pub fn state_home() -> String { hearth_common::state_home().to_string_lossy().into_owned() }
pub fn cache_home() -> String { hearth_common::cache_home().to_string_lossy().into_owned() }
pub fn config_home() -> String { hearth_common::config_home().to_string_lossy().into_owned() }
pub fn state_file() -> String { format!("{}/hearth/ai-models.json", state_home()) }
pub fn catalog_cache() -> String { format!("{}/hearth/ai-catalog.json", cache_home()) }
pub fn magnitude_bin() -> String {
    hearth_common::env("HEARTH_MAGNITUDE_BIN").unwrap_or_else(|| format!("{}/.magnitude/bin/magnitude", home()))
}

pub const CATEGORIES: &[(&str, &str)] = &[
    ("llm", "Language"),
    ("embedding", "Embeddings"),
    ("stt", "Speech to text"),
    ("tts", "Text to speech"),
    ("image", "Image generation"),
    ("video", "Video generation"),
    ("audio", "Audio & music"),
    ("vision", "Vision"),
    ("other", "Other"),
];

pub fn category_label(c: &str) -> &'static str {
    CATEGORIES.iter().find(|(k, _)| *k == c).map(|(_, v)| *v).unwrap_or("Other")
}

// --- categories --------------------------------------------------------------

fn pipeline(tag: &str) -> Option<&'static str> {
    Some(match tag {
        "text-generation" | "text2text-generation" | "image-text-to-text" | "conversational" | "any-to-any"
        | "visual-question-answering" => "llm",
        "feature-extraction" | "sentence-similarity" | "text-ranking" => "embedding",
        "automatic-speech-recognition" => "stt",
        "text-to-speech" => "tts",
        "text-to-audio" | "audio-to-audio" | "audio-classification" | "voice-activity-detection" => "audio",
        "text-to-image" | "image-to-image" | "unconditional-image-generation" => "image",
        "text-to-video" | "image-to-video" | "video-to-video" => "video",
        "image-segmentation" | "image-classification" | "object-detection" | "zero-shot-image-classification"
        | "depth-estimation" | "image-feature-extraction" | "mask-generation" | "image-to-text" => "vision",
        _ => return None,
    })
}

/// Name patterns, checked in order (most models in caches carry no pipeline tag).
static NAME_RULES: LazyLock<Vec<(&'static str, regex::Regex)>> = LazyLock::new(|| {
    [
        ("stt", r"whisper|parakeet|canary|wav2vec|\basr\b|-stt\b|moonshine|sensevoice"),
        ("tts", r"tts|kokoro|piper|chatterbox|voice|bark|xtts|\bf5\b|maya1|s2-pro|orpheus|snac|styletts|melo|dia-"),
        ("video", r"wan2|wan-ai|\bwan\b|hunyuan.?video|ltx|cogvideo|mochi|-video|video-|t2v|i2v|skyreels"),
        ("audio", r"musicgen|stable-audio|ace-step|audioldm|riffusion|ecapa|spkrec|accent-id|demucs|audiogen|yue"),
        ("image", r"sdxl|stable-diffusion|\bsd3|flux|z-image|ip-adapter|controlnet|imaje|qwen-image|hidream|pixart|kolors|lumina|\bvae\b|-vae|lora|playground"),
        ("embedding", r"embed|\bbge\b|bge-|\be5-|gte-|nomic|minilm|siglip|\bclip\b|colbert|rerank"),
        ("vision", r"birefnet|\bsam\b|sam2|segment|depth|yolo|detr|florence|rmbg|grounding"),
    ].into_iter().map(|(c, p)| (c, regex::Regex::new(p).unwrap())).collect()
});

fn gguf_arch(a: &str) -> Option<&'static str> {
    Some(match a {
        "clip" => "vision", "whisper" => "stt", "bert" | "nomic-bert" | "jina-bert-v2" | "t5encoder" => "embedding",
        "wavtokenizer-dec" | "outetts" => "tts",
        _ => return None,
    })
}

pub fn classify(name: &str, tag: &str, arch: &str, default: &str) -> String {
    if let Some(c) = pipeline(tag) { return c.into(); }
    let low = name.to_lowercase();
    for (cat, rx) in NAME_RULES.iter() {
        if rx.is_match(&low) { return (*cat).into(); }
    }
    if let Some(c) = gguf_arch(arch) { return c.into(); }
    if !arch.is_empty() && re!(r"ForCausalLM|ForConditionalGeneration|LMHead").is_match(arch) {
        return "llm".into();
    }
    default.into()
}

// --- GGUF metadata -------------------------------------------------------------

fn gguf_size(t: u32) -> Option<u64> {
    Some(match t { 0 | 1 | 7 => 1, 2 | 3 => 2, 4 | 5 | 6 => 4, 10 | 11 | 12 => 8, _ => return None })
}

/// The first scalar metadata keys of a GGUF (stops at the tokenizer's big
/// arrays): general.architecture, general.name, general.size_label and
/// *.context_length. Empty if it isn't one.
pub fn gguf_meta(path: &str) -> Map<String, Value> {
    let mut out = Map::new();
    let _ = (|| -> Option<()> {
        let mut f = std::fs::File::open(path).ok()?;
        let mut b4 = [0u8; 4];
        let mut b8 = [0u8; 8];
        f.read_exact(&mut b4).ok()?;
        if &b4 != b"GGUF" { return None; }
        f.read_exact(&mut b4).ok()?;
        if u32::from_le_bytes(b4) < 2 { return None; }
        f.read_exact(&mut b8).ok()?;
        f.read_exact(&mut b8).ok()?;
        let kvs = u64::from_le_bytes(b8);
        let rstr = |f: &mut std::fs::File| -> Option<String> {
            let mut b8 = [0u8; 8];
            f.read_exact(&mut b8).ok()?;
            let n = u64::from_le_bytes(b8);
            if n > 1 << 16 { return None; }
            let mut v = vec![0u8; n as usize];
            f.read_exact(&mut v).ok()?;
            Some(String::from_utf8_lossy(&v).into_owned())
        };
        for _ in 0..kvs.min(64) {
            let key = rstr(&mut f)?;
            f.read_exact(&mut b4).ok()?;
            let t = u32::from_le_bytes(b4);
            let val: Value = if t == 8 {
                Value::from(rstr(&mut f)?)
            } else if t == 9 {
                // An array: skip numeric ones and small string arrays (e.g.
                // general.tags), stop at large string arrays (tokenizer vocab).
                f.read_exact(&mut b4).ok()?;
                let et = u32::from_le_bytes(b4);
                f.read_exact(&mut b8).ok()?;
                let n = u64::from_le_bytes(b8);
                if et == 8 && n <= 256 {
                    for _ in 0..n {
                        f.read_exact(&mut b8).ok()?;
                        let slen = u64::from_le_bytes(b8);
                        if slen > 1 << 16 { return None; }
                        f.seek(SeekFrom::Current(slen as i64)).ok()?;
                    }
                    continue;
                }
                let Some(sz) = gguf_size(et) else { break };
                f.seek(SeekFrom::Current((sz * n) as i64)).ok()?;
                continue;
            } else if let Some(sz) = gguf_size(t) {
                let mut raw = vec![0u8; sz as usize];
                f.read_exact(&mut raw).ok()?;
                match t {
                    0 => Value::from(raw[0]),
                    1 => Value::from(raw[0] as i8),
                    2 => Value::from(u16::from_le_bytes([raw[0], raw[1]])),
                    3 => Value::from(i16::from_le_bytes([raw[0], raw[1]])),
                    4 => Value::from(u32::from_le_bytes(raw[..4].try_into().ok()?)),
                    5 => Value::from(i32::from_le_bytes(raw[..4].try_into().ok()?)),
                    6 => fl(f32::from_le_bytes(raw[..4].try_into().ok()?) as f64),
                    7 => Value::from(raw[0] != 0),
                    10 => Value::from(u64::from_le_bytes(raw[..8].try_into().ok()?)),
                    11 => Value::from(i64::from_le_bytes(raw[..8].try_into().ok()?)),
                    _ => fl(f64::from_le_bytes(raw[..8].try_into().ok()?)),
                }
            } else {
                break;
            };
            if ["general.architecture", "general.name", "general.size_label"].contains(&key.as_str())
                || key.ends_with(".context_length") {
                out.insert(key.clone(), val);
            }
            if key.starts_with("tokenizer.") { break; }
        }
        Some(())
    })();
    out
}

fn rotational(path: &str) -> bool {
    use std::os::unix::fs::MetadataExt;
    let Ok(m) = std::fs::metadata(path) else { return false };
    let dev = m.dev();
    let major = ((dev >> 8) & 0xfff) | ((dev >> 32) & !0xfff);
    let minor = (dev & 0xff) | ((dev >> 12) & !0xff);
    let d = realpath(&format!("/sys/dev/block/{major}:{minor}"));
    for x in [d.clone(), dirname(&d)] {
        let r = read(format!("{x}/queue/rotational"));
        let r = r.trim();
        if !r.is_empty() { return r == "1"; }
    }
    false
}

/// Bytes per second a cold load reads at, for load-time estimates.
pub fn load_speed(path: &str) -> f64 {
    if !path.is_empty() && rotational(path) { 160e6 } else { 1.6e9 }
}

static GGUF_CACHE: LazyLock<Mutex<HashMap<(String, u64), Map<String, Value>>>> = LazyLock::new(Default::default);

fn part_split(stem: &str) -> Option<(String, String)> {
    let c = re!(r"-(\d{5})-of-(\d{5})$").captures(stem)?;
    Some((stem[..c.get(0).unwrap().start()].to_string(), c[1].to_string()))
}

pub fn scan_gguf(dirs: &[String], source: &str) -> Vec<Value> {
    let skip = re!(r"(?i)mmproj|dspark|dflash|draft|-mtp\b|-ngram\b|imatrix|\.vocab");
    let mut out = Vec::new();
    for d in dirs {
        let d = expanduser(d);
        if !is_dir(&d) { continue; }
        // (folder, stem) -> files, size, first, in the order found
        let mut order: Vec<(String, String)> = Vec::new();
        let mut groups: HashMap<(String, String), (Vec<String>, u64, Option<String>)> = HashMap::new();
        for f in walk_files(&d, &|n| n.ends_with(".gguf")) {
            let base = basename(&f);
            let st = stem(&base);
            if skip.is_match(&st) { continue; }
            let (gstem, part) = match part_split(&st) { Some((s, p)) => (s, Some(p)), None => (st.clone(), None) };
            let key = (dirname(&f), gstem);
            if !groups.contains_key(&key) { order.push(key.clone()); }
            let g = groups.entry(key).or_insert((Vec::new(), 0, None));
            g.1 += file_size(&f).unwrap_or(0);
            if part.as_deref().is_none_or(|p| p == "00001") { g.2 = Some(f.clone()); }
            g.0.push(f);
        }
        for key in order {
            let (folder, st) = key.clone();
            let (files, size, first) = groups.remove(&key).unwrap();
            let first = first.unwrap_or_else(|| files[0].clone());
            let mt = mtime(&first).map(|t| t.to_bits()).unwrap_or(0);
            let meta = {
                let mut c = GGUF_CACHE.lock().unwrap();
                c.entry((first.clone(), mt)).or_insert_with(|| gguf_meta(&first)).clone()
            };
            let arch = meta.get("general.architecture").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let ctx = meta.iter().find(|(k, _)| k.ends_with(".context_length")).map(|(_, v)| v.clone())
                .unwrap_or(Value::from(0));
            let quant = re!(r"(?i)(UD-)?(IQ\d_\w+|Q\d_\w+|Q\d+|F16|BF16|F32|NVFP4|MXFP4|FP8|PQ\d_\d|PTQ\d_\d)$")
                .find(&st).map(|m| m.as_str().to_string()).unwrap_or_default();
            let mut files = files;
            files.sort();
            out.push(json!({
                "key": format!("file:{first}"), "name": st, "family": basename(&folder),
                "category": classify(&format!("{st} {}", basename(&folder)), "", &arch, "llm"),
                "source": source, "path": first, "folder": folder, "size": size,
                "sizeText": human_bytes(size as f64), "arch": arch, "context": ctx, "quant": quant,
                "params": meta.get("general.size_label").cloned().unwrap_or(Value::from("")), "deletable": true,
                "deletePaths": files, "runners": [],
            }));
        }
    }
    out
}

// --- Hugging Face cache ---------------------------------------------------------

pub fn hf_home() -> String {
    hearth_common::env("HF_HOME").unwrap_or_else(|| format!("{}/huggingface", cache_home()))
}

pub fn hf_cache_dir() -> String {
    if let Some(c) = hearth_common::env("HF_HUB_CACHE") { return c; }
    format!("{}/hub", hf_home())
}

static HF_CACHE: LazyLock<Mutex<HashMap<String, (f64, Value)>>> = LazyLock::new(Default::default);

fn front_matter(text: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    if !text.starts_with("---") { return out; }
    let head = text.split("\n---").next().unwrap_or("");
    for line in head.lines().skip(1) {
        if let Some(c) = re!(r"^(pipeline_tag|library_name):\s*(\S+)").captures(line) {
            out.insert(c[1].to_string(), c[2].trim_matches(|c| c == '\'' || c == '"').to_string());
        }
    }
    out
}

fn arch_of(cfg: &Value) -> String {
    if !cfg.is_object() { return String::new(); }
    let a = cfg.get("architectures").and_then(|a| a.as_array()).and_then(|a| a.first())
        .and_then(|v| v.as_str()).unwrap_or("");
    if !a.is_empty() { return a.into(); }
    cfg.s("model_type").to_string()
}

pub fn scan_hf() -> Vec<Value> {
    let hub = hf_cache_dir();
    let mut out = Vec::new();
    for d in glob_names(&hub, "models--*") {
        let repo = basename(&d)["models--".len()..].replacen("--", "/", 1);
        let blobs = join(&d, "blobs");
        let Some(mt) = mtime(&blobs) else { continue };
        if let Some((t, item)) = HF_CACHE.lock().unwrap().get(&d) {
            if *t == mt { out.push(item.clone()); continue; }
        }
        let mut size = 0u64;
        let mut incomplete = false;
        for name in listdir(&blobs) {
            if name.ends_with(".incomplete") { incomplete = true; continue; }
            size += std::fs::metadata(join(&blobs, &name)).map(|m| m.len()).unwrap_or(0);
        }
        let mut snaps = glob_names(&join(&d, "snapshots"), "*");
        snaps.sort_by(|a, b| mtime(b).unwrap_or(0.0).partial_cmp(&mtime(a).unwrap_or(0.0)).unwrap());
        let snap = snaps.first().cloned().unwrap_or_default();
        let fm = if snap.is_empty() { HashMap::new() } else { front_matter(&read(join(&snap, "README.md"))) };
        let cfg = if snap.is_empty() { Value::Null } else { read_json(join(&snap, "config.json")).unwrap_or(Value::Null) };
        let arch = arch_of(&cfg);
        let idx = if snap.is_empty() { Value::Null } else { read_json(join(&snap, "model_index.json")).unwrap_or(Value::Null) };
        let mut tag = fm.get("pipeline_tag").cloned().unwrap_or_default();
        if tag.is_empty() && idx.is_object() && idx.t("_class_name") {
            let cn = idx.s("_class_name");
            tag = if re!(r"Video|Wan|LTX|Mochi").is_match(cn) { "text-to-video".into() } else { "text-to-image".into() };
        }
        let (fam, name) = match repo.split_once('/') { Some((a, b)) => (a.to_string(), b.to_string()), None => (repo.clone(), repo.clone()) };
        let item = json!({
            "key": format!("hf:{repo}"), "name": name, "family": fam,
            "repo": repo, "category": classify(&repo, &tag, &arch, "other"),
            "source": "Hugging Face cache", "path": d, "size": size, "sizeText": human_bytes(size as f64),
            "arch": arch, "tag": tag, "library": fm.get("library_name").cloned().unwrap_or_default(),
            "incomplete": incomplete, "deletable": true, "deletePaths": [d], "runners": [],
        });
        if size < 1 << 20 && !incomplete { continue; }   // only a README or config was fetched
        HF_CACHE.lock().unwrap().insert(d.clone(), (mt, item.clone()));
        out.push(item);
    }
    out
}

// --- model folders in Hugging Face layout ------------------------------------------

/// Model folders as text-generation-webui, TabbyAPI, vLLM and LocalAI keep
/// them: a directory with config.json and its weights (*.safetensors, *.bin,
/// EXL2 shards), one model each, one level down from each dir.
pub fn scan_weight_dirs(dirs: &[String], source: &str) -> Vec<Value> {
    let mut out = Vec::new();
    for root in dirs {
        let mut cands = glob(&format!("{root}/*/config.json"));
        cands.extend(glob(&format!("{root}/*/*/config.json")));
        cands.sort();
        for c in cands {
            let d = dirname(&c);
            let files: Vec<String> = glob_names(&d, "*").into_iter()
                .filter(|f| re!(r"\.(safetensors|bin|pt|pth)$").is_match(f) && is_file(f)).collect();
            if files.is_empty() { continue; }
            let size: u64 = files.iter().map(|f| file_size(f).unwrap_or(0)).sum();
            let arch = arch_of(&read_json(join(&d, "config.json")).unwrap_or(Value::Null));
            let name = basename(&d);
            out.push(json!({"key": format!("file:{d}"), "name": name, "family": "",
                            "category": classify(&name, "", &arch, "llm"),
                            "source": source, "path": d, "size": size, "sizeText": human_bytes(size as f64),
                            "arch": arch, "deletable": true, "deletePaths": [d], "runners": []}));
        }
    }
    out
}

// --- other model folders -----------------------------------------------------------

pub fn comfy_roots() -> Vec<String> {
    let h = home();
    let mut roots = vec![std::env::var("COMFYUI_PATH").unwrap_or_default()];
    for p in ["ComfyUI", "src/ComfyUI", ".local/share/ComfyUI", "comfy/ComfyUI"] { roots.push(join(&h, p)); }
    roots.into_iter().filter(|r| !r.is_empty() && is_dir(&join(r, "models"))).collect()
}

pub fn scan_misc() -> Vec<Value> {
    let mut out = Vec::new();
    let mut add = |path: &str, cat: &str, source: &str| {
        let Some(size) = file_size(path) else { return };
        out.push(json!({"key": format!("file:{path}"), "name": basename(&stem(path)),
                        "family": "", "category": cat, "source": source, "path": path, "size": size,
                        "sizeText": human_bytes(size as f64), "deletable": true, "deletePaths": [path], "runners": []}));
    };
    for root in comfy_roots() {
        for (sub, cat) in [("checkpoints", "image"), ("diffusion_models", "image"), ("unet", "image"),
                           ("loras", "image"), ("upscale_models", "image")] {
            let exts = [".safetensors", ".ckpt", ".pt", ".pth", ".gguf", ".bin"];
            for f in walk_files(&format!("{root}/models/{sub}"), &|n| n.contains('.')) {
                if exts.iter().any(|e| f.ends_with(e)) {
                    let n = basename(&f);
                    let c = if classify(&n, "", "", "other") == "video" { "video" } else { cat };
                    add(&f, c, "ComfyUI");
                }
            }
        }
    }
    let ch = cache_home();
    let h = home();
    for f in glob_names(&format!("{ch}/whisper"), "*.pt") { add(&f, "stt", "Whisper"); }
    for d in [format!("{h}/.local/share/piper"), format!("{h}/.local/share/piper-voices"), format!("{ch}/piper")] {
        for f in walk_files(&d, &|n| n.ends_with(".onnx")) {
            if exists(&format!("{f}.json")) { add(&f, "tts", "Piper"); }
        }
    }
    for d in [format!("{h}/.local/share/whisper.cpp"), format!("{ch}/whisper.cpp")] {
        for f in walk_files(&d, &|n| n.starts_with("ggml-") && n.ends_with(".bin")) { add(&f, "stt", "whisper.cpp"); }
    }
    out
}

// --- GPU clients -------------------------------------------------------------------

const KNOWN_APPS: &[(&str, &str)] = &[
    (r"ollama", "Ollama"), (r"llama-server", "llama.cpp"), (r"magnitude-inference", "Magnitude"),
    (r"whisperlive|whisper_live|whisper-typer", "Whisper Typer"), (r"whisper", "Whisper"),
    (r"piper", "Piper"), (r"quickshell", "hearth"), (r"\barbor\b", "arbor (compositor)"),
    (r"[Xx]wayland", "Xwayland"), (r"comfy", "ComfyUI"),
];

static KNOWN_RX: LazyLock<Vec<(regex::Regex, &'static str)>> =
    LazyLock::new(|| KNOWN_APPS.iter().map(|(p, n)| (regex::Regex::new(p).unwrap(), *n)).collect());

/// The systemd user unit a process runs in ("" outside user@'s tree).
pub fn unit_of(pid: i64) -> String {
    let cg = read(format!("/proc/{pid}/cgroup"));
    let Some(c) = re!(r"(?m)/([^/\n]+\.(?:service|scope))\s*$").captures(&cg) else { return String::new() };
    if cg.contains("/user@") { c[1].to_string() } else { String::new() }
}

/// Process ids in /proc, ascending.
pub fn pids() -> Vec<i64> {
    let mut v: Vec<i64> = std::fs::read_dir("/proc").map(|rd| rd.filter_map(|e| e.ok())
        .filter_map(|e| e.file_name().to_str().and_then(|s| s.parse().ok())).collect()).unwrap_or_default();
    v.sort();
    v
}

/// [{pid, pci, vram, gtt, engineNs, name, comm, unit, models: [paths]}] for
/// processes with an open DRM device (amdgpu fdinfo), each DRM client counted
/// once. Processes of other users (Ollama runs as its own user) aren't
/// readable and are missing.
pub fn gpu_clients() -> Vec<Value> {
    #[derive(Default)]
    struct E { vram: i64, gtt: i64, engine: i64, shared: i64 }
    let mut order: Vec<(i64, String)> = Vec::new();
    let mut per: HashMap<(i64, String), E> = HashMap::new();
    for pid in pids() {
        let fdinfo = format!("/proc/{pid}/fdinfo");
        let Ok(rd) = std::fs::read_dir(&fdinfo) else { continue };
        let mut fds: Vec<(i64, String)> = rd.filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .map(|n| (n.parse().unwrap_or(i64::MAX), n)).collect();
        fds.sort();
        let mut seen = std::collections::HashSet::new();
        for (_, fd) in fds {
            let txt = read(format!("{fdinfo}/{fd}"));
            if !txt.contains("drm-client-id") { continue; }
            let cid = re!(r"drm-client-id:\s*(\d+)").captures(&txt).map(|c| c[1].to_string()).unwrap_or(fd.clone());
            let pdev = re!(r"drm-pdev:\s*(\S+)").captures(&txt).map(|c| c[1].to_string()).unwrap_or_default();
            if !seen.insert((cid, pdev.clone())) { continue; }
            let k = (pid, pdev);
            if !per.contains_key(&k) { order.push(k.clone()); }
            let e = per.entry(k).or_default();
            // Its own memory: drm-total minus drm-shared where the kernel says
            // (buffers shared with the compositor, a window's surfaces, are
            // otherwise counted again in every process holding them), else the
            // older drm-memory-*.
            let mut tot: HashMap<String, i64> = HashMap::new();
            for c in re!(r"drm-total-(vram|gtt):\s*(\d+)\s*KiB").captures_iter(&txt) {
                tot.insert(c[1].to_string(), c[2].parse::<i64>().unwrap_or(0) * 1024);
            }
            let mut shr: HashMap<String, i64> = HashMap::new();
            for c in re!(r"drm-shared-(vram|gtt):\s*(\d+)\s*(?:KiB)?").captures_iter(&txt) {
                shr.insert(c[1].to_string(), c[2].parse::<i64>().unwrap_or(0) * 1024);
            }
            if !tot.is_empty() {
                e.vram += (tot.get("vram").copied().unwrap_or(0) - shr.get("vram").copied().unwrap_or(0)).max(0);
                e.gtt += (tot.get("gtt").copied().unwrap_or(0) - shr.get("gtt").copied().unwrap_or(0)).max(0);
                e.shared += shr.get("vram").copied().unwrap_or(0);
            } else {
                for c in re!(r"drm-memory-(vram|gtt):\s*(\d+)\s*KiB").captures_iter(&txt) {
                    let n = c[2].parse::<i64>().unwrap_or(0) * 1024;
                    if &c[1] == "vram" { e.vram += n } else { e.gtt += n }
                }
            }
            for c in re!(r"drm-engine-(gfx|compute):\s*(\d+)\s*ns").captures_iter(&txt) {
                e.engine += c[2].parse::<i64>().unwrap_or(0);
            }
        }
    }
    let mut out = Vec::new();
    for k in order {
        let e = &per[&k];
        let (pid, pdev) = k.clone();
        let cmd = read(format!("/proc/{pid}/cmdline")).replace('\0', " ").trim().to_string();
        let comm = read(format!("/proc/{pid}/comm")).trim().to_string();
        if cmd.is_empty() && comm.is_empty() { continue; }
        let exe = if cmd.is_empty() { comm.clone() } else { basename(cmd.split(' ').next().unwrap_or("")) };
        let mut label = exe.trim_start_matches('.').to_string();
        if let Some(s) = label.strip_suffix("-wrapped") { label = s.to_string(); }
        if label.is_empty() { label = comm.clone(); }
        let hay = if cmd.is_empty() { &comm } else { &cmd };
        for (rx, name) in KNOWN_RX.iter() {
            if rx.is_match(hay) { label = name.to_string(); break; }
        }
        let models = if e.vram + e.gtt >= 256 << 20 { process_models(pid) } else { Vec::new() };
        let short: String = cmd.chars().take(300).collect();
        out.push(json!({"pid": pid, "pci": pdev, "name": label, "comm": comm, "cmd": short,
                        "vram": e.vram, "gtt": e.gtt, "engineNs": e.engine, "sharedVram": e.shared,
                        "vramText": human_bytes(e.vram as f64),
                        "gttText": if e.gtt >= 64 << 20 { human_bytes(e.gtt as f64) } else { String::new() },
                        "unit": unit_of(pid), "models": models}));
    }
    out.sort_by_key(|p| -(p.i("vram") + p.i("gtt")));
    out
}

/// Model files a process has mapped or open: Hugging Face cache repos (as
/// "hf:<repo>") and model files by path.
pub fn process_models(pid: i64) -> Vec<String> {
    let mut found = std::collections::BTreeSet::new();
    let hub = hf_cache_dir();
    for line in read(format!("/proc/{pid}/maps")).lines() {
        if !line.contains('/') { continue; }
        let parts = split_ws_max(line, 5);
        let p = if parts.len() == 6 { parts[5].clone() } else { String::new() };
        add_model_path(&p, &hub, &mut found);
    }
    for fd in listdir(&format!("/proc/{pid}/fd")) {
        if let Some(t) = readlink(&format!("/proc/{pid}/fd/{fd}")) { add_model_path(&t, &hub, &mut found); }
    }
    // llama-server style --model/-m arguments
    let argv: Vec<String> = read(format!("/proc/{pid}/cmdline")).split('\0').map(String::from).collect();
    for i in 0..argv.len().saturating_sub(1) {
        if (argv[i] == "--model" || argv[i] == "-m") && argv[i + 1].ends_with(".gguf") {
            found.insert(format!("file:{}", argv[i + 1]));
        }
    }
    found.into_iter().collect()
}

fn add_model_path(p: &str, hub: &str, found: &mut std::collections::BTreeSet<String>) {
    if p.is_empty() || p.starts_with('[') || p.contains(" (deleted)") { return; }
    if let Some(c) = re!(r"/models--([^/]+)").captures(p) {
        if p.starts_with(hub) {
            found.insert(format!("hf:{}", c[1].replacen("--", "/", 1)));
            return;
        }
    }
    if re!(r"\.(gguf|safetensors|onnx|ckpt|pth?)$").is_match(p) && !re!(r"/nix/store/|site-packages").is_match(p) {
        found.insert(format!("file:{p}"));
    }
}

// --- systemd model services -----------------------------------------------------------

fn unit_dirs() -> Vec<String> { vec![format!("{}/systemd/user", config_home())] }

/// A user unit job (start/stop/restart), waited for like `systemctl`
/// (systemd over D-Bus, in process). Err is the reason, as a sentence.
pub fn unit_job(verb: &str, unit: &str, timeout: f64) -> Result<(), String> {
    hearth_common::systemd::Systemd::user()?.job(verb, unit, std::time::Duration::from_secs_f64(timeout))
}

/// A user unit's ActiveState ("unknown" when systemd won't say).
pub fn unit_state(unit: &str) -> String {
    hearth_common::systemd::Systemd::user().map(|s| s.active_state(unit)).unwrap_or_else(|_| "unknown".into())
}

#[derive(Clone, Debug, Default)]
pub struct Svc {
    pub unit: String,
    pub desc: String,
    pub script: String,
    pub env: String,
    pub body: String,
    pub socket: String,
}

static SVC_CACHE: LazyLock<Mutex<(f64, Vec<Svc>)>> = LazyLock::new(|| Mutex::new((0.0, Vec::new())));

/// The llama-server a model unit runs (its own llama.cpp build beside its
/// run script, e.g. ~/.local/share/inkling-2-mini/llama.cpp/bin/llama-server).
pub fn service_server_bin(svc: &Svc) -> String {
    let d = dirname(&svc.script);
    if d.is_empty() { return String::new(); }
    let mut cands = glob(&format!("{d}/*/bin/llama-server"));
    cands.extend(glob(&format!("{d}/bin/llama-server")));
    for c in cands { if executable(&c) { return c; } }
    for c in re!(r#"(/[^\s"']*/llama-server)\b"#).captures_iter(&svc.body) {
        if executable(&c[1]) { return c[1].to_string(); }
    }
    String::new()
}

/// The llama-server to run a GGUF nothing else runs: the build of a model
/// unit whose model sits in the same folder (a newer quant of the same model
/// needs the same build), else one whose model has the same architecture,
/// else the newest unit build or one on PATH. "" if none.
pub fn pick_llama_server(path: &str) -> String {
    let arch = gguf_meta(path).get("general.architecture").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let folder = dirname(&realpath(path));
    let (mut same_dir, mut same_arch, mut any_bin) = (String::new(), String::new(), Vec::new());
    for svc in services() {
        let b = service_server_bin(&svc);
        if b.is_empty() { continue; }
        any_bin.push(b.clone());
        let mp = service_model_path(&svc);
        if !mp.is_empty() && dirname(&realpath(&mp)) == folder {
            if same_dir.is_empty() { same_dir = b; }
        } else if !arch.is_empty() && !mp.is_empty()
            && gguf_meta(&mp).get("general.architecture").and_then(|v| v.as_str()) == Some(arch.as_str()) {
            if same_arch.is_empty() { same_arch = b; }
        }
    }
    if !same_dir.is_empty() { return same_dir; }
    if !same_arch.is_empty() { return same_arch; }
    if !any_bin.is_empty() {
        let mut best = any_bin[0].clone();
        for b in &any_bin {
            if mtime(&realpath(b)).unwrap_or(0.0) > mtime(&realpath(&best)).unwrap_or(0.0) { best = b.clone(); }
        }
        return best;
    }
    which("llama-server").unwrap_or_default()
}

/// Servers that run one model per process: a user unit running one of them
/// is a model unit (Load starts it, Unload stops it). Multi-model runtimes
/// in a unit (LocalAI, LM Studio...) are found by runtimes.rs instead.
const ONE_MODEL_SERVERS: &str = r"llama-server|\bvllm\b|\bsglang\b|koboldcpp|llamafile";

/// User units that each serve one model: a unit whose ExecStart runs
/// llama-server (directly or from a run script) or calls itself an
/// inference server. Units managed by hearth itself are left out.
pub fn services() -> Vec<Svc> {
    let now = now();
    let mut c = SVC_CACHE.lock().unwrap();
    if now - c.0 < 30.0 { return c.1.clone(); }
    let h = home();
    let mut units = Vec::new();
    for d in unit_dirs() {
        for f in glob_names(&d, "*.service") {
            let name = basename(&f);
            // magnitude.service is the Magnitude provider, not one model.
            if name.starts_with("hearth-") || name.ends_with("-proxy.service") || name == "magnitude.service" { continue; }
            let text = read(&f);
            let desc = re!(r"(?m)^Description=(.*)$").captures(&text).map(|c| c[1].to_string()).unwrap_or_default();
            let execs: Vec<String> = re!(r"(?m)^ExecStart=(.*)$").captures_iter(&text).map(|c| c[1].to_string()).collect();
            let mut script = String::new();
            for ex in &execs {
                for tok in ex.split_whitespace() {
                    let tok = tok.replace("%h", &h);
                    if tok.starts_with('/') && is_file(&tok) && !tok.starts_with("/nix/store") && !tok.starts_with("/usr/bin/env") {
                        script = tok;
                    }
                }
            }
            let body = if !script.is_empty() && file_size(&script).unwrap_or(u64::MAX) < 1 << 20 { read(&script) } else { String::new() };
            let one = regex::Regex::new(ONE_MODEL_SERVERS).unwrap();
            if !(re!(r"(?i)inference|model server|llm server").is_match(&desc)
                 || one.is_match(&format!("{} {}", execs.join(" "), body))) { continue; }
            let envf = re!(r"(?m)^EnvironmentFile=-?(.*)$").captures(&text).map(|c| c[1].to_string()).unwrap_or_default()
                .replace("%h", &h);
            units.push(Svc { socket: proxy_socket(&name), unit: name, desc, script, env: envf, body });
        }
    }
    *c = (now, units.clone());
    units
}

/// inkling-2-mini.service is started on demand through
/// inkling-2-mini-proxy.socket: report the socket.
fn proxy_socket(unit: &str) -> String {
    let base = unit.strip_suffix(".service").unwrap_or(unit);
    for d in unit_dirs() {
        for cand in [format!("{base}-proxy.socket"), format!("{base}.socket")] {
            if exists(&join(&d, &cand)) { return cand; }
        }
    }
    String::new()
}

/// The GGUF a model service loads, from its environment file and the run
/// script's defaults (`model_dir="${X_MODEL_DIR:-/path}"`).
pub fn service_model_path(svc: &Svc) -> String {
    let mut env = HashMap::new();
    for line in read(&svc.env).lines() {
        if let Some(c) = re!(r"^\s*([A-Z0-9_]+)=(.*)$").captures(line) {
            env.insert(c[1].to_string(), c[2].trim().trim_matches(|c| c == '\'' || c == '"').to_string());
        }
    }
    let body = &svc.body;
    let mut vals: Vec<(String, String)> = Vec::new();
    for c in re!(r#"(?m)^\s*(\w+)="\$\{(\w+):-([^}]*)\}""#).captures_iter(body) {
        let v = env.get(&c[2]).cloned().unwrap_or_else(|| c[3].to_string());
        if let Some(e) = vals.iter_mut().find(|(k, _)| k == &c[1]) { e.1 = v; } else { vals.push((c[1].to_string(), v)); }
    }
    let d = vals.iter().find(|(k, _)| k.ends_with("model_dir")).map(|(_, v)| v.clone()).unwrap_or_default();
    let f = vals.iter().find(|(k, _)| k.ends_with("model_file")).map(|(_, v)| v.clone()).unwrap_or_default();
    if !d.is_empty() && !f.is_empty() { return join(&expanduser(&d), &f); }
    if let Some(m) = re!(r#"(?m)^\s*model_path="\$\{model_dir\}/([^"]+)""#).captures(body) {
        if !d.is_empty() { return join(&expanduser(&d), &m[1]); }
    }
    re!(r"(?:--model|-m)\s+(\S+\.gguf)").captures(body).map(|c| c[1].to_string()).unwrap_or_default()
}

pub fn unit_info(unit: &str) -> Map<String, Value> {
    hearth_common::systemd::Systemd::user().map(|s| s.props_text(unit, &[
        "ActiveState", "MainPID", "ExecMainStartTimestampMonotonic", "ActiveEnterTimestampMonotonic",
        "InactiveExitTimestampMonotonic", "UnitFileState"])).unwrap_or_default()
}

/// The split parts of a model unit's GGUF (`-00001-of-N.gguf` -> every part).
pub fn model_parts(path: &str) -> Vec<String> {
    let pat = re!(r"-00001-of-(\d+)\.gguf$").replace(path, "-*-of-${1}.gguf").to_string();
    glob(&pat)
}

// --- Magnitude ---------------------------------------------------------------------------

pub fn magnitude_installed() -> bool { executable(&magnitude_bin()) }

pub fn magnitude_running(timeout: f64) -> Option<Value> {
    // Magnitude answers Python's default User-Agent with 503.
    let raw = request("GET", "http://127.0.0.1:10100/health", None, &[], Some(timeout)).ok()?;
    let t = String::from_utf8_lossy(&raw);
    serde_json::from_str(if t.is_empty() { "{}" } else { &t }).ok()
}

pub fn magnitude(args: &[&str], timeout: f64) -> anyhow::Result<String> {
    let bin = magnitude_bin();
    let mut a = vec![bin.as_str()];
    a.extend_from_slice(args);
    let r = run(&a, timeout)?;
    if r.timed_out { anyhow::bail!("magnitude timed out"); }
    if r.code != 0 {
        let t = if !r.stderr.is_empty() { &r.stderr } else if !r.stdout.is_empty() { &r.stdout } else { "magnitude failed" };
        anyhow::bail!("{}", last_line(t, "magnitude failed"));
    }
    Ok(r.stdout)
}

/// (installed, loaded) from `magnitude models list --json`.
pub fn magnitude_models() -> (Vec<Value>, Vec<Value>) {
    let Ok(text) = magnitude(&["models", "list", "--json"], 15.0) else { return (vec![], vec![]) };
    let Ok(data) = serde_json::from_str::<Value>(&text) else { return (vec![], vec![]) };
    let (mut inst, mut loaded) = (Vec::new(), Vec::new());
    for m in data.arr("models") {
        let pres = m.g("presentation");
        let acq = m.g("acquisitionState");
        let serving = m.g("servingState");
        let meta = serving.g("metadata");
        let assess = serving.g("assessment");
        let resid = acq.g("residencyState").s("_tag").to_string();
        let size = if m.t("storageBytes") { m.g("storageBytes").clone() } else if meta.t("storageBytes") { meta.g("storageBytes").clone() } else { Value::from(0) };
        let origin = m.g("origin");
        let src = if origin.s("_tag") == "Found" { origin.g("source").s("_tag").to_string() } else { "Magnitude".into() };
        let fit = assess.s("_tag").to_string();
        let note = if fit == "DoesNotFit" { format!("Doesn't fit: needs {} more", human_bytes(assess.f("deficitBytes"))) } else { String::new() };
        let served = assess.g("served").g("contextLength");
        let ctx = if truthy(served) { served.clone() } else if meta.has("maximumContextLength") { meta.g("maximumContextLength").clone() } else { Value::from(0) };
        let name = if pres.t("displayName") { pres.s("displayName") } else { m.s("modelId") };
        let item = json!({
            "id": m.s("modelId"), "name": name,
            "quant": pres.s("variantLabel"), "size": size, "sizeText": human_bytes(num_f(&size)),
            "arch": meta.s("architecture"), "context": ctx,
            "maxContext": if meta.has("maximumContextLength") { meta.g("maximumContextLength").clone() } else { Value::from(0) },
            "fits": fit, "note": note,
            "found": src != "Magnitude", "residency": resid,
            "vision": serving.g("capabilities").t("vision"),
        });
        if ["Loaded", "Loading", "Resident", "Active", "Serving"].contains(&resid.as_str()) { loaded.push(item.clone()); }
        inst.push(item);
    }
    (inst, loaded)
}

// --- persistent model memory (load times, last use) ------------------------------------------

pub struct Memory {
    pub data: Value,
    pub dirty: bool,
    pub saved: f64,
}

impl Memory {
    pub fn load() -> Memory {
        let mut data = read_json(state_file()).filter(|v| v.is_object()).unwrap_or_else(obj);
        if !data.get("models").is_some_and(|m| m.is_object()) { set(&mut data, "models", obj()); }
        Memory { data, dirty: false, saved: 0.0 }
    }

    pub fn models(&self) -> &Map<String, Value> { self.data["models"].as_object().unwrap() }

    pub fn get(&mut self, key: &str) -> &mut Value {
        self.data["models"].as_object_mut().unwrap().entry(key.to_string()).or_insert_with(obj)
    }

    /// A copy of a key's record ({} when new; created like Python's get()).
    pub fn peek(&mut self, key: &str) -> Value { self.get(key).clone() }

    pub fn note(&mut self, key: &str, kv: &[(&str, Value)]) {
        let m = self.get(key);
        let mut changed = false;
        for (k, v) in kv {
            if m.get(*k) != Some(v) { set(m, k, v.clone()); changed = true; }
        }
        if changed { self.dirty = true; }
    }

    pub fn save(&mut self, force: bool) {
        if !self.dirty || (!force && now() - self.saved < 15.0) { return; }
        let f = state_file();
        let _ = std::fs::create_dir_all(dirname(&f));
        let tmp = format!("{f}.tmp");
        if std::fs::write(&tmp, dumps(&self.data, &PY)).is_ok() && std::fs::rename(&tmp, &f).is_ok() {
            self.dirty = false;
            self.saved = now();
        }
    }
}

// --- catalog ---------------------------------------------------------------------------------

/// hearth's picks per category: well known models that run locally. Sizes
/// are fetched (Ollama registry, Hugging Face API) when the list is shown.
pub static PICKS: LazyLock<Vec<Value>> = LazyLock::new(|| {
    let p = |c: &str, pr: &str, r: &str, d: &str| json!({"category": c, "provider": pr, "ref": r, "desc": d});
    vec![
        // Language (Ollama)
        p("llm", "ollama", "qwen3.5:4b", "Small, fast assistant with tools and vision"),
        p("llm", "ollama", "qwen3.5:9b", "Stronger all-rounder, still quick"),
        p("llm", "ollama", "qwen4:35b-a3b", "Big mixture-of-experts model, near-frontier quality at small-model speed"),
        p("llm", "ollama", "gemma3:12b", "Google's open model, good writing"),
        p("llm", "ollama", "llama3.2:3b", "Tiny and fast for simple tasks"),
        p("llm", "ollama", "qwen2.5-coder:14b", "Code completion and edits"),
        // Embeddings
        p("embedding", "ollama", "nomic-embed-text", "Text search embeddings"),
        p("embedding", "ollama", "mxbai-embed-large", "Higher quality text embeddings"),
        p("embedding", "hf", "BAAI/bge-m3", "Multilingual embeddings for search"),
        // Speech to text
        p("stt", "hf", "Systran/faster-whisper-large-v3", "Whisper large-v3 for faster-whisper"),
        p("stt", "hf", "mobiuslabsgmbh/faster-whisper-large-v3-turbo", "Whisper turbo: nearly as good, much faster"),
        p("stt", "hf", "nvidia/parakeet-tdt-0.6b-v2", "Very fast English transcription"),
        // Text to speech
        p("tts", "hf", "hexgrad/Kokoro-82M", "Tiny, natural voices"),
        p("tts", "hf", "ResembleAI/chatterbox", "Expressive voices, voice cloning"),
        p("tts", "hf", "Qwen/Qwen3-TTS-12Hz-1.7B-CustomVoice", "Multilingual voices"),
        p("tts", "hf", "microsoft/VibeVoice-1.5B", "Long multi-speaker speech"),
        // Image
        p("image", "hf", "Tongyi-MAI/Z-Image-Turbo", "Fast, high quality images"),
        p("image", "hf", "black-forest-labs/FLUX.1-schnell", "FLUX in a few steps"),
        p("image", "hf", "stabilityai/stable-diffusion-xl-base-1.0", "SDXL, huge ecosystem of add-ons"),
        // Video
        p("video", "hf", "Wan-AI/Wan2.1-T2V-1.3B-Diffusers", "Small text-to-video model"),
        p("video", "hf", "Lightricks/LTX-Video", "Fast video generation"),
        // Audio & music
        p("audio", "hf", "facebook/musicgen-small", "Music from a description"),
        p("audio", "hf", "stabilityai/stable-audio-open-1.0", "Sound effects and loops"),
        // Vision
        p("vision", "hf", "ZhengPeng7/BiRefNet", "Background removal"),
        p("vision", "hf", "facebook/sam2.1-hiera-large", "Segment anything in images"),
    ]
});

/// Hugging Face pipeline tags searched for each category.
fn category_tags(c: &str) -> &'static [&'static str] {
    match c {
        "llm" => &["text-generation", "image-text-to-text"], "embedding" => &["feature-extraction", "sentence-similarity"],
        "stt" => &["automatic-speech-recognition"], "tts" => &["text-to-speech"], "image" => &["text-to-image"],
        "video" => &["text-to-video", "image-to-video"], "audio" => &["text-to-audio"],
        "vision" => &["image-segmentation", "object-detection", "depth-estimation"], _ => &[],
    }
}

pub fn http_json(url: &str, timeout: f64) -> anyhow::Result<Value> {
    let mut h: Vec<(&str, String)> = vec![("Accept", "application/json".into())];
    if url.starts_with("https://huggingface.co/") {
        if let Some(t) = hf_token() { h.push(("Authorization", format!("Bearer {t}"))); }
    }
    let hr: Vec<(&str, &str)> = h.iter().map(|(k, v)| (*k, v.as_str())).collect();
    let raw = request("GET", url, None, &hr, Some(timeout))?;
    let t = String::from_utf8_lossy(&raw);
    Ok(serde_json::from_str(if t.is_empty() { "null" } else { &t })?)
}

/// The user's Hugging Face token (HF_TOKEN, else `hf auth login`'s file),
/// for gated models.
pub fn hf_token() -> Option<String> {
    if let Some(t) = hearth_common::env("HF_TOKEN") { return Some(t); }
    let f = hearth_common::env("HF_TOKEN_PATH").unwrap_or_else(|| format!("{}/token", hf_home()));
    let t = read(f).trim().to_string();
    if t.is_empty() { None } else { Some(t) }
}

pub fn ollama_size(r: &str) -> anyhow::Result<i64> {
    let (name, tag) = r.split_once(':').unwrap_or((r, ""));
    let name = if name.contains('/') { name.to_string() } else { format!("library/{name}") };
    let url = format!("https://registry.ollama.ai/v2/{name}/manifests/{}", if tag.is_empty() { "latest" } else { tag });
    let raw = request("GET", &url, None, &[("Accept", "application/vnd.docker.distribution.manifest.v2+json")], Some(10.0))?;
    let man: Value = serde_json::from_slice(&raw)?;
    Ok(man.arr("layers").iter().map(|l| l.i("size")).sum())
}

pub fn hf_info(repo: &str) -> anyhow::Result<Value> {
    let d = http_json(&format!("https://huggingface.co/api/models/{}?blobs=true", quote(repo, "/")), 10.0)?;
    let size: i64 = d.arr("siblings").iter().map(|s| s.i("size")).sum();
    Ok(json!({"size": size, "gated": d.t("gated"), "tag": d.s("pipeline_tag"),
              "downloads": d.g("downloads").clone().as_i64().unwrap_or(0), "likes": d.g("likes").as_i64().unwrap_or(0)}))
}

/// Sizes of the picks, cached a week.
pub fn catalog_sizes() -> Map<String, Value> {
    let cache = read_json(catalog_cache()).unwrap_or_else(obj);
    let fresh = now() - cache.f("time") < 7.0 * 86400.0;
    if fresh && cache.t("sizes") {
        return cache["sizes"].as_object().cloned().unwrap_or_default();
    }
    let mut sizes = cache.g("sizes").as_object().cloned().unwrap_or_default();
    for p in PICKS.iter() {
        let k = format!("{}:{}", p.s("provider"), p.s("ref"));
        let got = if p.s("provider") == "ollama" { ollama_size(p.s("ref")).map(|s| json!({"size": s})) } else { hf_info(p.s("ref")) };
        if let Ok(v) = got { sizes.insert(k, v); }
    }
    let f = catalog_cache();
    let _ = std::fs::create_dir_all(dirname(&f));
    let _ = std::fs::write(&f, dumps(&json!({"time": fl(now()), "sizes": sizes}), &PY));
    sizes
}

pub fn hf_search(query: &str, category: &str, limit: usize) -> Vec<Value> {
    let tags: Vec<&str> = { let t = category_tags(category); if t.is_empty() { vec![""] } else { t.to_vec() } };
    let mut out: Vec<Value> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let lim = limit.to_string();
    for tag in tags {
        let mut q = vec![("sort", "downloads"), ("direction", "-1"), ("limit", lim.as_str()), ("full", "false")];
        if !query.is_empty() { q.push(("search", query)); }
        if !tag.is_empty() { q.push(("pipeline_tag", tag)); }
        let Ok(res) = http_json(&format!("https://huggingface.co/api/models?{}", urlencode(&q)), 10.0) else { continue };
        for m in res.as_array().cloned().unwrap_or_default() {
            let rid = if m.t("id") { m.s("id").to_string() } else { m.s("modelId").to_string() };
            if rid.is_empty() || !seen.insert(rid.clone()) { continue; }
            let ptag = if m.t("pipeline_tag") { m.s("pipeline_tag") } else { tag };
            let (fam, name) = match rid.split_once('/') { Some((a, b)) => (a.to_string(), b.to_string()), None => (rid.clone(), rid.clone()) };
            out.push(json!({"provider": "hf", "ref": rid, "name": name, "family": fam,
                            "category": classify(&rid, ptag, "", if category.is_empty() { "other" } else { category }),
                            "downloads": m.g("downloads").as_i64().unwrap_or(0), "likes": m.g("likes").as_i64().unwrap_or(0), "desc": "",
                            "gguf": m.arr("tags").iter().any(|t| t.as_str() == Some("gguf"))}));
        }
    }
    out.sort_by_key(|m| -m.i("downloads"));
    out.truncate(limit);
    out
}

/// Move to the trash (the freedesktop trash, in process), never delete outright.
pub fn trash(paths: &[String]) -> anyhow::Result<()> {
    for p in paths {
        hearth_common::desktop::trash(p).map_err(|e| anyhow::anyhow!(e))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn categories() {
        assert_eq!(classify("Systran/faster-whisper-large-v3", "", "", "other"), "stt");
        assert_eq!(classify("hexgrad/Kokoro-82M", "", "", "other"), "tts");
        assert_eq!(classify("x", "text-to-image", "", "other"), "image");
        assert_eq!(classify("Qwen3-8B-Q4_K_M", "", "", "llm"), "llm");
        assert_eq!(classify("nomic-embed-text", "", "", "llm"), "embedding");
        assert_eq!(classify("foo", "", "Qwen3ForCausalLM", "other"), "llm");
        assert_eq!(classify("foo", "", "clip", "other"), "vision");
        assert_eq!(classify("Wan-AI/Wan2.1-T2V", "", "", "other"), "video");
    }

    #[test]
    fn gguf_reads_metadata() {
        let dir = std::env::temp_dir().join(format!("hearth-ai-gguf-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("m-Q4_K_M.gguf");
        let mut b: Vec<u8> = b"GGUF".to_vec();
        b.extend(3u32.to_le_bytes());
        b.extend(0u64.to_le_bytes());
        b.extend(4u64.to_le_bytes());
        let s = |b: &mut Vec<u8>, x: &str| { b.extend((x.len() as u64).to_le_bytes()); b.extend(x.as_bytes()); };
        s(&mut b, "general.architecture"); b.extend(8u32.to_le_bytes()); s(&mut b, "qwen3");
        // Small string array (like general.tags) must be skipped rather than stopping before context_length.
        s(&mut b, "general.tags"); b.extend(9u32.to_le_bytes()); b.extend(8u32.to_le_bytes()); b.extend(1u64.to_le_bytes()); s(&mut b, "code");
        s(&mut b, "qwen3.context_length"); b.extend(4u32.to_le_bytes()); b.extend(40960u32.to_le_bytes());
        s(&mut b, "tokenizer.ggml.model"); b.extend(8u32.to_le_bytes()); s(&mut b, "gpt2");
        std::fs::write(&p, &b).unwrap();
        let m = gguf_meta(p.to_str().unwrap());
        assert_eq!(m["general.architecture"], "qwen3");
        assert_eq!(m["qwen3.context_length"], 40960);
        let items = scan_gguf(&[dir.to_string_lossy().into_owned()], "Folder");
        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["quant"], "Q4_K_M");
        assert_eq!(items[0]["context"], 40960);
        assert_eq!(items[0]["category"], "llm");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn service_paths() {
        let svc = Svc { body: "model_dir=\"${INK_MODEL_DIR:-~/m}\"\nmodel_file=\"${INK_MODEL_FILE:-x.gguf}\"\n".into(), ..Default::default() };
        assert_eq!(service_model_path(&svc), format!("{}/m/x.gguf", home()));
        let svc = Svc { body: "exec llama-server -m /a/b.gguf --port 9".into(), ..Default::default() };
        assert_eq!(service_model_path(&svc), "/a/b.gguf");
    }
}
