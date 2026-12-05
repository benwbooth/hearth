//! hearth-sys: the shell's one-shot system calls, in process (CLAUDE.md: no
//! systemctl, timedatectl, busctl, notify-send, ps, kill). Each verb prints
//! its answer (text or one JSON line) and exits 0, or prints a sentence on
//! stderr and exits 1, so QML keeps reading stdout/stderr as before.
//!
//!   unit [--system] start|stop|restart|try-restart|reload|enable|disable|freeze|thaw|is-active UNIT
//!   unit-show [--system] UNIT [PROP...]        JSON {prop: text}
//!   unit-status UNIT [PROP...]                 unit-show plus "sockets": the MainPID's TCP sockets [{state, local, peer}]
//!   power poweroff|reboot|suspend|hibernate    via logind, never prompts
//!   can CanHibernate|CanSuspend|...            yes / no / challenge / na
//!   timezone | timezones | set-timezone ZONE
//!   notify [notify-send flags: -a -i -t -u -e -p -w -A key=label] SUMMARY [BODY]
//!   call [--system] DEST PATH IFACE METHOD [SIG ARG...]   JSON {"data": [...]}
//!   get-property [--system] DEST PATH IFACE PROP          JSON {"data": value}
//!   ps                                          JSON [{pid,cpu,rss,name}] of this user's processes, busiest first
//!   kill [-SIG] PID...
//!   trash PATH...                               the freedesktop trash (no gio)
//!   play [--volume 0..1] FILE.oga               a sound effect through PipeWire (pw_audio)
//!   touch|rm|mkdir [--private] PATH...         (mkdir makes parents; rm ignores missing; touch makes parents)
//!   write [--private] PATH TEXT                 atomically (temp file + rename), parents made; --private = 0600
//!   copy SRC DEST                               parents made
//!   read-glob GLOB                              JSON {path: text} of the matching files
//!   ls DIR [SUFFIX]                             names in DIR (ending in SUFFIX, which is cut off)
//!   kill-procs REGEX VAR                        SIGTERM this user's processes whose command line matches
//!                                               REGEX and whose environment has our value of VAR
//!   desktop-file ID                             JSON {path, real, modified} of the app's .desktop file
//!   desktop-file-local ID                       copy the app's .desktop file into ~/.local/share/applications
//!                                               (if not there yet, made writable) and print its path
//!   autostart on|off ID                         copy its .desktop file into ~/.config/autostart, or remove it
//!   arbor-config-write PATH TEXT                write if changed, after `arbor validate` accepts it
//!   greeter-mirror DIR SRC [removed]            copy an arbor config piece for the login screen
//!   capslock                                    1 or 0
//!   hypr [-j] COMMAND...                        Hyprland's socket, as hyprctl (prints the reply)
//!   hyprlock                                    start hyprlock (the fallback locker) unless it runs
//!   icon-index                                  Breeze's symbolic icons: "BASE\tdark/\tlight/", then
//!                                               "name\tcategory\tdarkMask\tlightMask" (16=1 22=2 24=4 32=8)
//!   ddc-detect | ddc-get BUS | ddc-set BUS N    monitor brightness over DDC/CI (helpers/src/ddc.rs)
//!   wait-file PATH [MS]                         exit 0 once PATH exists and isn't empty (default 5000 ms)
//!   save-image SRC OUT png|jpg|webp QUALITY AUTO  save a PNG as OUT (libvips); AUTO=1 picks
//!                                               name_1, name_2... when OUT is taken; prints where
//!   hid-watch                                   JSON lines: {"present": [names in /sys/bus/hid/devices]},
//!                                               then {"add"|"remove": name} from kernel uevents
//!   bookmarks BROWSER FILE ICON...              JSON [{name, url, browser, icon}] from Chromium-style
//!                                               Bookmarks files (triplets; unreadable files skipped)
//!   scripts DIR                                 JSON [{path, title}]: executables, titled by a
//!                                               "title:" or "@raycast.title" line
//!   hw                                          JSON {gpus: [{card, dev, temp, display, vramTotal, name}],
//!                                               cpuTemp, net: [...]} (the menu bar's monitors)
//!   df                                          JSON [{source, used, size, target}] of real filesystems
//!   lock-probe PAMDIR                           4 lines: password PAM service, fingerprint service,
//!                                               real name, avatar file (the lock screen's setup)
//!   ln TARGET LINK                              symlink, replacing LINK, parents made
//!   check which:CMD exists:PATH unit-file:NAME icons:THEME/cursors  JSON {"which:CMD": true, ...}
//!   cursor THEME SIZE                           the pointer theme for apps: dconf, GTK settings.ini,
//!                                               ~/.icons/default, X resources (Xcursor.*)
//!   dconf-write KEY GVARIANT | dconf-reset KEY | dconf-dump [PREFIX]

use std::time::Duration;

use anyhow::{Result, bail};
use hearth_common::systemd::{Systemd, login, notify, timedate};
use hearth_common::{bus, emit, json};
use serde_json::Value;

