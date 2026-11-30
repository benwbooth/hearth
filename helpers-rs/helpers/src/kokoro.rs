//! hearth-kokoro: Kokoro text to speech for hearth-voice (Kokoro-82M, hexgrad).
//!
//! Runs on the CPU (onnxruntime, a few threads): faster than real time on a
//! desktop CPU, no graphics memory, so it never competes with the language
//! model and Whisper for VRAM. Stays running so the model loads once; each
//! reply is spoken sentence by sentence, so the first words play while the
//! rest is still being made ("start" comes with the first sound).
//!
//! The model is Kokoro-82M v1.0 as ONNX (onnx-community/Kokoro-82M-v1.0-ONNX,
//! fetched into the Hugging Face cache on first use, like huggingface_hub
//! does), the pronunciation comes from espeak-ng (IPA, mapped to Kokoro's
//! phonemes the way misaki's espeak fallback does). onnxruntime is loaded
//! at run time: $ORT_DYLIB_PATH, else the path the build was given
//! (HEARTH_ONNXRUNTIME at compile time), else libonnxruntime.so.
//!
//! Started by hearth-voice. JSON lines:
//!
//!   stdin  {"text": "...", "voice": "af_heart", "speed": 1.0}   speak (stops anything playing)
//!          {"cmd": "stop"}                                      stop speaking
//!   stdout {"type": "ready"}  {"type": "start"}  {"type": "done"}  {"type": "error", "message": "..."}
//!
//! Tests: `hearth-kokoro --wav OUT.wav [--voice V] [--speed S] TEXT` writes
//! the speech to a file instead of playing it.
//! HEARTH_KOKORO_THREADS (6), HEARTH_KOKORO_MODEL (onnx file name in the
//! repo's onnx/ folder, "model" = full precision), HF_HUB_CACHE / HF_HOME /
//! HF_HUB_OFFLINE as in huggingface_hub.

