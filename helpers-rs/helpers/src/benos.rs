//! hearth-benos: benOS system detection, status snapshot, and streaming `ben` actions.
//!
//! Subcommands:
//!   hearth-benos detect
//!   hearth-benos status [--config-dir DIR]
//!   hearth-benos run <action> [--dry-run] [--gen N] [--config-dir DIR]

use anyhow::{Result, bail};
use hearth_common::{emit, env, env_flag, home, json};
use std::fs;
use std::io::{BufRead, BufReader};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, UNIX_EPOCH};

pub fn main(args: Vec<String>) -> Result<i32> {
    let sub = args.get(1).map(String::as_str).unwrap_or("status");
    let rest = if args.len() > 2 { &args[2..] } else { &[] };
    match sub {
        "detect" => {
            let os = read_os_release();
            emit(&json!({
                "isBenos": os.is_benos,
                "osId": os.id,
                "prettyName": os.pretty_name,
                "version": os.version,
            }));
            Ok(0)
        }
        "status" => {
            let cfg_override = flag_val(rest, "--config-dir").map(PathBuf::from);
            cmd_status(cfg_override.as_deref())?;
            Ok(0)
        }
        "run" => {
            let Some(action) = rest.first().map(String::as_str) else {
                bail!("usage: hearth-benos run <action> [--dry-run] [--gen N] [--config-dir DIR]");
            };
            let flags = &rest[1..];
            let dry_run = flags.iter().any(|a| a == "--dry-run");
            let gen_num = flag_val(flags, "--gen").and_then(|s| s.parse::<u64>().ok());
            let cfg_override = flag_val(flags, "--config-dir").map(PathBuf::from);
            let code = cmd_run(action, dry_run, gen_num, cfg_override.as_deref())?;
            Ok(code)
        }
        other => bail!("unknown subcommand: {other}"),
    }
}

fn flag_val<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.windows(2).find(|w| w[0] == name).map(|w| w[1].as_str())
}

struct OsInfo {
    is_benos: bool,
    id: String,
    pretty_name: String,
    version: String,
}

fn read_os_release() -> OsInfo {
    let mut id = String::new();
    let mut pretty = String::new();
    let mut version = String::new();
    if let Ok(text) = fs::read_to_string("/etc/os-release") {
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            let v = v.trim().trim_matches('"').trim_matches('\'').to_string();
            match k.trim() {
                "ID" => id = v,
                "PRETTY_NAME" => pretty = v,
                "VERSION" => version = v,
                "VERSION_ID" if version.is_empty() => version = v,
                _ => {}
            }
        }
    }
    let is_benos = match env("HEARTH_BENOS").map(|s| s.to_ascii_lowercase()).as_deref() {
        Some("1" | "true" | "yes") => true,
        Some("0" | "false" | "no") => false,
        _ => id.eq_ignore_ascii_case("benos"),
    };
    if is_benos && pretty.is_empty() {
        pretty = "benOS".into();
    }
    OsInfo {
        is_benos,
        id,
        pretty_name: pretty,
        version,
    }
}

fn ben_root() -> PathBuf {
    env("BEN_ROOT").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/ben"))
}

fn find_ben_bin() -> Option<PathBuf> {
    for p in [
        "/ben/profiles/system/sw/bin/ben",
        "/usr/bin/ben",
        "/usr/local/bin/ben",
    ] {
        let pb = PathBuf::from(p);
        if pb.is_file() {
            return Some(pb);
        }
    }
    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let cand = dir.join("ben");
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    None
}

fn find_config_dir(override_dir: Option<&Path>) -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(d) = override_dir {
        candidates.push(d.to_path_buf());
    }
    if let Some(d) = env("BENOS_CONFIG_DIR") {
        candidates.push(PathBuf::from(d));
    }
    candidates.push(PathBuf::from("/etc/benos"));
    candidates.push(home().join("src/benos-config"));
    for dir in candidates {
        if dir.join("ben.tsh").is_file() {
            return Some(dir);
        }
    }
    None
}

