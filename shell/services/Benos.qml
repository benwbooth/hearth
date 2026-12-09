pragma Singleton
import QtQuick
import Quickshell
import Quickshell.Io

// benOS system dashboard backend (helpers/hearth-benos).
// Only active on benOS (`ID=benos` in /etc/os-release, or HEARTH_BENOS=1 for
// testing); hidden completely on NixOS.
//
//   hearth-ipc call benos status
//   hearth-ipc call benos open
Singleton {
    id: root

    property bool isBenos: false
    property bool detected: false
    property var status: null
    property bool loading: false

    property bool busy: false
    property string activeAction: ""
    property string activeCommand: ""
    property var logLines: []
    property var lastResult: null

    Component.onCompleted: detectProc.running = true

    function refresh() {
        if (!isBenos || statusProc.running) return;
        loading = true;
        statusProc.command = ["hearth-benos", "status"];
        statusProc.running = true;
    }

    function runAction(action, opts) {
        if (!isBenos || runProc.running) return;
        const o = opts || {};
        const cmd = ["hearth-benos", "run", action];
        if (o.dryRun) cmd.push("--dry-run");
        if (o.gen !== undefined && o.gen !== null) {
            cmd.push("--gen", String(o.gen));
        }
        activeAction = action;
        activeCommand = "";
        logLines = [];
        lastResult = null;
        busy = true;
        runProc.command = cmd;
        runProc.running = true;
    }

    function cancel() {
        if (runProc.running) {
            runProc.running = false;
            logLines = logLines.concat([{ stream: "stderr", text: "Cancelled." }]);
            lastResult = { action: activeAction, ok: false, code: -1 };
            busy = false;
        }
    }

    function clearLog() {
        logLines = [];
        lastResult = null;
        activeCommand = "";
    }

    function openConfigDir() {
        const dir = status && status.configDir ? status.configDir : "";
        if (!dir) return;
        openProc.command = ["hearth-open", dir];
        openProc.running = true;
    }

    function formatBytes(bytes) {
        if (!bytes || bytes <= 0) return "0 B";
        const units = ["B", "KB", "MB", "GB", "TB"];
        let v = bytes;
        let i = 0;
        while (v >= 1024 && i < units.length - 1) {
            v /= 1024;
            i++;
        }
        return (i === 0 ? String(Math.round(v)) : v.toFixed(1)) + " " + units[i];
    }

    Process {
        id: detectProc
        command: ["hearth-benos", "detect"]
        stdout: StdioCollector {
            onStreamFinished: {
                try {
                    const d = JSON.parse(text);
                    root.isBenos = !!d.isBenos;
                } catch (e) {
                    root.isBenos = false;
                }
                root.detected = true;
                if (root.isBenos) root.refresh();
            }
        }
        onExited: root.detected = true
    }

    Process {
        id: statusProc
        stdout: StdioCollector {
            onStreamFinished: {
                try {
                    root.status = JSON.parse(text);
                } catch (e) {
                    console.warn("hearth-benos status:", e);
                }
                root.loading = false;
            }
        }
        onExited: root.loading = false
    }

    Process {
        id: runProc
        stdout: SplitParser {
            onRead: line => {
                if (!line || !line.trim()) return;
                try {
                    const msg = JSON.parse(line);
                    if (msg.type === "start") {
                        root.activeCommand = msg.cmd || "";
                    } else if (msg.type === "line") {
                        const next = root.logLines.concat([{ stream: msg.stream || "stdout", text: msg.text || "" }]);
                        root.logLines = next.length > 500 ? next.slice(next.length - 500) : next;
                    } else if (msg.type === "done") {
                        root.lastResult = { action: root.activeAction, ok: !!msg.ok, code: msg.code ?? 0 };
                    }
                } catch (e) {
                    root.logLines = root.logLines.concat([{ stream: "stdout", text: line }]);
                }
            }
        }
        onExited: code => {
            root.busy = false;
            if (!root.lastResult) {
                root.lastResult = { action: root.activeAction, ok: code === 0, code: code };
            }
            root.refresh();
        }
    }

    Process {
        id: openProc
    }

    IpcHandler {
        target: "benos"
        function isBenos(): bool { return root.isBenos; }
        function status(): string { return JSON.stringify(root.status); }
        function refresh(): void { root.refresh(); }
        function open(): void {
            if (root.isBenos) Settings.openRequested("benos");
        }
    }
}
