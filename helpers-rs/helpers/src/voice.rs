//! hearth-voice: hearth's voice input and spoken replies
//! (shell/services/Voice.qml, README "Voice assistant").
//!
//! Listening: the microphone (pw-record, 16 kHz mono float) streams to the
//! WhisperLive server whisper-typer already runs (ws://127.0.0.1:9090 by
//! default), which transcribes on the GPU. Listening ends by itself after a
//! second of quiet once you've spoken (or press the shortcut again); nothing
//! is recorded while idle, and there is no wake word.
//!
//! Replies: Kokoro (hearth-kokoro) or Piper (local neural text to speech)
//! when Settings > Voice > Speak replies is on.
//!
//!   stdin  {"cmd": "listen", "follow": bool} {"cmd": "stop"} {"cmd": "cancel"}
//!          {"cmd": "speak", "text": "..."} {"cmd": "hush"}   (Kokoro or Piper: settings ttsEngine)
//!          {"cmd": "voices"} {"cmd": "download", "voice": "en_US-ryan-high"}
//!   stdout {"type": "state", "state": "connecting|listening|transcribing|idle"}
//!          {"type": "level", "level": 0.0-1.0}       (about 10 a second)
//!          {"type": "partial", "text": "..."}  {"type": "final", "text": "..."}
//!          {"type": "error", "message": "..."} {"type": "speaking", "on": true}
//!          {"type": "talking"} (the first sound plays) {"type": "speaking", "on": false, "stopped": true}
//!          {"type": "voices", "installed": [...], "available": [...]}
//!
//! HEARTH_VOICE_INPUT=file.wav replaces the microphone (tests).

use hearth_common::{emit, json, Value};
use regex::Regex;
use std::io::{BufRead, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};
use tungstenite::Message;
use crate::pw_audio;

const VOICE_BASE: &str = "https://huggingface.co/rhasspy/piper-voices/resolve/main/";
const RATE: u32 = 16000;
const CHUNK: usize = 1600; // 0.1 s

/// A few good Piper voices (rhasspy/piper-voices); any other name works too.
const CATALOG: &[(&str, &str)] = &[
    ("en_US-ryan-high", "Ryan (US English, man)"),
    ("en_US-amy-medium", "Amy (US English, woman)"),
    ("en_US-lessac-high", "Lessac (US English, woman)"),
    ("en_US-joe-medium", "Joe (US English, man)"),
    ("en_GB-alba-medium", "Alba (British English, woman)"),
    ("en_GB-northern_english_male-medium", "Northern English (man)"),
];

fn voices_dir() -> PathBuf { hearth_common::data_home().join("hearth/piper") }

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> { m.lock().unwrap_or_else(|e| e.into_inner()) }

/// Settings > Voice over the defaults.
fn settings() -> serde_json::Map<String, Value> {
    let mut cfg = json!({
        "whisperUrl": "ws://127.0.0.1:9090",
        "whisperModel": "small",
        "language": "en",
        "silenceMs": 1000,
        "maxSeconds": 15,
        "speak": false,
        "piperVoice": "en_US-ryan-high",
        // Spoken replies: "kokoro" (Kokoro-82M, natural, CPU, hearth-kokoro)
        // or "piper" (lighter, more robotic).
        "ttsEngine": "kokoro",
        "kokoroVoice": "af_heart",
    });
    let file = hearth_common::config_home().join("hearth/settings.json");
    if let Some(Value::Object(v)) = std::fs::read_to_string(file).ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|s| s.get("voice").cloned())
    {
        for (k, val) in v { cfg[k.as_str()] = val; }
    }
    match cfg { Value::Object(m) => m, _ => unreachable!() }
}

fn cfg_str(cfg: &serde_json::Map<String, Value>, k: &str) -> String {
    match cfg.get(k) {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Null) | None => String::new(),
        Some(v) => v.to_string(),
    }
}

fn cfg_num(cfg: &serde_json::Map<String, Value>, k: &str, default: f64) -> f64 {
    match cfg.get(k) {
        Some(Value::Number(n)) => n.as_f64().unwrap_or(default),
        Some(Value::String(s)) => s.trim().parse().unwrap_or(default),
        _ => default,
    }
}

fn truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64() != Some(0.0),
        Some(Value::String(s)) => !s.is_empty(),
        Some(Value::Array(a)) => !a.is_empty(),
        Some(Value::Object(o)) => !o.is_empty(),
    }
}

