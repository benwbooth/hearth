#!/usr/bin/env python3
"""The global menu checklist: one row per app, its solution and progress.

menu-survey/checklist.tsv is the source of truth (in git, diffable). This
script (re)builds it from the measurements (data/survey.sqlite, made by
build_db.py) and KEEPS every hand-set column of existing rows: `solution`,
`status`, `notes`, `checked` are only filled in where empty or still
machine-made (status in AUTO).

Columns
  rank attr source toolkit pop       from apps.tsv / classification
  measured  full | burger | none | untested | no-window   (installed hearth)
  route     how the menus came today (dbusmenu, gtk, atspi, registrar, x11)
  solution  general:<route>   inherits a general solution (no per-app work)
            module:<file>     a per-app module in menus/<app-id>.yaml
            none-needed       the app has no menus at all (dialog tools, games)
            todo
  status    done        real menus verified in a nested session
            partial     only its ☰ / app actions; a module could add the rest
            todo        needs a solution (general fix or module)
            retest      not measured yet, or the harness couldn't run it
            blocked     can't be tested here (root, hardware, account)
  gap       for apps not done: the general mechanism missing, named so that
            every app with the same gap is fixed together (e.g.
            kirigami-drawer, swt-late-menubar, mpris, gtk4-shortcuts-window)
  checked   date of the last verification
  notes     free text

Usage: checklist.py            rebuild/merge checklist.tsv
       checklist.py --summary  progress counts (weighted by popularity too)
"""
import argparse
import csv
import glob
import os
import re
import sqlite3
import time

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..")
# MENU_SURVEY_LOCAL=1: this machine's installed apps too, into
# data/local/checklist.tsv (gitignored; run build_db.py the same way first).
LOCAL = os.environ.get("MENU_SURVEY_LOCAL") == "1"
TSV = os.path.join(ROOT, "data", "local", "checklist.tsv") if LOCAL else os.path.join(ROOT, "checklist.tsv")
DBFILE = os.path.join(ROOT, "data", "local" if LOCAL else "", "survey.sqlite")
COLS = ["rank", "attr", "source", "toolkit", "pop", "measured", "route", "solution", "status",
        "gap", "checked", "notes"]
AUTO = {"", "todo", "retest", "partial", "none-needed", "blocked"}  # statuses the measurements may overwrite


def load_exec_results():
    """Per app, the result of its build/exec row when the probe never ran
    it (terminal-only, no-entry, not-prebuilt, install-failed)."""
    import glob, json
    res = {}
    for fn in sorted(glob.glob(os.path.join(ROOT, "data", "probe*.jsonl"))):
        for l in open(fn):
            try:
                j = json.loads(l)
            except ValueError:
                continue
            if j.get("variant") in ("build", "exec"):
                res[j["attr"]] = j.get("result") or ""
    return res


def load_build_errors():
    """Latest build/exec row's error per app (why it wasn't run)."""
    import glob, json
    errs = {}
    for fn in sorted(glob.glob(os.path.join(ROOT, "data", "probe*.jsonl"))):
        for l in open(fn):
            try:
                j = json.loads(l)
            except ValueError:
                continue
            if j.get("variant") in ("build", "exec"):
                errs[j["attr"]] = j.get("error") or ""
    return errs


def load_probes():
    """Latest session row per app from data/probe*.jsonl (with inspect)."""
    import glob, json
    rows = {}
    for fn in sorted(glob.glob(os.path.join(ROOT, "data", "probe*.jsonl"))
                     + (glob.glob(os.path.join(ROOT, "data", "local", "probe*.jsonl")) if LOCAL else [])):
        for l in open(fn):
            try:
                j = json.loads(l)
            except ValueError:
                continue
            if j.get("variant") == "session":
                rows[j["attr"]] = j
    return rows


def load_triaged():
    """data/triaged.tsv: apps decided by hand, with the reason: attr,
    status (none-needed | blocked), gap, note. For what no measurement can
    settle (run as root, a tray or daemon, another desktop's part, needs
    hardware or an account). Never over a measured "done"."""
    out = {}
    try:
        for line in open(os.path.join(ROOT, "data", "triaged.tsv")):
            f = line.rstrip("\n").split("\t")
            if len(f) >= 3 and not line.startswith("#"):
                out[f[0]] = (f[1], f[2], f[3] if len(f) > 3 else "")
    except OSError:
        pass
    return out


def load_looked():
    """data/looked.tsv: what a person saw in a no-tree window's top strip
    (strips.py contact sheets): attr, verdict, note. Verdicts: none (no
    menu bar, no menu button: nothing to show), bar (a drawn menu bar),
    button (a drawn ☰/⋮ or named menu button), dialog (the first window was
    a dialog or splash, not the app's main window)."""
    out = {}
    try:
        for line in open(os.path.join(ROOT, "data", "looked.tsv")):
            f = line.rstrip("\n").split("\t")
            if len(f) >= 2 and not line.startswith("#"):
                out[f[0]] = (f[1], f[2] if len(f) > 2 else "")
    except OSError:
        pass
    return out


MENU_BUTTON_NAMES = {"menu", "main menu", "application menu", "app menu", "open menu", "primary menu",
                     "more options", "options menu", "more actions", "...", "…", "⋮", "☰", "options",
                     "settings", "help", "help & about", "help and about", "more", "tools", "preferences"}


