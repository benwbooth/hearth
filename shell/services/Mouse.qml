pragma Singleton
import QtQuick
import Quickshell
import Quickshell.Io

// Mouse & touchpad settings and the pointer theme from hearth's Settings
// window, applied live:
// through ~/.config/hearth/arbor-input.kdl, which the arbor config includes
// (optional) and reloads on change.
// Values in ~/.config/hearth/mouse.json, next to settings.json.
Singleton {
    id: root

    property real speed: -0.1         // -1 .. 1 (libinput accel-speed)
    property bool acceleration: true  // adaptive, as Plasma; off = flat
    property bool naturalScroll: true // touchpad: content follows fingers
    property bool tapToClick: true    // touchpad: a light tap clicks (two fingers: right-click)
    property bool loaded: false

    function set(key, value) {
        root[key] = value;
        save();
        apply();
    }
    function save() {
        file.setText(JSON.stringify({ speed: root.speed, acceleration: root.acceleration,
                                      naturalScroll: root.naturalScroll, tapToClick: root.tapToClick }, null, 2));
    }
    function apply() {
        const s = Math.round(root.speed * 100) / 100;
        const profile = root.acceleration ? "adaptive" : "flat";
        if (Compositor.isArbor) {
            // Through ArborConfig.write: checked with `arbor validate` before it
            // replaces the file, so a bad line can never break arbor's config
            // (it once wrote `natural-scroll true`; arbor wants a bare flag).
            const cursorBlock = root.themeChecked ? `cursor {
    xcursor-theme "${root.cursorTheme}"
    xcursor-size ${root.cursorSize}
}
` : "";
            ArborConfig.write("arbor-input.kdl", `// Written by hearth (Settings > Mouse & Touchpad). Edits here are replaced.
input {
    mouse {
        accel-speed ${s}
        accel-profile "${profile}"
    }
    touchpad {
        accel-speed ${s}
        accel-profile "${profile}"
${root.tapToClick ? "        tap\n" : ""}${root.naturalScroll ? "        natural-scroll\n" : ""}    }
}
${cursorBlock}`, (ok, err) => { if (!ok) console.warn("hearth: arbor-input.kdl not written:", err); });
        }
    }

    // --- pointer (Settings > Appearance > Pointer) ---
    // "adwaita" (default): GNOME's Adwaita cursors (adwaita-icon-theme, data
    // only); "macos": the open macOS-style cursors (nixpkgs apple-cursor,
    // theme "macOS") at 28; "breeze": KDE's.
    // Applied live (arbor's cursor block) when the
    // theme is installed; otherwise the compositor keeps its own.
    readonly property string cursorChoice: Settings.appearance.cursor || "adwaita"
    readonly property string cursorTheme: cursorChoice === "macos" && macInstalled ? "macOS"
                                        : cursorChoice === "breeze" && breezeInstalled ? "breeze_cursors"
                                        : adwaitaInstalled ? "Adwaita"
                                        : macInstalled ? "macOS"
                                        : breezeInstalled ? "breeze_cursors"
                                        : "Adwaita"
    readonly property int cursorSize: cursorTheme === "macOS" ? 28 : 24
    property bool themeChecked: false
    property bool macInstalled: false
    property bool adwaitaInstalled: false
    property bool breezeInstalled: false
    Process {
        id: findTheme
        running: true
        command: ["hearth-sys", "check", "icons:macOS/cursors", "icons:Adwaita/cursors", "icons:breeze_cursors/cursors"]
        stdout: StdioCollector {
            onStreamFinished: {
                let c = {};
                try { c = JSON.parse(text); } catch (e) {}
                root.macInstalled = !!c["icons:macOS/cursors"];
                root.adwaitaInstalled = !!c["icons:Adwaita/cursors"];
                root.breezeInstalled = !!c["icons:breeze_cursors/cursors"];
                root.themeChecked = true;
                root.applyCursor();
            }
        }
        onExited: {
            if (!root.themeChecked) {
                root.themeChecked = true;
                root.applyCursor();
            }
        }
    }
    onCursorThemeChanged: Qt.callLater(applyCursor)
    function applyCursor() {
        if (!root.themeChecked) return;
        if (Compositor.isArbor) apply();
        // Apps draw their own pointer from these: GTK 4 / libadwaita and the
        // settings portal (dconf), GTK 3 (settings.ini), X11 apps (xrdb), and
        // anything that only reads ~/.icons/default (hearth-sys cursor).
        appCursorProc.command = ["hearth-sys", "cursor", cursorTheme, String(cursorSize)];
        appCursorProc.running = true;
    }
    Process { id: cursorProc }
    Process { id: appCursorProc }
    FileView {
        id: file
        path: (Quickshell.env("XDG_CONFIG_HOME") || (Quickshell.env("HOME") + "/.config")) + "/hearth/mouse.json"
        blockLoading: true
        printErrors: false
        onLoaded: {
            try {
                const d = JSON.parse(text());
                if (typeof d.speed === "number") root.speed = d.speed;
                if (typeof d.acceleration === "boolean") root.acceleration = d.acceleration;
                if (typeof d.naturalScroll === "boolean") root.naturalScroll = d.naturalScroll;
                if (typeof d.tapToClick === "boolean") root.tapToClick = d.tapToClick;
                root.loaded = true;
                root.apply();
            } catch (e) {}
        }
    }
}