/// Text without Whisper's sound labels ("(chimes)", "[MUSIC PLAYING]",
/// "*beep*"): the start chime alone mustn't count as the user talking.
fn spoken(text: &str) -> String {
    static LABELS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\([^)]*\)|\[[^\]]*\]|\*[^*]*\*").unwrap());
    LABELS.replace_all(text, " ").split_whitespace().collect::<Vec<_>>().join(" ")
}

/// RMS of a chunk of f32 samples and the level the shell shows for it.
fn rms_level(samples: &[f32]) -> (f64, f64) {
    let sum: f64 = samples.iter().map(|x| *x as f64 * *x as f64).sum();
    let rms = (sum / samples.len().max(1) as f64).sqrt();
    (rms, (rms.sqrt() * 3.0).min(1.0))
}

fn round3(x: f64) -> f64 { (x * 1000.0).round() / 1000.0 }

// --- microphone -----------------------------------------------------------------

enum Source {
    Mic { cap: pw_audio::Capture, pending: Vec<f32> },
    /// HEARTH_VOICE_INPUT: a 16 kHz mono WAV, paced in real time.
    File { samples: Vec<f32>, pos: usize, t0: Instant },
}

impl Source {
    /// The next 0.1 s of samples; None at the end or when `stopped`.
    fn next_chunk(&mut self, stopped: impl Fn() -> bool) -> Option<Vec<f32>> {
        match self {
            Source::Mic { cap, pending } => {
                let mut waited = 0;
                while pending.len() < CHUNK {
                    if stopped() { return None; }
                    match cap.read(Duration::from_millis(100)) {
                        Some(s) => { pending.extend(s); waited = 0; }
                        // No samples for 3 s: the stream is stuck or gone.
                        None if waited >= 30 => return None,
                        None => waited += 1,
                    }
                }
                Some(pending.drain(..CHUNK).collect())
            }
            Source::File { samples, pos, t0 } => {
                if *pos >= samples.len() { return None; }
                let end = (*pos + CHUNK).min(samples.len());
                let due = *t0 + Duration::from_secs_f64(end as f64 / RATE as f64);
                if let Some(wait) = due.checked_duration_since(Instant::now()) { std::thread::sleep(wait); }
                let chunk = samples[*pos..end].to_vec();
                *pos = end;
                Some(chunk)
            }
        }
    }
}

/// Samples of a 16 kHz mono WAV (16-bit or float).
fn read_wav(path: &Path) -> anyhow::Result<Vec<f32>> {
    let b = std::fs::read(path)?;
    anyhow::ensure!(b.len() > 12 && &b[..4] == b"RIFF" && &b[8..12] == b"WAVE", "{} isn't a WAV file", path.display());
    let (mut fmt, mut i) = (None, 12);
    while i + 8 <= b.len() {
        let id = &b[i..i + 4];
        let len = u32::from_le_bytes(b[i + 4..i + 8].try_into().unwrap()) as usize;
        let body = &b[i + 8..(i + 8 + len).min(b.len())];
        if id == b"fmt " && body.len() >= 16 {
            let u16_at = |o: usize| u16::from_le_bytes([body[o], body[o + 1]]);
            let rate = u32::from_le_bytes(body[4..8].try_into().unwrap());
            fmt = Some((u16_at(0), u16_at(2), rate, u16_at(14)));
        } else if id == b"data" {
            let Some((tag, channels, rate, bits)) = fmt else { anyhow::bail!("WAV data before its format") };
            anyhow::ensure!(channels == 1 && rate == RATE, "HEARTH_VOICE_INPUT must be {RATE} Hz mono");
            return match (tag, bits) {
                (1, 16) => Ok(body.chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0).collect()),
                (3, 32) => Ok(body.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()),
                _ => anyhow::bail!("HEARTH_VOICE_INPUT must be 16-bit or float WAV"),
            };
        }
        i += 8 + len + (len & 1);
    }
    anyhow::bail!("{}: no audio data", path.display())
}

// --- WhisperLive -----------------------------------------------------------------

type Ws = tungstenite::WebSocket<TcpStream>;