pub fn main(args: Vec<String>) -> Result<i32> {
    let mut a: Vec<String> = args.into_iter().skip(1).collect();
    if a.is_empty() { bail!("usage: hearth-sys VERB ARGS... (see helpers/src/sys.rs)"); }
    let verb = a.remove(0);
    let system = take_flag(&mut a, "--system");
    let r: Result<(), String> = match verb.as_str() {
        "unit" => unit(system, &a),
        "unit-show" => {
            let Some(u) = a.first() else { return usage() };
            let props: Vec<&str> = a[1..].iter().map(String::as_str).collect();
            Systemd::new(!system).map(|s| emit(&Value::Object(s.props_text(u, &props))))
        }
        "unit-status" => {
            let Some(u) = a.first() else { return usage() };
            let props: Vec<&str> = a[1..].iter().map(String::as_str).collect();
            Systemd::new(!system).map(|s| {
                let mut m = s.props_text(u, &props);
                let pid: u32 = s.props_text(u, &["MainPID"]).get("MainPID").and_then(|v| v.as_str()?.parse().ok()).unwrap_or(0);
                m.insert("sockets".into(), Value::Array(if pid > 0 { tcp_sockets(pid) } else { Vec::new() }));
                emit(&Value::Object(m));
            })
        }
        "power" => login::power(a.first().map(String::as_str).unwrap_or("")),
        "can" => { println!("{}", login::can(a.first().map(String::as_str).unwrap_or("CanPowerOff"))); Ok(()) }
        "timezone" => { println!("{}", timedate::zone()); Ok(()) }
        "timezones" => { for z in timedate::zones() { println!("{z}"); } Ok(()) }
        "set-timezone" => timedate::set_zone(a.first().map(String::as_str).unwrap_or("")),
        "notify" => notify_send(&a),
        "call" => call(system, &a),
        "get-property" => get_property(system, &a),
        "ps" => { emit(&Value::Array(ps())); Ok(()) }
        "kill" => kill(&a),
        "trash" => a.iter().try_for_each(|p| hearth_common::desktop::trash(p)),
        "play" => play(&a),
        "touch" | "rm" | "mkdir" => {
            let private = take_flag(&mut a, "--private");
            files(&verb, &a, private)
        }
        "write" => {
            let private = take_flag(&mut a, "--private");
            match a.as_slice() {
                [path, text, ..] => write_file(path, text, private),
                _ => Err("write PATH TEXT".into()),
            }
        }
        "copy" => match a.as_slice() {
            [src, dest, ..] => parent(dest).and_then(|_| std::fs::copy(src, dest).map(|_| ()).map_err(|e| format!("{dest}: {e}"))),
            _ => Err("copy SRC DEST".into()),
        },
        "read-glob" => {
            let mut m = serde_json::Map::new();
            for p in glob::glob(a.first().map(String::as_str).unwrap_or("")).into_iter().flatten().flatten() {
                if let Ok(t) = std::fs::read_to_string(&p) { m.insert(p.to_string_lossy().into_owned(), Value::String(t)); }
            }
            emit(&Value::Object(m));
            Ok(())
        }
        "ls" => {
            let suffix = a.get(1).map(String::as_str).unwrap_or("");
            let mut names: Vec<String> = std::fs::read_dir(a.first().map(String::as_str).unwrap_or(".")).into_iter().flatten().flatten()
                .filter_map(|e| e.file_name().to_str().and_then(|n| n.strip_suffix(suffix)).map(String::from))
                .filter(|n| !n.starts_with('.')).collect();
            names.sort();
            for n in names { println!("{n}"); }
            Ok(())
        }
        "kill-procs" => match a.as_slice() {
            [re, var, ..] => kill_procs(re, var),
            _ => Err("kill-procs REGEX VAR".into()),
        },
        "desktop-file" => match desktop_file(a.first().map(String::as_str).unwrap_or("")) {
            Some(p) => {
                let real = std::fs::canonicalize(&p).unwrap_or_else(|_| p.clone());
                let modified = if real.starts_with("/nix/store") { String::new() } else {
                    std::fs::metadata(&real).and_then(|m| m.modified()).ok()
                        .map(|t| chrono::DateTime::<chrono::Local>::from(t).format("%Y-%m-%d %H:%M").to_string()).unwrap_or_default()
                };
                emit(&json!({"path": p, "real": real, "modified": modified}));
                Ok(())
            }
            None => Err("no desktop file".into()),
        },
        "desktop-file-local" => desktop_file_local(a.first().map(String::as_str).unwrap_or("")).map(|p| println!("{p}")),
        "autostart" => match a.as_slice() {
            [on, id, ..] => autostart(on == "on", id),
            _ => Err("autostart on|off ID".into()),
        },
        "arbor-config-write" => match a.as_slice() {
            [path, text, ..] => arbor_config_write(path, text),
            _ => Err("arbor-config-write PATH TEXT".into()),
        },
        "greeter-mirror" => match a.as_slice() {
            [dir, src, rest @ ..] => greeter_mirror(dir, src, rest.first().is_some_and(|r| r == "removed")),
            _ => Err("greeter-mirror DIR SRC [removed]".into()),
        },
        "lock-probe" => { lock_probe(a.first().map(String::as_str).unwrap_or("/etc/pam.d")); Ok(()) }
        "hw" => { emit(&hw()); Ok(()) }
        "df" => { emit(&Value::Array(df())); Ok(()) }
        "bookmarks" => { emit(&Value::Array(bookmarks(&a))); Ok(()) }
        "scripts" => { emit(&Value::Array(scripts(a.first().map(String::as_str).unwrap_or("")))); Ok(()) }
        "hid-watch" => hid_watch(),
        "wait-file" => {
            let path = a.first().cloned().unwrap_or_default();
            let ms: u64 = a.get(1).and_then(|m| m.parse().ok()).unwrap_or(5000);
            let end = std::time::Instant::now() + Duration::from_millis(ms);
            loop {
                if std::fs::metadata(&path).is_ok_and(|m| m.len() > 0) { break Ok(()); }
                if std::time::Instant::now() >= end { break Err(String::new()); }
                std::thread::sleep(Duration::from_millis(50));
            }
        }
        "save-image" => match a.as_slice() {
            [src, out, fmt, q, auto, ..] => save_image(src, out, fmt, q.parse().unwrap_or(92), auto == "1").map(|p| print!("{p}")),
            _ => Err("save-image SRC OUT FMT QUALITY AUTO".into()),
        },
        "ddc-detect" => { emit(&Value::Array(crate::ddc::detect())); Ok(()) }
        "ddc-get" => a.first().and_then(|b| b.parse().ok()).ok_or_else(|| "ddc-get BUS".to_string())
            .and_then(crate::ddc::brightness_line).map(|l| println!("{l}")),
        "ddc-set" => match (a.first().and_then(|b| b.parse().ok()), a.get(1).and_then(|v| v.parse().ok())) {
            (Some(bus), Some(v)) => crate::ddc::set_brightness(bus, v),
            _ => Err("ddc-set BUS VALUE".into()),
        },
        "icon-index" => { icon_index(); Ok(()) }
        "hypr" => {
            let json = take_flag(&mut a, "-j");
            let cmd = a.join(" ");
            hearth_common::hypr::request(&if json { format!("j/{cmd}") } else { cmd }).map(|r| print!("{r}"))
        }
        "hyprlock" => {
            if hearth_common::procs::by_name("hyprlock").is_empty() {
                if let Some(h) = hearth_common::which("hyprlock") {
                    use std::os::unix::process::CommandExt;
                    let mut c = std::process::Command::new(h);
                    c.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
                    unsafe { c.pre_exec(|| { libc::setsid(); Ok(()) }); }
                    let _ = c.spawn();
                }
            }
            Ok(())
        }
        "capslock" => {
            let on = glob::glob("/sys/class/leds/*::capslock/brightness").into_iter().flatten().flatten()
                .any(|p| std::fs::read_to_string(p).is_ok_and(|t| t.trim() != "0"));
            println!("{}", if on { 1 } else { 0 });
            Ok(())
        }
        "ln" => match a.as_slice() {
            [target, link, ..] => symlink(target, link),
            _ => Err("ln TARGET LINK".into()),
        },
        "check" => { emit(&check(&a)); Ok(()) }
        "cursor" => match a.as_slice() {
            [theme, size, ..] => cursor(theme, size),
            _ => Err("cursor THEME SIZE".into()),
        },
        "dconf-write" => match a.as_slice() {
            [key, text, ..] => crate::portal::gvariant_value(text)
                .ok_or_else(|| format!("{text:?} isn't a GVariant value"))
                .and_then(|v| crate::dconf::write(key, Some(v))),
            _ => Err("dconf-write KEY VALUE".into()),
        },
        "dconf-reset" => crate::dconf::write(a.first().map(String::as_str).unwrap_or(""), None),
        // Debug aid: the user dconf database as dconf dump would see it.
        "dconf-dump" => {
            for (k, v) in crate::dconf::dump(a.first().map(String::as_str).unwrap_or("/")) { println!("{k}={}", &*v); }
            Ok(())
        }
        _ => return usage(),
    };
    match r {
        Ok(()) => Ok(0),
        Err(e) => { if !e.is_empty() { eprintln!("{e}"); } Ok(1) }
    }
}

