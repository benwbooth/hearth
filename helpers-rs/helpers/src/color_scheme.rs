//! Switch apps between light and dark: hearth-color-scheme light|dark [--accent #RRGGBB]
//!
//! hearth runs this when its own light/dark changes (Settings > Appearance,
//! including Auto's 7:00/19:00 switch), so the whole desktop follows:
//!
//! - Qt/KDE apps: Breeze Light/Dark colours and icon theme in kdeglobals, then
//!   the signals running KDE apps listen for (they recolour live).
//! - Browsers, Electron, Qt (xdgdesktopportal theme), GTK 4 and Flatpak apps:
//!   the settings portal's color-scheme and accent-color, which hearth's own
//!   portal backend (hearth-portal) serves from
//!   $XDG_STATE_HOME/hearth/appearance.json, written here; it announces the
//!   change itself when the file changes.
//! - GTK 3/4: the Hearth GTK theme (hearth-gtk-theme: hearth's palette, Mac
//!   menus), Hearth or Hearth-dark, or for another accent a small
//!   Hearth-<accent>[-dark] theme over it in ~/.themes (a new name, so running
//!   apps reload); in dconf (GSettings) and ~/.config/gtk-{3,4}.0/settings.ini.
//!   libadwaita apps take no theme: in ~/.config/gtk-4.0/gtk.css, between
//!   hearth's markers, the theme's libadwaita-user.css (both modes by media
//!   query, so they follow live). Without the theme installed: Breeze or
//!   Adwaita, and the gtk.css block draws menus as hearth's apps do
//!   (shared/app-menus/MacMenuStyle.qml). Chromium and Electron take their
//!   menu colours from GTK 3 too.
//! - GTK 2 apps (gftp...): ~/.gtkrc-2.0, Hearth (Adwaita's GTK 2 theme from
//!   gnome-themes-extra) with hearth's palette, accent and menu colour as its
//!   gtk-color-scheme, Breeze icons, Inter; lines it doesn't set are kept.
//! - Qt 5/6 apps outside Plasma (QT_QPA_PLATFORMTHEME=qt5ct, set in the NixOS
//!   config): ~/.config/qt{5,6}ct/qt{5,6}ct.conf and a "hearth" colour scheme,
//!   hearth's own palette and accent (shell/Theme.qml), Breeze icons, Inter and
//!   the Hearth widget style (github.com/benwbooth/hearth-qt-style, also named
//!   in kdeglobals for KDE apps). Running Qt apps reload them when they change.
//!
//! Only what differs is written; with nothing to change it does nothing.
//! Prints one JSON line: {"mode", "changed": [...]}.

use hearth_common::py::{self, read_text, splitlines};
use hearth_common::{Value, json};
use regex::Regex;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

// KDE's Breeze colour schemes (color-schemes/README.md): Breeze's own went
// with Plasma, and with none found kdeglobals was never written.
const BREEZE_LIGHT: &str = include_str!("../color-schemes/BreezeLight.colors");
const BREEZE_DARK: &str = include_str!("../color-schemes/BreezeDark.colors");
// Menus as hearth's apps draw theirs, @name@ for the colours (menu_css).
const MENUS_GTK3: &str = include_str!("../data/menus-gtk3.css.in");
const MENUS_GTK4: &str = include_str!("../data/menus-gtk4.css.in");

const MENU_BEGIN: &str = "/* hearth menus: begin (written by hearth-color-scheme; edits here are replaced) */";
const MENU_END: &str = "/* hearth menus: end */";
const GTKRC_BEGIN: &str = "# hearth: begin (written by hearth-color-scheme; edits here are replaced)";
const GTKRC_END: &str = "# hearth: end";

// Apps that draw their menus opaque (Chromium, Electron): arbor draws their
// popups' background colour (the plain `menu` colour of menu_css, what
// Chromium reads) see-through at the glass tint's opacity, keeping text and
// highlights solid, so they compose to the same glass as GTK's and hearth's
// Qt menus.
const CHROMIUM_APPS: &str = r"(?i)^(com\.anthropic\.claude|claude|brave-browser.*|chromium.*|google-chrome.*|code|code-url-handler|electron.*|bluebubbles|spotify|discord|slack|signal|obsidian|vesktop)$";

struct Ctx {
    mode: String,
    /// --accent as given (appearance.json keeps it so).
    accent_arg: String,
    dark: bool,
    config: PathBuf,
    scheme: &'static str,
    icons: &'static str,
    look: &'static str,
    /// The accent hearth's theme is built with (Theme.qml: macOS's system
    /// blue, a shade lighter in dark mode). Any other accent gets a small
    /// theme of its own (accent_theme).
    default_accent: &'static str,
    /// The accent in use, lower case (#007aff becomes dark mode's #0a84ff).
    accent: String,
    hearth_base: &'static str,
    hearth_dir: Option<String>,
    gtk_theme: String,
    changed: Vec<String>,
}

fn data_home() -> PathBuf { hearth_common::data_home() }

fn data_dirs() -> Vec<String> {
    let rest = hearth_common::env("XDG_DATA_DIRS").unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    let mut v = vec![data_home().to_string_lossy().into_owned()];
    v.extend(rest.split(':').filter(|d| !d.is_empty()).map(String::from));
    v.push("/run/current-system/sw/share".into());
    v
}

fn join(base: &str, parts: &[&str]) -> String {
    let mut p = PathBuf::from(base);
    for x in parts { p.push(x) }
    p.to_string_lossy().into_owned()
}