/// Connect to a ws:// URL within `timeout` (the handshake too).
fn ws_connect(url: &str, timeout: Duration) -> anyhow::Result<Ws> {
    let rest = url.strip_prefix("ws://").ok_or_else(|| anyhow::anyhow!("only ws:// URLs"))?;
    let hostport = rest.split('/').next().unwrap_or(rest);
    let hostport = if hostport.rsplit_once(':').is_some_and(|(_, p)| p.chars().all(|c| c.is_ascii_digit()))
        && !hostport.ends_with(']') { hostport.to_string() } else { format!("{hostport}:80") };
    let addr = hostport.to_socket_addrs()?.next().ok_or_else(|| anyhow::anyhow!("no address"))?;
    let stream = TcpStream::connect_timeout(&addr, timeout)?;
    stream.set_read_timeout(Some(timeout))?;
    stream.set_write_timeout(Some(timeout))?;
    let (ws, _) = tungstenite::client(url, stream).map_err(|e| anyhow::anyhow!("{e}"))?;
    ws.get_ref().set_write_timeout(None)?;
    // Short reads, so the receiver lets go of the socket for sends.
    ws.get_ref().set_read_timeout(Some(Duration::from_millis(20)))?;
    Ok(ws)
}

fn ws_send(ws: &Mutex<Ws>, m: Message) -> bool { lock(ws).send(m).is_ok() }

#[derive(Default)]
struct Transcript {
    /// Segments by start time (tenths of a second): the server repeats them as they settle.
    segments: std::collections::BTreeMap<i64, String>,
    text: String,
}

/// One server message into the transcript; true when the text changed.
fn take_segments(t: &mut Transcript, msg: &Value) -> bool {
    let Some(segs) = msg.get("segments").and_then(Value::as_array).filter(|a| !a.is_empty()) else { return false };
    for s in segs {
        let start = match s.get("start") {
            Some(Value::Number(n)) => n.as_f64().unwrap_or(0.0),
            Some(Value::String(x)) => x.trim().parse().unwrap_or(0.0),
            _ => 0.0,
        };
        let text = s.get("text").and_then(Value::as_str).unwrap_or_default().trim().to_string();
        t.segments.insert((start * 10.0).round() as i64, text);
    }
    let text = t.segments.values().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join(" ").trim().to_string();
    if !text.is_empty() && text != t.text {
        t.text = text;
        return true;
    }
    false
}

// --- listening -------------------------------------------------------------------

struct Listener {
    thread: Mutex<Option<std::thread::JoinHandle<()>>>,
    stop: AtomicBool,
    cancel: AtomicBool,
}

impl Listener {
    fn busy(&self) -> bool { lock(&self.thread).as_ref().is_some_and(|t| !t.is_finished()) }

    fn start(self: &Arc<Self>, follow: bool) {
        if self.busy() { return; }
        self.stop.store(false, Ordering::SeqCst);
        self.cancel.store(false, Ordering::SeqCst);
        let me = self.clone();
        *lock(&self.thread) = Some(std::thread::spawn(move || me.run(follow)));
    }

    fn stopped(&self) -> bool { self.stop.load(Ordering::SeqCst) || self.cancel.load(Ordering::SeqCst) }

    fn source() -> anyhow::Result<Source> {
        if let Some(test) = hearth_common::env("HEARTH_VOICE_INPUT") {
            return Ok(Source::File { samples: read_wav(Path::new(&test))?, pos: 0, t0: Instant::now() });
        }
        Ok(Source::Mic { cap: pw_audio::Capture::open(RATE, "Communication")?, pending: Vec::new() })
    }