fn usage() -> Result<i32> {
    eprintln!("hearth-sys: unknown verb or missing argument (see helpers/src/sys.rs)");
    Ok(2)
}

fn take_flag(a: &mut Vec<String>, flag: &str) -> bool {
    let n = a.len();
    a.retain(|x| x != flag);
    a.len() != n
}

fn unit(system: bool, a: &[String]) -> Result<(), String> {
    let [verb, unit, ..] = a else { return Err("unit VERB UNIT".into()) };
    let s = Systemd::new(!system)?;
    match verb.as_str() {
        "enable" | "disable" => s.enable(unit, verb == "enable"),
        "freeze" | "thaw" => s.freeze(unit, verb == "freeze"),
        "is-active" => {
            let st = s.active_state(unit);
            println!("{st}");
            if st == "active" { Ok(()) } else { Err(String::new()) }
        }
        v => s.job(v, unit, Duration::from_secs(300)),
    }
}

// ------------------------------------------------------------- notify-send

fn notify_send(a: &[String]) -> Result<(), String> {
    let (mut app, mut icon, mut expire, mut urgency) = ("hearth".to_string(), String::new(), -1i32, None);
    let (mut transient, mut print_id, mut wait) = (false, false, false);
    let mut actions = Vec::new();
    let mut rest = Vec::new();
    let mut it = a.iter();
    while let Some(x) = it.next() {
        match x.as_str() {
            "-a" | "--app-name" => app = it.next().cloned().unwrap_or_default(),
            "-i" | "--icon" => icon = it.next().cloned().unwrap_or_default(),
            "-t" | "--expire-time" => expire = it.next().and_then(|s| s.parse().ok()).unwrap_or(-1),
            "-u" | "--urgency" => urgency = match it.next().map(String::as_str) {
                Some("low") => Some(0), Some("critical") => Some(2), _ => Some(1),
            },
            "-e" | "--transient" => transient = true,
            "-p" | "--print-id" => print_id = true,
            "-w" | "--wait" => wait = true,
            "-A" | "--action" => if let Some(s) = it.next() {
                let (k, l) = s.split_once('=').unwrap_or((s, s));
                actions.push((k.to_string(), l.to_string()));
            },
            "--" => rest.extend(it.by_ref().cloned()),
            _ => rest.push(x.clone()),
        }
    }
    let summary = rest.first().cloned().unwrap_or_default();
    let body = rest.get(1).cloned().unwrap_or_default();
    let n = notify::Note {
        app: &app, icon: &icon, summary: &summary, body: &body, actions,
        expire_ms: expire, urgency, transient, replaces: 0,
    };
    // Actions only come back to a client that waits (notify-send's rule too).
    if wait || !n.actions.is_empty() {
        return notify::send_and_wait(&n,
            |id| if print_id { println!("{id}"); flush() },
            |key| { println!("{key}"); flush() });
    }
    let conn = bus::session().map_err(|e| e.to_string())?;
    let id = notify::send(&conn, &n)?;
    if print_id { println!("{id}"); }
    Ok(())
}

fn flush() { use std::io::Write; let _ = std::io::stdout().flush(); }

// ------------------------------------------------------------- generic D-Bus

fn conn(system: bool) -> Result<zbus::blocking::Connection, String> {
    if system { bus::system() } else { bus::session() }.map_err(|e| e.to_string())
}

/// busctl-style arguments: a signature, then one word per value (an array
/// is a count, then its items). Basic types and arrays of them only.
fn parse_args(sig: &str, words: &[String]) -> Result<Vec<zbus::zvariant::Value<'static>>, String> {
    use zbus::zvariant::Value as V;
    fn one(t: char, w: &str) -> Result<V<'static>, String> {
        let bad = || format!("{w:?} isn't a {t}");
        Ok(match t {
            's' => V::from(w.to_string()),
            'o' => V::from(zbus::zvariant::ObjectPath::try_from(w.to_string()).map_err(|_| bad())?),
            'b' => V::from(matches!(w, "true" | "yes" | "1")),
            'y' => V::from(w.parse::<u8>().map_err(|_| bad())?),
            'n' => V::from(w.parse::<i16>().map_err(|_| bad())?),
            'q' => V::from(w.parse::<u16>().map_err(|_| bad())?),
            'i' => V::from(w.parse::<i32>().map_err(|_| bad())?),
            'u' => V::from(w.parse::<u32>().map_err(|_| bad())?),
            'x' => V::from(w.parse::<i64>().map_err(|_| bad())?),
            't' => V::from(w.parse::<u64>().map_err(|_| bad())?),
            'd' => V::from(w.parse::<f64>().map_err(|_| bad())?),
            _ => return Err(format!("type {t} isn't supported here")),
        })
    }
    /// The length of the complete type at the start of `s` ("a(ss)s" -> 5).
    fn type_len(s: &[char]) -> Result<usize, String> {
        match s.first() {
            Some('a') => Ok(1 + type_len(&s[1..])?),
            Some('(') => {
                let mut i = 1;
                while s.get(i) != Some(&')') {
                    if i >= s.len() { return Err("unclosed ( in signature".into()); }
                    i += type_len(&s[i..])?;
                }
                Ok(i + 1)
            }
            Some(_) => Ok(1),
            None => Err("signature ended early".into()),
        }
    }
    /// One value of complete type `t`, taking its words from `w`.
    fn value(t: &[char], w: &mut std::slice::Iter<'_, String>) -> Result<V<'static>, String> {
        match t[0] {
            'a' => {
                let et: String = t[1..].iter().collect();
                let n: usize = w.next().and_then(|x| x.parse().ok()).ok_or("array count missing")?;
                let sig = zbus::zvariant::Signature::try_from(et.as_str()).map_err(|e| e.to_string())?;
                let mut arr = zbus::zvariant::Array::new(&sig);
                for _ in 0..n { arr.append(value(&t[1..], w)?).map_err(|e| e.to_string())?; }
                Ok(V::Array(arr))
            }
            '(' => {
                let mut b = zbus::zvariant::StructureBuilder::new();
                let mut i = 1;
                while t[i] != ')' {
                    let l = type_len(&t[i..])?;
                    b = b.append_field(value(&t[i..i + l], w)?);
                    i += l;
                }
                Ok(V::Structure(b.build().map_err(|e| e.to_string())?))
            }
            c => one(c, w.next().ok_or("too few arguments")?),
        }
    }
    let sig: Vec<char> = sig.chars().collect();
    let mut out = Vec::new();
    let mut w = words.iter();
    let mut i = 0;
    while i < sig.len() {
        let l = type_len(&sig[i..])?;
        out.push(value(&sig[i..i + l], &mut w)?);
        i += l;
    }
    Ok(out)
}