use hearth_common::{emit, json, Value};
use regex::Regex;
use std::io::{BufRead, Read, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{mpsc, Arc, LazyLock, Mutex};
use std::time::Duration;

const RATE: u32 = 24000;
const REPO: &str = "onnx-community/Kokoro-82M-v1.0-ONNX";
/// Phoneme tokens per model call (512 with the padding at both ends).
const MAX_TOKENS: usize = 510;

/// Kokoro-82M v1.0's phoneme vocabulary (its config.json / tokenizer.json).
const VOCAB: &[(char, i64)] = &[
    (';', 1), (':', 2), (',', 3), ('.', 4), ('!', 5), ('?', 6), ('—', 9), ('…', 10), ('"', 11), ('(', 12),
    (')', 13), ('“', 14), ('”', 15), (' ', 16), ('\u{303}', 17), ('ʣ', 18), ('ʥ', 19), ('ʦ', 20), ('ʨ', 21),
    ('ᵝ', 22), ('ꭧ', 23), ('A', 24), ('I', 25), ('O', 31), ('Q', 33), ('S', 35), ('T', 36), ('W', 39),
    ('Y', 41), ('ᵊ', 42), ('a', 43), ('b', 44), ('c', 45), ('d', 46), ('e', 47), ('f', 48), ('h', 50),
    ('i', 51), ('j', 52), ('k', 53), ('l', 54), ('m', 55), ('n', 56), ('o', 57), ('p', 58), ('q', 59),
    ('r', 60), ('s', 61), ('t', 62), ('u', 63), ('v', 64), ('w', 65), ('x', 66), ('y', 67), ('z', 68),
    ('ɑ', 69), ('ɐ', 70), ('ɒ', 71), ('æ', 72), ('β', 75), ('ɔ', 76), ('ɕ', 77), ('ç', 78), ('ɖ', 80),
    ('ð', 81), ('ʤ', 82), ('ə', 83), ('ɚ', 85), ('ɛ', 86), ('ɜ', 87), ('ɟ', 90), ('ɡ', 92), ('ɥ', 99),
    ('ɨ', 101), ('ɪ', 102), ('ʝ', 103), ('ɯ', 110), ('ɰ', 111), ('ŋ', 112), ('ɳ', 113), ('ɲ', 114),
    ('ɴ', 115), ('ø', 116), ('ɸ', 118), ('θ', 119), ('œ', 120), ('ɹ', 123), ('ɾ', 125), ('ɻ', 126),
    ('ʁ', 128), ('ɽ', 129), ('ʂ', 130), ('ʃ', 131), ('ʈ', 132), ('ʧ', 133), ('ʊ', 135), ('ʋ', 136),
    ('ʌ', 138), ('ɣ', 139), ('ɤ', 140), ('χ', 142), ('ʎ', 143), ('ʒ', 147), ('ʔ', 148), ('ˈ', 156),
    ('ˌ', 157), ('ː', 158), ('ʰ', 162), ('ʲ', 164), ('↓', 169), ('→', 171), ('↗', 172), ('↘', 173),
    ('ᵻ', 177),
];

fn token(c: char) -> Option<i64> { VOCAB.iter().find(|(v, _)| *v == c).map(|(_, id)| *id) }

// --- text -> phonemes ----------------------------------------------------------

/// Where text is cut into pieces that are made and played one after another:
/// after a sentence's end (., !, ?, …, : or ; followed by a space) and at
/// line breaks. (Python's `(?<=[.!?…:;])["')\]]*\s+|\n+`; the regex crate
/// has no lookbehind.)
fn split_sentences(text: &str) -> Vec<String> {
    static AFTER_END: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"^["')\]]*\s+"#).unwrap());
    static NEWLINES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\n+").unwrap());
    let mut out = Vec::new();
    let mut start = 0;
    let mut prev: Option<char> = None;
    let mut i = 0;
    while i < text.len() {
        let rest = &text[i..];
        let m = prev.filter(|c| ".!?…:;".contains(*c)).and_then(|_| AFTER_END.find(rest))
            .or_else(|| NEWLINES.find(rest));
        if let Some(m) = m.filter(|m| m.end() > 0) {
            out.push(text[start..i].to_string());
            i += m.end();
            start = i;
            prev = text[..i].chars().next_back();
            continue;
        }
        let c = rest.chars().next().unwrap();
        prev = Some(c);
        i += c.len_utf8();
    }
    out.push(text[start..].to_string());
    out.into_iter().filter(|s| !s.trim().is_empty()).collect()
}

/// espeak-ng's voice for a Kokoro voice's language (its first letter).
fn espeak_lang(voice: &str) -> &'static str {
    match voice.chars().next() {
        Some('b') => "en-gb",
        Some('e') => "es",
        Some('f') => "fr-fr",
        Some('h') => "hi",
        Some('i') => "it",
        Some('j') => "ja",
        Some('p') => "pt-br",
        Some('z') => "cmn",
        _ => "en-us",
    }
}

const PUNCT: &str = ";:,.!?—…\"()“”";

/// Text split at punctuation (kept, it shapes Kokoro's pauses and tone):
/// (words, punctuation after them). A "." or "," between two letters or
/// digits (3.5, 1,000, e.g) stays inside the words.
fn split_punct(text: &str) -> Vec<(String, String)> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let (mut words, mut punct) = (String::new(), String::new());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if PUNCT.contains(c) {
            let inside = i > 0 && chars[i - 1].is_alphanumeric()
                && chars.get(i + 1).is_some_and(|n| n.is_alphanumeric()) && ".,:".contains(c);
            if !inside {
                // A run of punctuation (and the spaces between it).
                let mut j = i;
                while j < chars.len() && (PUNCT.contains(chars[j]) || chars[j].is_whitespace()) {
                    if !chars[j].is_whitespace() { punct.push(chars[j]); }
                    j += 1;
                }
                let spaced = j > i && chars[j - 1].is_whitespace();
                if spaced && j < chars.len() { punct.push(' '); }
                out.push((std::mem::take(&mut words), std::mem::take(&mut punct)));
                i = j;
                continue;
            }
        }
        words.push(c);
        i += 1;
    }
    if !words.trim().is_empty() || !punct.is_empty() { out.push((words, punct)); }
    out
}

