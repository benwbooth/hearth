//! The assistant (voice and Search's "Ask"): a model calling tools in a
//! loop. hearth's own tools run here or in the shell (launch_app,
//! desktop_action, get_weather go to the shell as {"type": "tool"} and come
//! back as toolResult); computer use, Turbine and shell commands ask the user
//! first ({"type": "approve"}) unless Settings > AI allows them.

use crate::arbiter::{make_room_for, note_user, ARB};
use crate::config::*;
use crate::mcp::{COMPUTER, TURBINE};
use crate::providers::*;
use crate::util::*;
use crate::re;
use anyhow::Result;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::{mpsc, LazyLock, Mutex};
use std::time::Duration;

fn tool(name: &str, desc: &str, props: Value, required: &[&str]) -> Value {
    json!({"type": "function", "function": {"name": name, "description": desc, "parameters": {
        "type": "object", "properties": if props.is_null() { json!({}) } else { props }, "required": required}}})
}

fn s(desc: &str) -> Value { json!({"type": "string", "description": desc}) }

pub static TOOLS: LazyLock<Vec<Value>> = LazyLock::new(|| {
    let st = json!({"type": "string"});
    vec![
        tool("search_files", "Search the user's files and folders (names and contents). Dates are YYYY-MM-DD.", json!({
            "query": s("words to look for, e.g. 'taxes'"),
            "kind": s("optional: pdf, image, folder, document, music, video, spreadsheet, presentation"),
            "modified_after": s("optional YYYY-MM-DD"),
            "modified_before": s("optional YYYY-MM-DD"),
        }), &["query"]),
        tool("open_file", "Open a file or folder with its default app.", json!({"path": st}), &["path"]),
        tool("reveal_file", "Show a file in the file manager.", json!({"path": st}), &["path"]),
        tool("launch_app", "Open an application by name, e.g. 'Kog', 'Firefox', 'Terminal'.", json!({"name": st}), &["name"]),
        tool("set_volume", "Set the speaker volume in percent (0-150).", json!({"percent": {"type": "number"}}), &["percent"]),
        tool("change_volume", "Turn the volume up or down by percent points (negative for down).",
             json!({"delta": {"type": "number"}}), &["delta"]),
        tool("mute", "Mute or unmute the speakers.", json!({"muted": {"type": "boolean"}}), &["muted"]),
        tool("media", "Play, pause or skip music and videos (Spotify, browsers, any MPRIS player). play resumes \
              the player's last music and starts the player if it isn't running (no launch_app needed). For any \
              music request call this first, with nothing before it; never click in a music app.", json!({
            "action": {"type": "string", "enum": ["play", "pause", "toggle", "next", "previous", "now_playing"]},
            "player": s("optional, e.g. 'spotify'; default: the one playing or last used"),
        }), &["action"]),
        tool("desktop_action", "Run a desktop action.", json!({
            "action": {"type": "string", "enum": ["lock_screen", "sleep", "dark_mode_on", "dark_mode_off",
                                                  "do_not_disturb_on", "do_not_disturb_off", "screenshot",
                                                  "show_desktop", "show_all_windows", "next_wallpaper",
                                                  "set_brightness", "open_settings"]},
            "value": s("set_brightness: percent; open_settings: a pane such as wallpaper, displays, dock, sound"),
        }), &["action"]),
        tool("get_weather", "Current weather and today's forecast for the user's place.", Value::Null, &[]),
        tool("calculate", "Calculate or convert units/currency, e.g. '5 ft to m'.", json!({"expression": st}), &["expression"]),
        tool("web_search", "Open a web search in the browser.", json!({"query": st}), &["query"]),
        tool("open_url", "Open a web address in the browser.", json!({"url": st}), &["url"]),
    ]
});

const SHELL_TOOLS: &[&str] = &["launch_app", "desktop_action", "get_weather"];

static HAND_OFF: LazyLock<Value> = LazyLock::new(|| tool("hand_off",
    "Pass this request to the larger, smarter model. Call it right away (instead of \
     answering) when the request needs reasoning, planning, writing, several steps in apps, or \
     when you're not sure what to do.", json!({"why": s("a few words on why")}), &[]));

const FAST_NOTE: &str = "You are the quick assistant: answer simple requests yourself with the tools. For anything that needs \
    reasoning, writing, several steps in apps, or that you're unsure about, call hand_off at once. ";

static RUN_COMMAND: LazyLock<Value> = LazyLock::new(|| tool("run_command",
    "Run a shell command (bash) on the user's computer and get its output and exit \
     code. The user is asked to allow each command first. Use it for what no other tool does.", json!({
        "command": {"type": "string"},
        "why": s("one short sentence for the user saying what the command does"),
    }), &["command"]));

/// server url -> whether its model takes images, as last answered
static VISION: LazyLock<Mutex<HashMap<String, bool>>> = LazyLock::new(Default::default);

/// Whether a llama.cpp-style server's model takes images (/props). The last
/// answer stands in when the server can't say right now (still starting): it
/// decides whether the screenshot tool is in the prompt, and a different tool
/// list misses the saved prompt.
fn model_vision(p: &Provider) -> bool {
    if p.url.is_empty() { return false; }
    if let Ok(r) = http(&format!("{}/props", p.url), None, 3.0, None) {
        VISION.lock().unwrap().insert(p.url.clone(), r.g("modalities").t("vision"));
    }
    VISION.lock().unwrap().get(&p.url).copied().unwrap_or(false)
}