fn call(system: bool, a: &[String]) -> Result<(), String> {
    let [dest, path, iface, method, rest @ ..] = a else { return Err("call DEST PATH IFACE METHOD [SIG ARG...]".into()) };
    let c = conn(system)?;
    let values = match rest.split_first() {
        Some((sig, words)) => parse_args(sig, words)?,
        None => Vec::new(),
    };
    let p = hearth_common::proxy(&c, dest, path, iface).map_err(|e| e.to_string())?;
    let reply = if values.is_empty() {
        p.call_method(method.as_str(), &())
    } else {
        let mut b = zbus::zvariant::StructureBuilder::new();
        for v in values { b = b.append_field(v); }
        p.call_method(method.as_str(), &b.build().map_err(|e| e.to_string())?)
    }.map_err(|e| e.to_string())?;
    let body = reply.body();
    let data = if body.signature().to_string().is_empty() {
        Vec::new()
    } else {
        match body.deserialize::<zbus::zvariant::Structure>() {
            Ok(s) => s.fields().iter().map(bus::to_json).collect(),
            Err(e) => return Err(e.to_string()),
        }
    };
    emit(&json!({"data": data}));
    Ok(())
}

fn get_property(system: bool, a: &[String]) -> Result<(), String> {
    let [dest, path, iface, prop, ..] = a else { return Err("get-property DEST PATH IFACE PROP".into()) };
    let c = conn(system)?;
    let p = hearth_common::proxy(&c, dest, path, "org.freedesktop.DBus.Properties").map_err(|e| e.to_string())?;
    let v: zbus::zvariant::OwnedValue = p.call("Get", &(iface.as_str(), prop.as_str())).map_err(|e| e.to_string())?;
    emit(&json!({"data": bus::to_json(&v)}));
    Ok(())
}

// ------------------------------------------------------------- processes

/// This user's processes from /proc: pid, lifetime CPU % (what `ps -o pcpu`
/// shows), resident KiB, command name. Busiest first.
fn ps() -> Vec<Value> {
    let uid = hearth_common::passwd::uid();
    let hz = unsafe { libc::sysconf(libc::_SC_CLK_TCK) }.max(1) as f64;
    let page_kb = (unsafe { libc::sysconf(libc::_SC_PAGESIZE) }.max(4096) / 1024) as u64;
    let uptime: f64 = std::fs::read_to_string("/proc/uptime").ok()
        .and_then(|s| s.split_whitespace().next()?.parse().ok()).unwrap_or(0.0);
    let me = std::process::id();
    let mut rows: Vec<(f64, Value)> = Vec::new();
    let Ok(dir) = std::fs::read_dir("/proc") else { return Vec::new() };
    for ent in dir.flatten() {
        let Some(pid) = ent.file_name().to_str().and_then(|s| s.parse::<u32>().ok()) else { continue };
        if pid == me { continue; }
        use std::os::unix::fs::MetadataExt;
        if ent.metadata().map(|m| m.uid()).ok() != Some(uid) { continue; }
        let Ok(stat) = std::fs::read_to_string(format!("/proc/{pid}/stat")) else { continue };
        // comm is in parentheses and may hold spaces: split at the last ')'.
        let (Some(open), Some(close)) = (stat.find('('), stat.rfind(')')) else { continue };
        let name = stat[open + 1..close].to_string();
        let f: Vec<&str> = stat[close + 2..].split(' ').collect();
        // After comm: state(0) ... utime(11) stime(12) ... starttime(19) ... rss(21)
        let num = |i: usize| f.get(i).and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
        if f.first() == Some(&"Z") { continue; }
        let secs = (num(11) + num(12)) as f64 / hz;
        let age = uptime - num(19) as f64 / hz;
        let cpu = if age > 0.0 { (secs / age * 1000.0).round() / 10.0 } else { 0.0 };
        rows.push((cpu, json!({"pid": pid, "cpu": cpu, "rss": num(21) * page_kb, "name": name})));
    }
    rows.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    rows.into_iter().map(|r| r.1).collect()
}

fn kill(a: &[String]) -> Result<(), String> {
    let mut sig = libc::SIGTERM;
    let mut failed = Vec::new();
    for x in a {
        if let Some(s) = x.strip_prefix('-') {
            sig = signal_number(s).ok_or_else(|| format!("unknown signal {s}"))?;
            continue;
        }
        let pid: i32 = x.parse().map_err(|_| format!("{x:?} isn't a process id"))?;
        if pid <= 0 { return Err("refusing to signal a process group".into()); }
        if unsafe { libc::kill(pid, sig) } != 0 { failed.push(format!("{pid}: {}", std::io::Error::last_os_error())); }
    }
    if failed.is_empty() { Ok(()) } else { Err(failed.join("\n")) }
}

fn signal_number(s: &str) -> Option<i32> {
    if let Ok(n) = s.parse() { return Some(n); }
    Some(match s.trim_start_matches("SIG") {
        "TERM" => libc::SIGTERM, "KILL" => libc::SIGKILL, "INT" => libc::SIGINT,
        "HUP" => libc::SIGHUP, "STOP" => libc::SIGSTOP, "CONT" => libc::SIGCONT,
        "QUIT" => libc::SIGQUIT, "USR1" => libc::SIGUSR1, "USR2" => libc::SIGUSR2,
        _ => return None,
    })
}

// ------------------------------------------------------------- files

fn parent(path: &str) -> Result<(), String> {
    match std::path::Path::new(path).parent() {
        Some(d) if !d.as_os_str().is_empty() => std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display())),
        _ => Ok(()),
    }
}

fn files(verb: &str, paths: &[String], private: bool) -> Result<(), String> {
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
    for p in paths {
        let r = match verb {
            "mkdir" => std::fs::DirBuilder::new().recursive(true).mode(if private { 0o700 } else { 0o777 }).create(p),
            "rm" => match std::fs::remove_file(p) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                r => r,
            },
            _ => {
                parent(p)?;
                std::fs::OpenOptions::new().create(true).append(true).mode(if private { 0o600 } else { 0o666 })
                    .open(p).map(|_| ())
            }
        };
        r.map_err(|e| format!("{p}: {e}"))?;
    }
    Ok(())
}

fn write_atomic(path: &str, text: &str) -> Result<(), String> { write_file(path, text, false) }

/// Writes `text` to `path` through a temp file + rename; `private` = 0600.
fn write_file(path: &str, text: &str, private: bool) -> Result<(), String> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    parent(path)?;
    let tmp = format!("{path}.tmp{}", std::process::id());
    let r = std::fs::OpenOptions::new().create(true).write(true).truncate(true)
        .mode(if private { 0o600 } else { 0o666 }).open(&tmp)
        .and_then(|mut f| f.write_all(text.as_bytes()))
        .and_then(|_| std::fs::rename(&tmp, path));
    r.map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("{path}: {e}")
    })
}