/// espeak-ng's IPA for some words (no punctuation): one line, ties as "^".
fn espeak(words: &str, lang: &str) -> anyhow::Result<String> {
    let out = hearth_common::run_timeout(
        Command::new(espeak_bin()).args(["-q", "--ipa", "--tie=^", "-v", lang, "--"]).arg(words),
        Duration::from_secs(10));
    match out {
        Ok(o) => Ok(String::from_utf8_lossy(&o).split_whitespace().collect::<Vec<_>>().join(" ")),
        Err(hearth_common::RunError::Spawn(e)) => anyhow::bail!("espeak-ng: {e}"),
        Err(hearth_common::RunError::Timeout) => anyhow::bail!("espeak-ng took too long"),
    }
}

fn espeak_bin() -> String { hearth_common::env("HEARTH_ESPEAK").unwrap_or_else(|| "espeak-ng".into()) }

/// espeak's IPA -> Kokoro's phonemes (misaki's EspeakFallback: E2M, then
/// the American or British fixes).
fn espeak_to_kokoro(ps: &str, lang: &str) -> String {
    static E2M: &[(&str, &str)] = &[
        // Longest first, like misaki's sorted table.
        ("ʔˌn\u{329}", "tᵊn"), ("ʔn\u{329}", "tᵊn"),
        ("a^ɪ", "I"), ("a^ʊ", "W"), ("d^ʒ", "ʤ"), ("e^ɪ", "A"), ("t^ʃ", "ʧ"), ("ɔ^ɪ", "Y"), ("ə^l", "ᵊl"),
        ("ʔn", "tᵊn"), ("ʲo", "jo"), ("ʲə", "jə"),
        ("ʔ", "t"), ("e", "A"), ("ʲ", ""), ("ɚ", "əɹ"), ("r", "ɹ"), ("x", "k"), ("ç", "k"), ("ɐ", "ə"),
        ("ɬ", "l"), ("\u{303}", ""),
    ];
    static SYLLABIC: LazyLock<Regex> = LazyLock::new(|| Regex::new("(\\S)\u{329}").unwrap());
    let english = lang.starts_with("en");
    let mut ps = ps.to_string();
    if english {
        for (old, new) in E2M { ps = ps.replace(old, new); }
        ps = SYLLABIC.replace_all(&ps, "ᵊ$1").replace('\u{329}', "");
        if lang == "en-gb" {
            ps = ps.replace("e^ə", "ɛː").replace("iə", "ɪə").replace("ə^ʊ", "Q");
        } else {
            ps = ps.replace("o^ʊ", "O").replace("ɜːɹ", "ɜɹ").replace("ɜː", "ɜɹ").replace("ɪə", "iə").replace('ː', "");
        }
    }
    ps.replace('^', "")
}

/// A piece of text as Kokoro's phonemes.
fn phonemize(text: &str, lang: &str) -> anyhow::Result<String> {
    let mut out = String::new();
    for (words, punct) in split_punct(text) {
        if !words.trim().is_empty() {
            if !out.is_empty() && !out.ends_with(' ') { out.push(' '); }
            out.push_str(&espeak_to_kokoro(&espeak(words.trim(), lang)?, lang));
        }
        out.push_str(&punct);
    }
    Ok(out.chars().filter(|c| token(*c).is_some()).collect::<String>().trim().to_string())
}

/// Phonemes cut into pieces the model takes in one go (at spaces, else anywhere).
fn chunk_phonemes(ps: &str) -> Vec<String> {
    let chars: Vec<char> = ps.chars().collect();
    let mut out = Vec::new();
    let mut start = 0;
    while chars.len() - start > MAX_TOKENS {
        let end = start + MAX_TOKENS;
        let cut = (start + 1..end).rev().find(|&i| chars[i] == ' ').unwrap_or(end);
        out.push(chars[start..cut].iter().collect::<String>().trim().to_string());
        start = cut;
    }
    out.push(chars[start..].iter().collect::<String>().trim().to_string());
    out.into_iter().filter(|s| !s.is_empty()).collect()
}

// --- the Hugging Face cache ------------------------------------------------------

/// huggingface_hub's cache folder.
fn hf_cache() -> PathBuf {
    if let Some(c) = hearth_common::env("HF_HUB_CACHE") { return c.into(); }
    if let Some(h) = hearth_common::env("HF_HOME") { return PathBuf::from(h).join("hub"); }
    hearth_common::cache_home().join("huggingface/hub")
}