def gap_of(measured, toolkit, p):
    """Name the general mechanism missing for an app that isn't done.
    Shared names group every app a single fix would cover."""
    if measured == "full":
        return ""
    p = p or {}
    if measured in ("no-window", "untested"):
        if measured != "no-window":
            return ""
        # Why it opened no window in the rig, from its log: most are limits
        # of a private test session, not of hearth.
        log = " ".join((p.get("log_tail") or []) + (p.get("log_errors") or [])).lower()
        for pat, gap in (("only supported under gnome", "blocked:gnome-only"),
                         ("cannot open display", "blocked:needs-root"),
                         ("pkexec", "blocked:needs-root"),
                         ("jack server", "blocked:needs-jack"),
                         ("jackshm", "blocked:needs-jack"),
                         ("was not provided by any .service files", "blocked:needs-session-service"),
                         ("cannot connect to d-bus service", "blocked:needs-session-service"),
                         ("cannot connect to d-bus interface", "blocked:needs-session-service"),
                         ("already running", "harness-single-instance"),
                         ("--help", "harness-needs-arguments"), ("usage:", "harness-needs-arguments"),
                         ("pa_context_connect", "blocked:needs-sound-server"),
                         ("pulseaudio", "blocked:needs-sound-server"),
                         ("namespace xdp not available", "blocked:app-packaging"),
                         ("flatpak-spawn", "blocked:app-packaging"),
                         # Tauri's AppImage check, from runs before the probe
                         # extracted under $TMPDIR/.mount_cache.
                         ("not detected as an appimage", "harness-appimage-tauri"),
                         ("cannot open shared object", "harness-missing-library"),
                         ("version `glibc_", "harness-missing-library"),
                         ("couldn't find a valid icu", "harness-missing-library"),
                         # A host library needing a newer one than the app
                         # bundles (KiCad's old libmount under our glib,
                         # "MOUNT_2_40 ... required by /nix/store/...glib" or
                         # "/lib/libgio-2.0.so.0" in the FHS env):
                         # the app's partial bundle.
                         ("not found (required by /nix/store", "blocked:app-packaging"),
                         ("not found (required by /lib/", "blocked:app-packaging"),
                         # A library version we could ship ("version `CURL_OPENSSL_4'
                         # not found" for the app's own binary): the FHS env's.
                         ("not found (required by", "harness-missing-library"),
                         # An AppImage that bundles part of a library stack
                         # and takes the rest from the host (old libgio with
                         # a new libgmodule, old FreeType under a new
                         # fontconfig, old nettle under gnutls): broken on any
                         # current distro, not only here.
                         ("symbol lookup error", "blocked:app-packaging"),
                         ("undefined symbol:", "blocked:app-packaging"),
                         # .NET apps published framework-dependent: they need
                         # a system-wide .NET of their exact version.
                         ("you must install .net", "blocked:app-packaging"),
                         ("missing_runtime=true", "blocked:app-packaging"),
                         # Not an x86_64 program, or the AppImage's AppRun
                         # points at a file it doesn't ship.
                         ("exec format error", "blocked:app-packaging"),
                         ("cannot execute: required file not found", "blocked:app-packaging"),
                         ("not the real appimage payload", "blocked:app-packaging"),
                         ("unsupported appimage type", "blocked:app-packaging"),
                         ("unable to spawn a new child process", "blocked:app-packaging"),
                         # A nixpkgs Qt Quick app without a QML module it
                         # imports (KDE apps relying on Plasma's system-wide
                         # Kirigami Addons, QtMultimedia): it fails on this
                         # desktop too (Qt's messages reach the log since
                         # QT_FORCE_STDERR_LOGGING, 2026-11-30).
                         ("is not installed", "blocked:missing-qml-module"),
                         ("no constructor defined", "blocked:app-crash"),
                         # The app's own failures, seen once Qt and the rest
                         # log to the app log (2026-12-01).
                         ("modulenotfounderror", "blocked:app-crash"),
                         ("buffer overflow detected", "blocked:app-crash"),
                         ("a fatal exception has occurred", "blocked:app-crash"),
                         ("exception in thread", "blocked:app-crash"),
                         ("unhandledpromiserejection", "blocked:app-crash"),
                         ("core dumped", "blocked:app-crash"),
                         ("typeerror:", "blocked:app-crash"),
                         ("attributeerror", "blocked:app-crash"),
                         ("importerror", "blocked:app-crash"),
                         ("eoferror", "blocked:app-crash"),
                         ("glib.gerror", "blocked:app-crash"),
                         ("unexpectedly quit", "blocked:app-crash"),
                         ("invocationtargetexception", "blocked:app-crash"),
                         ("process exited with code", "blocked:app-crash"),
                         ("sys_error", "blocked:app-crash"),
                         ("ldconfig failed", "blocked:app-packaging"),
                         ("reinstalling the application may fix", "blocked:app-packaging"),
                         ("couldn't exec", "blocked:app-packaging"),
                         ("no such file or directory: '", "blocked:app-packaging"),
                         ("use -h for help", "harness-needs-arguments"),
                         ("no command specified", "harness-needs-arguments"),
                         ("will output this usage message", "harness-needs-arguments"),
                         ("cannot find java", "blocked:app-packaging"),
                         ("no qt platform plugin could be initialized", "blocked:app-packaging"),
                         ("no gsettings schemas are installed", "blocked:app-packaging"),
                         ("g_settings_schema_source_lookup", "blocked:app-packaging"),
                         ("terminate called after throwing", "blocked:app-crash"),
                         ("startwithclassicdesktoplifetime", "blocked:app-crash"),
                         ("not an appimage file", "blocked:install-failed"),
                         ("no usable version of libssl", "blocked:removed-library"),
                         ("make sure your iwads", "blocked:needs-game-data"),
                         ("assertionerror", "blocked:app-crash"),
                         ("addresssanitizer check failed", "blocked:app-crash"),
                         ("child process terminated by signal", "blocked:app-crash"),
                         ("stack smashing", "blocked:app-crash"),
                         ("double free", "blocked:app-crash"),
                         ("panic", "blocked:app-crash"), ("segmentation fault", "blocked:app-crash"),
                         ("traceback", "blocked:app-crash"), ("bail out", "blocked:app-crash")):
            if pat in log:
                return gap
        # Patterns a substring can't say (2026-12-04, from the probe's error lines).
        for rx, gap in ((r"readelf: error: not an elf file", "blocked:install-failed"),  # the download isn't an AppImage
                        (r"error: runtime/\S+ not installed", "blocked:install-failed"),  # a Flatpak runtime that didn't install
                        (r"namespace \w+ not available", "blocked:app-packaging"),  # GI typelib missing from AppImage
                        (r"\bfs\s+0x0\b.*\bgs\s+0x0\b", "blocked:app-crash"),  # register dump from segfault/abort
                        # The AppImage's AppRun runs a file it doesn't ship, or
                        # one at a path only its .deb would install.
                        (r"line \d+: \S+: (no such file or directory|permission denied|is a directory)", "blocked:app-packaging"),
                        (r"env: .(/usr|/opt)/\S+.: no such file or directory", "blocked:app-packaging"),
                        (r"could not find the qt platform plugin", "blocked:app-packaging")):
            if re.search(rx, log, re.S):
                return gap
        # Wanted the network the rig withholds (downloaded apps run offline):
        # a fetch or name lookup failed before any window.
        if re.search(r"err_internet_disconnected|err_name_not_resolved|enotfound|getaddrinfo|network is unreachable|"
                     r"could not resolve|temporary failure in name resolution|failed to fetch|dns error|error sending request|"
                     r"reqwest::error|connectionerror|max retries exceeded", log):
            return "blocked:needs-network"
        # Electron's start-up noise and nothing else: no renderer ever starts.
        # GPU, sandbox, Wayland/X11, keyring, portal, a11y bridge and a 3-minute
        # wait ruled out (TRIAGE.md, 2026-12-03): parked as impossible in the offline rig.
        if re.search(r"atk-bridge|appmenu-gtk-module|electron|zygote", log) and not re.search(r"error|fatal|exception", log):
            return "blocked:electron-silent"
        return "blocked:no-window"
    if measured == "burger":
        return "burger-only"
    w = p.get("window") or {}
    ins = p.get("inspect") or {}
    a = ins.get("atspi") or {}
    # A startup error dialog in front (Evolution without its data server).
    shown = " ".join(a.get("texts") or []).lower()
    if "cannot connect to d-bus service" in shown or "was not provided by any .service files" in shown:
        return "blocked:needs-session-service"
    # Refuses to run outside another desktop (Spectacle on Wayland: KWin).
    if any(t in shown for t in ("requires kde plasma", "kwin compositor", "requires gnome",
                                "only supported under gnome", "requires a kde")):
        return "blocked:needs-other-desktop"
    # Stopped at a login or account screen: the main window comes after
    # signing in, which a throwaway home can't (Nheko, cloud sync clients).
    # A small screen with no tabs or menus: a main window with a password
    # field (PDFChain) or an optional sign-in step of a wizard isn't one.
    roles = a.get("roles") or {}
    small = (a.get("nodes") or 0) < 120 and not (roles.get("page tab list") or roles.get("menu item"))
    if small and re.search(r"\b(sign ?in|log ?in|login|password|homeserver|enter the token|create (an )?account|"
                           r"server (address|url)|connect to (your )?server|two-factor)\b", shown):
        return "blocked:needs-account"
    # An exported menu bar that came empty only counts when the app shows
    # menus on AT-SPI (appmenu-gtk-module exports an empty one for every GTK
    # 3 window, dialogs and splash screens included).
    # Combo boxes' popups count as menus on AT-SPI: only a menu bar with
    # items says the app really has menus the export lost.
    if w.get("app_menu") and a.get("menubars") and a.get("menu_items"):
        return "dbusmenu-empty"
    if (w.get("gtk_menu") or {}).get("menubar_path") and a.get("menubars"):
        return "gtkmenu-empty"
    if ins.get("mpris"):
        return "mpris-not-shown"
    if not a.get("found"):
        tk = toolkit or "unknown"
        if tk in ("electron", "chromium", "cef"):
            return "electron-no-a11y"
        if ins.get("flatpak") and tk != "sdl-glfw":  # a Flatpak game is still a game
            return "flatpak-no-a11y"
        return f"no-a11y:{tk}"
    if a.get("menubars") and a.get("menu_items"):
        return "atspi-menubar-not-read"
    # Only a button that opens the app's menu ("Menu", "Main menu (F10)",
    # "Help", "Settings", ☰, unnamed): content dropdowns ("Sort by", "Save
    # Profile", a calendar's month) are no app menu.
    def menuish(b):
        n = (b.get("name") or "").strip().split("\n")[0]
        n = re.sub(r"\s*\((?:F\d{1,2}|(?:Ctrl|Alt|Shift|Super)\s*\+[^)]*)\)$", "", n, flags=re.I).strip().lower()
        pops = b.get("popup") or b.get("role") == "push button menu"
        return (not n and pops) or (pops and n in MENU_BUTTON_NAMES)
    btns = [b for b in a.get("menu_buttons") or [] if menuish(b)]
    if btns:
        return "menu-button-not-read"
    if toolkit in ("qt6-mixed", "qt6-quick", "qt5-quick"):
        return "kirigami-no-menu"
    return "no-menus-visible"  # likely none-needed: check a screenshot