fn symlink(target: &str, link: &str) -> Result<(), String> {
    parent(link)?;
    let tmp = format!("{link}.tmp{}", std::process::id());
    let _ = std::fs::remove_file(&tmp);
    std::os::unix::fs::symlink(target, &tmp).and_then(|_| std::fs::rename(&tmp, link))
        .map_err(|e| format!("{link}: {e}"))
}

fn check(items: &[String]) -> Value {
    let mut out = serde_json::Map::new();
    let user = std::cell::OnceCell::new();
    for it in items {
        let (kind, arg) = it.split_once(':').unwrap_or((it, ""));
        let v = match kind {
            "which" => hearth_common::which(arg).is_some(),
            "exists" => std::path::Path::new(arg).exists(),
            "nonempty" => std::fs::metadata(arg).is_ok_and(|m| m.len() > 0),
            "running" => !hearth_common::procs::by_name(arg).is_empty(),
            // A folder under any icon theme base (~/.icons, the data dirs' icons/).
            "icons" => std::iter::once(hearth_common::home().join(".icons"))
                .chain(data_dirs().into_iter().map(|d| d.join("icons")))
                .chain(std::iter::once(std::path::PathBuf::from("/run/current-system/sw/share/icons")))
                .any(|b| b.join(arg).is_dir()),
            "unit-file" => user.get_or_init(|| Systemd::user().ok()).as_ref().is_some_and(|s| s.has_unit_file(arg)),
            _ => false,
        };
        out.insert(it.clone(), Value::Bool(v));
    }
    Value::Object(out)
}

// ------------------------------------------------------------- sockets

/// TCP sockets process `pid` holds (what `ss -tanp` shows for it): state
/// ("LISTEN", "ESTAB", ...), local and peer "addr:port" (IPv6 bracketed,
/// IPv4-mapped IPv6 shown as plain IPv4).
fn tcp_sockets(pid: u32) -> Vec<Value> {
    let mut inodes = std::collections::HashSet::new();
    if let Ok(fds) = std::fs::read_dir(format!("/proc/{pid}/fd")) {
        for fd in fds.flatten() {
            if let Ok(t) = std::fs::read_link(fd.path()) {
                let t = t.to_string_lossy();
                if let Some(n) = t.strip_prefix("socket:[").and_then(|r| r.strip_suffix(']')) {
                    inodes.insert(n.to_string());
                }
            }
        }
    }
    let mut out = Vec::new();
    for (file, v6) in [("/proc/net/tcp", false), ("/proc/net/tcp6", true)] {
        let Ok(text) = std::fs::read_to_string(file) else { continue };
        for line in text.lines().skip(1) {
            let f: Vec<&str> = line.split_whitespace().collect();
            if f.len() < 10 || !inodes.contains(f[9]) { continue; }
            let state = match f[3] {
                "01" => "ESTAB", "02" => "SYN-SENT", "03" => "SYN-RECV", "04" => "FIN-WAIT-1",
                "05" => "FIN-WAIT-2", "06" => "TIME-WAIT", "07" => "UNCONN", "08" => "CLOSE-WAIT",
                "09" => "LAST-ACK", "0A" => "LISTEN", "0B" => "CLOSING", _ => "UNKNOWN",
            };
            let (Some(l), Some(r)) = (hex_addr(f[1], v6), hex_addr(f[2], v6)) else { continue };
            out.push(json!({"state": state, "local": l, "peer": r}));
        }
    }
    out
}

fn hex_addr(s: &str, v6: bool) -> Option<String> {
    let (a, p) = s.split_once(':')?;
    let port = u16::from_str_radix(p, 16).ok()?;
    // The kernel prints each 32-bit word in host (little-endian) order.
    let words: Vec<u32> = (0..a.len() / 8).map(|i| u32::from_str_radix(&a[i * 8..i * 8 + 8], 16).ok())
        .collect::<Option<_>>()?;
    let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
    if !v6 {
        let ip = std::net::Ipv4Addr::new(bytes[0], bytes[1], bytes[2], bytes[3]);
        return Some(format!("{ip}:{port}"));
    }
    let arr: [u8; 16] = bytes.try_into().ok()?;
    let ip = std::net::Ipv6Addr::from(arr);
    Some(match ip.to_ipv4_mapped() {
        Some(v4) => format!("{v4}:{port}"),
        None => format!("[{ip}]:{port}"),
    })
}

// ------------------------------------------------------------- sounds

/// Plays an Ogg Vorbis file (the freedesktop sound theme's .oga) to the
/// default output, mixed down to mono, waiting until it has played.
fn play(a: &[String]) -> Result<(), String> {
    let mut volume = 1.0f32;
    let mut file = None;
    let mut it = a.iter();
    while let Some(x) = it.next() {
        if x == "--volume" { volume = it.next().and_then(|v| v.parse().ok()).unwrap_or(1.0); } else { file = Some(x.clone()); }
    }
    let file = file.ok_or("play FILE")?;
    let f = std::fs::File::open(&file).map_err(|e| format!("{file}: {e}"))?;
    let mut ogg = lewton::inside_ogg::OggStreamReader::new(std::io::BufReader::new(f)).map_err(|e| format!("{file}: {e}"))?;
    let rate = ogg.ident_hdr.audio_sample_rate;
    let channels = ogg.ident_hdr.audio_channels.max(1) as usize;
    let out = crate::pw_audio::Playback::open(rate, "Notification").map_err(|e| e.to_string())?;
    while let Some(packet) = ogg.read_dec_packet_itl().map_err(|e| format!("{file}: {e}"))? {
        let mono: Vec<i16> = packet.chunks(channels)
            .map(|fr| (fr.iter().map(|&s| s as f32).sum::<f32>() / channels as f32 * volume).clamp(-32768.0, 32767.0) as i16)
            .collect();
        out.write(&mono);
    }
    out.finish(|| false);
    Ok(())
}

// ------------------------------------------------------------- cursor

fn cursor(theme: &str, size: &str) -> Result<(), String> {
    use zbus::zvariant::Value as V;
    let size_n: i32 = size.parse().map_err(|_| format!("{size:?} isn't a size"))?;
    let mut errs = Vec::new();
    // GTK 4 / libadwaita and the settings portal.
    if let Err(e) = crate::dconf::write("/org/gnome/desktop/interface/cursor-theme", Some(V::from(theme))) { errs.push(e); }
    if let Err(e) = crate::dconf::write("/org/gnome/desktop/interface/cursor-size", Some(V::from(size_n))) { errs.push(e); }
    // GTK 3/4 settings.ini: only the keys already there.
    for v in ["gtk-3.0", "gtk-4.0"] {
        let f = hearth_common::config_home().join(v).join("settings.ini");
        let Ok(text) = std::fs::read_to_string(&f) else { continue };
        let new: String = text.lines().map(|l| {
            if l.starts_with("gtk-cursor-theme-name=") { format!("gtk-cursor-theme-name={theme}\n") }
            else if l.starts_with("gtk-cursor-theme-size=") { format!("gtk-cursor-theme-size={size}\n") }
            else { format!("{l}\n") }
        }).collect();
        if new != text { if let Err(e) = write_atomic(&f.to_string_lossy(), &new) { errs.push(e); } }
    }
    // Anything that only reads ~/.icons/default.
    let idx = hearth_common::home().join(".icons/default/index.theme");
    if let Err(e) = write_atomic(&idx.to_string_lossy(), &format!("[Icon Theme]\nInherits={theme}\n")) { errs.push(e); }
    // X11 apps: Xcursor.theme/size in the root window's RESOURCE_MANAGER (xrdb -merge).
    if hearth_common::env("DISPLAY").is_some() {
        if let Err(e) = xrdb_merge(&[("Xcursor.theme", theme), ("Xcursor.size", size)]) { errs.push(format!("X resources: {e}")); }
    }
    if errs.is_empty() { Ok(()) } else { Err(errs.join("\n")) }
}

