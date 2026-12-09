//! hearth-helpers: every hearth helper in one binary. Installed once and
//! symlinked under each helper's name (share/hearth/helpers/hearth-badges ->
//! hearth-helpers); the name it was started as picks the helper, so the
//! shell, systemd units and D-Bus .service files call them as before.
//! `hearth-helpers NAME ARGS...` runs one by name too.

mod accounts;
mod badges;
mod bt_agent;
mod calendar;
mod file_chooser;
mod fprint_watch;
mod greeter_info;
mod keyring;
mod keyring_prompter;
mod kokoro;
mod search;
mod sysinfo;
mod askpass;
mod color_scheme;
mod portal;
mod printers;
mod rclone;
mod camera_users;
mod tray_pids;
mod user;
mod clipboard;
mod indexer;
mod llama_server;
mod open;
mod recover_lock;
mod session;
mod launch;
mod wallpaper;
mod voice;
mod pw_audio;
mod sys;
mod dconf;
mod vips;
mod network;
mod drives;
mod ssh;
mod ddc;
mod ipp;
mod wl;
mod video;
mod benos;

type Main = fn(Vec<String>) -> anyhow::Result<i32>;

/// Every helper by its installed name.
pub const HELPERS: &[(&str, Main)] = &[
    ("hearth-accounts", accounts::main),
    ("hearth-badges", badges::main),
    ("hearth-bt-agent", bt_agent::main),
    ("hearth-calendar", calendar::main),
    ("hearth-file-chooser", file_chooser::main),
    ("hearth-fprint-watch", fprint_watch::main),
    ("hearth-greeter-info", greeter_info::main),
    ("hearth-keyring", keyring::main),
    ("hearth-keyring-prompter", keyring_prompter::main),
    ("hearth-kokoro", kokoro::main),
    ("hearth-search", search::main),
    ("hearth-sysinfo", sysinfo::main),
    ("hearth-askpass", askpass::main),
    ("hearth-color-scheme", color_scheme::main),
    ("hearth-portal", portal::main),
    ("hearth-printers", printers::main),
    ("hearth-rclone", rclone::main),
    ("hearth-camera-users", camera_users::main),
    ("hearth-tray-pids", tray_pids::main),
    ("hearth-user", user::main),
    ("hearth-ai", hearth_ai::main),
    ("hearth-clipboard", clipboard::main),
    ("hearth-indexer", indexer::main),
    ("hearth-llama-server", llama_server::main),
    ("hearth-open", open::main),
    ("hearth-recover-lock", recover_lock::main),
    ("hearth-session", session::main),
    ("hearth-launch", launch::main),
    ("hearth-wallpaper", wallpaper::main),
    ("hearth-appmenu", hearth_appmenu::appmenu::main),
    ("hearth-atspi-menu", hearth_appmenu::atspi_menu::main),
    ("hearth-voice", voice::main),
    ("hearth-sys", sys::main),
    ("hearth-network", network::main),
    ("hearth-drives", drives::main),
    ("hearth-screenshot", wl::screenshot_main),
    ("hearth-record", wl::record_main),
    ("hearth-gamma", wl::gamma_main),
    ("hearth-idle", wl::idle_main),
    ("hearth-benos", benos::main),
];

/// Other names a helper is started as, not linked by nix (`--list` leaves
/// them out): xdg-open and open are links to the hearth-open wrapper, whose
/// `exec -a "$0"` hands their name on.
const ALIASES: &[(&str, &str)] = &[("xdg-open", "hearth-open"), ("open", "hearth-open")];

fn main() {
    let mut args: Vec<String> = std::env::args().collect();
    let argv0 = args.first().cloned().unwrap_or_default();
    let mut name = std::path::Path::new(&argv0)
        .file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    if name == "hearth-helpers" {
        if args.len() < 2 || args[1] == "--list" {
            for (n, _) in HELPERS { println!("{n}"); }
            std::process::exit(if args.len() < 2 { 2 } else { 0 });
        }
        args.remove(0);
        name = args[0].clone();
    }
    let real = ALIASES.iter().find(|(a, _)| *a == name).map(|(_, n)| *n).unwrap_or(&name);
    let Some((_, run)) = HELPERS.iter().find(|(n, _)| *n == real) else {
        eprintln!("hearth-helpers: no helper named {name:?}");
        std::process::exit(127);
    };
    // The shell closing our stdout is the normal way to end: no panic on EPIPE.
    reset_sigpipe();
    match run(args) {
        Ok(code) => std::process::exit(code),
        Err(e) => { eprintln!("{name}: {e:#}"); std::process::exit(1) }
    }
}

fn reset_sigpipe() {
    unsafe extern "C" { fn signal(sig: i32, handler: usize) -> usize; }
    // SIGPIPE = 13, SIG_DFL = 0
    unsafe { signal(13, 0); }
}
