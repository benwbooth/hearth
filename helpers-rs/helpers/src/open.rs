//! hearth-open: xdg-open (and `open`, the same) for the Hearth desktop.
//!
//!   xdg-open FILE|URL...   each with its default app
//!
//! xdg-utils' xdg-open chooses by the desktop's name, and arbor says
//! "arbor:KDE" (for KDE apps' sake), so it went looking for KDE's tools.
//! This opens in process instead (hearth_common::apps): the default apps
//! (mimeapps.list) and the desktop entries, hearth-launch's among them, so
//! what opens gets its launch rules (launch/rules.yaml) like a launch from
//! the dock.
//!
//! nix links xdg-open and open to the wrapper ($out/bin/hearth-open), which
//! execs this binary as `xdg-open`/`open`: main.rs's ALIASES send those here.

use std::os::unix::process::CommandExt;
use std::process::Command;

/// The hearth hearth's dev loop builds from the checkout, when there is one
/// (hearth-launch hands over the same way): its copy, without a rebuild.
/// `tool` is the wrapper's name in its bin/ (hearth-open, hearth-launch);
/// `flag` the variable that marks the handed-over run. Returns only when
/// there is nothing to hand over to.
pub fn hand_over(tool: &str, flag: &str, args: &[String]) {
    if hearth_common::env(flag).is_some() { return; }
    let dev = hearth_common::home().join(".local/state/devloop/hearth/result");
    let bin = dev.join("bin").join(tool);
    if !hearth_common::access(&bin, libc::X_OK) { return; }
    // The dev build is another hearth when its helpers folder isn't ours
    // (the helpers are links to one binary, which may well be the same).
    let theirs = dev.join("share/hearth/helpers").canonicalize().ok();
    let mine = hearth_common::helpers_dir();
    if theirs.is_some() && theirs == mine { return; }
    let e = Command::new(&bin).args(&args[1..]).env(flag, "1").exec();
    eprintln!("{tool}: {}: {e}", bin.display());
}

const HELP: &str = "hearth-open: xdg-open (and `open`, the same) for the Hearth desktop.\n\n  xdg-open FILE|URL...   each with its default app\n";

pub fn main(args: Vec<String>) -> anyhow::Result<i32> {
    hand_over("hearth-open", "HEARTH_OPEN_HANDED_OVER", &args);
    // SAFETY: single-threaded here, before anything else runs.
    unsafe { std::env::remove_var("HEARTH_OPEN_HANDED_OVER"); } // (not for what it opens)
    match args.get(1).map(String::as_str).unwrap_or("") {
        "" | "-h" | "--help" | "--manual" => {
            print!("{HELP}");
            return Ok(if args.get(1).is_some_and(|a| !a.is_empty()) { 0 } else { 1 });
        }
        "--version" => { println!("hearth-open 1"); return Ok(0); }
        // What would open it, without opening it: TYPE and the app's desktop id.
        "--which" => {
            for a in &args[2..] {
                let (mime, _) = hearth_common::apps::classify(a);
                let (default, _) = hearth_common::apps::apps_for(&mime);
                println!("{a}\t{mime}\t{}", default.unwrap_or_default());
            }
            return Ok(0);
        }
        _ => {}
    }
    let mut status = 0;
    for a in &args[1..] {
        // The default app, found and started in process (hearth_common::apps).
        if let Err(e) = hearth_common::apps::open(a) {
            eprintln!("xdg-open: {a}: {e}");
            status = 4;
        }
    }
    Ok(status)
}
