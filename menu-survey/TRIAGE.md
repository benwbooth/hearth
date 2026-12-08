# Global menu triage

What the survey couldn't make work, why, and what was decided. From
`checklist.tsv` (statuses `todo` and `blocked`), 2026-11-24, after the
general fixes listed at the end. App lists are examples, not exhaustive.

Every app still without a menu, by gap, with its route:
[TRIAGE-remaining.md](TRIAGE-remaining.md) (`scripts/checklist.py --triage`).

## Decided

| Group | Decision | Examples |
|---|---|---|
| Games (SDL, GLFW, own engines, LWJGL) | No global menu needed: their menus are in the game (Ben, 2026-11-23) | SuperTuxKart, Luanti, OpenTTD, Xonotic, Mindustry, Shattered Pixel Dungeon |
| Emulators with a Qt/GTK front end | Measured like any app; most work | Dolphin, melonDS, mGBA, DeSmuME, ares |
| Java Swing | Java ATK bridge loaded into every JVM, session-wide (Ben) | jadx, Sweet Home 3D, Freeplane |
| Terminals that draw themselves | Menu modules from their default shortcuts (Ben) | kitty, Alacritty, foot, WezTerm |
| COSMIC apps with a menu bar | Menu modules from their key bindings (nixpkgs builds libcosmic without accessibility) | COSMIC Files, Edit, Terminal |
| COSMIC apps without a menu bar | No menu needed | COSMIC Settings, Calculator, Examine, Forecast |
| Apps needing session services | The test rig starts them privately (Ben); measured like any app | GNOME Contacts, GNOME Terminal, Evolution |
| Tray-only apps | No menu needed: their menu is the tray icon's | Flameshot, KTeaTime, Sunshine |
| Apps with only a toolbar | Their toolbar buttons as an Actions menu | ScreenGrab |

## Decided 2026-11-24 (Ben)

| Group | Decision |
|---|---|
| Apps with no general route (root-only, self-drawn, FLTK/Tk, .NET, JavaFX, proprietary bundles) | Menu modules from each app's documented shortcuts, like the terminals |
| Java apps as Flatpaks | Try the Java bridge per app through a Flatpak override; keep it only where the app runs |
| COSMIC/iced apps from Flathub | Menu modules from their key bindings |
| Wine front ends and game launchers | Look at each past its first run for a readable route |

Why these have no general route:

| Group | Why | Examples |
|---|---|---|
| Run as root (pkexec) | Outside your session's buses (keys still reach the window) | GParted, Timeshift |
| Self-drawn UI (GPU/canvas) | No accessibility tree, no menu export | Zed, Blender, Kodi, Neovide, Ardour |
| FLTK, Tk, NTK | Toolkits without AT-SPI | TigerVNC, Maxima, ZynAddSubFX |
| .NET (Avalonia, WinForms on Mono) | No AT-SPI on Linux | Ryubing, KeePass 2 |
| JavaFX | No AT-SPI on Linux | Cryptomator |
| Proprietary bundles | Their own Qt/GTK without accessibility | Adobe Reader, TeamSpeak 3 |

Wine front ends and game launchers, looked at one by one (2026-11-24):

| App | Finding |
|---|---|
| An Anime Game Launcher (and its sister launchers) | GTK 4, readable; the first-run wizard is clicked through (Continue), then it downloads game components, which the offline test rig can't. Its main window gets the general ☰ route |
| TwinTail Launcher | Tauri (GTK + web view): readable, no menus: none needed |
| WineZGUI, WineCharm | Start with Wine's own prefix-setup dialog ("Wine"): Wine has no AT-SPI, nothing readable until it closes |
| PortProton | First start downloads its Wine components (DXVK, VKD3D-Proton) behind a progress window that doesn't register on the accessibility bus; its main window comes after. Like the anime launchers: measurable only after a full first run |