fn read_generations(root: &Path) -> (Option<u64>, Vec<hearth_common::Value>) {
    let dir = root.join("profiles");
    let current_name = fs::read_link(dir.join("system"))
        .ok()
        .map(|p| p.to_string_lossy().into_owned());
    let current_num = current_name
        .as_deref()
        .and_then(|s| s.strip_prefix("system-"))
        .and_then(|s| s.parse::<u64>().ok());

    let mut items: Vec<(u64, String, i64)> = Vec::new();
    if let Ok(rd) = fs::read_dir(&dir) {
        for entry in rd.flatten() {
            let fname = entry.file_name();
            let name = fname.to_string_lossy();
            let Some(num_str) = name.strip_prefix("system-") else { continue };
            let Ok(num) = num_str.parse::<u64>() else { continue };
            let target = fs::read_link(entry.path())
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default();
            let mtime = entry
                .path()
                .symlink_metadata()
                .ok()
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0);
            items.push((num, target, mtime));
        }
    }
    items.sort_by(|a, b| b.0.cmp(&a.0));
    let list = items
        .into_iter()
        .map(|(num, target, mtime)| {
            let short_target = target.strip_prefix("/ben/store/").unwrap_or(&target).to_string();
            let date = if mtime > 0 {
                chrono::DateTime::from_timestamp(mtime, 0)
                    .map(|dt| dt.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M").to_string())
                    .unwrap_or_default()
            } else {
                String::new()
            };
            json!({
                "number": num,
                "target": short_target,
                "current": current_num == Some(num),
                "mtime": mtime,
                "date": date,
            })
        })
        .collect();
    (current_num, list)
}

fn read_store_stats(root: &Path) -> (usize, u64, bool) {
    let store_dir = root.join("store");
    let Ok(rd) = fs::read_dir(&store_dir) else {
        return (0, 0, false);
    };
    let mut count = 0usize;
    let mut entries: Vec<PathBuf> = Vec::new();
    for entry in rd.flatten() {
        let name = entry.file_name();
        if name.to_string_lossy().starts_with('.') {
            continue;
        }
        count += 1;
        entries.push(entry.path());
    }
    // Sum allocated disk blocks with a strict time budget (400ms) so status is always snappy.
    let deadline = Instant::now() + Duration::from_millis(400);
    let mut bytes = 0u64;
    let mut complete = true;
    let mut stack = entries;
    while let Some(p) = stack.pop() {
        if Instant::now() > deadline {
            complete = false;
            break;
        }
        let Ok(meta) = fs::symlink_metadata(&p) else { continue };
        if meta.is_dir() {
            if let Ok(sub) = fs::read_dir(&p) {
                for e in sub.flatten() {
                    stack.push(e.path());
                }
            }
        } else if meta.is_file() {
            bytes = bytes.saturating_add(meta.blocks().saturating_mul(512));
        }
    }
    (count, bytes, complete)
}

fn git_status(dir: &Path) -> (String, usize) {
    if !dir.join(".git").exists() {
        return (String::new(), 0);
    }
    let branch = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["rev-parse", "--abbrev-ref", "HEAD"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default();
    let dirty = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["status", "--porcelain"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).lines().filter(|l| !l.trim().is_empty()).count())
        .unwrap_or(0);
    (branch, dirty)
}

fn cmd_status(cfg_override: Option<&Path>) -> Result<()> {
    let os = read_os_release();
    let root = ben_root();
    let kernel = fs::read_to_string("/proc/sys/kernel/osrelease")
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    let ben_bin = find_ben_bin();
    let daemon_sock = env("BEN_DAEMON_SOCKET").unwrap_or_else(|| "/run/ben-daemon.sock".into());
    let daemon_running = Path::new(&daemon_sock).exists();

    let config_dir = find_config_dir(cfg_override);
    let (git_branch, git_dirty) = config_dir
        .as_deref()
        .map(git_status)
        .unwrap_or_else(|| (String::new(), 0));
    let (current_gen, generations) = read_generations(&root);
    let (store_count, store_bytes, store_exact) = read_store_stats(&root);

    emit(&json!({
        "isBenos": os.is_benos,
        "osId": os.id,
        "prettyName": os.pretty_name,
        "version": os.version,
        "kernel": kernel,
        "benRoot": root.to_string_lossy(),
        "benAvailable": ben_bin.is_some(),
        "benBin": ben_bin.map(|p| p.to_string_lossy().into_owned()).unwrap_or_default(),
        "daemonRunning": daemon_running,
        "configDir": config_dir.as_ref().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default(),
        "configFile": config_dir.as_ref().map(|p| p.join("ben.tsh").to_string_lossy().into_owned()).unwrap_or_default(),
        "gitBranch": git_branch,
        "gitDirty": git_dirty,
        "currentGeneration": current_gen,
        "generations": generations,
        "store": {
            "path": root.join("store").to_string_lossy(),
            "count": store_count,
            "bytes": store_bytes,
            "exact": store_exact,
        }
    }));
    Ok(())
}