pub fn run_command(command: &str, timeout: f64) -> String {
    let h = home();
    let argv = vec!["bash".to_string(), "-lc".into(), command.into()];
    let r = match run_opts(&argv, Opts { timeout, cwd: Some(&h), new_session: true }) {
        Ok(r) => r,
        Err(e) => return format!("Error: {e}"),
    };
    if r.timed_out {
        let tail: String = { let c: Vec<char> = r.stdout.chars().collect(); c[c.len().saturating_sub(6000)..].iter().collect() };
        return format!("Stopped after {} s. Output so far:\n{tail}", timeout as i64);
    }
    let mut out = r.stdout.clone();
    if !r.stderr.trim().is_empty() { out += &format!("\n[stderr]\n{}", r.stderr); }
    let n = out.chars().count();
    if n > 8000 {
        let c: Vec<char> = out.chars().collect();
        out = format!("[first {} characters cut]\n{}", n - 8000, c[n - 8000..].iter().collect::<String>());
    }
    let o = out.trim();
    format!("Exit code {}.\n{}", r.code, if o.is_empty() { "(no output)" } else { o })
}

fn cut60(t: &str) -> String {
    let c: Vec<char> = t.chars().collect();
    if c.len() > 60 { format!("{}…", c[..60].iter().collect::<String>()) } else { t.to_string() }
}

pub fn describe_action(name: &str, a: &Value) -> String {
    let or = |k: &str, d: &str| if truthy(a.g(k)) { py_str(&a[k]) } else { d.to_string() };
    if let Some(n) = name.strip_prefix("turbine_") {
        return match n {
            "open" => format!("open {} in Turbine", or("path", "a file")),
            "menu" => format!("pick {} in Turbine's menus", or("path", "a menu item")),
            "click" => format!("click {} in Turbine", or("target", "in the editor")),
            "type" => format!("type “{}” in Turbine", cut60(&py_str(a.get("text").unwrap_or(&Value::from(""))))),
            "key" => format!("press {} in Turbine", or("key", "a key")),
            _ => format!("{n} in Turbine"),
        };
    }
    match name {
        "launch_app" => {
            let app = if truthy(a.g("name")) { py_str(&a["name"]) } else { or("app", "an app") };
            format!("open {app}")
        }
        "click" => {
            let what = if truthy(a.g("name")) { py_str(&a["name"]) } else if truthy(a.g("text")) { py_str(&a["text"]) } else { String::new() };
            format!("click {}", if what.is_empty() { "on the screen".to_string() } else { format!("“{what}”") })
        }
        "click_window" => format!("click in window {}", or("window_id", "the window")),
        "send_keys" => format!("press {}", if truthy(a.g("keys")) { py_str(&a["keys"]) } else { or("chords", "keys") }),
        "type_text" => format!("type “{}”", cut60(&py_str(a.get("text").unwrap_or(&Value::from(""))))),
        "press_key" => format!("press {}", if truthy(a.g("key")) { py_str(&a["key"]) } else { or("keys", "a key") }),
        "resize_window" => format!("resize window {}", or("window_id", "the window")),
        "window_state" => format!("change state of window {}", or("window_id", "the window")),
        "diff_screenshots" => "compare screenshots".to_string(),
        "set_thought" => {
            let t = if truthy(a.g("task")) { py_str(&a["task"]) } else { or("thought", "working") };
            format!("update HUD: {}", cut60(&t))
        }
        "stress_test_app" => format!("stress test {}", or("app", "an app")),
        _ => name.replace('_', " "),
    }
}

pub fn system_prompt(computer: bool, commands: bool, turbine: bool) -> String {
    let mut extra = String::new();
    if turbine {
        extra += "The Turbine code editor is running and you can work it directly: turbine_look shows its widgets \
                  (ids, * marks focus) and screen as text, turbine_open opens a file, turbine_menu picks a menu item \
                  such as 'File/Save', turbine_click clicks a widget id, turbine_type types into what has focus, \
                  turbine_key presses keys such as 'Ctrl+S', turbine_read reads the active window's text and \
                  turbine_wait waits for text to show. For anything in Turbine use these tools, never the \
                  screen-reading ones; call turbine_look first and after each change, and save when you edit. ";
    }
    if computer {
        extra += "You can use the computer like the user does via Arbor-native computer use (ben-computer-use): \
                  list_apps, list_windows, focused_window, screenshot and diff_screenshots inspect what's on screen; \
                  launch_app, click_window, send_keys, type_text, resize_window, window_state and stress_test_app \
                  act on apps and windows (if using the legacy backend, get_app_state, click, press_key, scroll, \
                  set_value and perform_action are also available). Always call set_thought(task, thought) before \
                  taking actions so the live Skydive HUD shows what you are working on and thinking. \
                  Keep going until the task is done, then say briefly what you did. ";
    }
    if commands {
        extra += "run_command runs a bash command after the user allows it; use it for files, settings and \
                  system questions a command answers directly, and give a short 'why'. ";
    }
    format!("{}{extra}",
        "You are the voice assistant of the user's Linux desktop (hearth). Each message starts with the date and \
         time (and where the user is, when known). \
         Do what the user asks by calling tools; you may call several in a row. For music, call media \
         directly (it opens the player itself); 'play something' means media play. Never take an action the user didn't \
         ask for (don't open apps, files or websites unless asked). \
         For files the user 'edited yesterday' etc., work out the dates and pass modified_after/modified_before. \
         When a search finds what they asked to open, open the best match. If a search finds nothing, search again \
         right away with fewer filters (drop the kind, then widen the dates) before telling the user. \
         If nothing matches, say so in one sentence and offer one next step. Answer in one or two short, friendly sentences meant to be spoken aloud: no markdown, no lists, no file paths \
         unless asked. If you can't do something, say so plainly.")
}