/// The installed Hearth GTK theme (hearth-gtk-theme, in the system's
/// share/themes), or None.
fn hearth_theme_dir(name: &str) -> Option<String> {
    // The system profile first: accent themes @import from it, and its path
    // stays the same across rebuilds (a store path wouldn't).
    let mut dirs = vec!["/run/current-system/sw/share".to_string()];
    dirs.extend(data_dirs().into_iter().skip(1));
    dirs.iter().map(|d| join(d, &["themes", name]))
        .find(|p| Path::new(p).join("gtk-3.0").join("gtk.css").is_file())
}

/// os.path.realpath: symlinks resolved as far as the path exists.
fn realpath(p: &Path) -> PathBuf {
    fn walk(p: &Path, depth: u32) -> PathBuf {
        let abs = if p.is_absolute() { p.to_path_buf() } else { std::env::current_dir().unwrap_or_default().join(p) };
        let mut out = PathBuf::from("/");
        for c in abs.components() {
            use std::path::Component::*;
            match c {
                RootDir | Prefix(_) | CurDir => {}
                ParentDir => { out.pop(); }
                Normal(n) => {
                    let cand = out.join(n);
                    match std::fs::read_link(&cand) {
                        Ok(t) if depth < 40 => {
                            let t = if t.is_absolute() { t } else { out.join(t) };
                            out = walk(&t, depth + 1);
                        }
                        _ => out = cand,
                    }
                }
            }
        }
        out
    }
    walk(p, 0)
}

static TMP_COUNTER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// The file replaced whole (a temp file renamed over it), keeping its
/// permissions; a new file is private (0600), as Python's mkstemp made it.
fn write_atomic(path: &Path, text: &str) -> std::io::Result<()> {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    let dir = path.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir)?;
    let (tmp, mut f) = loop {
        let n = TMP_COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.subsec_nanos()).unwrap_or(0);
        let tmp = dir.join(format!(".hearth-{:x}{:x}{n}", std::process::id(), nanos));
        match std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp) {
            Ok(f) => break (tmp, f),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    };
    f.write_all(text.as_bytes())?;
    drop(f);
    if let Ok(m) = std::fs::metadata(path) {
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(m.permissions().mode() & 0o777))?;
    }
    std::fs::rename(&tmp, path)
}