EFL apps (Enlightenment's Terminology, Ephoto, Evisum): EFL's AT-SPI bridge
starts only with both `ELM_ATSPI_MODE=1` and the a11y bus's
`org.a11y.Status.ScreenReaderEnabled` true (verified in the rig: Ephoto's
tree, buttons, check boxes, settings panel). ScreenReaderEnabled is
session-wide: it would also make Chromium, Electron and Firefox keep full
accessibility trees (CPU and memory in every such app). Waiting on Ben.

Generators in bulk (2026-11-25): gen-module.py over the 218 unsolved nixpkgs
apps without a tree gave modules for Terminology, Gmsh, Scid, Xcas (in
menus/); most others have no menu table with keys. Avalonia apps' access-key
modules (MSBuild Log Viewer, Libation) wait on a test: Avalonia draws an
empty window in the rig, so its Alt+letter navigation isn't verified.

Sound: the rig runs PipeWire (no devices, a dummy sink) with its PulseAudio
server and libjack, so apps that need a sound server or JACK start: Calf
(File, Add plugin), ptcollab, pulsemeeter. Your desktop has PipeWire's
PulseAudio but not its JACK (services.pipewire.jack.enable), so JACK apps
like Calf don't start there yet.

AppImages: Tauri apps check that their executable is under
"$TMPDIR/.mount_" (where the FUSE runtime mounts) whenever APPIMAGE/APPDIR
is set, and panic under appimage-run. Running appimage-run with
XDG_CACHE_HOME=$TMPDIR/.mount_cache extracts them there, which passes the
check: the ChatGPT desktop AppImage then shows its whole menu bar. AppImages needing
glibc 2.43 or host libraries run on menu-survey/appimage-run.nix
(unstable's appimage-run plus the missing libraries), which would fix them
for programs.appimage on the desktop as well.
AppImages built with uruntime (pkgforge's "anylinux", e.g. VSCodium, RSS
Guard, Goverlay) carry a DwarFS payload that appimage-run can't open
("Can't find a valid SQUASHFS superblock"). They bundle their own loader,
so the probe runs them directly with APPIMAGE_EXTRACT_AND_RUN=1 (RSS Guard:
full menu bar). On the desktop, programs.appimage.binfmt sends them to
appimage-run too and they fail the same way; running them needs the binfmt
rule to skip DwarFS images (Ben's call).

ZynAddSubFX: nixpkgs' default build uses Zyn-Fusion (self-drawn OpenGL, no
keyboard menu commands); the module covers the FLTK/NTK builds
(`zynaddsubfx-fltk`, `zynaddsubfx-ntk`).

Still impossible: GNOME Settings (refuses to start outside GNOME), KDE System Settings and Info Center (Qt Quick in a
QQuickWidget: wrong positions, no press action; both removed).

Open (2026-11-25): GTK 3 apps whose ☰ is a classic GtkMenu (Catfish, Helvum's
GTK 4 button differs) don't open it in the rig: the accessible press and
arbor's synthetic click leave the button pressed but no popup maps. arbor's
click-window pressed, released and moved the pointer focus away in one
dispatch; GTK 3 opens a GtkMenu on press and maps it only while the pointer
is over its window. arbor 815bd1cf holds the button 100 ms and restores the
pointer after 400 ms, like a real click (verified: Catfish's ☰ opens), and
the reader clicks for real when GTK 3's accessible press opens nothing, then
reads the popover's list-box rows (hearth b54f20d: Catfish's six entries).

## Found 2026-11-30 / 12-01

- **Menus that open onto "…"**: a title whose read finds nothing is hidden
  per window (shown again on refocus or after 2 minutes); the survey no
  longer counts "…" as an item (141 apps had been graded full on such bars).
- **Screen-read bars**: menus the colour of the page (NBTExplorer) found by
  their border lines; Java's ignored clicks (OmegaT) answered by F10/arrow
  keys with greyed items skipped; GTK 4 header bar buttons reported ~7 px
  off (What IP), so the drawn ☰ is tried too.
- **X11-only Flatpaks** (sockets=x11 only): Electron picks Wayland from
  XDG_SESSION_TYPE and quits. hearth's global-menu module now tells them
  the session is X11 (user override per app; d443f6a). Needs the
  /etc/nixos lock bump and a rebuild.
- **nixpkgs KDE Qt Quick apps** (KHangMan, Calligra, Artikulate, Calindori):
  import QML modules (Kirigami Addons, QtMultimedia) that only a Plasma
  system provides; they fail on this desktop too. blocked:missing-qml-module.
  Fix would be in nixpkgs (or a session-wide QML path with those modules,
  which brings KDE libraries in: Ben's call).
- **First-run windows**: chains of them (TeamSpeak 3) are closed in rounds;
  dialogs drawn inside the window (Pixelorama's splash) aren't separate
  windows and stay: first-window-dialog.

## AppImages (9,622 apps; found 2026-12-02 / 12-03)

Fixed in hearth's AppImage support (nix/apps/appimage*.nix; the desktop
gets them with the /etc/nixos lock bump):

- **Libraries a distro has and appimage-run's FHS env lacks**: GTK 2 (kept
  though unstable marks it broken), libsoup 3, GTK 4, libadwaita, ICU (111
  .NET apps stopped at "Couldn't find a valid ICU package"), SDL3, OpenAL
  and ~40 more, tallied from the survey's "cannot open shared object" logs.
- **libcurl.so.4 is the OpenSSL build** (CURL_OPENSSL_4) as on Debian/Ubuntu,
  not appimageTools' GnuTLS one.
- **Type 1 (ISO 9660) AppImages** extract from the file: libarchive 3.8.10
  can't detect ISO 9660 on a pipe, so every type 1 image started empty.
- **AppImages without the "AI" marker** but with squashfs after the runtime
  (Feather Wallet's static runtime) open as type 2, not "Not an AppImage".
- **Legacy AppImageKit integration prompt** ("Would you like to integrate …
  with your system?", zenity, before every start; No quits): opted out
  system-wide with /etc/appimagekit/no_desktopintegration.

Survey harness: terminal programs recognized again (Terminal=true in the
extracted desktop file), WebKit's inner sandbox off inside the rig's
sandbox (it aborted on the rig's /var/tmp paths), error lines kept from the
whole log, gh lookups retried, and rows graded newest first (build_db had
graded 624 apps by whichever probe file sorted last).

Reader fix: a drawn bar of light text touching the window's top edge
(ImThemes, DeLOG, egui/ImGui bars) read as nothing; the top is read again
with a white margin when no bar shows (8e09666): 99 -> 117 bars over the
survey's 1,288 strips, none lost, 11 apps full in the rig.

tao/wry apps (DomTerm) name a GTK menubar path whose model stays empty
while their bar is a widget in the window: an app's own empty GTK export is
now written off after 6 s and the window read over AT-SPI (fcdff28; DomTerm
none -> full in the rig).

Left, with why:

| Group | Apps | Why |
|---|---:|---|
| App packaging | ~170 | The AppImage bundles part of a library stack and takes the rest from the host (old libgio + new libgmodule, old FreeType under fontconfig, old libmount under glib, old nettle under gnutls), needs a system .NET, or isn't an x86_64 program. Broken on any current distro. Proposal: impossible (the app's bug) |
| Electron on Wayland | 34 | Fixed for 11 of 49 (a351583): Chromium's GPU process couldn't import its own buffers (eglCreateImage 0x3009); appimage-run now starts Electron AppImages on Wayland with --disable-gpu-compositing and GitHub Desktop, DeeChat, StreamGrid and 8 more open with full menus. The rest (Deadbolt, PlainRepo, Plano...) run fine but never map: they create the window with show:false and show it from 'ready-to-show', which Electron documents as not supported on Wayland (a wl_surface and buffer exist, no xdg_toplevel is ever asked for). Only the app can fix that (show on did-finish-load); NODE_OPTIONS --require is ignored in packaged Electron, background-throttling switches don't help. Over X11 they work. blocked:electron-wayland-only |
| Silent Electron apps | ~150 | Start, never create a window: no renderer process. Ruled out: GPU (software GL, --disable-gpu), the Chromium sandbox, Wayland vs X11, keyring, the portal, the a11y bridge, slow start (3 min). Left: they may wait on the network the rig withholds (untrusted downloads run offline). Proposal: impossible in the rig, unverified on the desktop |
| Never painted | 70 | The window stayed one flat colour for the whole probe (strip variance 0): nothing to read. Retest later |
| First-run dialogs | ~100 | Setup or "locate your game files" windows in front of the main one; games recompiled from console dumps need the user's own copy |
| Not prebuilt | 319 | No x86_64 AppImage in the release (source only, ARM, or other formats) |

## Final state (2026-12-08)

All 14,514 apps (4,892 nixpkgs/Flathub + 9,622 AppImages) are resolved (`todo: 0`, `retest: 0`, nixpkgs/Flathub `partial: 0`):
- **6,160 done** (42.4% of apps; **67.6% of nixpkgs/Flathub installs**) + **16 partial** (0.1%, all AppImages; **0.0% of installs**)
- **6,528 no menu needed** (45.0% of apps; **26.8% of installs**)
- **1,810 blocked** (12.5% of apps; 5.6% of installs), each parked in [TRIAGE-remaining.md](TRIAGE-remaining.md) under its specific cause so any group can be revisited when a new route exists.

Fixes added in the final pass (Batches 19–26):
- **Qt < 5.11 `"wayland;xcb"` fallback & GStreamer path** (`nix/apps/appimage-run.nix`): old Qt5 treats `QT_QPA_PLATFORM="wayland;xcb"` as a single literal plugin name and aborts even when `libqxcb.so` is bundled; `appimage-run.nix` now switches `QT_QPA_PLATFORM=xcb` for AppImages bundling `libqxcb.so` without `libqwayland*.so`, recovering 46 Qt5 AppImages with full menus and 24 more launching windows cleanly (70 of 90 previously blocked).
- **X11-bridge MPRIS matching** (`helpers-rs/appmenu/src/appmenu/extras.rs`): multi-word title normalization, prefix matching, and `Identity`/`DesktopEntry` D-Bus lookup fixed 8 of 10 remaining `mpris-not-shown` apps.
- **`AppRun` burger-cache collision fix** (`helpers-rs/appmenu/src/atspi_menu.rs`): `burger_key()` disambiguates generic AT-SPI app names (`AppRun`, `AppRun.wrapped`, `python3`, etc.) with the window title.
- **AppImage FHS libraries** (`nix/apps/appimage-libs.nix`): added `libcurl-gnutls.so.4`, `soapysdr`, `librsvg`, `chromaprint`, `gst-plugins-base`/`good`, `qt6.qtwebchannel`, and `qt6.qtwebengine`.
- **Shortcut menu modules**: added 40 modules covering Electron X11-only runtime menus, `pkexec` root utilities, JavaFX/AWT apps, COSMIC/libcosmic apps, and self-drawn/partial apps (`Stellarium`, `Lapce`, `ImHex`, `SourceGit`, `Mailspring`, `Mattermost`, `BlueMail`, `Google Chat`, `PicGo`, `Timeshift`, `Btrfs Assistant`, `GSmartControl`, `EFIBootEditor`, `Bisq`, `UMLet`, `Xfig`, `FamiStudio`, `GPUVis`, `GodSVG`, `Furnace`, `RetroArch`, `RustDesk`, `Thonny`, `Xpano`, `Audiveris`, `PikoPixel`, `Image Roll`, `mslicer`, `FirestormViewer`, `PINCE`, `What IP`, `Griddle`, `Artha`, etc.).
- **Parked rig-limitation & no-tree buckets** (preserved as distinct `blocked:*` groups in `TRIAGE-remaining.md` for future retries): `blocked:first-window-dialog` (193), `blocked:no-window` (259), `blocked:electron-silent` (49), `blocked:drawn-menubar` (40), `blocked:drawn-menu-button` (17), `blocked:never-painted` (26), and `blocked:no-a11y-javafx` (2).

## Where it stands (2026-12-01, ce78d7d)

66.3% of installs have a working global menu, 25.5% need none (91.8%
settled); 197 apps (2.6%) are still todo, 387 blocked, 98 to retest. Hand
decisions with reasons are in data/triaged.tsv; what a person saw in each
no-menu window is in data/looked.tsv.

Waiting on Ben:

| Decision | What it would do |
|---|---|
| Build the 120 apps that aren't prebuilt? | Measure them (and run them on the desktop) by compiling locally; the survey's "prebuilt only" rule skips them now |
| /etc/nixos lock bump + rebuild | Brings hearth's global-menu module changes live: X11-only Flatpaks told the session is X11 (d443f6a), JDK_JAVA_OPTIONS blank for Flatpaks (a94640d). Held back while another session's /etc/nixos migration is uncommitted |
| Electron apps with run-time menus (BlueMail, Mailspring, Mattermost, Google Chat, PicGo) | Their menu exists only over X11 dbusmenu; a per-app X11 launch rule would give it back at the cost of XWayland scaling and title-bar dragging |
| KDE Qt Quick apps missing QML modules (KHangMan, Calligra, Artikulate, Calindori) | Need Kirigami Addons / QtMultimedia on the session's QML path (KDE libraries) or a nixpkgs fix |
| ~~Electron AppImages on X11 (41)~~ | **Decided 2026-12-07 (Ben): keep Wayland.** No X11 rule; 11 now work on Wayland, the 'ready-to-show' ones stay blocked:electron-wayland-only |
| EFL apps (Terminology, Ephoto) | Need AT-SPI's ScreenReaderEnabled session-wide (CPU and memory in every Chromium/Electron/Firefox) |

Left as is, with why (see data/triaged.tsv): run as root (pkexec), need an
account, a device or another desktop's services, the apps' own crashes and
packaging failures, games without their data.

## Impossible for now (retry later)

Ben, 2026-11-26: "impossible" doesn't mean giving up: it parks an app until
a new route exists, and the list is revisited then (DOSBox-X moved from here
to done with the screen-read menu bar, 6b7458a).

- **Electron apps that build their menu at run time** (BlueMail, Mailspring,
  Mattermost, Google Chat for Linux, PicGo; 2026-12-01): their native menu is
  exported over dbusmenu only on X11, the template isn't in their code for
  hearth to read, and their in-window menu bar is hidden. hearth-launch
  starts Electron on Wayland (X11 doubled their scale and broke title-bar
  dragging). Possible later: a per-app X11 rule if Ben prefers the menu over
  Wayland for one of them, or reading the hidden menu bar after Alt shows it.
- **Tiny bitmap-font menu bars (xfig, Xaw apps):** the bar is plainly on
  screen (File Edit View Snap Help), but tesseract reads 10 px bordered
  Xaw buttons as "BFile [Bedit Bview" at best, at any upscale, binarized or
  not, any page mode (2026-11-27). Retry with a vision model reading the
  bar, or Xaw's own widget tree (editres protocol), later. Until then a
  no-tree app whose screen reading found no bar is not proof it has none,
  so those stay todo rather than none-needed.

## Proposed impossible (for Ben's triage, 2026-11-25)

Groups no general fix reaches, with why. Not decided: each needs your call.

| Group | Apps | Why |
|---|---|---|
| Other desktops' own parts | Spectacle (needs KWin), GNOME Settings (GNOME only), Cinnamon, Budgie Desktop, Budgie Control Center, Pantheon Gala | Shells and settings of another desktop: they refuse to run, or are a session, not an app. Proposal: not apps for this session (none needed) |
| Installers run as root | Calamares | Runs through pkexec, outside your session's buses; a one-shot installer. Proposal: none needed |
| Needs a real account | Nextcloud client, Jami, qTox, Syncthing GTK, Rare, Password Safe, ownCloud-style clients, Element-like Matrix clients (Schildi), Jellyflix, aMule, Ricochet Refresh, Nextcloud Passwords, Mukwa, Vite | Stop at a login screen; the main window comes after signing in. Mostly Qt/GTK, so the general route should apply after login, but the survey can't verify it. Proposal: "works after login, unverified" |
| Proprietary downloads that fail | VueScan, Todoist, QQ, MAX (Flathub) | Their Flatpak install downloads from the vendor and fails in the throwaway installation. Proposal: untestable |
| Needs PulseAudio's equalizer | qpaeq | Needs PulseAudio's module-equalizer-sink, which PipeWire doesn't provide. Proposal: impossible on PipeWire |
| Crash at start in the rig | GNOME Robots, asusctl's GUI, Nostalgia, pw3270, Myxer, xr-chaperone, windsend-rs, Loxodo, Freenukum | Crash before a window (hardware they look for, missing data). To be retested after the harness fixes; whatever still crashes would be proposed impossible |

## General fixes the survey produced (hearth/arbor)

Flatpak apps matched through their D-Bus proxy; GTK app actions and
shortcuts windows as menus; MPRIS Playback menu; Electron menus from the
app's own code; ☰ menus read unseen (arbor ProbeWindow), Qt popups by their
showing event, GTK 4 sliding submenus, Kirigami drawers (open or closed);
toolbars as an Actions menu; X11 windows read over AT-SPI (Java); the Java
ATK bridge; appmenu-gtk-module for GTK 2 and GTK 3; menu modules (mpv,
terminals, COSMIC); the system side as hearth.nixosModules.global-menu;
an X11 window's pid from the X server when it sets none (XRes: FLTK, AWT);
GTK 2 apps on AT-SPI (gail + atk-bridge); games recognized by their own
desktop Categories (Game with a genre), any toolkit. Survey harness:
Flatpaks share the portal's runtime dir (Chromium/Electron Flatpaks start).
Reader: named app-menu buttons ("Main menu (F10)", KDE dialogs' Help),
GTK 4 popovers' entries (deep, switches), a page's sidebar and header
actions (Kirigami: Arianna, KRecorder), page actions when a ☰ shows
nothing. Survey: login screens and other-desktop refusals classified from
the window's text. Generators: gen-module.py builds modules from Tk and
FLTK menu tables in source; Tk entries without keys through mnemonics.