/// A file of a Hugging Face model repo, from the cache or downloaded into
/// it (blobs/<etag>, snapshots/<commit>/<file> -> blob, refs/main), the way
/// hf_hub_download lays it out, so other tools find it too.
pub fn hf_file(repo: &str, file: &str) -> anyhow::Result<PathBuf> {
    let root = hf_cache().join(format!("models--{}", repo.replace('/', "--")));
    if let Ok(commit) = std::fs::read_to_string(root.join("refs/main")) {
        let p = root.join("snapshots").join(commit.trim()).join(file);
        if p.exists() { return Ok(p); }
    }
    if hearth_common::env_flag("HF_HUB_OFFLINE") {
        anyhow::bail!("{repo}/{file} isn't downloaded (HF_HUB_OFFLINE)");
    }
    let url = format!("https://huggingface.co/{repo}/resolve/main/{file}");
    // The redirect's headers name the commit and the file's hash.
    let head: ureq::Agent = ureq::Agent::config_builder()
        .max_redirects(0).http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(30))).build().into();
    let r = head.head(&url).header("User-Agent", "hearth-kokoro").call()?;
    let header = |n: &str| r.headers().get(n).and_then(|v| v.to_str().ok()).map(|s| s.trim_matches('"').to_string());
    if !(r.status().is_success() || r.status().is_redirection()) {
        anyhow::bail!("{url}: HTTP {}", r.status());
    }
    let commit = header("x-repo-commit").ok_or_else(|| anyhow::anyhow!("{url}: no commit in the answer"))?;
    let etag = header("x-linked-etag").or_else(|| header("etag"))
        .ok_or_else(|| anyhow::anyhow!("{url}: no etag in the answer"))?;
    let blob = root.join("blobs").join(&etag);
    if !blob.exists() {
        std::fs::create_dir_all(root.join("blobs"))?;
        let get: ureq::Agent = ureq::Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(30))).build().into();
        let mut resp = get.get(&url).header("User-Agent", "hearth-kokoro").call()?;
        let tmp = root.join("blobs").join(format!("{etag}.incomplete"));
        let mut f = std::fs::File::create(&tmp)?;
        std::io::copy(&mut resp.body_mut().as_reader(), &mut f)?;
        f.sync_all()?;
        std::fs::rename(&tmp, &blob)?;
    }
    let snap = root.join("snapshots").join(&commit).join(file);
    std::fs::create_dir_all(snap.parent().unwrap())?;
    let depth = file.matches('/').count() + 2;
    let rel = PathBuf::from("../".repeat(depth)).join("blobs").join(&etag);
    let _ = std::fs::remove_file(&snap);
    std::os::unix::fs::symlink(&rel, &snap)?;
    std::fs::create_dir_all(root.join("refs"))?;
    std::fs::write(root.join("refs/main"), &commit)?;
    Ok(snap)
}

// --- the model -----------------------------------------------------------------

struct Kokoro {
    session: ort::session::Session,
    voices: std::collections::HashMap<String, Vec<f32>>,
    _env: ort::environment::Environment,
}

fn ort_library() -> String {
    hearth_common::env("ORT_DYLIB_PATH")
        .or_else(|| option_env!("HEARTH_ONNXRUNTIME").map(String::from))
        .unwrap_or_else(|| "libonnxruntime.so".into())
}

impl Kokoro {
    fn load() -> anyhow::Result<Kokoro> {
        let name = hearth_common::env("HEARTH_KOKORO_MODEL").unwrap_or_else(|| "model".into());
        let model = hf_file(REPO, &format!("onnx/{name}.onnx"))?;
        let env = ort::init_from(ort_library())
            .map_err(|e| anyhow::anyhow!("onnxruntime ({}): {e}", ort_library()))?
            .with_name("hearth-kokoro").build()?;
        let threads = hearth_common::env("HEARTH_KOKORO_THREADS").and_then(|s| s.parse().ok()).unwrap_or(6);
        let session = ort::session::Session::builder(&env)?
            .with_intra_threads(threads).map_err(|e| anyhow::anyhow!("{e}"))?
            .commit_from_file(&model)?;
        Ok(Kokoro { session, voices: Default::default(), _env: env })
    }

