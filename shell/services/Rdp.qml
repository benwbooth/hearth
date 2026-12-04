pragma Singleton
import QtQuick
import Quickshell
import Quickshell.Io

// The arbor-rdp systemd user service (RDP into this arbor session; arbor's
// NixOS module `programs.arbor.rdp` installs it, with its config passed as
// `--config` in ExecStart). State, the listening address and the connected
// clients come from `hearth-sys unit-status` (systemd over D-Bus, the
// MainPID's sockets from /proc) (arbor-rdp itself has no status IPC). The unit only runs
// inside arbor (ConditionEnvironment=ARBOR_SOCKET); hearth isn't used under
// Plasma, where KRDP has its own tray icon.
Singleton {
    id: root

    // HEARTH_RDP_UNIT points it at another unit (headless tests).
    property string unit: Quickshell.env("HEARTH_RDP_UNIT") || "arbor-rdp.service"
    readonly property int defaultPort: 3389

    // LoadState=not-found until the unit is installed: the tray hides then.
    property bool installed: false
    property string activeState: "inactive"   // active, activating, deactivating, failed, inactive
    property string subState: ""
    property bool enabled: false               // starts with the session ("Start at login")
    // enable/disable only work for a unit with an [Install] section that
    // systemd can (un)link itself; a NixOS-wired `wantedBy` is fixed.
    property bool canSetEnabled: false
    property int mainPid: 0
    property string listen: ""                 // "127.0.0.1:3389" while running, else from ExecStart/config
    property var clients: []                   // ["192.168.1.20:51234", ...]
    property bool busy: false                  // a start/stop/enable is in flight

    readonly property bool running: activeState === "active"
    readonly property bool failed: activeState === "failed"
    readonly property bool connected: running && clients.length > 0

    // A poll already in flight may predate the last action: queue another.
    property bool pollAgain: false
    function refresh() {
        if (poll.running) root.pollAgain = true;
        else poll.running = true;
    }

    function systemctl(verb) {
        if (act.running) return;   // one systemctl at a time
        root.busy = true;
        act.command = ["hearth-sys", "unit", verb, root.unit];
        act.running = true;
    }
    function start() { systemctl("start"); }
    function stop() { systemctl("stop"); }
    function toggle() { systemctl(root.running ? "stop" : "start"); }
    function setEnabled(on) { systemctl(on ? "enable" : "disable"); }

    // "[::ffff:1.2.3.4]:5" / "1.2.3.4:5" -> port number
    function portOf(addr) {
        const i = addr.lastIndexOf(":");
        return i < 0 ? -1 : parseInt(addr.slice(i + 1));
    }
    function cleanAddr(addr) {
        return addr.replace("[::ffff:", "").replace("]:", ":").replace(/^\[/, "").replace(/^\*:/, "0.0.0.0:");
    }

    function parse(text) {
        let props = {};
        try { props = JSON.parse(text); } catch (e) { return; }
        root.installed = props.LoadState !== undefined && props.LoadState !== "not-found";
        root.activeState = props.ActiveState || "inactive";
        root.subState = props.SubState || "";
        const ufs = props.UnitFileState || "";
        root.enabled = ufs.startsWith("enabled") || (props.WantedBy || "").includes("graphical-session.target");
        root.canSetEnabled = ufs === "enabled" || ufs === "disabled";
        root.mainPid = parseInt(props.MainPID || "0") || 0;

        let listenAddr = "";
        const peers = [];
        // The MainPID's TCP sockets (hearth-sys reads /proc, like ss).
        const rows = props.sockets || [];
        const lst = rows.find(r => r.state === "LISTEN");
        if (lst) listenAddr = cleanAddr(lst.local);
        const port = lst ? portOf(lst.local) : -1;
        for (const r of rows)
            if (r.state === "ESTAB" && portOf(r.local) === port) peers.push(cleanAddr(r.peer));
        if (!listenAddr) {
            // Not running: what it would listen on. CLI beats config file;
            // arbor-rdp's own default is loopback only.
            const m = (props.ExecStart || "").match(/--bind[= ]([^\s;]+)/);
            const c = (props.ExecStart || "").match(/--config[= ]([^\s;]+)/);
            root.configPath = c ? c[1] : (Quickshell.env("XDG_CONFIG_HOME") || Quickshell.env("HOME") + "/.config") + "/arbor-rdp/config.toml";
            const cfg = root.configText.match(/^\s*bind\s*=\s*["']([^"']+)["']/m);
            listenAddr = m ? m[1] : cfg ? cfg[1] : "127.0.0.1:" + root.defaultPort;
        }
        root.listen = listenAddr;
        if (JSON.stringify(peers) !== JSON.stringify(root.clients)) root.clients = peers;
    }

    Process {
        id: poll
        command: ["hearth-sys", "unit-status", root.unit, "LoadState", "ActiveState", "SubState",
                  "UnitFileState", "WantedBy", "MainPID", "ExecStart"]
        stdout: StdioCollector {
            onStreamFinished: root.parse(text)
        }
        onExited: if (root.pollAgain) { root.pollAgain = false; poll.running = true; }
    }

    // arbor-rdp's config (ExecStart's --config, else the default): its
    // `bind` is where it would listen while stopped.
    property string configPath: ""
    property string configText: ""
    FileView {
        path: root.configPath
        printErrors: false
        watchChanges: true
        onFileChanged: reload()
        onLoaded: { root.configText = text(); root.refresh(); }
        onLoadFailed: root.configText = ""
    }

    Process {
        id: act
        onExited: { root.busy = false; root.refresh(); settle.restart(); }
    }
    // Start is asynchronous (activating -> active, then the socket appears).
    Timer { id: settle; interval: 1200; onTriggered: root.refresh() }

    // `hearth-ipc call rdp toggle|start|stop|enable|disable|status`
    IpcHandler {
        target: "rdp"
        function toggle(): void { root.toggle(); }
        function start(): void { root.start(); }
        function stop(): void { root.stop(); }
        function enable(): void { root.setEnabled(true); }
        function disable(): void { root.setEnabled(false); }
        function status(): string {
            return JSON.stringify({ installed: root.installed, state: root.activeState,
                                    enabled: root.enabled, listen: root.listen, clients: root.clients });
        }
    }

    Timer {
        interval: 4000
        running: true
        repeat: true
        triggeredOnStart: true
        onTriggered: root.refresh()
    }
}