/// The text of a file, or None when it isn't there (any other error is one).
fn read_if_there(path: &Path) -> std::io::Result<Option<String>> {
    match read_text(path) {
        Ok(t) => Ok(Some(t)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

// --- INI files that keep their order and anything we don't touch ------------

type Sections = Vec<(Option<String>, Vec<String>)>;

/// [(header line or None, [lines])], in file order.
fn parse_sections(text: &str) -> Sections {
    let mut sections: Sections = vec![(None, Vec::new())];
    for line in splitlines(text) {
        if line.starts_with('[') {
            sections.push((Some(line.trim().to_string()), Vec::new()));
        } else {
            sections.last_mut().unwrap().1.push(line.to_string());
        }
    }
    sections
}

fn read_sections(path: &Path) -> std::io::Result<Sections> {
    Ok(parse_sections(&read_if_there(path)?.unwrap_or_default()))
}

fn render(sections: &Sections) -> String {
    let mut out: Vec<&str> = Vec::new();
    for (header, lines) in sections {
        if let Some(h) = header {
            if out.last().is_some_and(|l| !l.is_empty()) { out.push("") }
            out.push(h);
        }
        out.extend(lines.iter().map(String::as_str));
    }
    while out.last() == Some(&"") { out.pop(); }
    out.join("\n") + "\n"
}

fn key_of(line: &str) -> &str { line.split('=').next().unwrap_or("").trim() }

fn set_key(sections: &mut Sections, header: &str, key: &str, value: &str) {
    let line = format!("{key}={value}");
    for (h, lines) in sections.iter_mut() {
        if h.as_deref() == Some(header) {
            if let Some(l) = lines.iter_mut().find(|l| key_of(l) == key) {
                *l = line;
                return;
            }
            // Before trailing blank lines.
            let mut at = lines.len();
            while at > 0 && lines[at - 1].trim().is_empty() { at -= 1 }
            lines.insert(at, line);
            return;
        }
    }
    sections.push((Some(header.to_string()), vec![line]));
}

fn drop_key(sections: &mut Sections, header: &str, key: &str) {
    for (h, lines) in sections.iter_mut() {
        if h.as_deref() == Some(header) { lines.retain(|l| key_of(l) != key) }
    }
}

impl Ctx {
    fn new(args: &[String]) -> Option<Ctx> {
        let mode = args.get(1).cloned().unwrap_or_default();
        if mode != "light" && mode != "dark" { return None }
        // (As Python's sys.argv.index: the first --accent, when a value follows.)
        let accent_arg = match args[..args.len() - 1].iter().position(|a| a == "--accent") {
            Some(i) => args[i + 1].clone(),
            None => String::new(),
        };
        let dark = mode == "dark";
        let default_accent = if dark { "#0a84ff" } else { "#007aff" };
        let mut accent = if accent_arg.is_empty() { default_accent.to_string() } else { accent_arg.to_lowercase() };
        if accent == "#007aff" && dark { accent = "#0a84ff".into() }
        let hearth_base = if dark { "Hearth-dark" } else { "Hearth" };
        Some(Ctx {
            dark, accent_arg, default_accent, accent, hearth_base,
            config: hearth_common::config_home(),
            scheme: if dark { "BreezeDark" } else { "BreezeLight" },
            icons: if dark { "breeze-dark" } else { "breeze" },
            look: if dark { "org.kde.breezedark.desktop" } else { "org.kde.breeze.desktop" },
            hearth_dir: hearth_theme_dir(hearth_base),
            gtk_theme: String::new(),
            changed: Vec::new(),
            mode,
        })
    }

    /// ~/.themes/Hearth-<accent>[-dark]: Hearth's files with the accent
    /// redefined (a later @define-color wins; the theme draws every accent
    /// from @accent_bg_color). A new name per accent, so running GTK apps
    /// reload it live, as they do on any theme change. Older accent themes
    /// are removed. Returns the theme's name.
    ///
    /// ~/.themes, not ~/.local/share/themes, so Flatpak apps can see it too
    /// (Flatpaks read ~/.themes when allowed to; their XDG data dir is their
    /// own). GTK 3's files import Hearth from the host's path and from where
    /// the org.gtk.Gtk3theme.Hearth[-dark] Flatpak extension puts it in a
    /// sandbox (hearth-gtk-theme's flatpak/build.sh); the one that isn't
    /// there is skipped with a warning.
    fn accent_theme(&self) -> std::io::Result<String> {
        let hexa = self.accent.trim_start_matches('#');
        let name = format!("Hearth-{hexa}{}", if self.dark { "-dark" } else { "" });
        let root = hearth_common::home().join(".themes");
        // (Where they were written before 2026-11-26.)
        let old_root = data_home().join("themes");
        // (By the stable system path, not the store path, so it survives rebuilds.)
        let base = self.hearth_dir.clone().unwrap_or_default();
        let mut files: Vec<(String, String)> = vec![("index.theme".into(), format!(
            "[Desktop Entry]\nType=X-GNOME-Metatheme\nName={name}\n\
             Comment=Hearth with the accent {} (written by hearth-color-scheme)\n\n\
             [X-GNOME-Metatheme]\nGtkTheme={name}\n", self.accent))];
        for ver in ["gtk-3.0", "gtk-4.0"] {
            for css in ["gtk.css", "gtk-dark.css"] {
                let mut imports = format!("@import url(\"file://{base}/{ver}/{css}\");\n");
                if ver == "gtk-3.0" {
                    imports += &format!("@import url(\"file:///usr/share/runtime/share/themes/{}/gtk-3.0/{css}\");\n", self.hearth_base);
                }
                files.push((format!("{ver}/{css}"), imports + &format!("@define-color accent_bg_color {};\n", self.accent)));
            }
        }
        let d = root.join(&name);
        for (rel, text) in &files {
            let path = d.join(rel);
            if read_if_there(&path)?.as_deref() == Some(text.as_str()) { continue }
            write_atomic(&path, text)?;
        }
        let gtk2 = d.join("gtk-2.0");
        let target = Path::new(&base).join("gtk-2.0");
        if realpath(&gtk2) != realpath(&target) {
            if gtk2.symlink_metadata().is_ok() { std::fs::remove_file(&gtk2)? }
            std::os::unix::fs::symlink(&target, &gtk2)?;
        }
        // Only ours: Hearth-<6 hex digits>[-dark].
        let ours = Regex::new(r"^Hearth-[0-9a-f]{6}(-dark)?$").unwrap();
        for r in [&root, &old_root] {
            let names = match std::fs::read_dir(r) {
                Ok(it) => it,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                Err(e) => return Err(e),
            };
            for entry in names.flatten() {
                let old = entry.file_name().to_string_lossy().into_owned();
                if ours.is_match(&old) && (r == &old_root || (old != name && old.ends_with("-dark") == self.dark)) {
                    let p = r.join(&old);
                    // (rmtree leaves a symlink alone.)
                    if p.symlink_metadata().map(|m| !m.file_type().is_symlink()).unwrap_or(false) {
                        let _ = std::fs::remove_dir_all(&p);
                    }
                }
            }
        }
        Ok(name)
    }

    /// Hearth (hearth-gtk-theme: hearth's palette, Mac menus) when it is
    /// installed, in hearth's accent; else Breeze if installed, else GTK's
    /// own Adwaita (built into GTK, always there). A theme that isn't
    /// installed left GTK on light Adwaita whatever the mode (2026-11-25:
    /// Breeze went with Plasma).
    fn gtk_theme(&self) -> String {
        if self.hearth_dir.is_some() {
            if self.accent == self.default_accent { return self.hearth_base.into() }
            return match self.accent_theme() {
                Ok(n) => n,
                Err(e) => {
                    eprintln!("hearth-color-scheme: accent theme: {e}");
                    self.hearth_base.into()
                }
            };
        }
        let name = if self.dark { "Breeze-Dark" } else { "Breeze" };
        let mut dirs = data_dirs();
        dirs.push(hearth_common::home().join(".themes").to_string_lossy().into_owned());
        if dirs.iter().any(|d| Path::new(&join(d, &["themes", name, "gtk-3.0"])).is_dir()
                           || Path::new(&join(d, &[name, "gtk-3.0"])).is_dir()) {
            return name.into();
        }
        (if self.dark { "Adwaita-dark" } else { "Adwaita" }).into()
    }

    fn rgb(&self) -> anyhow::Result<String> {
        let a = &self.accent;
        let part = |i: usize| -> anyhow::Result<String> {
            let s = a.get(i..i + 2).ok_or_else(|| anyhow::anyhow!("invalid accent {a:?}"))?;
            Ok(u8::from_str_radix(s, 16).map_err(|_| anyhow::anyhow!("invalid accent {a:?}"))?.to_string())
        };
        Ok([part(1)?, part(3)?, part(5)?].join(","))
    }

    // --- kdeglobals -------------------------------------------------------------

    fn apply_kdeglobals(&mut self) -> anyhow::Result<bool> {
        let path = self.config.join("kdeglobals");
        let before = if path.exists() { render(&read_sections(&path)?) } else { String::new() };
        let mut sections = read_sections(&path)?;
        let scheme = parse_sections(if self.dark { BREEZE_DARK } else { BREEZE_LIGHT });
        // The scheme's colour sections replace ours (plasma-apply-colorscheme
        // does the same); its [General]/[KDE] only carry its name and contrast.
        let colour = |h: &Option<String>| h.as_deref().is_some_and(|h| h.starts_with("[Colors:") || h.starts_with("[ColorEffects:") || h == "[WM]");
        sections.retain(|s| !colour(&s.0));
        let first = sections.iter().position(|s| s.0.is_some()).unwrap_or(sections.len());
        let theirs: Sections = scheme.into_iter().filter(|s| colour(&s.0))
            .map(|(h, l)| (h, l.into_iter().filter(|l| !l.trim().is_empty()).collect())).collect();
        sections.splice(first..first, theirs);
        // hearth's accent where KDE uses one (Breeze's own is #3daee9): the
        // selection, focus/hover lines and links in every colour group, so KDE
        // and Kirigami apps (Haruna...) select in the same blue as hearth and
        // our apps; and Inter, hearth's UI font.
        let rgb = self.rgb()?;
        let groups: Vec<String> = sections.iter().filter_map(|s| s.0.clone()).filter(|h| h.starts_with("[Colors:")).collect();
        for h in &groups {
            set_key(&mut sections, h, "DecorationFocus", &rgb);
            set_key(&mut sections, h, "DecorationHover", &rgb);
            set_key(&mut sections, h, "ForegroundLink", &rgb);
        }
        for key in ["BackgroundNormal", "BackgroundAlternate"] {
            set_key(&mut sections, "[Colors:Selection]", key, &rgb);
        }
        set_key(&mut sections, "[Colors:Selection]", "ForegroundNormal", "255,255,255");
        set_key(&mut sections, "[Colors:Selection]", "ForegroundActive", "255,255,255");
        set_key(&mut sections, "[General]", "AccentColor", &rgb);
        set_key(&mut sections, "[General]", "font", "Inter,10,-1,5,400,0,0,0,0,0,0,0,0,0,0,1");
        set_key(&mut sections, "[General]", "menuFont", "Inter,10,-1,5,400,0,0,0,0,0,0,0,0,0,0,1");
        set_key(&mut sections, "[General]", "toolBarFont", "Inter,10,-1,5,400,0,0,0,0,0,0,0,0,0,0,1");
        set_key(&mut sections, "[General]", "smallestReadableFont", "Inter,8,-1,5,400,0,0,0,0,0,0,0,0,0,0,1");
        set_key(&mut sections, "[WM]", "activeFont", "Inter,10,-1,5,600,0,0,0,0,0,0,0,0,0,0,1");
        set_key(&mut sections, "[General]", "ColorScheme", self.scheme);
        drop_key(&mut sections, "[General]", "ColorSchemeHash");
        set_key(&mut sections, "[Icons]", "Theme", self.icons);
        set_key(&mut sections, "[KDE]", "LookAndFeelPackage", self.look);
        let after = render(&sections);
        if after == before { return Ok(false) }
        write_atomic(&path, &after)?;
        self.changed.push("kdeglobals".into());
        Ok(true)
    }

    fn notify_kde(&self) {
        // No bus (tests): the files are still right.
        if let Err(e) = notify_kde_bus() {
            eprintln!("hearth-color-scheme: no D-Bus notify: {e}");
        }
    }

    // --- GTK --------------------------------------------------------------------

    fn apply_settings_ini(&mut self) -> anyhow::Result<()> {
        for ver in ["gtk-3.0", "gtk-4.0"] {
            let path = self.config.join(ver).join("settings.ini");
            if !path.exists() { continue }
            let mut sections = read_sections(&path)?;
            let before = render(&sections);
            set_key(&mut sections, "[Settings]", "gtk-application-prefer-dark-theme", if self.dark { "true" } else { "false" });
            set_key(&mut sections, "[Settings]", "gtk-icon-theme-name", self.icons);
            if ver == "gtk-3.0" || self.hearth_dir.is_some() {
                set_key(&mut sections, "[Settings]", "gtk-theme-name", &self.gtk_theme);
            }
            if self.hearth_dir.is_some() {
                // hearth's font (as the Mac menus and GTK 2 use).
                set_key(&mut sections, "[Settings]", "gtk-font-name", "Inter 10");
            }
            if ver == "gtk-4.0" {
                // GTK 4.20+: what @media (prefers-color-scheme) sees (the
                // libadwaita block in gtk.css follows it), if no portal says.
                set_key(&mut sections, "[Settings]", "gtk-interface-color-scheme", if self.dark { "dark" } else { "light" });
            }
            let after = render(&sections);
            if after != before {
                write_atomic(&path, &after)?;
                self.changed.push(format!("{ver}/settings.ini"));
            }
        }
        Ok(())
    }

    /// Menus as hearth's apps draw theirs (MacMenuStyle.qml), in GTK CSS.
    /// GTK can't blur what's behind a menu; arbor does (its window rule
    /// `popups { background-effect { blur true } }`), so menus in GTK's own
    /// popup windows get MacMenuStyle's translucent glassTint over that blur
    /// (and its top highlight). Plain `menu` is solid: Chromium/Electron read
    /// their menu colour from `window.background menu` (not a popup) and
    /// flatten a translucent one onto the window colour. It is the tint's own
    /// colour instead, and arbor draws that colour see-through at the tint's
    /// 0.74 opacity (apply_arbor_popups), which gives the same glass.
    fn menu_css(&self, gtk4: bool) -> String {
        let c: &[(&str, &str)] = if self.dark { &[
            ("bg", "#2b2d30"), ("glass", "rgba(38, 40, 43, 0.74)"), ("chromium", "#26282b"),
            ("highlight", "rgba(255, 255, 255, 0.06)"), ("hover", "rgba(255, 255, 255, 0.06)"),
            ("press", "rgba(255, 255, 255, 0.12)"), ("fg", "#f5f5f7"), ("accent", "#0a84ff"),
            ("dim", "rgba(255, 255, 255, 0.55)"), ("dimHover", "rgba(255, 255, 255, 0.85)"),
            ("disabled", "rgba(255, 255, 255, 0.28)"), ("sep", "rgba(255, 255, 255, 0.13)"),
            ("edge", "rgba(0, 0, 0, 0.28)"), ("rim", "rgba(255, 255, 255, 0.05)"), ("shadow", "rgba(0, 0, 0, 0.32)"),
        ] } else { &[
            ("bg", "#f9f9fa"), ("glass", "rgba(249, 249, 250, 0.74)"), ("chromium", "#f9f9fa"),
            ("highlight", "rgba(255, 255, 255, 0.20)"), ("hover", "rgba(0, 0, 0, 0.05)"),
            ("press", "rgba(0, 0, 0, 0.10)"), ("fg", "#1d1d1f"), ("accent", "#007aff"),
            ("dim", "rgba(0, 0, 0, 0.5)"), ("dimHover", "rgba(255, 255, 255, 0.85)"),
            ("disabled", "rgba(0, 0, 0, 0.26)"), ("sep", "rgba(0, 0, 0, 0.11)"),
            ("edge", "rgba(0, 0, 0, 0.09)"), ("rim", "rgba(255, 255, 255, 0.40)"), ("shadow", "rgba(0, 0, 0, 0.2)"),
        ] };
        let font = r#"font-family: Inter, "Inter Variable", "SF Pro", "Noto Sans", sans-serif; font-size: 14.1px; letter-spacing: -0.09px;"#;
        let mut t = (if gtk4 { MENUS_GTK4 } else { MENUS_GTK3 }).replace("@font@", font);
        for (k, v) in c { t = t.replace(&format!("@{k}@"), v) }
        t
    }

    /// What goes between hearth's markers in gtk.css. With the Hearth theme
    /// installed, GTK 3 needs nothing (the theme draws the menus), and GTK 4
    /// gets the theme's libadwaita-user.css: hearth's palette for both modes
    /// (by media query, so running apps follow light/dark live) and its look,
    /// the only way into libadwaita apps, which never load a GTK theme; plus
    /// the accent when it isn't the theme's own. Without the theme: menus
    /// only (menu_css).
    fn hearth_user_css(&self, gtk4: bool) -> String {
        let Some(dir) = &self.hearth_dir else { return self.menu_css(gtk4) };
        if !gtk4 { return "/* (the Hearth GTK theme draws menus and the rest) */\n".into() }
        let Ok(mut css) = read_text(Path::new(dir).join("gtk-4.0").join("libadwaita-user.css")) else {
            return self.menu_css(gtk4);
        };
        if self.accent != self.default_accent {
            css += &format!("@define-color accent_bg_color {};\n", self.accent);
        }
        css
    }

    /// hearth's block in gtk.css: replaced in place, everything else kept.
    fn apply_menu_css(&mut self) -> anyhow::Result<()> {
        for ver in ["gtk-3.0", "gtk-4.0"] {
            let path = self.config.join(ver).join("gtk.css");
            let before = read_if_there(&path)?.unwrap_or_default();
            let block = format!("{MENU_BEGIN}\n{}{MENU_END}\n", self.hearth_user_css(ver == "gtk-4.0"));
            let after = match before.split_once(MENU_BEGIN) {
                Some((head, rest)) if before.contains(MENU_END) => {
                    let tail = rest.split_once(MENU_END).ok_or_else(|| anyhow::anyhow!("{}: hearth's end marker comes before its begin marker", path.display()))?.1;
                    format!("{head}{block}{}", tail.trim_start_matches('\n'))
                }
                _ => format!("{before}{}{block}", if before.ends_with('\n') || before.is_empty() { "" } else { "\n" }),
            };
            if after != before {
                write_atomic(&path, &after)?;
                self.changed.push(format!("{ver}/gtk.css"));
            }
        }
        Ok(())
    }

    /// ~/.config/hearth/arbor-popups.kdl (included by hearth's arbor config):
    /// the see-through colour follows light/dark, and so do arbor's title
    /// bars (macOS-style: the window's own background, a semibold title).
    fn apply_arbor_popups(&mut self) -> anyhow::Result<()> {
        let key = if self.dark { "#26282b" } else { "#f9f9fa" };
        let mode = if self.dark { "dark" } else { "light" };
        let text = format!(r##"// Written by hearth-color-scheme (light/dark); edits here are replaced.
// Chromium/Electron menus: their background colour see-through over arbor's
// popup blur, text and highlights solid (hearth's menu glass).
window-rule {{
    match app-id=r#"{CHROMIUM_APPS}"#
    popups {{
        see-through-color "{key}"
        see-through-opacity 0.74
    }}
}}
// Title bars arbor draws (server-side decorations) in hearth's mode.
layout {{
    title-bars {{
        {mode}
    }}
}}
"##);
        let path = self.config.join("hearth").join("arbor-popups.kdl");
        if read_if_there(&path)?.as_deref() == Some(text.as_str()) { return Ok(()) }
        write_atomic(&path, &text)?;
        self.changed.push("arbor-popups.kdl".into());
        Ok(())
    }

    /// The QPalette roles (WindowText, Button, Light, Midlight, Dark, Mid,
    /// Text, BrightText, ButtonText, Base, Window, Shadow, Highlight,
    /// HighlightedText, Link, LinkVisited, AlternateBase, NoRole, ToolTipBase,
    /// ToolTipText, PlaceholderText, Accent) for active, inactive and
    /// disabled, from hearth's Theme.qml colours.
    fn qt_palette(&self) -> (Vec<String>, Vec<String>, Vec<String>) {
        let accent = self.accent.as_str();
        let (fg, dim, window, base, alt, button, light, midlight, dark_, mid, shadow, tip, off) = if self.dark {
            ("#fcfcfc", "#a1a9b1", "#202326", "#1a1c1f", "#26292d", "#31363b",
             "#4a5058", "#3f444a", "#141618", "#2a2e32", "#000000", "#31363b", "#6e747a")
        } else {
            ("#232629", "#6e7882", "#eff0f1", "#ffffff", "#f7f7f8", "#fcfcfc",
             "#ffffff", "#f3f3f4", "#a0a5aa", "#c9ced3", "#474a4c", "#fcfcfc", "#a0a5aa")
        };
        let visited = "#a550a7";
        let active: Vec<String> = [fg, button, light, midlight, dark_, mid, fg, "#ffffff", fg, base, window, shadow,
            accent, "#ffffff", accent, visited, alt, "#000000", tip, fg, dim, accent].iter().map(|s| s.to_string()).collect();
        let mut disabled = active.clone();
        for i in [0, 6, 8, 19] { disabled[i] = off.into() }   // the texts
        disabled[12] = mid.into();                            // no accent selection on disabled widgets
        disabled[20] = off.into();
        (active.clone(), active, disabled)
    }

    /// qt5ct/qt6ct: the look, and the "hearth" colour scheme.
    fn apply_qtct(&mut self) -> anyhow::Result<()> {
        let (active, inactive, disabled) = self.qt_palette();
        let scheme = format!("[ColorScheme]\nactive_colors={}\ndisabled_colors={}\ninactive_colors={}\n",
                             active.join(", "), disabled.join(", "), inactive.join(", "));
        for (ct, font, mono) in [
            ("qt5ct", "Inter,10,-1,5,50,0,0,0,0,0", "Monospace,10,-1,5,50,0,0,0,0,0"),
            ("qt6ct", "Inter,10,-1,5,400,0,0,0,0,0,0,0,0,0,0,1", "Monospace,10,-1,5,400,0,0,0,0,0,0,0,0,0,0,1"),
        ] {
            let base = self.config.join(ct);
            let colors = base.join("colors").join("hearth.conf");
            // standard_dialogs=xdgdesktopportal: open/save dialogs (QFileDialog,
            // QtQuick.Dialogs) through the FileChooser portal, which arbor's
            // portal config gives to grove; "default" left Qt's own dialogs.
            let conf = format!("[Appearance]\ncolor_scheme_path={}\ncustom_palette=true\nicon_theme={}\n\
                standard_dialogs=xdgdesktopportal\nstyle=Hearth\n\n[Fonts]\nfixed=\"{mono}\"\ngeneral=\"{font}\"\n\n\
                [Interface]\nactivate_item_on_single_click=1\nbuttonbox_layout=0\ndialog_buttons_have_icons=0\n\
                menus_have_icons=true\nshow_shortcuts_in_context_menus=true\ntoolbutton_style=4\n\
                underline_shortcut=0\nwheel_scroll_lines=3\n", colors.display(), self.icons);
            for (path, rel, text) in [(colors.clone(), format!("{ct}/colors/hearth.conf"), &scheme),
                                      (base.join(format!("{ct}.conf")), format!("{ct}/{ct}.conf"), &conf)] {
                if read_text(&path).ok().as_deref() == Some(text.as_str()) { continue }
                write_atomic(&path, text)?;
                self.changed.push(rel);
            }
        }
        self.apply_kde_widget_style()
    }

    /// kdeglobals [KDE] widgetStyle=Hearth: KDE apps outside Plasma
    /// (KStyleManager::initStyle, KXmlGui apps, Haruna...) set the style
    /// named there, and Breeze when none is, over the qt5ct/qt6ct one.
    fn apply_kde_widget_style(&mut self) -> anyhow::Result<()> {
        let path = self.config.join("kdeglobals");
        let mut sections = read_sections(&path)?;
        let before = if path.exists() { render(&sections) } else { String::new() };
        set_key(&mut sections, "[KDE]", "widgetStyle", "Hearth");
        let after = render(&sections);
        if after == before { return Ok(()) }
        write_atomic(&path, &after)?;
        if !self.changed.iter().any(|c| c == "kdeglobals") { self.changed.push("kdeglobals".into()) }
        Ok(())
    }

    /// ~/.gtkrc-2.0: GTK 2's theme, colours, icons and font.
    fn apply_gtkrc2(&mut self) -> anyhow::Result<()> {
        let path = hearth_common::home().join(".gtkrc-2.0");
        // (Always named: GTK 2 skips a theme that isn't installed and still
        // takes the colours, and this only runs when the mode changes.)
        let name = if self.hearth_dir.is_some() { self.gtk_theme.as_str() } else if self.dark { "Adwaita-dark" } else { "Adwaita" };
        let accent = self.accent.as_str();
        let mut c: Vec<(&str, &str)> = if self.dark { vec![
            ("fg_color", "#fcfcfc"), ("bg_color", "#202326"), ("base_color", "#1a1c1f"), ("text_color", "#fcfcfc"),
            ("insensitive_fg_color", "#6e747a"), ("insensitive_bg_color", "#202326"), ("menu_color", "#2b2d30"),
            ("window_color", "#202326"), ("tooltip_fg_color", "#fcfcfc"), ("tooltip_bg_color", "#31363b"),
        ] } else { vec![
            ("fg_color", "#232629"), ("bg_color", "#eff0f1"), ("base_color", "#ffffff"), ("text_color", "#232629"),
            ("insensitive_fg_color", "#a0a5aa"), ("insensitive_bg_color", "#eff0f1"), ("menu_color", "#f9f9fa"),
            ("window_color", "#eff0f1"), ("tooltip_fg_color", "#232629"), ("tooltip_bg_color", "#fcfcfc"),
        ] };
        c.extend([("selected_fg_color", "#ffffff"), ("selected_bg_color", accent), ("link_color", accent), ("visited_link_color", "#a550a7")]);
        let scheme = c.iter().map(|(k, v)| format!("{k}:{v}")).collect::<Vec<_>>().join("\\n");
        // (The cursor GTK 3 has, hearth's choice.)
        let mut cursor = String::new();
        if let Ok(t) = read_text(self.config.join("gtk-3.0").join("settings.ini")) {
            for line in t.split_inclusive('\n') {
                if let Some(rest) = line.strip_prefix("gtk-cursor-theme-name=") { cursor = rest.trim().to_string() }
            }
        }
        let mut want: Vec<(&str, String)> = vec![
            ("gtk-theme-name", format!("\"{name}\"")),
            ("gtk-icon-theme-name", format!("\"{}\"", self.icons)),
            ("gtk-font-name", "\"Inter 10\"".into()),
            ("gtk-color-scheme", format!("\"{scheme}\"")),
        ];
        if !cursor.is_empty() { want.push(("gtk-cursor-theme-name", format!("\"{cursor}\""))) }
        // Menu rows highlighted in the accent itself, flat (Adwaita's engine
        // shades it darker), as in hearth's and the apps' menus.
        let block = format!("{GTKRC_BEGIN}\n\
            style \"hearth-menu-item\" {{\n\
            \x20 bg[PRELIGHT] = @selected_bg_color\n\
            \x20 bg[SELECTED] = @selected_bg_color\n\
            \x20 fg[PRELIGHT] = @selected_fg_color\n\
            \x20 text[PRELIGHT] = @selected_fg_color\n\
            \x20 engine \"pixmap\" {{}}\n\
            }}\n\
            widget_class \"*<GtkMenu>*<GtkMenuItem>*\" style \"hearth-menu-item\"\n\
            {GTKRC_END}");
        let before = read_text(&path).unwrap_or_default();
        let mut rest = before.clone();
        if rest.contains(GTKRC_BEGIN) && rest.contains(GTKRC_END) {
            let (head, tail) = rest.split_once(GTKRC_BEGIN).unwrap();
            let after_end = tail.split_once(GTKRC_END).ok_or_else(|| anyhow::anyhow!("~/.gtkrc-2.0: hearth's end marker comes before its begin marker"))?.1;
            rest = format!("{head}{after_end}");
        }
        let mut kept: Vec<String> = splitlines(&rest).into_iter()
            .filter(|l| !want.iter().any(|(k, _)| *k == key_of(l))).map(String::from).collect();
        while kept.last().is_some_and(|l| l.trim().is_empty()) { kept.pop(); }
        kept.extend(want.iter().map(|(k, v)| format!("{k}={v}")));
        kept.push(block);
        let after = kept.join("\n") + "\n";
        if after != before {
            write_atomic(&path, &after)?;
            self.changed.push("~/.gtkrc-2.0".into());
        }
        Ok(())
    }

    /// GSettings keys GTK and the GTK portal read, written straight to dconf
    /// (as services/Mouse.qml does): no schemas needed, which hearth's
    /// environment doesn't carry.
    fn apply_gsettings(&mut self) {
        let Some(dconf) = hearth_common::which("dconf") else { return };
        let dconf = dconf.to_string_lossy().into_owned();
        let want = [
            ("color-scheme", if self.dark { "prefer-dark" } else { "prefer-light" }.to_string()),
            ("gtk-theme", self.gtk_theme.clone()),
            ("icon-theme", self.icons.to_string()),
        ];
        for (k, v) in want {
            let key = format!("/org/gnome/desktop/interface/{k}");
            let quoted = format!("'{v}'");
            let five = Duration::from_secs(5);
            use hearth_common::proc::{Ran, run};
            match run(&[&dconf, "read", &key], five, None) {
                Ran::Done { stdout, .. } if stdout.trim() == quoted => continue,
                Ran::TimedOut => { eprintln!("hearth-color-scheme: dconf {k}: dconf read timed out"); continue }
                _ => {}
            }
            // (dconf write's own complaints go to our stderr, as before.)
            let wrote = std::process::Command::new(&dconf).args(["write", &key, &quoted])
                .stdin(std::process::Stdio::inherit()).spawn()
                .and_then(|mut ch| wait_timeout(&mut ch, five));
            match wrote {
                Ok(true) => self.changed.push(format!("gsettings {k}")),
                Ok(false) => eprintln!("hearth-color-scheme: dconf {k}: dconf write failed"),
                Err(e) => eprintln!("hearth-color-scheme: dconf {k}: {e}"),
            }
        }
    }

    /// What hearth-portal's Settings serve (org.freedesktop.appearance).
    fn apply_portal_state(&mut self) -> anyhow::Result<()> {
        let path = hearth_common::state_home().join("hearth").join("appearance.json");
        let mut want = serde_json::Map::new();
        want.insert("mode".into(), self.mode.clone().into());
        if !self.accent_arg.is_empty() { want.insert("accent".into(), self.accent_arg.clone().into()); }
        let have: Value = std::fs::read(&path).ok()
            .and_then(|b| String::from_utf8(b).ok())
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or(json!({}));
        let Value::Object(mut have) = have else { anyhow::bail!("{}: not a JSON object", path.display()) };
        if want.iter().all(|(k, v)| have.get(k) == Some(v)) { return Ok(()) }
        for (k, v) in want { have.insert(k, v); }
        write_atomic(&path, &(py::dumps(&Value::Object(have)) + "\n"))?;
        self.changed.push("portal".into());
        Ok(())
    }
}

/// Waits up to `t` for a child; true when it exited 0. Killed when late.
fn wait_timeout(ch: &mut std::process::Child, t: Duration) -> std::io::Result<bool> {
    let deadline = std::time::Instant::now() + t;
    loop {
        if let Some(st) = ch.try_wait()? { return Ok(st.success()) }
        if std::time::Instant::now() >= deadline {
            let _ = ch.kill();
            let _ = ch.wait();
            return Err(std::io::Error::new(std::io::ErrorKind::TimedOut, "dconf write timed out"));
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// KConfigWatcher (KDE apps, the KDE portal backend: color-scheme), and
/// KGlobalSettings for older Qt apps: palette (0) and icons (4) changed.
fn notify_kde_bus() -> zbus::Result<()> {
    let conn = hearth_common::bus::session()?;
    // (In the order the Python helper sent them.)
    let groups: std::collections::BTreeMap<&str, Vec<Vec<u8>>> = [
        ("General", vec![b"ColorScheme".to_vec()]),
        ("Icons", vec![b"Theme".to_vec()]),
        ("KDE", vec![b"LookAndFeelPackage".to_vec()]),
    ].into_iter().collect();
    conn.emit_signal(None::<zbus::names::BusName>, "/kdeglobals", "org.kde.kconfig.notify", "ConfigChanged", &(groups,))?;
    for kind in [0i32, 4] {
        conn.emit_signal(None::<zbus::names::BusName>, "/KGlobalSettings", "org.kde.KGlobalSettings", "notifyChange", &(kind, 0i32))?;
    }
    Ok(())
}

pub fn main(args: Vec<String>) -> anyhow::Result<i32> {
    let Some(mut ctx) = Ctx::new(&args) else {
        eprintln!("usage: hearth-color-scheme light|dark [--accent #RRGGBB]");
        return Ok(1);
    };
    // (First: it may write an accent theme.)
    ctx.gtk_theme = ctx.gtk_theme();
    ctx.apply_portal_state()?;
    if ctx.apply_kdeglobals()? { ctx.notify_kde() }
    ctx.apply_settings_ini()?;
    ctx.apply_menu_css()?;
    ctx.apply_arbor_popups()?;
    ctx.apply_qtct()?;
    ctx.apply_gtkrc2()?;
    ctx.apply_gsettings();
    println!("{}", py::dumps(&json!({"mode": ctx.mode, "changed": ctx.changed})));
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ini_keeps_order_and_unknown_lines() {
        let mut s = parse_sections("; top\n[General]\nfoo=1\nColorSchemeHash=abc\n\n\n[Icons]\nTheme = old\n");
        set_key(&mut s, "[General]", "bar", "2");
        set_key(&mut s, "[Icons]", "Theme", "breeze");
        drop_key(&mut s, "[General]", "ColorSchemeHash");
        set_key(&mut s, "[KDE]", "widgetStyle", "Hearth");
        assert_eq!(render(&s), "; top\n\n[General]\nfoo=1\nbar=2\n\n\n[Icons]\nTheme=breeze\n\n[KDE]\nwidgetStyle=Hearth\n");
        assert_eq!(render(&parse_sections("")), "\n");
    }

    #[test]
    fn accents() {
        let args = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let c = Ctx::new(&args(&["x", "dark", "--accent", "#007AFF"])).unwrap();
        assert_eq!((c.accent.as_str(), c.accent_arg.as_str()), ("#0a84ff", "#007AFF"));
        assert_eq!(c.rgb().unwrap(), "10,132,255");
        let c = Ctx::new(&args(&["x", "light", "--accent"])).unwrap();
        assert_eq!(c.accent, "#007aff");
        assert!(Ctx::new(&args(&["x", "dim"])).is_none());
        let c = Ctx::new(&args(&["x", "light", "--accent", "#abc"])).unwrap();
        assert!(c.rgb().is_err());
    }

    #[test]
    fn palette_and_menus() {
        let c = Ctx::new(&["x".into(), "light".into(), "--accent".into(), "#ff2d55".into()]).unwrap();
        let (a, _, d) = c.qt_palette();
        assert_eq!(a.len(), 22);
        assert_eq!(a[12], "#ff2d55");
        assert_eq!(d[12], "#c9ced3");
        let css = c.menu_css(false);
        assert!(!css.contains('@') || !css.contains("@bg@"));
        assert!(css.contains("background-color: #f9f9fa; color: #1d1d1f; border-radius: 14px; border: none; padding: 5px;"));
        assert!(c.menu_css(true).starts_with("popover.menu > contents {\n  background-color: rgba(249, 249, 250, 0.74);"));
    }
}