/// Save or restore a llama.cpp server's processed assistant prompt (system
/// prompt + tools) on disk: --slot-save-path. Restoring ~60 MB of KV cache
/// takes a moment; reading the prompt again takes Inkling ~20 s. The file is
/// named after the prompt, so a changed prompt or setting misses and is saved
/// again. False when the server can't.
pub fn prompt_slot(p: &Provider, model: &str, tools: &[Value], system: &Value, action: &str) -> Result<bool> {
    if !p.is_llama() { return Ok(false); }
    let base = re!(r"/v1/chat/completions$").replace(&p.chat_url()?, "").to_string();
    let name = format!("hearth-assistant-{}.bin", slot_key(model, system, tools));
    let t0 = now();
    // A cold server behind its socket starts on this request (loading takes
    // ~10-30 s, more when room has to be made first).
    let (r, ok) = match http(&format!("{base}/slots/0?action={action}"), Some(&json!({"filename": name})), 360.0, None) {
        Ok(r) => { let ok = truthy(&r) && !truthy(r.g("error")); (r, ok) }
        Err(e) => (json!({"error": e.to_string()}), false),
    };
    let how = if ok { "ok".to_string() } else { format!("failed ({})", py_str(r.get("error").unwrap_or(&Value::Null))) };
    log(&format!("prompt {action} {name}: {how} in {:.1} s", now() - t0));
    Ok(ok)
}

/// The saved prompt's name: sha1 of json.dumps([model, system, tools],
/// sort_keys=True), as the Python hub named it (its files stay valid).
pub fn slot_key(model: &str, system: &Value, tools: &[Value]) -> String {
    use sha1::{Digest, Sha1};
    let text = dumps(&json!([model, system, tools]), &SORTED);
    let h = Sha1::digest(text.as_bytes());
    h.iter().map(|b| format!("{b:02x}")).collect::<String>()[..16].to_string()
}

/// The user's words, after the date, time and place (kept out of the system
/// prompt so it stays the same: the server's prompt cache and the saved
/// prompt's file name depend on it, and the place is empty until Weather has
/// a location).
pub fn user_message(text: &str, ctx: &Value) -> Value {
    let when = strftime("%A, %B %-d, %Y, %-I:%M %p", now());
    let place = if truthy(ctx.g("place")) { format!("; in {}", py_str(&ctx["place"])) } else { String::new() };
    json!({"role": "user", "content": format!("[{when}{place}] {text}")})
}

fn dry() -> bool { hearth_common::env("HEARTH_AI_DRYRUN").is_some() }

fn title(s: &str) -> String {
    let mut out = String::new();
    let mut start = true;
    for c in s.chars() {
        if c.is_alphabetic() { if start { out.extend(c.to_uppercase()); } else { out.extend(c.to_lowercase()); } start = false; }
        else { out.push(c); start = true; }
    }
    out
}

/// The media tool, over MPRIS in process (no playerctl). A player that
/// isn't running is started first (Spotify registers on the bus a few
/// seconds in).
pub fn media(action: &str, player: &str) -> String {
    use hearth_common::desktop::mpris;
    let player = player.trim().to_lowercase();
    let Ok(conn) = hearth_common::bus::session() else { return "The session bus isn't reachable.".into() };
    let mut found = mpris::find(&conn, &player);
    if !player.is_empty() && found.is_none() {
        if action != "play" { return format!("{} isn't running.", title(&player)); }
        let Some(exe) = which(&player) else {
            return format!("{} isn't running; open it with launch_app, then call media play.", title(&player));
        };
        if !dry() {
            let unit = format!("app-hearth-{player}-{}.service", std::process::id());
            let _ = hearth_common::systemd::Systemd::user()
                .and_then(|s| s.run_transient(&unit, &[exe.clone()], Vec::new()));
        }
        for _ in 0..30 {
            std::thread::sleep(Duration::from_millis(500));
            found = mpris::find(&conn, &player);
            if found.is_some() {
                std::thread::sleep(Duration::from_millis(1500));   // Spotify answers before it has loaded its last song
                break;
            }
        }
        if found.is_none() { return format!("Started {}, but it isn't ready to play yet.", title(&player)); }
    }
    let Some(p) = found else {
        return "No music or video player is running. Open one (for example Spotify) with media play and player.".into();
    };
    let line = |with_status: bool| {
        let (artist, song) = mpris::now(&conn, &p);
        let what = format!("{artist} - {song}");
        if with_status { format!("{}: {what}", mpris::status(&conn, &p)) } else { what }
    };
    if action == "now_playing" {
        let st = mpris::status(&conn, &p);
        return if st.is_empty() { "Nothing is playing.".into() } else { format!("{} ({})", line(true), p.name) };
    }
    if dry() {
        return if action == "play" || action == "toggle" { format!("Playing: {}", line(false)) } else { "Done.".into() };
    }
    let method = match action {
        "toggle" | "play-pause" => "PlayPause",
        "play" => "Play",
        "pause" => "Pause",
        "next" => "Next",
        "previous" => "Previous",
        "stop" => "Stop",
        other => return format!("Couldn't {other}: unknown action"),
    };
    if let Err(e) = mpris::command(&conn, &p, method) { return format!("Couldn't {action}: {e}"); }
    std::thread::sleep(Duration::from_millis(600));
    let now = line(true);
    if now.trim_matches([':', ' ', '-']).is_empty() { "Done.".into() } else { now }
}

/// Commands Claude may run itself as the assistant (Bash prefixes): what
/// hearth's own tools do, by hand. Everything else needs runCommands "allow".
const CLAUDE_COMMANDS: &[&str] = &["playerctl", "wpctl", "qalc", "xdg-open", "gtk-launch", "hearth-search", "date",
                                   "busctl --user call org.freedesktop.FileManager1"];