def module_attrs():
    """{checklist attr: module file} from the repo's menus/*.yaml."""
    res = {}
    for fn in sorted(glob.glob(os.path.join(ROOT, "..", "menus", "*.yaml"))):
        text = open(fn).read()
        for kind, prefix in (("nixpkgs", ""), ("flatpak", "flathub:")):
            m = re.search(rf"^\s+{kind}:\s*\[([^\]]*)\]", text, re.M)
            for a in (m.group(1).split(",") if m else []):
                a = a.strip().strip("\"'")
                if a:
                    res.setdefault(prefix + a, os.path.basename(fn))
    return res


APPSTREAM = "/var/lib/flatpak/appstream/flathub/x86_64/active/appstream.xml"
NOT_ONLY_GAME = {"Emulator", "Development", "Utility", "Graphics", "AudioVideo", "Audio", "Video",
                 "Office", "Education", "Science", "Network", "System", "Settings", "PackageManager",
                 "Music", "BoardGame", "CardGame", "LogicGame"}


def app_categories():
    """{attr: set of freedesktop Categories}: the app's own desktop files
    (nix-locate's list for nixpkgs) and Flathub's AppStream (Flathub apps,
    and nixpkgs apps through their Flathub twin)."""
    import json
    import xml.etree.ElementTree as ET
    by_path = {}
    try:
        for l in open(os.path.join(ROOT, "data", "desktop_entries.jsonl")):
            d = json.loads(l)
            by_path[d["path"]] = set(c for c in (d.get("Categories") or "").split(";") if c)
    except OSError:
        pass
    cats = {}
    try:
        for l in open(os.path.join(ROOT, "data", "raw", "nixlocate_desktop.tsv")):
            a, _, path = l.rstrip("\n").partition("\t")
            cats.setdefault(a.removesuffix(".out"), set()).update(by_path.get(path, ()))
    except OSError:
        pass
    flat = {}
    try:
        for _, el in ET.iterparse(APPSTREAM):
            if el.tag == "component":
                i = el.findtext("id") or ""
                flat[i.removesuffix(".desktop")] = {c.text for c in el.iter("category") if c.text}
                el.clear()
    except (OSError, ET.ParseError):
        pass
    with open(os.path.join(ROOT, "data", "apps.tsv")) as f:
        for r in csv.DictReader(f, delimiter="\t", quoting=csv.QUOTE_NONE):
            fid = r["attr"].removeprefix("flathub:") if r["attr"].startswith("flathub:") else r.get("flathub") or ""
            if fid in flat:
                cats.setdefault(r["attr"], set()).update(flat[fid])
    # AppImages: AppImageHub's feed by GitHub repo (AM's catalog has none).
    try:
        feed = json.load(open(os.path.expanduser("~/.cache/hearth-menu-survey/catalogs/appimagehub-feed.json")))
        hub = {}
        for it in feed["items"]:
            for l in it.get("links") or []:
                if l.get("type") == "GitHub" and l.get("url"):
                    hub[l["url"].strip("/").lower()] = {c for c in it.get("categories") or [] if c}
        for a, d in json.load(open(os.path.join(ROOT, "data", "appimages.json"))).items():
            c = hub.get((d.get("repo") or "").lower())
            if c:
                cats.setdefault(a, set()).update(c)
    except (OSError, ValueError, KeyError):
        pass
    return cats