    fn run(&self, follow: bool) {
        let cfg = settings();
        emit(&json!({"type": "state", "state": "connecting"}));
        let url = cfg_str(&cfg, "whisperUrl");
        let ws = match ws_connect(&url, Duration::from_secs(3)) {
            Ok(ws) => Arc::new(Mutex::new(ws)),
            Err(_) => {
                emit(&json!({"type": "error", "message": format!(
                    "Speech recognition isn't running (no Whisper server at {url}). \
                     It comes with whisper-typer; see Settings > Voice.")}));
                emit(&json!({"type": "state", "state": "idle"}));
                return;
            }
        };
        let transcript = Arc::new(Mutex::new(Transcript::default()));
        let ready = Arc::new(AtomicBool::new(false));
        let closed = Arc::new(AtomicBool::new(false));
        let done = Arc::new(AtomicBool::new(false));
        {
            let (ws, transcript, ready, closed, done) = (ws.clone(), transcript.clone(), ready.clone(), closed.clone(), done.clone());
            std::thread::spawn(move || {
                while !done.load(Ordering::SeqCst) {
                    let r = lock(&ws).read();
                    let raw = match r {
                        Ok(Message::Text(t)) => t.to_string(),
                        Ok(Message::Close(_)) => break,
                        Ok(_) => continue,
                        Err(tungstenite::Error::Io(e))
                            if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {
                            std::thread::sleep(Duration::from_millis(5));
                            continue;
                        }
                        Err(_) => break,
                    };
                    let Ok(msg) = serde_json::from_str::<Value>(&raw) else { continue };
                    if msg.get("message").and_then(Value::as_str) == Some("SERVER_READY") {
                        ready.store(true, Ordering::SeqCst);
                    }
                    if msg.get("status").and_then(Value::as_str) == Some("WAIT") {
                        emit(&json!({"type": "error", "message": "The Whisper server is busy; try again in a moment."}));
                    }
                    if msg.get("message").and_then(Value::as_str) == Some("DISCONNECT") { break; }
                    let mut t = lock(&transcript);
                    if take_segments(&mut t, &msg) {
                        emit(&json!({"type": "partial", "text": t.text}));
                    }
                }
                closed.store(true, Ordering::SeqCst);
            });
        }
        let options = json!({
            "uid": format!("hearth-voice-{}", std::process::id()), "language": cfg.get("language"),
            "task": "transcribe", "model": cfg.get("whisperModel"), "use_vad": true,
            "vad_parameters": {"onset": 0.5, "offset": 0.35, "min_speech_duration_ms": 0,
                               "min_silence_duration_ms": 300, "speech_pad_ms": 100},
        });
        ws_send(&ws, Message::text(options.to_string()));
        let t0 = Instant::now();
        while !ready.load(Ordering::SeqCst) && !closed.load(Ordering::SeqCst) && t0.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(20));
        }
        let close = |ws: &Mutex<Ws>| {
            let mut w = lock(ws);
            let _ = w.close(None);
            let _ = w.flush();
        };
        let mut source = match Self::source() {
            Ok(p) => p,
            Err(e) => {
                emit(&json!({"type": "error", "message": format!("Can't open the microphone: {e}")}));
                done.store(true, Ordering::SeqCst);
                close(&ws);
                emit(&json!({"type": "state", "state": "idle"}));
                return;
            }
        };
        emit(&json!({"type": "state", "state": "listening"}));
        let started = Instant::now();
        let mut noise: Option<f64> = None;
        let mut spoke_at: Option<Instant> = None;
        let mut last_loud: Option<Instant> = None;
        let silence = cfg_num(&cfg, "silenceMs", 1000.0) / 1000.0;
        let max_seconds = cfg_num(&cfg, "maxSeconds", 15.0);
        // Listening again for a reply after an answer: give the user time
        // to think before they start.
        let wait_for_speech = if follow { 10.0 } else { 6.0 };
        let heard = |transcript: &Mutex<Transcript>| !spoken(&lock(transcript).text).is_empty();
        // Only exact zeros so far: a muted microphone (PipeWire or the
        // mic's own switch) sends those, a live one never does.
        let mut all_zero = true;
        while !self.stopped() {
            let Some(samples) = source.next_chunk(|| self.stopped()) else { break };
            all_zero &= samples.iter().all(|x| *x == 0.0);
            if all_zero && started.elapsed() > Duration::from_secs(1) {
                drop(source);
                done.store(true, Ordering::SeqCst);
                close(&ws);
                emit(&json!({"type": "error", "mic": "muted", "message":
                    "Your microphone is muted. Unmute it (Sound in the menu bar) and try again."}));
                emit(&json!({"type": "state", "state": "idle"}));
                return;
            }
            let (rms, level) = rms_level(&samples);
            let chunk: Vec<u8> = samples.iter().flat_map(|x| x.to_le_bytes()).collect();
            // Noise floor from the first 0.3 s, then speech = well above it.
            let now = Instant::now();
            if noise.is_none() || (spoke_at.is_none() && now.duration_since(started).as_secs_f64() < 0.3) {
                noise = Some(match noise { None => rms, Some(n) => n * 0.7 + rms * 0.3 });
            }
            let loud = rms > 0.012f64.max(noise.unwrap_or(0.0) * 3.0);
            if loud {
                last_loud = Some(now);
                spoke_at.get_or_insert(now);
            }
            emit(&json!({"type": "level", "level": round3(level)}));
            if !ws_send(&ws, Message::binary(chunk)) { break; }
            let quiet_for = |t: Option<Instant>| t.map(|t| now.duration_since(t).as_secs_f64());
            // Quiet after speech ends listening, but only once Whisper
            // has words: the start chime or the end of a spoken answer
            // is loud too, and ending on the quiet after it closed a
            // follow-up after 2 s, before the user had said anything
            // (empty, so the conversation ended).
            if spoke_at.is_some() && quiet_for(last_loud).is_some_and(|q| q >= silence)
                && quiet_for(spoke_at).is_some_and(|q| q > 0.4) && heard(&transcript) {
                break;
            }
            if !heard(&transcript) && now.duration_since(started).as_secs_f64() > wait_for_speech
                && quiet_for(last_loud).is_none_or(|q| q >= silence) {
                break;
            }
            if now.duration_since(started).as_secs_f64() > max_seconds { break; }
        }
        drop(source);
        if self.cancel.load(Ordering::SeqCst) {
            done.store(true, Ordering::SeqCst);
            close(&ws);
            emit(&json!({"type": "state", "state": "idle"}));
            return;
        }
        emit(&json!({"type": "state", "state": "transcribing"}));
        emit(&json!({"type": "level", "level": 0}));
        ws_send(&ws, Message::binary(b"END_OF_AUDIO".to_vec()));
        // Let the server finish the last pass (it repeats segments as they settle).
        let deadline = Instant::now() + Duration::from_secs(3);
        let mut last = lock(&transcript).text.clone();
        let mut stable_since = Instant::now();
        while Instant::now() < deadline && !closed.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(100));
            let now_text = lock(&transcript).text.clone();
            if now_text != last {
                last = now_text;
                stable_since = Instant::now();
            } else if !last.is_empty() && stable_since.elapsed() > Duration::from_millis(800) {
                break;
            }
        }
        done.store(true, Ordering::SeqCst);
        close(&ws);
        let raw = lock(&transcript).text.clone();
        let text = if spoken(&raw).is_empty() { String::new() } else { raw.trim().to_string() };
        if text.is_empty() {
            emit(&json!({"type": "final", "text": "", "heard": spoke_at.is_some()}));
        } else {
            emit(&json!({"type": "final", "text": text}));
        }
        emit(&json!({"type": "state", "state": "idle"}));
    }
}