    /// A voice's style vectors (510 x 256: one per phoneme count).
    fn voice(&mut self, voice: &str) -> anyhow::Result<&[f32]> {
        if !self.voices.contains_key(voice) {
            if voice.is_empty() || !voice.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                anyhow::bail!("unknown voice {voice:?}");
            }
            let path = hf_file(REPO, &format!("voices/{voice}.bin"))?;
            let bytes = std::fs::read(path)?;
            let v: Vec<f32> = bytes.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
            if v.len() < 256 || v.len() % 256 != 0 { anyhow::bail!("voice {voice} is damaged"); }
            self.voices.insert(voice.to_string(), v);
        }
        Ok(&self.voices[voice])
    }

    /// One piece of phonemes -> samples (24 kHz mono float).
    fn synth(&mut self, ps: &str, voice: &str, speed: f32) -> anyhow::Result<Vec<f32>> {
        let mut ids: Vec<i64> = vec![0];
        ids.extend(ps.chars().filter_map(token));
        ids.push(0);
        let n = ids.len() - 2;
        let pack = self.voice(voice)?;
        // The style for this length (Kokoro's pipeline: pack[len(ps) - 1]).
        let rows = pack.len() / 256;
        let row = n.saturating_sub(1).min(rows - 1);
        let style = pack[row * 256..(row + 1) * 256].to_vec();
        let ids_t = ort::value::Tensor::from_array(([1usize, ids.len()], ids))?;
        let style_t = ort::value::Tensor::from_array(([1usize, 256], style))?;
        let speed_t = ort::value::Tensor::from_array(([1usize], vec![speed]))?;
        let out = self.session.run(ort::inputs![
            "input_ids" => ids_t, "style" => style_t, "speed" => speed_t,
        ])?;
        let (_, audio) = out[0].try_extract_tensor::<f32>()?;
        Ok(audio.to_vec())
    }

    /// Text -> the pieces of audio, one at a time (f returns false to stop).
    fn speak(&mut self, text: &str, voice: &str, speed: f32,
             mut f: impl FnMut(Vec<f32>) -> bool) -> anyhow::Result<()> {
        let lang = espeak_lang(voice);
        // Sentence by sentence: the first one plays while the rest is made.
        for sentence in split_sentences(text) {
            let ps = phonemize(&sentence, lang)?;
            for piece in chunk_phonemes(&ps) {
                let audio = self.synth(&piece, voice, speed)?;
                if !f(audio) { return Ok(()); }
            }
        }
        Ok(())
    }
}

fn to_s16(audio: &[f32]) -> Vec<u8> {
    audio.iter().flat_map(|x| (((x.clamp(-1.0, 1.0)) * 32767.0) as i16).to_le_bytes()).collect()
}

fn wav(samples: &[u8]) -> Vec<u8> {
    let mut h = Vec::with_capacity(44 + samples.len());
    let len = samples.len() as u32;
    h.extend_from_slice(b"RIFF");
    h.extend_from_slice(&(36 + len).to_le_bytes());
    h.extend_from_slice(b"WAVEfmt ");
    h.extend_from_slice(&16u32.to_le_bytes());
    h.extend_from_slice(&1u16.to_le_bytes());
    h.extend_from_slice(&1u16.to_le_bytes());
    h.extend_from_slice(&RATE.to_le_bytes());
    h.extend_from_slice(&(RATE * 2).to_le_bytes());
    h.extend_from_slice(&2u16.to_le_bytes());
    h.extend_from_slice(&16u16.to_le_bytes());
    h.extend_from_slice(b"data");
    h.extend_from_slice(&len.to_le_bytes());
    h.extend_from_slice(samples);
    h
}

// --- the service -------------------------------------------------------------------

struct Current {
    generation: u64,
    play: Option<Child>,
}

type Shared = Arc<Mutex<Current>>;

fn lock(s: &Shared) -> std::sync::MutexGuard<'_, Current> { s.lock().unwrap_or_else(|e| e.into_inner()) }

fn emit_py(v: Value) {
    // Python's json.dumps spacing isn't needed: hearth-voice parses the line.
    emit(&v);
}

fn stop(cur: &Shared) {
    let mut c = lock(cur);
    c.generation += 1;
    if let Some(mut p) = c.play.take() {
        let _ = p.kill();
        let _ = p.wait();
    }
}