# Genres of games played full-window. A bare "Game" is launchers, mod
# managers and companion tools; board, card and logic games are often
# ordinary windows with menus (Scid): those keep their measurement.
GAME_GENRES = {"ActionGame", "AdventureGame", "ArcadeGame", "BlocksGame", "KidsGame", "RolePlaying",
               "Shooter", "Simulation", "SportsGame", "StrategyGame"}


def is_game(cats):
    """A game by its own Categories: Game with a genre, and nothing that
    makes it a tool (emulators, editors, launchers keep their measurement)."""
    return "Game" in cats and bool(cats & GAME_GENRES) and not (cats & NOT_ONLY_GAME)


def machine_row(r):
    today = r["today"] or "untested"
    if today == "no-window" and r["best"] == "full" and r["lever"] == "x11":
        # An Electron AppImage whose GPU process dies on Wayland in the rig
        # and shows full menus on X11 (menu-probe's x11 attempt): the desktop
        # starts it on Wayland (ELECTRON_OZONE_PLATFORM_HINT=auto), so it
        # needs that switch (or works there; the rig can't tell). Ben,
        # 2026-12-07: Electron AppImages stay on Wayland, no X11 rule.
        status, solution = "blocked", "todo"
    elif today == "no-window":
        status, solution = "retest", "todo"
    elif today == "full":
        status, solution = "done", f"general:{r['route_today']}"
    elif today == "burger":
        status, solution = "partial", f"general:{r['route_today']}-burger"
    elif r["best"] == "full" and r["lever"] == "hearth-launch":
        # Full menus as the desktop starts it: hearth-launch's rules
        # (launch/rules.yaml) from the dock, launcher and xdg-open.
        status, solution = "done", "general:hearth-launch"
    elif r["best"] == "full" and r["lever"] == "flatpak+registrar":
        # Full menus once the Flatpak may talk to the registrar: the global
        # Flatpak override in nix/global-menu.nix (2026-11-25).
        status, solution = "done", "general:registrar+flatpak-override"
    elif r["best"] == "full" and r["lever"] in ("chromium-a11y", "electron+libdbusmenu"):
        # Full menus with a per-app switch the session doesn't give every
        # Electron app: a wrapper flag (hearth.lib.globalMenu.electronFlags)
        # or libdbusmenu on its library path.
        status, solution = "todo", "todo"
    elif today == "none":
        status, solution = "todo", "todo"
    elif today == "terminal-only":
        # A terminal program (its desktop file says Terminal=true): its
        # menus are the terminal's. Skipped (Ben, 2026-11-24).
        status, solution = "none-needed", "none-needed:terminal"
    elif today == "tray-only":
        # No window, a tray icon: its menu is the tray icon's.
        status, solution = "none-needed", "none-needed:tray"
    elif r["skipped"] in ("not-prebuilt", "install-failed") and today == "untested":
        # Nothing to run without building it (unfree or uncached, no Flathub
        # copy), or the download failed: blocked, not waiting.
        status, solution = "blocked", "todo"
    else:
        status, solution = "retest", "todo"
    return {"rank": r["rank"], "attr": r["attr"], "source": r["source"], "toolkit": r["toolkit"] or "",
            "pop": f"{r['pop']:.3f}", "measured": today, "route": r["route_today"] or "",
            "solution": solution, "status": status, "gap": "", "skipped": r["skipped"] or "",
            "checked": time.strftime("%Y-%m-%d") if today in ("full", "burger", "none") else "", "notes": ""}