/// `xrdb -merge` for a few resources: RESOURCE_MANAGER on the first
/// screen's root window, with these keys replaced or added.
fn xrdb_merge(set: &[(&str, &str)]) -> Result<(), String> {
    use x11rb::connection::Connection as _;
    use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _, PropMode};
    use x11rb::wrapper::ConnectionExt as _;
    let (conn, screen) = x11rb::connect(None).map_err(|e| e.to_string())?;
    let root = conn.setup().roots[screen].root;
    let reply = conn.get_property(false, root, AtomEnum::RESOURCE_MANAGER, AtomEnum::STRING, 0, u32::MAX / 4)
        .map_err(|e| e.to_string())?.reply().map_err(|e| e.to_string())?;
    let old = String::from_utf8_lossy(&reply.value).into_owned();
    let mut lines: Vec<String> = old.lines().filter(|l| {
        let k = l.split(':').next().unwrap_or("").trim();
        !set.iter().any(|(key, _)| *key == k)
    }).map(String::from).collect();
    for (k, v) in set { lines.push(format!("{k}:\t{v}")); }
    let text = lines.join("\n") + "\n";
    conn.change_property8(PropMode::REPLACE, root, AtomEnum::RESOURCE_MANAGER, AtomEnum::STRING, text.as_bytes())
        .map_err(|e| e.to_string())?;
    conn.flush().map_err(|e| e.to_string())?;
    Ok(())
}

// ------------------------------------------------------------- processes by name

/// SIGTERM this user's processes whose command line (args joined by
/// spaces) matches `re` and whose environment has our value of `var`
/// (another session's or test rig's copy is left alone).
fn kill_procs(re: &str, var: &str) -> Result<(), String> {
    let re = regex::Regex::new(re).map_err(|e| e.to_string())?;
    let want = format!("{var}={}", std::env::var(var).unwrap_or_default());
    let uid = hearth_common::passwd::uid();
    let me = std::process::id();
    for ent in std::fs::read_dir("/proc").into_iter().flatten().flatten() {
        let Some(pid) = ent.file_name().to_str().and_then(|s| s.parse::<u32>().ok()) else { continue };
        if pid == me { continue; }
        use std::os::unix::fs::MetadataExt;
        if ent.metadata().map(|m| m.uid()).ok() != Some(uid) { continue; }
        let Ok(cmd) = std::fs::read(format!("/proc/{pid}/cmdline")) else { continue };
        let cmd: String = cmd.split(|&b| b == 0).filter(|s| !s.is_empty())
            .map(|s| String::from_utf8_lossy(s).into_owned()).collect::<Vec<_>>().join(" ");
        if !re.is_match(&cmd) { continue; }
        let Ok(env) = std::fs::read(format!("/proc/{pid}/environ")) else { continue };
        if env.split(|&b| b == 0).any(|e| e == want.as_bytes()) {
            unsafe { libc::kill(pid as i32, libc::SIGTERM); }
        }
    }
    Ok(())
}

// ------------------------------------------------------------- desktop files

fn data_dirs() -> Vec<std::path::PathBuf> {
    let mut dirs = vec![hearth_common::data_home()];
    let sys = hearth_common::env("XDG_DATA_DIRS").unwrap_or_else(|| "/run/current-system/sw/share".into());
    dirs.extend(sys.split(':').filter(|s| !s.is_empty()).map(std::path::PathBuf::from));
    dirs
}

/// An app's .desktop file by id ("org.kde.dolphin"; "a-b" also as "a/b.desktop").
fn desktop_file(id: &str) -> Option<std::path::PathBuf> {
    if id.is_empty() || id.contains("..") { return None; }
    for d in data_dirs() {
        let apps = d.join("applications");
        for f in [apps.join(format!("{id}.desktop")), apps.join(format!("{}.desktop", id.replace('-', "/")))] {
            if f.is_file() { return Some(f); }
        }
    }
    None
}

fn autostart(on: bool, id: &str) -> Result<(), String> {
    let dir = hearth_common::config_home().join("autostart");
    let dest = dir.join(format!("{id}.desktop"));
    if !on {
        return match std::fs::remove_file(&dest) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
            _ => Ok(()),
        };
    }
    let src = desktop_file(id).ok_or_else(|| format!("no desktop file for {id}"))?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let text = std::fs::read(&src).map_err(|e| e.to_string())?;
    use std::os::unix::fs::PermissionsExt;
    std::fs::write(&dest, text).and_then(|_| std::fs::set_permissions(&dest, std::fs::Permissions::from_mode(0o644)))
        .map_err(|e| e.to_string())
}

// ------------------------------------------------------------- arbor config

/// Writes an arbor config piece when it changed, only if `arbor validate`
/// (arbor's own check; skipped where arbor isn't installed) accepts it.
/// Exit 1 + arbor's message when it doesn't, 3 when it can't be written.
fn arbor_config_write(path: &str, text: &str) -> Result<(), String> {
    let text = format!("{}\n", text.trim_end_matches('\n'));
    if std::fs::read_to_string(path).is_ok_and(|cur| cur.trim_end_matches('\n') == text.trim_end_matches('\n')) { return Ok(()); }
    parent(path)?;
    let tmp = format!("{path}.{}.kdl", std::process::id());
    std::fs::write(&tmp, &text).map_err(|e| format!("{path}: {e}"))?;
    if let Some(arbor) = hearth_common::which("arbor") {
        let out = std::process::Command::new(arbor).args(["validate", "-c", &tmp])
            .stdin(std::process::Stdio::null()).output();
        match out {
            Ok(o) if o.status.success() => {}
            Ok(o) => {
                let _ = std::fs::remove_file(&tmp);
                return Err(format!("{}{}", String::from_utf8_lossy(&o.stderr), String::from_utf8_lossy(&o.stdout)).trim().to_string());
            }
            Err(e) => { let _ = std::fs::remove_file(&tmp); return Err(e.to_string()); }
        }
    }
    std::fs::rename(&tmp, path).map_err(|e| { let _ = std::fs::remove_file(&tmp); format!("{path}: {e}") })
}