fn is_root() -> bool {
    fs::metadata("/proc/self").map(|m| m.uid() == 0).unwrap_or(false)
}

fn cmd_run(action: &str, dry_run: bool, gen_num: Option<u64>, cfg_override: Option<&Path>) -> Result<i32> {
    let config_dir = find_config_dir(cfg_override);
    let config_file = config_dir
        .as_ref()
        .map(|d| d.join("ben.tsh").to_string_lossy().into_owned())
        .unwrap_or_else(|| "ben.tsh".into());

    let (ben_args, needs_root): (Vec<String>, bool) = match action {
        "outdated" => (vec!["outdated".into()], false),
        "update" => (vec!["update".into()], false),
        "check" => (vec!["check".into()], false),
        "verify" => (vec!["store".into(), "verify".into()], false),
        "switch" => {
            let mut a = vec!["switch".into(), config_file.clone()];
            if dry_run {
                a.push("--dry-run".into());
            }
            (a, !dry_run)
        }
        "rollback" => {
            let mut a = vec!["rollback".into()];
            if let Some(n) = gen_num {
                a.push(n.to_string());
            }
            (a, true)
        }
        "gc" => {
            let mut a = vec!["gc".into()];
            if dry_run {
                a.push("--dry-run".into());
            }
            (a, !dry_run)
        }
        "home-sync" => {
            let mut a = vec!["home".into(), "--config".into(), config_file.clone(), "sync".into()];
            if dry_run {
                a.push("--dry-run".into());
            }
            (a, false)
        }
        "flatpak-sync" => {
            let mut a = vec!["flatpak".into(), "--config".into(), config_file.clone(), "sync".into()];
            if dry_run {
                a.push("--dry-run".into());
            }
            (a, false)
        }
        other => bail!("unknown benos action: {other}"),
    };

    let ben_bin = match find_ben_bin() {
        Some(p) => p,
        None => {
            let msg = "ben CLI was not found on PATH or in /ben/profiles/system/sw/bin/ben.";
            emit(&json!({ "type": "start", "action": action, "cmd": format!("ben {}", ben_args.join(" ")) }));
            emit(&json!({ "type": "line", "stream": "stderr", "text": msg }));
            emit(&json!({ "type": "done", "ok": false, "code": 127 }));
            return Ok(127);
        }
    };

    let use_pkexec = needs_root && !is_root();
    let display_cmd = if use_pkexec {
        format!("pkexec {} {}", ben_bin.display(), ben_args.join(" "))
    } else {
        format!("{} {}", ben_bin.display(), ben_args.join(" "))
    };
    emit(&json!({ "type": "start", "action": action, "cmd": display_cmd }));

    if env_flag("HEARTH_SESSION_DRYRUN") && needs_root {
        emit(&json!({ "type": "line", "stream": "stdout", "text": format!("[dry-run test session] would run: {display_cmd}") }));
        emit(&json!({ "type": "done", "ok": true, "code": 0 }));
        return Ok(0);
    }

    let mut cmd = if use_pkexec {
        let mut c = Command::new("pkexec");
        c.arg(&ben_bin);
        c.args(&ben_args);
        c
    } else {
        let mut c = Command::new(&ben_bin);
        c.args(&ben_args);
        c
    };
    if let Some(dir) = &config_dir {
        cmd.current_dir(dir);
    }
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            emit(&json!({ "type": "line", "stream": "stderr", "text": format!("Failed to start command: {e}") }));
            emit(&json!({ "type": "done", "ok": false, "code": 1 }));
            return Ok(1);
        }
    };

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let t_out = std::thread::spawn(move || {
        if let Some(out) = stdout {
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                emit(&json!({ "type": "line", "stream": "stdout", "text": line }));
            }
        }
    });
    let t_err = std::thread::spawn(move || {
        if let Some(err) = stderr {
            for line in BufReader::new(err).lines().map_while(Result::ok) {
                emit(&json!({ "type": "line", "stream": "stderr", "text": line }));
            }
        }
    });

    let status = child.wait()?;
    let _ = t_out.join();
    let _ = t_err.join();
    let code = status.code().unwrap_or(1);
    emit(&json!({ "type": "done", "ok": status.success(), "code": code }));
    Ok(code)
}