def rebuild():
    db = sqlite3.connect(DBFILE)
    db.row_factory = sqlite3.Row
    rows = [machine_row(r) for r in db.execute("select * from results order by rank")]
    probes = load_probes()
    execs = load_exec_results()
    looked = load_looked()
    berrs = load_build_errors()
    cats = app_categories()
    lever = {r["attr"]: r["lever"] for r in db.execute("select attr, lever from results where best = 'full'")}
    for r in rows:
        if r["status"] != "done" and lever.get(r["attr"]) == "x11" and r["measured"] == "no-window":
            r["gap"] = "blocked:electron-wayland-only"
        elif r["status"] != "done" and lever.get(r["attr"]) in ("chromium-a11y", "electron+libdbusmenu", "x11"):
            r["gap"] = "needs-switch:" + lever[r["attr"]]
        elif r["status"] != "done":
            r["gap"] = gap_of(r["measured"], r["toolkit"], probes.get(r["attr"]))
            if r["status"] == "blocked" and not r["gap"]:
                e = berrs.get(r["attr"], "")
                if re.search(r"does not provide attribute|Did you mean|has been removed|is not a list", e):
                    r["gap"] = "blocked:not-in-nixpkgs"  # renamed or removed since the app list
                elif re.search(r"max-jobs|/nix/store/\S+$|will be built|unfree", e) or not e:
                    r["gap"] = "blocked:" + (r.get("skipped") or "not-prebuilt")
                else:
                    # Evaluating /etc/nixos failed at that moment (a config
                    # mid-edit): the harness's, not the app's. Measure again.
                    r["status"], r["gap"] = "retest", ""
            if r["status"] == "retest" and r["measured"] == "untested" and r["attr"] in execs:
                # Never run, for a reason that stays: build_db only knows runs.
                x = execs[r["attr"]]
                if x == "terminal-only":
                    r["status"], r["solution"], r["gap"] = "none-needed", "none-needed:terminal", ""
                elif x == "no-entry":
                    # No desktop entry found in the output built: most are
                    # real apps (XnView MP, Snes9x) the probe must start
                    # some other way.
                    r["gap"] = "harness-no-entry"
                elif x in ("not-prebuilt", "install-failed"):
                    r["status"], r["gap"] = "blocked", "blocked:" + x
            if r["gap"] == "no-a11y:sdl-glfw" or (r["gap"].startswith(("no-a11y:", "flatpak-no-a11y"))
                                                  and (is_game(cats.get(r["attr"], set()))
                                                       # AppImageHub gives main categories only, no genre:
                                                       # a bare Game with no accessibility tree is a game.
                                                       or (r["source"] == "appimage"
                                                           and "Game" in cats.get(r["attr"], set())
                                                           and not cats[r["attr"]] & NOT_ONLY_GAME))):
                # Games (SDL/GLFW/own engine, or Categories=Game with no a11y): their menus are
                # in the game. Ben, 2026-11-23: no global menu needed; the
                # emulators with Qt/GTK front ends are classified by those.
                r["status"], r["solution"], r["gap"] = "none-needed", "none-needed:game", ""
                r["notes"] = r["notes"] or "game: menus are in-game"
            elif r["status"] in ("todo", "partial") and r["attr"] in looked:
                v, note = looked[r["attr"]]
                if v == "none":
                    r["status"], r["solution"], r["gap"] = "none-needed", "none-needed:looked", ""
                else:
                    r["gap"] = {"bar": "blocked:drawn-menubar", "button": "blocked:drawn-menu-button",
                                "dialog": "blocked:first-window-dialog"}.get(v, r["gap"])
                    if r["status"] == "todo" and r["gap"].startswith("blocked:"):
                        r["status"] = "blocked"
                r["notes"] = note or r["notes"]
            elif r["gap"] == "no-menus-visible":
                # On AT-SPI, but no menu bar, no menu button, no shortcuts
                # window, no commands exported: nothing a menu could show.
                r["status"], r["solution"], r["gap"] = "none-needed", "none-needed", ""
            elif r["gap"].startswith("blocked:"):
                r["status"] = "blocked"
    old = {}
    triaged = load_triaged()
    for r in rows:
        t = triaged.get(r["attr"])
        if t and r["status"] != "done":
            r["status"], r["gap"] = t[0], t[1]
            r["notes"] = t[2] or r.get("notes", "")
            r["solution"] = "none-needed:triaged" if t[0] == "none-needed" else r.get("solution", "todo")
    if os.path.exists(TSV):
        with open(TSV) as f:
            for r in csv.DictReader(f, delimiter="\t", quoting=csv.QUOTE_NONE):
                old[r["attr"]] = r
    out = []
    for r in rows:
        o = old.get(r["attr"])
        # "done" by a measured general route is machine-made too: a later
        # measurement that finds less (a bar of "…" menus counted as full
        # before 2026-11-30) takes it back. Done by hand or by a module stays.
        machine_done = bool(o) and o.get("status") == "done" and (o.get("solution") or "").startswith("general:")
        if o and o.get("status") not in AUTO and not machine_done:
            # Hand-set (done by a module, blocked, none-needed...): keep it,
            # refresh only the measured facts.
            for k in ("solution", "status", "gap", "checked", "notes"):
                r[k] = o.get(k, r[k])
        elif o:
            if o.get("notes"):
                r["notes"] = o["notes"]
            # A hand-written gap stays while the app is still unsolved.
            if o.get("gap") and not r["gap"] and r["status"] not in ("done", "none-needed"):
                r["gap"] = o["gap"]
            if o.get("solution", "todo") not in ("todo", "") and not o["solution"].startswith(("general:", "none-needed")):
                r["solution"] = o["solution"]
        out.append(r)
    # Apps a menu module covers (menus/*.yaml: its nixpkgs and flatpak
    # match lists): done by the module, whatever the measurement found
    # (a module wins over the other routes, so a measured "general:" there
    # was the module).
    mods = module_attrs()
    for r in out:
        m = mods.get(r["attr"])
        if m and r["status"] in AUTO | {"done"}:
            r["status"], r["solution"], r["gap"] = "done", f"module:{m}", ""
    for r in out:
        if r["status"] in ("done", "none-needed"):
            r["gap"] = ""  # solved: whatever gap it had is history
        # Read only with the Java bridge's Flatpak override: these go into
        # hearth.globalMenu.javaFlatpaks (nix/global-menu.nix).
        pr = probes.get(r["attr"]) or {}
        if r["solution"].startswith("general:"):  # kept rows: strip earlier runs' tag
            r["solution"] = "+".join(p for p in r["solution"].split("+") if p != "java-flatpak")
        if pr.get("java_override") and r["status"] == "done" and r["solution"].startswith("general:"):
            r["solution"] += "+java-flatpak"
    with open(TSV, "w") as f:
        f.write("\t".join(COLS) + "\n")
        for r in out:
            f.write("\t".join(str(r.get(c, "")).replace("\t", " ") for c in COLS) + "\n")
    return out


