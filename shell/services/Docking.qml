pragma Singleton
import QtQuick
import Quickshell
import Quickshell.Io

// Docking (arbor): windows dock side by side in a tree under a zoomable
// camera, the way the macOS TrellisWM app works. Opt-in: off, every window
// floats freely. Settings > Docking turns it on (or the docking tutorial,
// popups/DockingTutorial.qml), and the menu bar's docking control
// (bar/DockingControl.qml) drives the camera.
//
// Writes ~/.config/hearth/arbor-docking.kdl (arbor's config includes it):
// the on/off switch, pinch-anywhere and, when on, the Super+Ctrl+Alt camera keys
// (the window manager's keys all take Super: Ctrl+Alt+arrows stay the apps').
//
//   hearth-ipc call docking tutorial | on | off | arrange | floatAll | state
Singleton {
    id: root

    readonly property bool available: Compositor.isArbor
    readonly property bool enabled: available && !!Settings.docking.enabled
    // arbor's docking state of the focused workspace, or null (older arbor).
    readonly property var state: Compositor.docking
    readonly property bool supported: available && state !== null
    readonly property int docked: state ? state.docked : 0
    readonly property int floating: state ? state.floating : 0
    readonly property bool zoomed: !!(state && state.zoomed)
    readonly property bool showingAll: !!(state && state.showing_all)
    readonly property bool canGoBack: !!(state && state.can_go_back)
    readonly property bool canGoForward: !!(state && state.can_go_forward)
    readonly property var savedViews: state && state.saved_views ? state.saved_views : []
    readonly property bool desktopHidden: !!(state && state.desktop_hidden)

    signal tutorialRequested()
    // The docking tutorial points at the menu bar item: it blinks while set.
    property bool attention: false

    // --- actions (arbor IPC) ---
    function act(name, args) { Compositor.arborAction(name, args || {}); }
    function showAll() { act("CameraShowAll"); }
    function zoomOut() { act("CameraZoomOut"); }
    function zoomIn() { act("CameraZoomIn"); }
    function back() { act("CameraBack"); }
    function forward() { act("CameraForward"); }
    function frameWindow() { act("CameraFrameWindow"); }
    function pan(dir) { act({ left: "CameraPanLeft", right: "CameraPanRight", up: "CameraPanUp", down: "CameraPanDown" }[dir]); }
    function toggleDesktop() { act("ToggleDesktop"); }
    function arrange() { act("ArrangeWindows"); }
    function floatAll() { act("FloatAllWindows"); }
    function balance() { act("BalanceDockedWindows"); }
    function saveView(n) { act("CameraSaveView", { view: n }); }
    function recallView(n) { act("CameraRecallView", { view: n }); }
    function forgetView(n) { act("CameraForgetView", { view: n }); }
    function zoomToRectangle() { act("CameraZoomToRectangle"); }
    function dockFocused() { act("MoveWindowToTiling", { id: null }); }
    function floatFocused() { act("MoveWindowToFloating", { id: null }); }
    function splitWithFileManager() { act("SpawnDocked", { command: [Settings.docking.fileManager || "grove"] }); }

    // Turn docking on or off. Off never moves anything by itself;
    // `floatNow` also floats what is docked now (on every workspace's
    // focused one: the current workspace).
    function setEnabled(on, floatNow) {
        Settings.set("docking.enabled", !!on);
        if (!on && floatNow) root.floatAll();
    }

    // "Don't arrange <app>": its windows always open floating (a window
    // rule, Settings > Window Rules), and its docked ones float now.
    function dontArrange(appId, name, icon) {
        if (!appId) return;
        const i = WindowRules.add(appId, name, icon);
        WindowRules.update(i, "open", "floating");
        for (const w of Compositor.windows)
            if (w.appId === appId && !w.floating) act("MoveWindowToFloating", { id: Number(w.id) });
    }
    function isArranged(appId) {
        const r = WindowRules.rules.find(x => x.appId === appId);
        return !(r && r.open === "floating");
    }
    function allowArrange(appId) {
        const i = WindowRules.rules.findIndex(x => x.appId === appId);
        if (i >= 0) WindowRules.update(i, "open", "default");
    }

    // --- the arbor config piece ---
    readonly property string configText: {
        const d = Settings.docking;
        const on = root.available && !!d.enabled;
        const lines = [
            "// Written by hearth (Settings > Docking). Edits here are overwritten.",
            "layout {",
            "    docking {",
            "        enable " + (on ? "true" : "false"),
            "        pinch-anywhere " + (d.pinchAnywhere ? "true" : "false"),
            "    }",
            "    gaps " + Math.max(0, Math.round(Number(d.gaps) || 0)),
            "}"
        ];
        if (on && d.keys) {
            const fm = String(d.fileManager || "grove").replace(/"/g, "");
            lines.push("binds {");
            for (const [keys, title, action] of root.keyTable(fm))
                lines.push("    " + keys + " hotkey-overlay-title=\"" + title + "\" { " + action + "; }");
            lines.push("}");
        }
        return lines.join("\n");
    }
    // [keys, title, arbor action] for the camera keys (also listed in Help).
    function keyTable(fm) {
        const t = [
            ["Mod+Ctrl+Alt+Space", "Show everything (docking)", "camera-show-all"],
            ["Mod+Ctrl+Alt+Up", "Step out a level (docking)", "camera-zoom-out"],
            ["Mod+Ctrl+Alt+Down", "Step in a level (docking)", "camera-zoom-in"],
            ["Mod+Ctrl+Alt+Left", "Neighbouring window on the left (docking)", "camera-pan-left"],
            ["Mod+Ctrl+Alt+Right", "Neighbouring window on the right (docking)", "camera-pan-right"],
            ["Mod+Ctrl+Alt+Shift+Up", "Neighbouring window above (docking)", "camera-pan-up"],
            ["Mod+Ctrl+Alt+Shift+Down", "Neighbouring window below (docking)", "camera-pan-down"],
            ["Mod+Ctrl+Alt+BracketLeft", "Back (docking camera)", "camera-back"],
            ["Mod+Ctrl+Alt+BracketRight", "Forward (docking camera)", "camera-forward"],
            ["Mod+Ctrl+Alt+Return", "This window on its own, again to go back (docking)", "camera-frame-window"],
            ["Mod+Ctrl+Alt+D", "Hide or show the floating windows (docking)", "toggle-desktop"],
            ["Mod+Ctrl+Alt+N", "Split with a new file manager window (docking)", "spawn-docked \"" + (fm || "grove") + "\""],
            ["Mod+Shift+MouseLeft", "Drag a rectangle to zoom to it (docking)", "camera-zoom-to-rectangle"]
        ];
        for (let n = 1; n <= 9; n++) {
            t.push(["Mod+Ctrl+Alt+" + n, "Go to saved view " + n + " (docking)", "camera-recall-view " + n]);
            t.push(["Mod+Ctrl+Alt+Shift+" + n, "Save this view as " + n + " (docking)", "camera-save-view " + n]);
        }
        return t;
    }
    property string lastWritten: ""
    property string error: ""
    function writeConfig() {
        if (!root.available || !Settings.loaded) return;
        const text = root.configText;
        if (text === root.lastWritten) return;
        ArborConfig.write("arbor-docking.kdl", text, (ok, err) => {
            root.error = ok ? "" : err;
            if (ok) root.lastWritten = text;
        });
    }
    onConfigTextChanged: writeSoon.restart()
    Timer { id: writeSoon; interval: 200; onTriggered: root.writeConfig() }
    Connections {
        target: Settings
        function onLoadedChanged() { writeSoon.restart(); root.migrate(); }
    }

    // People who docked windows before docking became opt-in keep it on.
    function migrate() {
        if (!root.available || !Settings.loaded) return;
        const d = Settings.data.docking;
        if (d && d.enabled !== undefined) return;
        if (root.state === null) return;   // wait for arbor's answer
        const dockedNow = Compositor.windows.some(w => !w.floating);
        if (dockedNow) Settings.set("docking.enabled", true);
    }
    onStateChanged: if (Settings.loaded) migrate()

    IpcHandler {
        target: "docking"
        function tutorial(): void { root.tutorialRequested(); }
        function on(): void { root.setEnabled(true, false); }
        function off(): void { root.setEnabled(false, false); }
        function arrange(): void { root.arrange(); }
        function floatAll(): void { root.floatAll(); }
        function state(): string { return JSON.stringify({ enabled: root.enabled, arbor: root.state }); }
    }
}