/// Copies an arbor config piece into the greeter's folder (colour profiles
/// in a home folder left out: the greeter user can't read them), or removes
/// it there. Nothing when that folder is missing or not writable.
fn greeter_mirror(dir: &str, src: &str, removed: bool) -> Result<(), String> {
    let d = std::path::Path::new(dir);
    if !d.is_dir() || !hearth_common::access(d, libc::W_OK) { return Ok(()); }
    let name = std::path::Path::new(src).file_name().ok_or("no file name")?.to_string_lossy().into_owned();
    match std::fs::read_to_string(src) {
        Ok(t) => {
            let kept: String = t.lines().filter(|l| !l.contains("color-profile \"/home/")).map(|l| format!("{l}\n")).collect();
            let tmp = d.join(format!(".{name}.tmp"));
            use std::os::unix::fs::PermissionsExt;
            std::fs::write(&tmp, kept)
                .and_then(|_| std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o664)))
                .and_then(|_| std::fs::rename(&tmp, d.join(&name)))
                .map_err(|e| e.to_string())
        }
        Err(_) if removed => match std::fs::remove_file(d.join(&name)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
            _ => Ok(()),
        },
        Err(_) => Ok(()),
    }
}

// ------------------------------------------------------------- lock screen

fn lock_probe(pam: &str) {
    let d = std::path::Path::new(pam);
    let pw = ["hearth-lock", "kde", "login"].into_iter().find(|s| d.join(s).exists()).unwrap_or("");
    let fp_ok = hearth_common::which("fprintd-list").is_some() || hearth_common::env("HEARTH_LOCK_PAM_DIR").is_some();
    let fp = if fp_ok { ["hearth-lock-fingerprint", "kde-fingerprint"].into_iter().find(|s| d.join(s).exists()).unwrap_or("") } else { "" };
    let me = hearth_common::passwd::by_uid(hearth_common::passwd::uid());
    let name = me.as_ref().map(|e| e.gecos.split(',').next().unwrap_or("").to_string()).unwrap_or_default();
    let user = me.as_ref().map(|e| e.name.clone()).or_else(|| hearth_common::env("USER")).unwrap_or_default();
    // HEARTH_USER_MOCK_DIR: test runs of Settings > Users & Accounts.
    let icons = hearth_common::env("HEARTH_USER_MOCK_DIR").map(|m| format!("{m}/icons"))
        .unwrap_or_else(|| "/var/lib/AccountsService/icons".into());
    let home = hearth_common::home();
    let av = [std::path::PathBuf::from(&icons).join(&user), home.join(".face"), home.join(".face.icon")].into_iter()
        .find(|f| std::fs::metadata(f).is_ok_and(|m| m.len() > 0) && hearth_common::access(f, libc::R_OK))
        .map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
    println!("{pw}\n{fp}\n{name}\n{av}");
}

fn desktop_file_local(id: &str) -> Result<String, String> {
    let dir = hearth_common::data_home().join("applications");
    let dest = dir.join(format!("{id}.desktop"));
    if !dest.is_file() {
        let src = desktop_file(id).ok_or_else(|| format!("no desktop file for {id}"))?;
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        std::fs::copy(&src, &dest).map_err(|e| e.to_string())?;
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&dest).map(|m| m.permissions().mode()).unwrap_or(0o644) | 0o200;
        std::fs::set_permissions(&dest, std::fs::Permissions::from_mode(mode)).map_err(|e| e.to_string())?;
    }
    Ok(dest.to_string_lossy().into_owned())
}

// ------------------------------------------------------------- hardware, disks

fn read_trim(p: impl AsRef<std::path::Path>) -> String {
    std::fs::read_to_string(p).map(|s| s.trim().to_string()).unwrap_or_default()
}

/// GPUs (amdgpu's gpu_busy_percent: the ones treetop shows), the CPU's
/// temperature sensor, the physical network interfaces.
fn hw() -> Value {
    let mut gpus = Vec::new();
    for c in glob::glob("/sys/class/drm/card[0-9]*").into_iter().flatten().flatten() {
        let name = c.file_name().unwrap_or_default().to_string_lossy().into_owned();
        if name.contains('-') { continue; }
        let Ok(d) = std::fs::canonicalize(c.join("device")) else { continue };
        if !d.join("gpu_busy_percent").exists() { continue; }
        let hwmon = glob::glob(&format!("{}/hwmon/hwmon*", d.display())).into_iter().flatten().flatten().next();
        let mut temp = String::new();
        if let Some(h) = &hwmon {
            for l in glob::glob(&format!("{}/temp*_label", h.display())).into_iter().flatten().flatten() {
                if read_trim(&l) == "edge" { temp = l.to_string_lossy().replace("_label", "_input"); }
            }
            if temp.is_empty() { temp = h.join("temp1_input").to_string_lossy().into_owned(); }
        }
        let display = glob::glob(&format!("{}-*/status", c.display())).into_iter().flatten().flatten()
            .any(|s| read_trim(s) == "connected");
        let vram: u64 = read_trim(d.join("mem_info_vram_total")).parse().unwrap_or(0);
        let (dev, sub) = hearth_common::hwids::pci_names(&read_trim(d.join("vendor")), &read_trim(d.join("device")),
            &read_trim(d.join("subsystem_vendor")), &read_trim(d.join("subsystem_device")));
        let label = if sub.is_empty() { dev } else { format!("{dev} ({sub})") };
        gpus.push(json!({"card": name.trim_start_matches("card").parse::<u32>().unwrap_or(0), "dev": d,
            "temp": temp, "display": display, "vramTotal": vram, "name": label}));
    }
    let cpu = glob::glob("/sys/class/hwmon/hwmon*").into_iter().flatten().flatten()
        .find(|h| ["k10temp", "coretemp", "zenpower", "cpu_thermal"].contains(&read_trim(h.join("name")).as_str()))
        .map(|h| h.join("temp1_input").to_string_lossy().into_owned()).unwrap_or_default();
    let mut net: Vec<String> = std::fs::read_dir("/sys/class/net").into_iter().flatten().flatten()
        .filter(|n| !std::fs::canonicalize(n.path()).is_ok_and(|p| p.to_string_lossy().contains("/virtual/")))
        .map(|n| n.file_name().to_string_lossy().into_owned()).collect();
    net.sort();
    json!({"gpus": gpus, "cpuTemp": cpu, "net": net})
}

/// What `df -B1 --output=source,used,size,target -x tmpfs ...` listed.
fn df() -> Vec<Value> {
    hearth_common::mounts(&["tmpfs", "devtmpfs", "overlay", "squashfs", "efivarfs", "ramfs", "autofs", "fuse.portal"])
        .into_iter().map(|m| json!({"source": m.source, "used": m.used, "size": m.size, "target": m.target})).collect()
}

// ------------------------------------------------------------- Search sources