const CLAUDE_NOTE: &str = "Tools: the Arbor-native computer-use tools (list_apps, list_windows, focused_window, launch_app, \
    click_window, send_keys, type_text, resize_window, window_state, screenshot, diff_screenshots, set_thought, \
    stress_test_app; or legacy get_app_state/click/press_key) read and work the user's apps. Call \
    set_thought(task, thought) before actions so the live Skydive HUD shows what you're working on and thinking. \
    With Bash you can run: playerctl (music and videos over MPRIS: playerctl -p spotify play, pause, \
    next, metadata; use it for plain play/pause/skip), xdg-open 'spotify:search:<words>' (Spotify's \
    search; then click a result), wpctl (volume: wpctl set-volume \
    @DEFAULT_AUDIO_SINK@ 50%%), gtk-launch <desktop id> or xdg-open to open apps, files and URLs, \
    hearth-search --once '{\"q\": \"words\"}' to find files, qalc to calculate. \
    The user is waiting for a spoken answer, so don't waste steps, but when they ask you to find, browse, \
    scroll or choose something in an app, do it in the app: scroll and click as a person would. ";

pub struct Setup {
    pub tools: Vec<Value>,
    pub computer: bool,
    pub commands: bool,
    pub vision: bool,
    pub turbine: bool,
    pub system: Value,
}

/// What the fast model did before handing off.
pub struct HandOff { pub why: String, pub done: Vec<String> }

pub struct Assistant {
    pending: Mutex<HashMap<(i64, i64), mpsc::Sender<String>>>,
    pub cancelled: Mutex<HashSet<i64>>,
    warming: Mutex<()>,
}

impl Default for Assistant {
    fn default() -> Self { Assistant { pending: Default::default(), cancelled: Default::default(), warming: Mutex::new(()) } }
}

fn reply(rid: i64, text: &str, error: bool) {
    if error { emit(&json!({"type": "reply", "id": rid, "done": true, "error": true, "text": text})); }
    else { emit(&json!({"type": "reply", "id": rid, "done": true, "text": text})); }
}

impl Assistant {
    fn is_cancelled(&self, rid: i64) -> bool { self.cancelled.lock().unwrap().contains(&rid) }

    pub fn run_local_tool(&self, name: &str, args: &Value) -> Result<String> {
        Ok(match name {
            "search_files" => {
                let mut q = json!({"q": args.s("query"), "limit": 8});
                if args.t("kind") { set(&mut q, "kind", args["kind"].clone()); }
                if args.t("modified_after") { set(&mut q, "after", args["modified_after"].clone()); }
                if args.t("modified_before") { set(&mut q, "before", args["modified_before"].clone()); }
                let r = run(&["hearth-search", "--once", &dumps(&q, &PY)], 20.0)?;
                let items: Value = serde_json::from_str(if r.stdout.is_empty() { "[]" } else { &r.stdout }).unwrap_or(json!([]));
                let items = items.as_array().cloned().unwrap_or_default();
                if items.is_empty() { return Ok("No files found.".into()); }
                let out: Vec<Value> = items.iter().take(8).map(|i| json!({"path": i["path"], "kind": i["kind"],
                    "modified": if i.t("mtime") { strftime("%Y-%m-%d %H:%M", i.f("mtime")) } else { String::new() }})).collect();
                dumps(&Value::from(out), &PY)
            }
            "open_file" => {
                let p = expanduser(args.s("path"));
                if !exists(&p) { return Ok("That file doesn't exist.".into()); }
                if dry() { return Ok(format!("Opened {} (dry run).", basename(&p))); }
                hearth_common::apps::open(&p).map_err(|e| anyhow::anyhow!(e))?;
                format!("Opened {}.", basename(&p))
            }
            "reveal_file" => {
                let p = expanduser(args.s("path"));
                let uri = format!("file://{p}");
                hearth_common::desktop::show_items(&[&uri]).map_err(|e| anyhow::anyhow!(e))?;
                "Showing it in the file manager.".into()
            }
            "set_volume" | "change_volume" | "mute" => {
                // The shell owns the default output (Quickshell's PipeWire):
                // its `volume` IPC target, no wpctl.
                let (cmd, done): (Vec<String>, String) = if name == "set_volume" {
                    let v = (if args.has("percent") { args.f("percent") } else { 50.0 }).clamp(0.0, 150.0);
                    (vec!["set".into(), format!("{}", v.round() as i64)], format!("Volume set to {}%.", v as i64))
                } else if name == "change_volume" {
                    let d = if args.has("delta") { args.f("delta") } else { 10.0 };
                    (vec!["change".into(), format!("{}", d.round() as i64)],
                     format!("Volume turned {}.", if d >= 0.0 { "up" } else { "down" }))
                } else {
                    let muted = if args.has("muted") { args.t("muted") } else { true };
                    (vec!["mute".into(), muted.to_string()], if muted { "Muted.".into() } else { "Unmuted.".into() })
                };
                if dry() { return Ok(format!("{done} (dry run)")); }
                let argv: Vec<String> = ["hearth-ipc", "call", "volume"].iter().map(|s| s.to_string()).chain(cmd).collect();
                let r = run_opts(&argv, Opts { timeout: 5.0, ..Default::default() })?;
                if r.code == 0 { done } else { format!("Couldn't change the volume: {}", r.stderr.trim()) }
            }
            "media" => media(if args.has("action") { args.s("action") } else { "play" }, args.s("player")),
            "calculate" => {
                hearth_common::calc::eval(args.s("expression")).unwrap_or_else(|| "Couldn't calculate that.".into())
            }
            "web_search" | "open_url" => {
                let mut url = if name == "open_url" { args.s("url").to_string() }
                              else { format!("https://duckduckgo.com/?q={}", quote(args.s("query"), "/")) };
                if !re!(r"^https?://").is_match(&url) { url = format!("https://{url}"); }
                if dry() { return Ok("Opened the browser (dry run).".into()); }
                hearth_common::apps::open(&url).map_err(|e| anyhow::anyhow!(e))?;
                "Opened the browser.".into()
            }
            _ => "Unknown tool.".into(),
        })
    }