def summary():
    with open(TSV) as f:
        everything = list(csv.DictReader(f, delimiter="\t", quoting=csv.QUOTE_NONE))
    # The headline always counts every app, AppImages included (Ben,
    # 2026-12-01). Install shares come only from nixpkgs/Flathub, whose pop
    # is installs; an AppImage's pop is GitHub stars.
    rows = [r for r in everything if r["source"] != "appimage"]
    ai = [r for r in everything if r["source"] == "appimage"]
    N = len(everything) or 1
    print(f"{len(everything)} apps in all ({len(rows)} nixpkgs/Flathub + {len(ai)} AppImages)")
    for s_ in ("done", "partial", "none-needed", "todo", "retest", "blocked"):
        k = sum(1 for r in everything if r["status"] == s_)
        ka = sum(1 for r in ai if r["status"] == s_)
        print(f"  {s_:11} {k:6}  {100 * k / N:5.1f}% of apps   ({ka} AppImages)")
    if ai:
        g = {}
        for r in ai:
            if r.get("gap"):
                g[r["gap"]] = g.get(r["gap"], 0) + 1
        print("  AppImage gaps:", ", ".join(f"{k} {v}" for k, v in sorted(g.items(), key=lambda x: -x[1])[:15]))
    tot = sum(float(r["pop"]) for r in rows) or 1
    by = {}
    for r in rows:
        n, w = by.get(r["status"], (0, 0.0))
        by[r["status"]] = (n + 1, w + float(r["pop"]))
    print(f"nixpkgs/Flathub by installs: {len(rows)} apps")
    for s in ("done", "partial", "none-needed", "todo", "retest", "blocked"):
        n, w = by.get(s, (0, 0.0))
        print(f"  {s:8} {n:5}  {100 * w / tot:5.1f}% of installs")
    sol = {}
    for r in rows:
        k = r["solution"].split(":")[0] + (":" + r["solution"].split(":")[1] if r["solution"].startswith("general:") else "")
        sol[k] = sol.get(k, 0) + 1
    gaps = {}
    for r in rows:
        if r.get("gap"):
            n, w = gaps.get(r["gap"], (0, 0.0))
            gaps[r["gap"]] = (n + 1, w + float(r["pop"]))
    print("  gaps (apps, share of installs):")
    for g, (n, w) in sorted(gaps.items(), key=lambda x: -x[1][1])[:25]:
        print(f"    {g:28} {n:5}  {100 * w / tot:5.1f}%")
    print("  solutions:", ", ".join(f"{k} {v}" for k, v in sorted(sol.items(), key=lambda x: -x[1])))