fn bookmarks(a: &[String]) -> Vec<Value> {
    fn walk(v: &Value, browser: &str, icon: &str, out: &mut Vec<Value>) {
        match v {
            Value::Object(m) => {
                if m.get("type").and_then(|t| t.as_str()) == Some("url") {
                    out.push(json!({"name": m.get("name").cloned().unwrap_or(Value::Null),
                                    "url": m.get("url").cloned().unwrap_or(Value::Null), "browser": browser, "icon": icon}));
                }
                for x in m.values() { walk(x, browser, icon, out); }
            }
            Value::Array(xs) => for x in xs { walk(x, browser, icon, out) },
            _ => {}
        }
    }
    let mut out = Vec::new();
    for t in a.chunks(3) {
        let [browser, file, icon] = t else { continue };
        let Ok(text) = std::fs::read_to_string(file) else { continue };
        let Ok(v) = serde_json::from_str::<Value>(&text) else { continue };
        walk(&v, browser, icon, &mut out);
    }
    out
}

fn scripts(dir: &str) -> Vec<Value> {
    use std::os::unix::fs::PermissionsExt;
    let re = regex::Regex::new(r"(@raycast\.title|title:)[ \t]*(.*)").unwrap();
    let mut files: Vec<std::path::PathBuf> = std::fs::read_dir(dir).into_iter().flatten().flatten()
        .map(|e| e.path())
        .filter(|p| !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.')))
        .filter(|p| std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0))
        .collect();
    files.sort();
    files.into_iter().map(|p| {
        let text = std::fs::read(&p).map(|b| String::from_utf8_lossy(&b[..b.len().min(64 * 1024)]).into_owned()).unwrap_or_default();
        let title = text.lines().find_map(|l| re.captures(l).map(|c| c[2].trim().to_string())).unwrap_or_default();
        json!({"path": p, "title": title})
    }).collect()
}

// ------------------------------------------------------------- HID hotplug

/// The kernel's uevents (what `udevadm monitor --kernel` shows) for the hid
/// subsystem, read from a NETLINK_KOBJECT_UEVENT socket. Subscribes before
/// listing what's there, so nothing plugged in between is missed.
fn hid_watch() -> Result<(), String> {
    let fd = unsafe { libc::socket(libc::AF_NETLINK, libc::SOCK_DGRAM | libc::SOCK_CLOEXEC, libc::NETLINK_KOBJECT_UEVENT) };
    if fd < 0 { return Err(std::io::Error::last_os_error().to_string()); }
    let mut sa: libc::sockaddr_nl = unsafe { std::mem::zeroed() };
    sa.nl_family = libc::AF_NETLINK as u16;
    sa.nl_groups = 1; // the kernel's own events
    if unsafe { libc::bind(fd, &sa as *const _ as *const libc::sockaddr, std::mem::size_of::<libc::sockaddr_nl>() as u32) } != 0 {
        return Err(std::io::Error::last_os_error().to_string());
    }
    let mut present: Vec<String> = std::fs::read_dir("/sys/bus/hid/devices").into_iter().flatten().flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    present.sort();
    emit(&json!({"present": present}));
    let mut buf = vec![0u8; 16384];
    loop {
        let n = unsafe { libc::recv(fd, buf.as_mut_ptr().cast(), buf.len(), 0) };
        if n < 0 {
            if std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted { continue; }
            return Err(std::io::Error::last_os_error().to_string());
        }
        let msg = &buf[..n as usize];
        let fields: Vec<&[u8]> = msg.split(|&b| b == 0).collect();
        let get = |k: &str| fields.iter().find_map(|f| f.strip_prefix(k.as_bytes()).and_then(|r| r.strip_prefix(b"=")))
            .map(|v| String::from_utf8_lossy(v).into_owned());
        if get("SUBSYSTEM").as_deref() != Some("hid") { continue; }
        let (Some(action), Some(devpath)) = (get("ACTION"), get("DEVPATH")) else { continue };
        if action != "add" && action != "remove" { continue; }
        let name = devpath.rsplit('/').next().unwrap_or("").to_string();
        emit(&json!({ action: name }));
    }
}

// ------------------------------------------------------------- screenshots

fn save_image(src: &str, out: &str, fmt: &str, q: u32, auto: bool) -> Result<String, String> {
    parent(out)?;
    let mut out = out.to_string();
    if auto && std::path::Path::new(&out).exists() {
        let (base, ext) = out.rsplit_once('.').map(|(b, e)| (b.to_string(), e.to_string())).unwrap_or((out.clone(), String::new()));
        let mut i = 1;
        while std::path::Path::new(&format!("{base}_{i}.{ext}")).exists() { i += 1; }
        out = format!("{base}_{i}.{ext}");
    }
    let q = q.clamp(1, 100);
    match fmt {
        "png" => std::fs::copy(src, &out).map(|_| ()).map_err(|e| e.to_string()),
        "jpg" => crate::vips::convert(src, &format!("{out}[Q={q},strip]")),
        "webp" => crate::vips::convert(src, &format!("{out}[Q={q}]")),
        other => Err(format!("unknown format {other}")),
    }?;
    Ok(out)
}

// ------------------------------------------------------------- icons

/// The first data dir with Breeze and Breeze Dark: for each icon name its
/// first category and which of the 16/22/24/32 px sizes each theme has
/// (what IconIndex.qml's find + awk produced).
fn icon_index() {
    use std::collections::BTreeMap;
    let dirs = std::env::var("XDG_DATA_DIRS").unwrap_or_else(|_| "/run/current-system/sw/share".into());
    for d in dirs.split(':').filter(|d| !d.is_empty()) {
        let base = std::path::Path::new(d).join("icons");
        if !base.join("breeze-dark/actions").is_dir() || !base.join("breeze/actions").is_dir() { continue; }
        println!("BASE\t{}/icons/breeze-dark/\t{}/icons/breeze/", d, d);
        // name -> (category, dark mask, light mask)
        let mut idx: BTreeMap<String, (String, u32, u32)> = BTreeMap::new();
        for (t, dark) in [("breeze-dark", true), ("breeze", false)] {
            let theme = base.join(t);
            let mut cats: Vec<_> = std::fs::read_dir(&theme).into_iter().flatten().flatten().map(|e| e.path()).collect();
            cats.sort();
            for cat in cats {
                let Some(cname) = cat.file_name().map(|n| n.to_string_lossy().into_owned()) else { continue };
                if cname.contains('@') { continue; }
                for (size, bit) in [("16", 1u32), ("22", 2), ("24", 4), ("32", 8)] {
                    let mut files: Vec<_> = std::fs::read_dir(cat.join(size)).into_iter().flatten().flatten().collect();
                    files.sort_by_key(|e| e.file_name());
                    for f in files {
                        let n = f.file_name().to_string_lossy().into_owned();
                        let Some(name) = n.strip_suffix(".svg") else { continue };
                        let e = idx.entry(name.to_string()).or_insert_with(|| (cname.clone(), 0, 0));
                        if e.0 != cname { continue; }
                        if dark { e.1 |= bit } else { e.2 |= bit }
                    }
                }
            }
        }
        for (n, (c, dm, lm)) in idx { println!("{n}\t{c}\t{dm}\t{lm}"); }
        return;
    }
}
