//! hearth-llama-server: llama.cpp for hearth's AI hub (README "AI"), run by
//! the systemd user unit hearth-llama-server.service (started and stopped
//! from Settings > AI). Router mode: every .gguf under the models folder is
//! listed, loaded on first use or from Settings > AI, and unloaded again
//! after the idle time.

use serde_json::Value;
use std::os::unix::process::CommandExt;
use std::process::Command;

/// A JSON value as `jq -r` prints it.
fn jq_raw(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => match n.as_f64() {
            Some(f) if n.is_f64() && f.fract() == 0.0 && f.abs() < 1e17 => format!("{}", f as i64),
            _ => n.to_string(),
        },
        other => serde_json::to_string_pretty(other).unwrap_or_default(),
    }
}

/// `jq -r '.a.b.c // empty'`: "" for a missing, null or false value.
fn get(settings: &Option<Value>, path: &str) -> String {
    let Some(mut v) = settings.as_ref() else { return String::new() };
    for k in path.split('.').filter(|k| !k.is_empty()) {
        match v.get(k) { Some(x) => v = x, None => return String::new() }
    }
    match v { Value::Null | Value::Bool(false) => String::new(), v => jq_raw(v) }
}

/// The command line the settings make.
fn command(settings: &Option<Value>, home: &str) -> Result<Vec<String>, String> {
    let url = get(settings, ".ai.providers.llamacpp.url");
    let url = if url.is_empty() { "http://127.0.0.1:8181".to_string() } else { url };
    // ${url##*:} then ${port%%/*}
    let port = url.rsplit_once(':').map(|(_, p)| p).unwrap_or(&url);
    let port = port.split('/').next().unwrap_or("").to_string();
    let dir = get(settings, ".ai.providers.llamacpp.modelsDir");
    let dir = if dir.is_empty() { "~/models".to_string() } else { dir };
    let dir = match dir.strip_prefix('~') { Some(rest) => format!("{home}{rest}"), None => dir };
    let max = get(settings, ".ai.providers.llamacpp.modelsMax");
    let max = if max.is_empty() { "1".to_string() } else { max };
    // Its own idle timer backs up hearth's memory manager (hearth-ai's
    // keep_minutes): an hour while "Unload unused models" is on, else "Unused for".
    let mut idle = "60".to_string();
    // (Read directly: get's `// empty` turns false into nothing.)
    let auto = settings.as_ref().and_then(|s| s.get("ai")).and_then(|a| a.get("autoUnload"));
    if auto == Some(&Value::Bool(false)) {
        idle = get(settings, ".ai.idleMinutes");
        if idle.is_empty() { idle = "5".into(); }
    }
    let idle: i64 = idle.trim().parse().map_err(|_| format!("{idle}: not a number of minutes"))?;
    // Context: Settings > AI "Context window" (0 = automatic: llama.cpp's --fit
    // sizes it to the free graphics memory).
    let ctx = match settings {
        Some(s) => match s.get("ai").and_then(|a| a.get("contextSize")) {
            None | Some(Value::Null) | Some(Value::Bool(false)) => "0".to_string(),
            Some(v) => jq_raw(v),
        },
        None => "0".to_string(),
    };
    let sizing: Vec<String> = match ctx.parse::<i64>() {
        Ok(c) if c > 0 => vec!["-c".into(), ctx.clone()],
        _ => ["--fit", "on", "--fit-target", "1536", "--fit-ctx", "4096"].map(String::from).to_vec(),
    };
    let mut cmd: Vec<String> = ["llama-server", "--host", "127.0.0.1", "--port", &port, "--models-dir", &dir,
        "--models-max", &max, "--sleep-idle-seconds", &(idle * 60).to_string(), "--jinja"]
        .map(String::from).to_vec();
    cmd.extend(sizing);
    Ok(cmd)
}

pub fn main(_args: Vec<String>) -> anyhow::Result<i32> {
    let path = hearth_common::config_home().join("hearth/settings.json");
    let settings: Option<Value> = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok());
    let home = hearth_common::home().to_string_lossy().into_owned();
    let cmd = match command(&settings, &home) {
        Ok(c) => c,
        Err(e) => { eprintln!("hearth-llama-server: {e}"); return Ok(1); }
    };
    std::fs::create_dir_all(&cmd[6])?;
    let e = Command::new(&cmd[0]).args(&cmd[1..]).exec();
    eprintln!("hearth-llama-server: llama-server: {e}");
    Ok(if e.kind() == std::io::ErrorKind::NotFound { 127 } else { 126 })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn cmd(j: &str) -> String {
        let s = if j.is_empty() { None } else { Some(serde_json::from_str(j).unwrap()) };
        command(&s, "/home/u").unwrap().join(" ")
    }
    #[test]
    fn defaults() {
        assert_eq!(cmd(""), "llama-server --host 127.0.0.1 --port 8181 --models-dir /home/u/models --models-max 1 \
            --sleep-idle-seconds 3600 --jinja --fit on --fit-target 1536 --fit-ctx 4096");
    }
    #[test]
    fn settings() {
        let j = r#"{"ai": {"autoUnload": false, "idleMinutes": 10, "contextSize": 8192,
            "providers": {"llamacpp": {"url": "http://127.0.0.1:9000/v1", "modelsDir": "~/m", "modelsMax": 2}}}}"#;
        assert_eq!(cmd(j), "llama-server --host 127.0.0.1 --port 9000 --models-dir /home/u/m --models-max 2 \
            --sleep-idle-seconds 600 --jinja -c 8192");
        assert_eq!(cmd(r#"{"ai": {"autoUnload": false}}"#).split(' ').nth(10), Some("300"));
        assert_eq!(cmd(r#"{"ai": {"autoUnload": true, "idleMinutes": 10}}"#).split(' ').nth(10), Some("3600"));
    }
}