def markdown():
    """The report's tables, from checklist.tsv (measured apps only)."""
    with open(TSV) as f:
        rows = [r for r in csv.DictReader(f, delimiter="\t", quoting=csv.QUOTE_NONE)]
    measured = [r for r in rows if r["status"] != "retest" or r["gap"].startswith(("blocked", "harness"))]
    tot = sum(float(r["pop"]) for r in measured) or 1
    print(f"Measured apps: {len(measured)} of {len(rows)}.\n")
    print("| Status | Apps | Share of installs |\n|---|---:|---:|")
    for st in ("done", "partial", "none-needed", "todo", "retest", "blocked"):
        xs = [r for r in measured if r["status"] == st]
        if xs:
            print(f"| {st} | {len(xs)} | {100 * sum(float(r['pop']) for r in xs) / tot:.1f}% |")
    print("\n| Gap | Apps | Share | Examples |\n|---|---:|---:|---|")
    gaps = {}
    for r in measured:
        if r["gap"]:
            gaps.setdefault(r["gap"], []).append(r)
    for g, xs in sorted(gaps.items(), key=lambda kv: -sum(float(r["pop"]) for r in kv[1])):
        ex = ", ".join(r["attr"].replace("kdePackages.", "").replace("flathub:", "") for r in xs[:5])
        print(f"| {g} | {len(xs)} | {100 * sum(float(r['pop']) for r in xs) / tot:.1f}% | {ex} |")
    print("\n| Toolkit | Apps | Done | Partial |\n|---|---:|---:|---:|")
    tks = {}
    for r in measured:
        tks.setdefault(r["toolkit"] or "unknown", []).append(r)
    for tk, xs in sorted(tks.items(), key=lambda kv: -len(kv[1])):
        d = sum(1 for r in xs if r["status"] == "done")
        p_ = sum(1 for r in xs if r["status"] == "partial")
        print(f"| {tk} | {len(xs)} | {100 * d / len(xs):.0f}% | {100 * p_ / len(xs):.0f}% |")


