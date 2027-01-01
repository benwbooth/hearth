//! Settings come from settings.json `ai` (Settings > AI), over these
//! defaults. Cloud CLIs are used only when `ai.allowCloud` is on.

use crate::util::*;
use serde_json::{json, Value};
use std::sync::LazyLock;

pub const LLAMA_UNIT: &str = "hearth-llama-server.service";

pub fn settings_file() -> String {
    format!("{}/hearth/settings.json", crate::models::config_home())
}

pub static DEFAULTS: LazyLock<Value> = LazyLock::new(|| json!({
    "allowCloud": false,
    // Memory manager: unload a model idle idleMinutes, or loadTimeFactor x
    // its load time when that's longer (up to an hour); evict idle models
    // when the card is nearly full. Pinned keys never unload by themselves.
    "autoUnload": true,
    "idleMinutes": 5,
    "loadTimeFactor": 10,
    "evictOnPressure": true,
    // What the assistant may do beyond its own tools: use the computer like
    // the user (ben-computer-use on Arbor, fallback codex-computer-use-linux:
    // read windows, click, type) and run shell commands. "ask" = an Allow/Deny
    // card first, "allow", or "off".
    "computerUse": "ask",
    // Show the live Skydive HUD overlay while ben-computer-use drives the
    // desktop.
    "computerUseHud": true,
    // The Turbine editor's own tools (turbine mcp: its widget tree, menus,
    // typing), while a Turbine runs: the same "ask" | "allow" | "off".
    "turbine": "ask",
    // How hard reasoning models think before answering the assistant
    // ("low" | "medium" | "high" | ""): opening apps and clicking needs
    // little, and every second of thinking is a second of waiting.
    "assistantReasoning": "low",
    // A small model that answers first while the assistant's own model isn't
    // loaded: it loads in seconds and handles quick commands, and passes
    // anything harder to the assistant's model (hand_off).
    "fastAssistant": {"enabled": false, "provider": "ollama", "model": "qwen3.5:4b"},
    "runCommands": "ask",
    // Graphics memory kept free for the desktop when making room for a
    // model: windows squeezed out of VRAM flicker and show artifacts.
    "desktopReserveMB": 2048,
    "pinned": [],
    "modelDirs": [],
    // Context window for the llama-servers hearth starts (its llama.cpp
    // server, GgufRunner): 0 = automatic (llama.cpp's --fit: the model's own
    // context, shrunk until it fits the free graphics memory), else tokens.
    // modelContext: {model file path: tokens} overrides it per model.
    "contextSize": 0,
    "modelContext": {},
    "providers": {
        "ollama": {"enabled": true, "url": "http://127.0.0.1:11434"},
        "llamacpp": {"enabled": true, "url": "http://127.0.0.1:8181", "modelsDir": "~/models"},
        "magnitude": {"enabled": true},
        "services": {"enabled": true},
        "claude": {"enabled": false},
        "codex": {"enabled": false},
        "gemini": {"enabled": false},
        "opencode": {"enabled": false},
    },
    "assistant": {"provider": "ollama", "model": "qwen3.5:4b"},
}));

/// b over a, nested objects merged.
pub fn merge(a: &Value, b: &Value) -> Value {
    let mut out = a.clone();
    if let (Value::Object(o), Value::Object(bm)) = (&mut out, b) {
        for (k, v) in bm {
            let merged = match (v, a.get(k)) {
                (Value::Object(_), Some(av @ Value::Object(_))) => merge(av, v),
                _ => v.clone(),
            };
            o.insert(k.clone(), merged);
        }
    }
    out
}

/// settings.json's `ai` over the defaults.
pub fn settings() -> Value {
    let data = read_json(settings_file()).unwrap_or(Value::Null);
    let ai = data.get("ai").filter(|v| truthy(v)).cloned().unwrap_or(Value::Null);
    merge(&DEFAULTS, &ai)
}

/// cfg.get(k, default): the value when the key exists (even null).
pub fn get<'a>(cfg: &'a Value, k: &str, default: &'a Value) -> &'a Value {
    cfg.get(k).unwrap_or(default)
}

/// A cfg string with a default (cfg.get(k, default)).
pub fn gs(cfg: &Value, k: &str, default: &str) -> String {
    match cfg.get(k) {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Null) => String::new(),
        Some(v) => py_str(v),
        None => default.into(),
    }
}

/// cfg.get(k, True) truthiness.
pub fn gb(cfg: &Value, k: &str, default: bool) -> bool {
    match cfg.get(k) { Some(v) => truthy(v), None => default }
}

/// Whether the live Skydive HUD overlay is enabled for computer use.
pub fn computer_use_hud(cfg: &Value) -> bool {
    gb(cfg, "computerUseHud", true)
}

/// How long a server keeps a model hearth loaded (Ollama's keep_alive).
/// With "Unload unused models" on, the memory manager decides (it may keep a
/// slow-loading model longer than idleMinutes), so the server's own timer
/// only backs it up at its one-hour ceiling; off, the server unloads after
/// idleMinutes itself. (Replaces the separate keepAlive setting.)
pub fn keep_minutes(cfg: &Value) -> i64 {
    if gb(cfg, "autoUnload", true) { return 60; }
    let v = cfg.get("idleMinutes").filter(|v| truthy(v)).map(num_f).unwrap_or(5.0);
    (v as i64).max(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merges_over_defaults() {
        let m = merge(&DEFAULTS, &json!({"providers": {"ollama": {"enabled": false}}, "extra": 1}));
        assert_eq!(m["providers"]["ollama"], json!({"enabled": false, "url": "http://127.0.0.1:11434"}));
        assert_eq!(m["providers"]["llamacpp"]["url"], "http://127.0.0.1:8181");
        assert_eq!(m["extra"], 1);
        // Key order: the defaults' first, new ones after.
        assert_eq!(m.as_object().unwrap().keys().next().unwrap(), "allowCloud");
        assert_eq!(keep_minutes(&m), 60);
        assert_eq!(keep_minutes(&json!({"autoUnload": false, "idleMinutes": 2.5})), 2);
        assert!(computer_use_hud(&m));
        assert!(!computer_use_hud(&json!({"computerUseHud": false})));
    }
}