    /// Claude Code as the assistant: one `claude -p` run with its own agent
    /// loop (much quicker than a CLI start per step), the computer-use MCP
    /// server and a few commands; its tool calls stream to the card as steps.
    fn run_claude(&self, rid: i64, req: &Value, cfg: &Value, model: &str, p: &Provider) {
        let ctx = req.g("context");
        let computer = gs(cfg, "computerUse", "ask") != "off" && COMPUTER.available();
        let commands = gs(cfg, "runCommands", "ask") == "allow";
        let system = system_prompt(computer, false, false)
            .replace("Do what the user asks by calling tools; you may call several in a row. ", CLAUDE_NOTE);
        let mut allowed: Vec<String> = if commands { vec!["Bash".into()] } else { CLAUDE_COMMANDS.iter().map(|c| format!("Bash({c}:*)")).collect() };
        let mut argv: Vec<String> = [p.cli_bin().unwrap_or("claude"), "-p", "--output-format", "stream-json", "--verbose",
            "--no-session-persistence", "--setting-sources", "", "--strict-mcp-config", "--tools", "Bash",
            "--model", if !model.is_empty() && model != "default" { model } else { "sonnet" }, "--system-prompt", &system]
            .iter().map(|s| s.to_string()).collect();
        if computer {
            let exe = std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_else(|_| "hearth-helpers".into());
            argv.push("--mcp-config".into());
            argv.push(dumps(&json!({"mcpServers": {"computer": {"command": exe, "args": ["hearth-ai", "--computer-mcp"]}}}), &PY));
            if gs(cfg, "computerUse", "ask") == "allow" {
                allowed.push("mcp__computer".into());
            } else {   // reading needs no OK; acting waits for Settings > AI > Always
                let _ = COMPUTER.start();
                allowed.extend(COMPUTER.readonly().iter().map(|n| format!("mcp__computer__{n}")));
            }
        }
        argv.push("--allowedTools".into());
        argv.extend(allowed);
        let convo: String = req.arr("history").iter().map(|m| format!("{}: {}\n", title(m.s("role")), if truthy(m.g("content")) { py_str(&m["content"]) } else { String::new() })).collect();
        let text = user_message(req.s("text"), ctx)["content"].as_str().unwrap_or("").to_string();
        argv.push("--".into());
        argv.push(if convo.is_empty() { text } else { format!("Earlier in this conversation:\n{convo}\n{text}") });
        let cwd = format!("{}/hearth/claude-assistant", hearth_common::env("XDG_RUNTIME_DIR").unwrap_or_else(|| "/tmp".into()));
        let _ = std::fs::create_dir_all(&cwd);
        let t0 = now();
        let mut cmd = std::process::Command::new(&argv[0]);
        cmd.args(&argv[1..]).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped())
            .stdin(std::process::Stdio::null()).current_dir(&cwd);
        new_session(&mut cmd);
        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => { reply(rid, &format!("Claude couldn't answer: {e}"), true); return; }
        };
        let pid = child.id() as i64;
        let stdout = child.stdout.take().unwrap();
        let mut stderr = child.stderr.take().unwrap();
        let err_t = std::thread::spawn(move || { let mut s = String::new(); let _ = std::io::Read::read_to_string(&mut stderr, &mut s); s });
        let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        {
            let done = done.clone();
            std::thread::spawn(move || {
                for _ in 0..2400 {
                    if done.load(std::sync::atomic::Ordering::SeqCst) { return; }
                    std::thread::sleep(Duration::from_millis(100));
                }
                if !done.load(std::sync::atomic::Ordering::SeqCst) { let _ = kill(pid, 9); }
            });
        }
        let (mut answer, mut error) = (String::new(), String::new());
        use std::io::BufRead;
        for line in std::io::BufReader::new(stdout).lines() {
            let Ok(line) = line else { break };
            if self.is_cancelled(rid) {
                let _ = child.kill();
                let _ = child.wait();
                done.store(true, std::sync::atomic::Ordering::SeqCst);
                return;
            }
            let Ok(m) = serde_json::from_str::<Value>(&line) else { continue };
            if m.s("type") == "assistant" {
                for c in m.g("message").arr("content") {
                    if c.s("type") != "tool_use" { continue; }
                    let (mut name, mut args) = (c.s("name").to_string(), if truthy(c.g("input")) { c["input"].clone() } else { json!({}) });
                    if name == "Bash" {
                        args = json!({"command": args.s("command")});
                        name = "run_command".into();
                    } else if let Some(n) = name.strip_prefix("mcp__computer__") {
                        name = n.to_string();
                    }
                    emit(&json!({"type": "step", "id": rid, "name": name, "args": args}));
                }
            } else if m.s("type") == "result" {
                answer = if truthy(m.g("result")) { py_str(&m["result"]).trim().to_string() } else { String::new() };
                if m.t("is_error") { error = if answer.is_empty() { m.s("subtype").to_string() } else { answer.clone() }; }
            }
        }
        let status = child.wait();
        done.store(true, std::sync::atomic::Ordering::SeqCst);
        log(&format!("claude assistant: {:.1} s", now() - t0));
        if self.is_cancelled(rid) { return; }
        let code = status.ok().and_then(|s| s.code()).unwrap_or(-1);
        if !error.is_empty() || (code != 0 && answer.is_empty()) {
            let err = if !error.is_empty() { error } else { last_line(&err_t.join().unwrap_or_default(), &format!("exit {code}")) };
            reply(rid, &format!("Claude couldn't answer: {err}"), true);
        } else {
            reply(rid, if answer.is_empty() { "Done." } else { &answer }, false);
        }
    }

    fn wait_answer(&self, rid: i64, call: i64, ev: Value, timeout: f64) -> Option<String> {
        let (tx, rx) = mpsc::channel();
        self.pending.lock().unwrap().insert((rid, call), tx);
        emit(&ev);
        let got = rx.recv_timeout(Duration::from_secs_f64(timeout)).ok();
        self.pending.lock().unwrap().remove(&(rid, call));
        got
    }

    fn shell_tool(&self, rid: i64, call: i64, name: &str, args: &Value) -> String {
        self.wait_answer(rid, call, json!({"type": "tool", "id": rid, "call": call, "name": name, "args": args}), 15.0)
            .unwrap_or_else(|| "The desktop didn't answer.".into())
    }

    /// Ask the user (an Allow/Deny card in the shell). True when allowed.
    fn approve(&self, rid: i64, call: i64, kind: &str, title: &str, detail: &str) -> bool {
        let got = self.wait_answer(rid, call, json!({"type": "approve", "id": rid, "call": call, "kind": kind,
                                                      "title": title, "detail": detail}), 300.0);
        emit(&json!({"type": "approved", "id": rid, "call": call}));
        got.as_deref() == Some("allow")
    }

    pub fn tool_result(&self, rid: i64, call: i64, result: String) {
        if let Some(tx) = self.pending.lock().unwrap().get(&(rid, call)) { let _ = tx.send(result); }
    }

    /// The tools and system prompt of a request. The same for every request
    /// with the same settings, so a server's prompt cache can reuse them.
    fn setup(&self, cfg: &Value, p: &Provider, fast: bool) -> Setup {
        // Computer use and shell commands (Settings > AI), for models that
        // call tools themselves (the agent CLIs bring their own).
        let mut tools: Vec<Value> = TOOLS.clone();
        let (mut computer, mut commands, mut vision, mut turbine) = (false, false, false, false);
        if !p.is_cli() {
            if gs(cfg, "turbine", "ask") != "off" && TURBINE.available() {
                let tt = TURBINE.tools(false);
                turbine = !tt.is_empty();
                tools.extend(tt);
            }
            if gs(cfg, "computerUse", "ask") != "off" && COMPUTER.available() {
                vision = model_vision(p);
                let ct = COMPUTER.tools(vision);
                computer = !ct.is_empty();
                tools.extend(ct);
            }
            if gs(cfg, "runCommands", "ask") != "off" {
                tools.push(RUN_COMMAND.clone());
                commands = true;
            }
        }
        let mut content = system_prompt(computer, commands, turbine);
        if fast {
            tools.push(HAND_OFF.clone());
            content = format!("{FAST_NOTE}{content}");
        }
        Setup { tools, computer, commands, vision, turbine, system: json!({"role": "system", "content": content}) }
    }

    fn feature(cfg: &Value, req: &Value) -> Value {
        let f = cfg.g(if req.has("feature") { req.s("feature") } else { "assistant" });
        if truthy(f) { f.clone() } else { cfg["assistant"].clone() }
    }

    /// Get the assistant's model ready while the user is still talking: load
    /// it (making room) and have the server read the system prompt and tools,
    /// so the question that follows only adds its own words. The model still
    /// unloads after the usual idle time.
    pub fn warm(&self, req: &Value) {
        let Ok(_g) = self.warming.try_lock() else { return };
        let res = (|| -> Result<()> {
            let cfg = settings();
            let feature = Self::feature(&cfg, req);
            let (mut pid, mut model) = (gs(&feature, "provider", "ollama"), gs(&feature, "model", ""));
            let provs = providers(&cfg);
            let Some(mut p) = provs.get(&pid) else { return Ok(()) };
            if p.is_cli() { return Ok(()); }
            let fast = self.fast_route(&cfg, &pid, &model);
            if let Some((fpid, fmodel)) = &fast {
                let Some(fp) = provs.get(fpid) else { return Ok(()) };
                p = fp;
                pid = fpid.clone();
                model = fmodel.clone();
            }
            let t0 = now();
            let loaded = make_room_for(&pid, &model);
            let su = self.setup(&cfg, p, fast.is_some());
            if loaded {
                // Probably cached already; a 1-token request makes sure.
                p.chat(&model, &[su.system.clone(), user_message("", &Value::Null)], &su.tools, keep_minutes(&cfg),
                       reasoning(&cfg).as_deref(), Some(1))?;
            } else {
                self.prime(p, &model, &su.tools, &su.system, &cfg)?;
            }
            log(&format!("warmed {pid}{} in {:.1} s", if loaded { "" } else { " (loaded it)" }, now() - t0));
            Ok(())
        })();
        if let Err(e) = res { log(&format!("warm-up: {e:#}")); }
    }

    /// A model that just loaded: restore its saved assistant prompt, or read
    /// it once and save it for next time.
    fn prime(&self, p: &Provider, model: &str, tools: &[Value], system: &Value, cfg: &Value) -> Result<()> {
        if prompt_slot(p, model, tools, system, "restore")? { return Ok(()); }
        // The 1-token request also loads a model that's started on demand.
        p.chat(model, &[system.clone(), user_message("", &Value::Null)], tools, keep_minutes(cfg), reasoning(cfg).as_deref(), Some(1))?;
        prompt_slot(p, model, tools, system, "save")?;
        Ok(())
    }

    pub fn ask(&self, req: &Value) {
        let rid = num_i(req.g("id"));
        let cfg = settings();
        let feature = Self::feature(&cfg, req);
        let pid = if truthy(req.g("provider")) { py_str(&req["provider"]) } else { gs(&feature, "provider", "ollama") };
        let model = if truthy(req.g("model")) { py_str(&req["model"]) } else { gs(&feature, "model", "") };
        let provs = providers(&cfg);
        let Some(p) = provs.get(&pid) else {
            reply(rid, &format!("The assistant's AI ({pid}) is turned off. Choose one in Settings > AI."), true);
            return;
        };
        if p.is_cli() && !gb(&cfg, "allowCloud", false) {
            reply(rid, &format!("{} sends what you say to the cloud. Allow cloud AI in Settings > AI first.", p.label), true);
            return;
        }
        let mut req = req.clone();
        if let Some((fpid, fmodel)) = self.fast_route(&cfg, &pid, &model).filter(|f| provs.get(&f.0).is_some()) {
            let fp = provs.get(&fpid).unwrap();
            let Some(out) = self.run(rid, &req, &cfg, &fpid, &fmodel, fp, true) else { return };
            // Handed off: free the small model's memory for the big one.
            emit(&json!({"type": "step", "id": rid, "name": "hand_off", "args": {"why": out.why}}));
            let _ = fp.unload(&fmodel);
            if !out.done.is_empty() {
                let t = format!("{}\n(A quicker model already did: {}.)", req.s("text"), out.done.join("; "));
                set(&mut req, "text", t);
            }
        }
        self.run(rid, &req, &cfg, &pid, &model, p, false);
    }

    /// The small model to try first (provider, model), or None: only while the assistant's own model isn't loaded (once it is,
    /// it's the quicker one).
    fn fast_route(&self, cfg: &Value, pid: &str, model: &str) -> Option<(String, String)> {
        let f = cfg.g("fastAssistant");
        if !f.t("enabled") || !f.t("model") { return None; }
        let (fpid, fmodel) = (gs(f, "provider", "ollama"), py_str(&f["model"]));
        if fpid == pid && fmodel == model { return None; }
        let provs = providers(cfg);
        let fi = provs.0.iter().position(|p| p.id == fpid)?;
        if provs.0[fi].is_cli() || provs.get(pid).is_some_and(|m| m.is_cli()) { return None; }
        let st = ARB.last_or_snapshot();
        let key = crate::arbiter::key_of(pid, model);
        if st.arr("loaded").iter().any(|e| e.s("key") == key) { return None; }
        if !st.arr("installed").iter().any(|i| i.arr("runners").iter().any(|r| r.s("provider") == fpid && r.s("model") == fmodel)) {
            return None;
        }
        Some((fpid, fmodel))
    }

    /// One model's tool loop. Replies itself and returns None, or (the small
    /// model) returns what it did to hand off.
    #[allow(clippy::too_many_arguments)]
    fn run(&self, rid: i64, req: &Value, cfg: &Value, pid: &str, model: &str, p: &Provider, fast: bool) -> Option<HandOff> {
        note_user(&crate::arbiter::key_of(pid, model), if fast { "Quick assistant" } else { "Assistant" });
        if p.is_cli() && p.id == "claude" && !fast {
            self.run_claude(rid, req, cfg, model, p);
            return None;
        }
        let mut was_loaded = true;
        if !p.is_cli() {
            // A warm-up still running from Voice is loading the model or
            // restoring its saved prompt: wait, or this request's first step
            // races the restore (reads the whole prompt, then the restore
            // replaces the slot under it).
            drop(self.warming.lock().unwrap_or_else(|e| e.into_inner()));
            was_loaded = make_room_for(pid, model);
        }
        let su = self.setup(cfg, p, fast);
        if !was_loaded {
            // Typed questions (Search) get the saved prompt too.
            if let Err(e) = self.prime(p, model, &su.tools, &su.system, cfg) { log(&format!("prime: {e:#}")); }
        }
        let mut computer_ok = gs(cfg, "computerUse", "ask") == "allow";
        let mut turbine_ok = gs(cfg, "turbine", "ask") == "allow";
        let mut messages = vec![su.system.clone()];
        messages.extend(req.arr("history").iter().cloned());
        messages.push(user_message(req.s("text"), req.g("context")));
        let mut call = 0i64;
        let mut done: Vec<String> = Vec::new();
        let steps = if fast { 6 } else if su.computer || su.turbine { 30 } else { 8 };
        let res = (|| -> Result<Option<HandOff>> {
            for _ in 0..steps {
                if self.is_cancelled(rid) { return Ok(None); }
                let (text, calls, raw) = p.chat(model, &messages, &su.tools, keep_minutes(cfg), reasoning(cfg).as_deref(), None)?;
                if fast {
                    if let Some(c) = calls.iter().find(|c| c.name == "hand_off") {
                        let why = c.args.s("why").to_string();
                        log(&format!("fast model handed off: {why}"));
                        return Ok(Some(HandOff { why, done: done.clone() }));
                    }
                }
                if calls.is_empty() {
                    let t = text.trim();
                    reply(rid, if t.is_empty() { "Done." } else { t }, false);
                    return Ok(None);
                }
                if p.is_cli() {
                    messages.push(raw);
                } else {
                    let mut am = json!({"role": "assistant", "content": raw.s("content"),
                                        "tool_calls": raw.get("tool_calls").cloned().unwrap_or(Value::Null)});
                    if raw.t("reasoning_content") {
                        // Sent back as generated, so the next step's prompt
                        // starts with exactly the tokens the server holds;
                        // without it the server dropped the step's ~50
                        // generated tokens and read them again.
                        set(&mut am, "reasoning_content", raw["reasoning_content"].clone());
                    }
                    messages.push(am);
                }
                for c in &calls {
                    call += 1;
                    emit(&json!({"type": "step", "id": rid, "name": c.name, "args": c.args}));
                    let mut images: Vec<(String, String)> = Vec::new();
                    if self.is_cancelled(rid) { return Ok(None); }
                    let result: String = if SHELL_TOOLS.contains(&c.name.as_str()) {
                        self.shell_tool(rid, call, &c.name, &c.args)
                    } else if c.name == "run_command" && su.commands {
                        let cmdline = py_str(c.args.get("command").unwrap_or(&Value::from(""))).trim().to_string();
                        if cmdline.is_empty() {
                            "No command given.".into()
                        } else if gs(cfg, "runCommands", "ask") == "allow" || self.approve(rid, call, "command",
                                &if c.args.t("why") { py_str(&c.args["why"]) } else { "Run this command?".into() }, &cmdline) {
                            if dry() { "Exit code 0.\n(dry run)".into() } else { run_command(&cmdline, 120.0) }
                        } else {
                            "The user didn't allow that command. Don't retry it; ask what they'd like instead.".into()
                        }
                    } else if su.turbine && TURBINE.names().contains(&c.name) {
                        let acts = TURBINE.acts(&c.name);
                        if acts && !turbine_ok {
                            turbine_ok = self.approve(rid, call, "turbine", "Let the assistant work in Turbine?",
                                &format!("It wants to {}, and may keep typing and editing in Turbine until this request is done.",
                                         describe_action(&c.name, &c.args)));
                        }
                        if acts && !turbine_ok {
                            "The user didn't allow working in Turbine for this request. Stop and say so.".into()
                        } else {
                            match TURBINE.call(&c.name, &c.args) {
                                Ok((t, im)) => { images = im; t }
                                Err(e) => { TURBINE.stop(); format!("Error: {e:#}") }
                            }
                        }
                    } else if su.computer && COMPUTER.names().contains(&c.name) {
                        let acts = COMPUTER.acts(&c.name);
                        if acts && !computer_ok {
                            computer_ok = self.approve(rid, call, "computer", "Let the assistant use your computer?",
                                &format!("It wants to {}, and may keep clicking and typing in your apps until this request is done.",
                                         describe_action(&c.name, &c.args)));
                        }
                        if acts && !computer_ok {
                            "The user didn't allow using the computer for this request. Stop and say so.".into()
                        } else {
                            match COMPUTER.call(&c.name, &c.args) {
                                Ok((t, im)) => { images = im; t }
                                Err(e) => format!("Error: {e:#}"),
                            }
                        }
                    } else {
                        match self.run_local_tool(&c.name, &c.args) { Ok(r) => r, Err(e) => format!("Error: {e:#}") }
                    };
                    let mut tm = json!({"role": "tool", "content": result});
                    if p.is_llama() { if let Some(id) = &c.id { set(&mut tm, "tool_call_id", id.clone()); } }
                    if pid == "ollama" { set(&mut tm, "tool_name", c.name.clone()); }
                    if p.is_cli() { tm = json!({"role": "user", "content": format!("Result of {}: {result}", c.name)}); }
                    messages.push(tm);
                    done.push(format!("{} -> {}", c.name, result.chars().take(120).collect::<String>()));
                    if !images.is_empty() && su.vision {
                        // Tool messages can't carry images in the OpenAI format: hand it over as the user.
                        let (mime, data) = &images[0];
                        messages.push(json!({"role": "user", "content": [{"type": "text", "text": "The screenshot:"},
                            {"type": "image_url", "image_url": {"url": format!("data:{mime};base64,{data}")}}]}));
                    }
                }
            }
            if fast { return Ok(Some(HandOff { why: "too many steps".into(), done: done.clone() })); }
            reply(rid, "That took too many steps; I stopped.", false);
            Ok(None)
        })();
        match res {
            Ok(x) => x,
            Err(e) => {
                if let Some(h) = e.downcast_ref::<HttpError>().filter(|h| h.is_url_error()) {
                    if fast { return Some(HandOff { why: "the quick model isn't reachable".into(), done }); }
                    reply(rid, &format!("I can't reach {} ({}). Is it running? See Settings > AI.", p.label, h.reason()), true);
                } else {
                    if fast { return Some(HandOff { why: format!("the quick model failed: {e:#}"), done }); }
                    reply(rid, &format!("Something went wrong: {e:#}"), true);
                }
                None
            }
        }
    }
}