GAP_NOTES = {
    "needs-switch:chromium-a11y": "Electron/Chromium: full menus with --force-renderer-accessibility (hearth.lib.globalMenu.electronFlags in its wrapper)",
    "blocked:electron-silent": "Starts silently with no renderer window in the offline rig (GPU, sandbox, Wayland/X11, keyring, portal, 3-min wait ruled out); unverified on desktop",
    "blocked:no-window": "Never opens a window in the headless offline rig after retests; unverified on desktop",
    "blocked:first-window-dialog": "Stops at a first-run licence, welcome, or setup dialog in the offline rig (OCR button-clicking unreliable); main window unverified",
    "blocked:drawn-menubar": "Draws its own menu bar with no AT-SPI tree and Tesseract OCR cannot read it (tiny bitmap font, non-English, or custom canvas); retry with vision-model bar reading or menu module",
    "blocked:drawn-menu-button": "Draws its own ☰/⋮ menu button with no AT-SPI tree to open it through; retry with menu module",
    "blocked:never-painted": "Window opened in the headless rig but stayed one flat solid color (never painted a frame even on single-worker Batch 19)",
    "blocked:no-a11y-javafx": "JavaFX has no AT-SPI accessibility bridge on Linux; needs a menu module",
    "blocked:needs-network": "Needs the network on its first start (sign-in, download, update check that blocks); the rig runs downloaded apps offline",
    "needs-switch:x11": "Electron AppImage: no window on Wayland in the rig (GPU process dies), full menus on X11",
    "blocked:electron-wayland-only": "Electron AppImage with menus only over X11 (no window on Wayland in the rig); Ben 2026-12-07: they stay on Wayland",
    "needs-switch:electron+libdbusmenu": "Electron on X11: full menus with libdbusmenu on its library path (its wrapper)",
    "no-a11y:unknown": "No accessibility tree, toolkit not recognized (iced, egui, Slint, Flutter, own engines): menu modules from source (gen-module.py) or the local model",
    "no-a11y:custom-drawn": "Draws its own UI (GPU/canvas): menu modules from its key bindings",
    "no-a11y:java-swing": "Java: retest with the bridge (Flatpaks with the javaFlatpaks override); LWJGL games fall to the game rule",
    "no-a11y:javafx": "JavaFX: no AT-SPI on Linux: menu modules",
    "drawn-menubar": "A menu bar the app draws itself (seen on its window) that screen reading doesn't find yet",
    "drawn-menu-button": "A ☰/⋮ menu button the app draws itself (seen on its window): no tree to open it through",
    "first-window-dialog": "Measured on a first dialog or splash, not the main window",
    "flatpak-no-a11y": "A Flatpak without a reachable tree: per-app look (a11y portal, first-run screen)",
    "no-a11y:gtk4-adwaita": "GTK 4 app without a tree in the rig: mostly mixed toolkits (SDL, EFL) or first-run screens; retest",
    "no-a11y:gtk3": "Links GTK 3 but draws with another kit (SDL, gdraw, giu): modules",
    "no-a11y:dotnet": ".NET (Avalonia, WinForms on Mono): no AT-SPI on Linux: gen-module.py's XAML/WinForms parsers, else modules",
    "no-a11y:game-engine": "A game engine's own UI (Godot, Unity): game rule or modules for editors",
    "no-a11y:fltk": "FLTK: gen-module.py's FLTK parser (menus without keys have nothing to send)",
    "no-a11y:tk": "Tk: gen-module.py's Tk parser (mnemonics reach items without keys)",
    "no-a11y:proprietary-bundle": "Ships its own Qt/GTK without accessibility: modules from documented shortcuts",
    "no-a11y:tui": "A terminal program in a window: its menus are the terminal's",
    "electron-no-a11y": "Electron without its renderer tree: hearth.lib.globalMenu.electronFlags in its wrapper",
    "no-a11y:firefox-xul": "Gecko app whose tree didn't come up in the rig: retest",
    "blocked:app-packaging": "The package itself fails in a private session (missing portal, flatpak-spawn, broken wrapper)",
    "blocked:needs-account": "Stops at a login screen; its main window needs an account",
    "blocked:app-crash": "Crashes at start in the rig",
    "blocked:needs-sound-server": "Refuses to start without PulseAudio/PipeWire",
    "blocked:needs-jack": "Needs a JACK server",
    "blocked:needs-session-service": "Needs a desktop service the rig doesn't start",
    "blocked:needs-root": "Runs as root (pkexec): outside your session's buses; keys still reach it (modules)",
    "blocked:needs-other-desktop": "Refuses to run outside its desktop (KWin, GNOME Shell)",
    "blocked:gnome-only": "Refuses to run outside GNOME",
    "blocked:needs-device": "Needs a device the test rig has none of (an Android phone, a smart-card reader)",
    "blocked:electron-x11-only-menu": "Electron menu built at run time: exported only on X11, and hearth-launch runs Electron on Wayland",
    "blocked:missing-qml-module": "nixpkgs package lacks a QML module it imports (Plasma supplies it system-wide); fails on this desktop too",
    "blocked:not-in-nixpkgs": "Renamed or removed from nixpkgs since the app list was made: dropped, or measured through its Flathub copy",
    "blocked:not-prebuilt": "Unfree or not in the binary cache, and no Flathub copy: testing it means building it (Ben: prebuilt only)",
    "blocked:install-failed": "Its download or install failed",
    "kirigami-no-menu": "Kirigami/Qt Quick with nothing read: page actions route, retest",
    "atspi-menubar-not-read": "A menu bar on AT-SPI the reader missed: reader bug to look at",
    "mpris-not-shown": "Has MPRIS but no menu shown: reader bug to look at",
    "dbusmenu-empty": "Exports an empty dbusmenu: app bug or late fill",
}


def triage():
    """TRIAGE-remaining.md: every unsolved or blocked app under its gap."""
    with open(TSV) as f:
        rows = [r for r in csv.DictReader(f, delimiter="\t", quoting=csv.QUOTE_NONE)]
    left = [r for r in rows if r["status"] in ("todo", "blocked")]
    by = {}
    for r in left:
        by.setdefault(r["gap"] or "(no gap)", []).append(r)
    out = ["# Global menu: apps still without a menu", "",
           f"Generated by `scripts/checklist.py --triage` from checklist.tsv ({len(left)} apps: "
           f"{sum(r['status'] == 'todo' for r in left)} todo, {sum(r['status'] == 'blocked' for r in left)} blocked; "
           f"{sum(r['status'] == 'retest' for r in rows)} more still to be measured). Decisions and the",
           "reasons per group are in TRIAGE.md.", ""]
    for gap, rs in sorted(by.items(), key=lambda kv: -len(kv[1])):
        out.append(f"## {gap} ({len(rs)})")
        out.append("")
        out.append(GAP_NOTES.get(gap, ""))
        out.append("")
        out.append(", ".join(r["attr"].replace("flathub:", "") for r in sorted(rs, key=lambda r: -float(r["pop"] or 0))))
        out.append("")
    with open(os.path.join(ROOT, "TRIAGE-remaining.md"), "w") as f:
        f.write("\n".join(out))
    print(f"TRIAGE-remaining.md: {len(left)} apps in {len(by)} groups")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--summary", action="store_true")
    ap.add_argument("--markdown", action="store_true")
    ap.add_argument("--triage", action="store_true")
    a = ap.parse_args()
    if a.markdown:
        markdown()
        return
    if a.triage:
        triage()
        return
    if not a.summary:
        rebuild()
    summary()


if __name__ == "__main__":
    main()