// --- Kokoro ----------------------------------------------------------------------

/// hearth-kokoro, kept running so the model loads once.
struct Kokoro {
    proc: Mutex<Option<(Child, ChildStdin)>>,
}

impl Kokoro {
    fn running(p: &mut Option<(Child, ChildStdin)>) -> bool {
        p.as_mut().is_some_and(|(c, _)| matches!(c.try_wait(), Ok(None)))
    }

    fn spawn(p: &mut Option<(Child, ChildStdin)>) {
        if Self::running(p) { return; }
        if let Some((mut c, _)) = p.take() { let _ = c.wait(); }
        // The same multicall binary, as hearth-kokoro.
        let exe = std::env::current_exe().unwrap_or_else(|_| "hearth-helpers".into());
        let child = Command::new(exe).arg("hearth-kokoro")
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn();
        let Ok(mut child) = child else { return };
        let stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        std::thread::spawn(move || Self::relay(stdout));
        *p = Some((child, stdin));
    }

    fn relay(stdout: std::process::ChildStdout) {
        for line in std::io::BufReader::new(stdout).lines() {
            let Ok(line) = line else { break };
            let Ok(m) = serde_json::from_str::<Value>(&line) else { continue };
            match m.get("type").and_then(Value::as_str) {
                Some("start") => emit(&json!({"type": "talking"})),
                Some("done") => emit(&json!({"type": "speaking", "on": false})),
                Some("error") => {
                    let msg = m.get("message").and_then(Value::as_str).unwrap_or_default();
                    emit(&json!({"type": "error", "message": format!("Couldn't speak: {msg}")}));
                    emit(&json!({"type": "speaking", "on": false}));
                }
                _ => {}
            }
        }
    }

    fn start(&self) { Self::spawn(&mut lock(&self.proc)); }

    fn send(&self, obj: Value) {
        let mut p = lock(&self.proc);
        if !Self::running(&mut p) {
            if obj.get("cmd").and_then(Value::as_str) == Some("stop") { return; }
            Self::spawn(&mut p);
        }
        let ok = match p.as_mut() {
            Some((_, stdin)) => writeln!(stdin, "{obj}").and_then(|_| stdin.flush()).is_ok(),
            None => false,
        };
        if !ok {
            if let Some((mut c, _)) = p.take() { let _ = c.kill(); let _ = c.wait(); }
        }
    }
}

static KOKORO: LazyLock<Kokoro> = LazyLock::new(|| Kokoro { proc: Mutex::new(None) });

fn uses_kokoro(cfg: &serde_json::Map<String, Value>) -> bool {
    match cfg.get("ttsEngine") {
        Some(Value::String(s)) => s == "kokoro",
        None => true,
        _ => false,
    }
}

