import QtQuick
import QtQuick.Layouts
import Quickshell
import Quickshell.Io
import "../../widgets"
import "../../services"
import "../.."

// Print queue, like Plasma's printer tray icon: shown while jobs are queued
// or a printer is stopped. The popup lists each printer's queue with cancel
// buttons; finished and failed jobs raise a notification.
Indicator {
    id: root
    readonly property var jobs: printers.reduce((a, p) => a.concat(p.jobs), [])
    readonly property var stopped: printers.filter(p => p.stopped)
    icon: stopped.length > 0 ? "printer-error" : jobs.length > 0 ? "printer-printing" : "printer"
    iconFallback: "printer"
    shown: jobs.length > 0 || stopped.length > 0
    tooltip: jobs.length > 0 ? (jobs.length === 1 ? "1 print job" : jobs.length + " print jobs")
           : stopped.length > 0 ? stopped[0].name + " is stopped" : "Printers"
    tooltipSub: jobs.map(j => (j.active ? "Printing: " : "Waiting: ") + j.file).join("\n")

    // [{ name, state, stopped, isDefault, jobs: [{ id, printer, rank, active, owner, file, size }] }]
    property var printers: []
    // Job ids seen last poll -> { printer, file }, to notify when they leave.
    property var lastJobs: ({})
    property string error: ""

    function fmtSize(s) {
        let b = parseInt(s);
        if (isNaN(b)) return s || "";
        const u = ["B", "KiB", "MiB", "GiB"];
        let i = 0;
        while (b >= 1024 && i < u.length - 1) { b /= 1024; i++; }
        return (i === 0 || b >= 100 ? Math.round(b) : b.toFixed(1)) + " " + u[i];
    }

    // hearth-printers list: {"default", "printers": [{name, state, jobs: [...]}]}.
    function parse(text) {
        let data = {};
        try { data = JSON.parse(text.trim().split("\n").pop() || "{}"); } catch (e) { return; }
        const ps = (data.printers || []).map(p => ({
            name: p.name, state: p.message || p.state, stopped: p.state === "paused", isDefault: !!p.isDefault,
            jobs: (p.jobs || []).map(j => ({ printer: p.name, rank: j.rank, active: j.active, owner: j.owner,
                                            id: j.id, file: j.file || "(untitled)", size: fmtSize(j.size) }))
        }));
        root.printers = ps;

        // Jobs that left the queue: done if CUPS lists them as completed.
        const now = {};
        for (const p of ps) for (const j of p.jobs) now[j.id] = { printer: p.name, file: j.file };
        const gone = Object.keys(root.lastJobs).filter(id => !now[id]);
        if (gone.length > 0) {
            completed.pending = gone.map(id => Object.assign({ id: id }, root.lastJobs[id]));
            completed.running = true;
        }
        root.lastJobs = now;
    }

    function notify(summary, body, icon, transient) {
        const cmd = ["hearth-sys", "notify"];
        if (transient) cmd.push("-e");
        cmd.push("-a", "Printers", "-i", icon, summary, body);
        Quickshell.execDetached(cmd);
    }

    // One pass over every queue (IPP, in hearth-printers).
    Process {
        id: poll
        command: ["hearth-printers", "list"]
        running: true
        stdout: StdioCollector {
            onStreamFinished: root.parse(text)
        }
    }
    Timer {
        // Quick while something's printing or the popup is open.
        interval: root.jobs.length > 0 || root.popup.open ? 2000 : 15000
        running: true
        repeat: true
        onTriggered: if (!poll.running) poll.running = true
    }

    Process {
        id: completed
        property var pending: []
        command: ["hearth-printers", "completed"]
        stdout: StdioCollector {
            onStreamFinished: {
                const done = text.split("\n").map(l => l.split(/\s+/)[0]);
                for (const j of completed.pending) {
                    const ok = done.some(d => d === j.printer + "-" + j.id);
                    if (ok) root.notify("Printed", `${j.file} on ${j.printer}`, "printer", true);
                    else root.notify("Print job ended", `${j.file} on ${j.printer} was cancelled or failed`, "printer-error");
                }
                completed.pending = [];
            }
        }
    }

    Process {
        id: action
        stderr: StdioCollector { id: actionErr }
        onExited: code => {
            root.error = code === 0 ? "" : (actionErr.text.trim() || "Failed (exit " + code + ")");
            if (!poll.running) poll.running = true;
        }
    }
    function run(cmd) { if (!action.running) { action.command = cmd; action.running = true; } }

    popupContent: ColumnLayout {
        spacing: 10

        Label {
            text: "Printers"
            font.weight: Font.DemiBold
            Layout.minimumWidth: 380
        }

        Repeater {
            model: root.printers
            delegate: ColumnLayout {
                id: pr
                required property var modelData
                Layout.fillWidth: true
                spacing: 4

                RowLayout {
                    Layout.fillWidth: true
                    spacing: 8
                    Icon {
                        implicitSize: 32
                        name: pr.modelData.stopped ? "printer-error" : "printer"
                    }
                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: 0
                        Label {
                            Layout.fillWidth: true
                            text: pr.modelData.name.replace(/_/g, " ") + (pr.modelData.isDefault ? "  (default)" : "")
                        }
                        Label {
                            Layout.fillWidth: true
                            text: pr.modelData.stopped ? "Stopped"
                                : pr.modelData.jobs.length > 0 ? (pr.modelData.jobs.length === 1 ? "1 job" : pr.modelData.jobs.length + " jobs")
                                : "Idle"
                            color: pr.modelData.stopped ? Theme.warn : Theme.fgDim
                            font.pointSize: Theme.smallFontSize
                        }
                    }
                    BarButton {
                        implicitHeight: 30
                        visible: pr.modelData.jobs.length > 1
                        icon: "edit-clear-all"
                        tooltip: "Cancel all jobs"
                        onClicked: root.run(["cancel", "-a", pr.modelData.name])
                    }
                }

                Repeater {
                    model: pr.modelData.jobs
                    delegate: RowLayout {
                        id: job
                        required property var modelData
                        Layout.fillWidth: true
                        Layout.leftMargin: 40
                        spacing: 8
                        ColumnLayout {
                            Layout.fillWidth: true
                            spacing: 0
                            Label {
                                Layout.fillWidth: true
                                text: job.modelData.file
                            }
                            Label {
                                Layout.fillWidth: true
                                text: (job.modelData.active ? "Printing" : "Waiting") + " · " + job.modelData.size
                                    + (job.modelData.owner ? " · " + job.modelData.owner : "")
                                color: job.modelData.active ? Theme.accent : Theme.fgDim
                                font.pointSize: Theme.smallFontSize
                            }
                        }
                        BarButton {
                            implicitHeight: 28
                            icon: "process-stop"
                            tooltip: "Cancel"
                            onClicked: root.run(["cancel", job.modelData.printer + "-" + job.modelData.id])
                        }
                    }
                }
            }
        }

        Label {
            visible: root.error !== ""
            Layout.fillWidth: true
            Layout.maximumWidth: 380
            text: root.error
            color: Theme.bad
            wrapMode: Text.Wrap
        }

        MenuItem {
            Layout.fillWidth: true
            text: "Printer settings…"
            icon: "configure"
            onTriggered: { Settings.openRequested("printers"); root.popup.close(); }
        }
    }
}