fn reader(cur: Shared, jobs: mpsc::Sender<(u64, Value)>) {
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        let Ok(req) = serde_json::from_str::<Value>(&line) else { continue };
        if req.get("cmd").and_then(Value::as_str) == Some("stop") {
            stop(&cur);
        } else if req.get("text").and_then(Value::as_str).is_some_and(|t| !t.is_empty()) {
            stop(&cur);
            let generation = lock(&cur).generation;
            let _ = jobs.send((generation, req));
        }
    }
    std::process::exit(0);
}

fn speed_of(req: &Value) -> f32 {
    match req.get("speed") {
        Some(Value::Number(n)) => n.as_f64().filter(|f| *f != 0.0).unwrap_or(1.0) as f32,
        Some(Value::String(s)) => s.trim().parse::<f32>().ok().filter(|f| *f != 0.0).unwrap_or(1.0),
        _ => 1.0,
    }
}

fn play_one(k: &mut Kokoro, cur: &Shared, generation: u64, req: &Value) -> anyhow::Result<()> {
    let text = req["text"].as_str().unwrap_or_default();
    let voice = req.get("voice").and_then(Value::as_str).filter(|s| !s.is_empty()).unwrap_or("af_heart");
    // --raw: without it pw-play takes "-" for a sound file and exits.
    let mut play = Command::new("pw-play")
        .args(["--raw", "--rate", &RATE.to_string(), "--channels", "1", "--format", "s16",
               "--media-role", "Assistant", "-"])
        .stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn()?;
    let mut stdin = play.stdin.take().unwrap();
    let mut stderr = play.stderr.take().unwrap();
    let err_reader = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = stderr.read_to_string(&mut s);
        s
    });
    {
        let mut c = lock(cur);
        if c.generation != generation {
            let _ = play.kill();
            let _ = play.wait();
            return Ok(());
        }
        c.play = Some(play);
    }
    let mut started = false;
    let res = k.speak(text, voice, speed_of(req), |audio| {
        if lock(cur).generation != generation { return false; }
        if !started {
            // "start" = the first sound is about to play.
            started = true;
            emit_py(json!({"type": "start"}));
        }
        stdin.write_all(&to_s16(&audio)).and_then(|_| stdin.flush()).is_ok()
    });
    drop(stdin);
    // Wait for pw-play to finish playing (stop() may kill and reap it).
    let status = loop {
        {
            let mut c = lock(cur);
            if c.generation != generation || c.play.is_none() { break None; }
            match c.play.as_mut().unwrap().try_wait() {
                Ok(Some(st)) => { c.play = None; break Some(st); }
                Ok(None) => {}
                Err(_) => { c.play = None; break None; }
            }
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    res?;
    if let Some(st) = status {
        use std::os::unix::process::ExitStatusExt;
        if !st.success() && st.signal() != Some(9) && lock(cur).generation == generation {
            let err = err_reader.join().unwrap_or_default();
            let last = err.trim().lines().last().unwrap_or("failed").to_string();
            emit_py(json!({"type": "error", "message": format!("pw-play: {last}")}));
        }
    }
    Ok(())
}

fn serve() -> anyhow::Result<i32> {
    let cur: Shared = Arc::new(Mutex::new(Current { generation: 0, play: None }));
    let (tx, rx) = mpsc::channel();
    // Read commands at once (a stop while the model loads counts).
    { let cur = cur.clone(); std::thread::spawn(move || reader(cur, tx)); }
    let mut k = match Kokoro::load().and_then(|mut k| { k.voice("af_heart")?; Ok(k) }) {
        Ok(k) => k,
        Err(e) => {
            eprintln!("hearth-kokoro: {e:#}");
            // A reply already asked for: say why it won't come.
            if rx.recv_timeout(Duration::from_millis(100)).is_ok() {
                emit_py(json!({"type": "error", "message": format!("{e:#}")}));
            }
            return Ok(1);
        }
    };
    emit_py(json!({"type": "ready"}));
    while let Ok((generation, req)) = rx.recv() {
        if let Err(e) = play_one(&mut k, &cur, generation, &req) {
            emit_py(json!({"type": "error", "message": format!("{e:#}")}));
        }
        let latest = {
            let mut c = lock(&cur);
            let latest = c.generation == generation;
            if latest { c.play = None; }
            latest
        };
        if latest { emit_py(json!({"type": "done"})); }
    }
    Ok(0)
}

fn to_wav(args: &[String]) -> anyhow::Result<i32> {
    let mut out = None;
    let mut voice = "af_heart".to_string();
    let mut speed = 1.0f32;
    let mut text = Vec::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--wav" => out = it.next().cloned(),
            "--voice" => voice = it.next().cloned().unwrap_or(voice),
            "--speed" => speed = it.next().and_then(|s| s.parse().ok()).unwrap_or(1.0),
            _ => text.push(a.clone()),
        }
    }
    let out = out.ok_or_else(|| anyhow::anyhow!("usage: hearth-kokoro --wav OUT.wav [--voice V] [--speed S] TEXT"))?;
    let mut k = Kokoro::load()?;
    let mut pcm = Vec::new();
    k.speak(&text.join(" "), &voice, speed, |a| { pcm.extend(to_s16(&a)); true })?;
    std::fs::write(&out, wav(&pcm))?;
    eprintln!("{out}: {:.2} s", pcm.len() as f64 / 2.0 / RATE as f64);
    Ok(0)
}