/// Start Kokoro (its model takes a few seconds to load) while the user talks.
fn prepare_speech() {
    let cfg = settings();
    if truthy(cfg.get("speak")) && uses_kokoro(&cfg) { KOKORO.start(); }
}

// --- speaking ----------------------------------------------------------------------

struct Speaker {
    /// Piper, while it runs.
    procs: Mutex<Vec<Child>>,
    /// Bumped by hush: playback of an older reply stops.
    generation: AtomicU64,
}

impl Speaker {
    fn hush(&self, quiet: bool) {
        KOKORO.send(json!({"cmd": "stop"}));
        // Kokoro says nothing more about a reply it was told to stop, so say
        // it here ("stopped": not a reply that ended, no follow-up listening).
        // Without this the shell thought it was still speaking, and every
        // later press of the speak key only stopped again.
        if !quiet { emit(&json!({"type": "speaking", "on": false, "stopped": true})); }
        self.generation.fetch_add(1, Ordering::SeqCst);
        for p in lock(&self.procs).iter_mut() { let _ = p.kill(); }
    }

    fn speak(self: &Arc<Self>, text: String) {
        self.hush(true);
        let cfg = settings();
        if uses_kokoro(&cfg) {
            // Speaking from now (the model may still be loading): pressing the
            // key again stops it. "talking" follows with the first sound.
            emit(&json!({"type": "speaking", "on": true}));
            let voice = Some(cfg_str(&cfg, "kokoroVoice")).filter(|v| !v.is_empty()).unwrap_or_else(|| "af_heart".into());
            KOKORO.send(json!({"text": text, "voice": voice}));
            return;
        }
        let voice = cfg_str(&cfg, "piperVoice");
        let model = voices_dir().join(format!("{voice}.onnx"));
        if !model.exists() && !adopt_voice(&voice) {
            // Not here or anywhere else on this computer: fetch it (~60-120 MB)
            // and speak once it's in, instead of failing.
            let me = self.clone();
            std::thread::spawn(move || {
                download(&voice);
                if model.exists() { me.speak(text); }
            });
            return;
        }
        let mut rate = 22050;
        if let Some(r) = std::fs::read_to_string(format!("{}.json", model.display())).ok()
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .and_then(|v| v.get("audio").and_then(|a| a.get("sample_rate")).and_then(Value::as_i64))
        {
            rate = r;
        }
        let me = self.clone();
        std::thread::spawn(move || {
            emit(&json!({"type": "speaking", "on": true}));
            if let Err(e) = me.piper(&model, rate, &text) {
                emit(&json!({"type": "error", "message": format!("Couldn't speak: {e}")}));
            }
            emit(&json!({"type": "speaking", "on": false}));
        });
    }

    fn piper(&self, model: &Path, rate: i64, text: &str) -> anyhow::Result<()> {
        let generation = self.generation.load(Ordering::SeqCst);
        let hushed = || self.generation.load(Ordering::SeqCst) != generation;
        let play = pw_audio::Playback::open(rate as u32, "Assistant")?;
        let mut tts = Command::new("piper").arg("--model").arg(model).arg("--output-raw")
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?;
        let mut pcm = tts.stdout.take().unwrap();
        let mut stdin = tts.stdin.take().unwrap();
        {
            let mut procs = lock(&self.procs);
            for mut p in procs.drain(..) { let _ = p.try_wait(); }
            procs.push(tts);
        }
        if hushed() { for p in lock(&self.procs).iter_mut() { let _ = p.kill(); } }
        let _ = stdin.write_all(text.as_bytes());
        drop(stdin);
        // Piper's raw output is s16 little-endian; hush kills Piper, which
        // ends this read.
        let mut buf = vec![0u8; 8192];
        let mut odd: Option<u8> = None;
        loop {
            let n = match pcm.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => n,
            };
            if hushed() { break; }
            let mut bytes: Vec<u8> = odd.take().into_iter().collect();
            bytes.extend_from_slice(&buf[..n]);
            if bytes.len() % 2 == 1 { odd = bytes.pop(); }
            if !play.write(&pw_audio::s16_from_le(&bytes)) { break; }
        }
        play.finish(hushed);
        for mut p in lock(&self.procs).drain(..) { let _ = p.kill(); let _ = p.wait(); }
        Ok(())
    }
}

// --- Piper voices ------------------------------------------------------------------