fn reasoning(cfg: &Value) -> Option<String> {
    let r = gs(cfg, "assistantReasoning", "low");
    if r.is_empty() { None } else { Some(r) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slot_names_match_python() {
        // python3 -c 'import json,hashlib; print(hashlib.sha1(json.dumps(["m", {"role": "system",
        //   "content": "hi é"}, [{"b": 1, "a": [1.5]}]], sort_keys=True).encode()).hexdigest()[:16])'
        let k = slot_key("m", &json!({"role": "system", "content": "hi é"}), &[json!({"b": 1, "a": [1.5]})]);
        assert_eq!(k, "f7300358d4b8a0f8");
    }

    #[test]
    fn descriptions() {
        assert_eq!(describe_action("turbine_open", &json!({"path": "/a.rs"})), "open /a.rs in Turbine");
        assert_eq!(describe_action("click", &json!({"name": "OK"})), "click “OK”");
        assert_eq!(describe_action("click", &json!({})), "click on the screen");
        assert_eq!(describe_action("scroll", &json!({})), "scroll");
        assert_eq!(describe_action("click_window", &json!({"window_id": 7})), "click in window 7");
        assert_eq!(describe_action("send_keys", &json!({"keys": "Ctrl+S"})), "press Ctrl+S");
        assert_eq!(describe_action("diff_screenshots", &json!({})), "compare screenshots");
        assert_eq!(describe_action("set_thought", &json!({"task": "Open settings"})), "update HUD: Open settings");
        assert_eq!(describe_action("stress_test_app", &json!({"app": "kog"})), "stress test kog");
        assert_eq!(title("spotify"), "Spotify");
        let sp = system_prompt(true, true, true);
        assert!(sp.contains("turbine_look"));
        assert!(sp.contains("set_thought"));
    }

    #[test]
    fn commands_run() {
        // (a login shell's profile may print a terminal title first)
        assert!(run_command("echo hi", 10.0).starts_with("Exit code 0.\n") && run_command("echo hi", 10.0).ends_with("hi"));
        let r = run_command("echo oops >&2; exit 3", 10.0);
        assert!(r.starts_with("Exit code 3.\n") && r.ends_with("\n[stderr]\noops"), "{r:?}");
        assert!(run_command("sleep 5", 0.5).starts_with("Stopped after 0 s"));
    }
}