pub fn main(args: Vec<String>) -> anyhow::Result<i32> {
    if args.iter().any(|a| a == "--wav") { return to_wav(&args[1..]); }
    if args.iter().any(|a| a == "--phonemes") {
        // Debugging: what Kokoro is told to say.
        let text: Vec<&str> = args[1..].iter().filter(|a| *a != "--phonemes").map(String::as_str).collect();
        for s in split_sentences(&text.join(" ")) { println!("{}", phonemize(&s, "en-us")?); }
        return Ok(0);
    }
    serve()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sentences() {
        assert_eq!(split_sentences("Hi there. How are you?\nFine; thanks! (Really.) Ok"),
                   vec!["Hi there.", "How are you?", "Fine;", "thanks!", "(Really.", "Ok"]);
        assert_eq!(split_sentences("It costs 3.5 dollars."), vec!["It costs 3.5 dollars."]);
        assert_eq!(split_sentences("\n\n"), Vec::<String>::new());
    }

    #[test]
    fn punctuation() {
        assert_eq!(split_punct("Hello there, my friend."),
                   vec![("Hello there".into(), ", ".into()), ("my friend".into(), ".".into())]);
        assert_eq!(split_punct("Pi is 3.14, roughly"),
                   vec![("Pi is 3.14".into(), ", ".into()), ("roughly".into(), "".into())]);
    }

    #[test]
    fn espeak_mapping() {
        assert_eq!(espeak_to_kokoro("həlˈo^ʊ ðˈɛ^ɹ", "en-us"), "həlˈO ðˈɛɹ");
        assert_eq!(espeak_to_kokoro("ma^ɪ fɹˈɛnd tədˈe^ɪ", "en-us"), "mI fɹˈɛnd tədˈA");
        assert_eq!(espeak_to_kokoro("t^ʃˈɜːt^ʃ d^ʒˈʌd^ʒ wˈɔːɾɚ", "en-us"), "ʧˈɜɹʧ ʤˈʌʤ wˈɔɾəɹ");
        assert_eq!(espeak_to_kokoro("bˈʌʔn̩ lˈɪɾə^l", "en-us"), "bˈʌtᵊn lˈɪɾᵊl");
        assert_eq!(espeak_to_kokoro("ɡˌə^ʊ hˈə^ʊm", "en-gb"), "ɡˌQ hˈQm");
    }

    #[test]
    fn chunks() {
        let long = "ab ".repeat(400);
        let c = chunk_phonemes(&long);
        assert!(c.len() == 3 && c.iter().all(|p| p.chars().count() <= MAX_TOKENS));
        assert_eq!(chunk_phonemes("  "), Vec::<String>::new());
    }

    #[test]
    fn wav_header() {
        let w = wav(&[0, 0, 1, 0]);
        assert_eq!(&w[..4], b"RIFF");
        assert_eq!(w.len(), 48);
        assert_eq!(u32::from_le_bytes([w[40], w[41], w[42], w[43]]), 4);
    }
}