/// The same Piper voice another app already has (GameBuddy, piper's own
/// folder, the Hugging Face cache of rhasspy/piper-voices).
fn voice_elsewhere(voice: &str) -> Option<PathBuf> {
    let data = hearth_common::data_home();
    let home = hearth_common::home();
    let esc = |p: &Path| glob::Pattern::escape(&p.to_string_lossy());
    let v = glob::Pattern::escape(voice);
    let pats = [
        format!("{}/*/piper/{v}.onnx", esc(&data)),
        format!("{}/*/models/piper/{v}.onnx", esc(&data)),
        format!("{}/piper*/{v}.onnx", esc(&data)),
        format!("{}/piper*/**/{v}.onnx", esc(&data)),
        format!("{}/.cache/huggingface/hub/models--rhasspy--piper-voices/snapshots/*/**/{v}.onnx", esc(&home)),
    ];
    let opts = glob::MatchOptions { case_sensitive: true, require_literal_separator: true, require_literal_leading_dot: true };
    let ours = voices_dir();
    for pat in pats {
        let Ok(paths) = glob::glob_with(&pat, opts) else { continue };
        for f in paths.flatten() {
            let json = PathBuf::from(format!("{}.json", f.display()));
            let big = std::fs::metadata(&f).map(|m| m.len() > 1 << 20).unwrap_or(false);
            if json.exists() && big && !f.to_string_lossy().starts_with(&*ours.to_string_lossy()) {
                return Some(f);
            }
        }
    }
    None
}

/// Link a copy found elsewhere into hearth's voices folder (no download).
fn adopt_voice(voice: &str) -> bool {
    let Some(src) = voice_elsewhere(voice) else { return false };
    let dir = voices_dir();
    if std::fs::create_dir_all(&dir).is_err() { return false; }
    let base = src.to_string_lossy();
    let base = &base[..base.len() - 5];
    for ext in [".onnx", ".onnx.json"] {
        let dest = dir.join(format!("{voice}{ext}"));
        if !dest.exists() {
            let real = std::fs::canonicalize(format!("{base}{ext}")).unwrap_or_else(|_| format!("{base}{ext}").into());
            let _ = std::os::unix::fs::symlink(real, &dest);
        }
    }
    true
}

fn voices() {
    let dir = voices_dir();
    let _ = std::fs::create_dir_all(&dir);
    let mut installed: Vec<String> = std::fs::read_dir(&dir).map(|rd| rd.filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter_map(|n| n.strip_suffix(".onnx").map(String::from)).collect()).unwrap_or_default();
    installed.sort();
    let available: Vec<Value> = CATALOG.iter().map(|(v, l)| json!({"id": v, "label": l})).collect();
    emit(&json!({"type": "voices", "installed": installed, "available": available}));
}

/// en_US-ryan-high -> .../en/en_US/ryan/high/en_US-ryan-high
fn voice_url(voice: &str) -> Option<String> {
    let mut parts = voice.splitn(3, '-');
    let (lang, name, quality) = (parts.next()?, parts.next()?, parts.next()?);
    let family = lang.split('_').next().unwrap_or(lang);
    Some(format!("{VOICE_BASE}{family}/{lang}/{name}/{quality}/{voice}"))
}

fn download(voice: &str) {
    let Some(base) = voice_url(voice) else {
        emit(&json!({"type": "error", "message": format!("Unknown voice {voice}")}));
        return;
    };
    let dir = voices_dir();
    let res = (|| -> anyhow::Result<()> {
        std::fs::create_dir_all(&dir)?;
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(30)))
            .timeout_recv_response(Some(Duration::from_secs(30)))
            .build().into();
        for ext in [".onnx.json", ".onnx"] {
            let dest = dir.join(format!("{voice}{ext}"));
            let tmp = dir.join(format!("{voice}{ext}.part"));
            let mut r = agent.get(&format!("{base}{ext}")).call()?;
            let total: u64 = r.headers().get("content-length").and_then(|v| v.to_str().ok())
                .and_then(|s| s.parse().ok()).unwrap_or(0);
            let mut body = r.body_mut().as_reader();
            let mut f = std::fs::File::create(&tmp)?;
            let mut buf = vec![0u8; 1 << 16];
            let mut done = 0u64;
            loop {
                let n = body.read(&mut buf)?;
                if n == 0 { break; }
                f.write_all(&buf[..n])?;
                done += n as u64;
                emit(&json!({"type": "download", "voice": voice, "done": done, "total": total, "file": ext}));
            }
            std::fs::rename(&tmp, &dest)?;
        }
        Ok(())
    })();
    match res {
        Ok(()) => emit(&json!({"type": "download", "voice": voice, "finished": true})),
        Err(e) => emit(&json!({"type": "download", "voice": voice, "finished": true, "error": e.to_string()})),
    }
    voices();
}

pub fn main(_args: Vec<String>) -> anyhow::Result<i32> {
    let listener = Arc::new(Listener { thread: Mutex::new(None), stop: AtomicBool::new(false), cancel: AtomicBool::new(false) });
    let speaker = Arc::new(Speaker { procs: Mutex::new(Vec::new()), generation: AtomicU64::new(0) });
    emit(&json!({"type": "state", "state": "idle"}));
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        let Ok(req) = serde_json::from_str::<Value>(&line) else { continue };
        match req.get("cmd").and_then(Value::as_str) {
            Some("listen") => {
                speaker.hush(false);
                prepare_speech();
                listener.start(truthy(req.get("follow")));
            }
            Some("stop") => listener.stop.store(true, Ordering::SeqCst),
            Some("cancel") => {
                listener.cancel.store(true, Ordering::SeqCst);
                speaker.hush(false);
            }
            Some("speak") => speaker.speak(req.get("text").and_then(Value::as_str).unwrap_or_default().to_string()),
            Some("hush") => speaker.hush(false),
            Some("voices") => { std::thread::spawn(voices); }
            Some("download") => {
                let v = req.get("voice").and_then(Value::as_str).unwrap_or_default().to_string();
                std::thread::spawn(move || download(&v));
            }
            _ => {}
        }
    }
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sound_labels() {
        assert_eq!(spoken("(chimes) [MUSIC PLAYING] *beep*"), "");
        assert_eq!(spoken(" hello (laughs) there "), "hello there");
    }

    #[test]
    fn levels() {
        let (rms, level) = rms_level(&[0.5, -0.5]);
        assert!((rms - 0.5).abs() < 1e-9);
        assert_eq!(level, 1.0);
        assert_eq!(rms_level(&[]).0, 0.0);
    }

    #[test]
    fn segments() {
        let mut t = Transcript::default();
        assert!(take_segments(&mut t, &json!({"segments": [{"start": "0.0", "text": " Hello"}]})));
        assert!(take_segments(&mut t, &json!({"segments": [{"start": 1.52, "text": "world "}, {"start": 0.04, "text": "Hello,"}]})));
        assert_eq!(t.text, "Hello, world");
        assert!(!take_segments(&mut t, &json!({"segments": [{"start": 1.5, "text": "world"}]})));
        assert!(!take_segments(&mut t, &json!({"message": "SERVER_READY"})));
    }

    #[test]
    fn wav_input() {
        let dir = std::env::temp_dir().join(format!("hearth-voice-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let wav = |rate: u32, data: &[i16]| {
            let mut b = Vec::new();
            let body: Vec<u8> = data.iter().flat_map(|x| x.to_le_bytes()).collect();
            b.extend(b"RIFF"); b.extend(((36 + body.len()) as u32).to_le_bytes()); b.extend(b"WAVE");
            b.extend(b"fmt "); b.extend(16u32.to_le_bytes());
            b.extend(1u16.to_le_bytes()); b.extend(1u16.to_le_bytes()); b.extend(rate.to_le_bytes());
            b.extend((rate * 2).to_le_bytes()); b.extend(2u16.to_le_bytes()); b.extend(16u16.to_le_bytes());
            b.extend(b"data"); b.extend((body.len() as u32).to_le_bytes()); b.extend(body);
            b
        };
        let ok = dir.join("ok.wav");
        std::fs::write(&ok, wav(RATE, &[16384, -32768])).unwrap();
        assert_eq!(read_wav(&ok).unwrap(), vec![0.5, -1.0]);
        let bad = dir.join("bad.wav");
        std::fs::write(&bad, wav(22050, &[0])).unwrap();
        assert!(read_wav(&bad).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn piper_urls() {
        assert_eq!(voice_url("en_US-ryan-high").unwrap(),
                   "https://huggingface.co/rhasspy/piper-voices/resolve/main/en/en_US/ryan/high/en_US-ryan-high");
        assert_eq!(voice_url("en_GB-northern_english_male-medium").unwrap(),
                   "https://huggingface.co/rhasspy/piper-voices/resolve/main/en/en_GB/northern_english_male/medium/en_GB-northern_english_male-medium");
        assert!(voice_url("bad").is_none());
    }
}
