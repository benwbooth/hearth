import QtQuick
import Quickshell
import Quickshell.Io

// "Hearth was updated" / "Hearth restarted after a crash": after a restart,
// says why, once the shell is up. The launcher (bin/hearth, flake.nix) and
// devloop's deploy leave the reason in $XDG_RUNTIME_DIR/hearth/restart-reason
// (first line update | crash, then an optional detail); at login there is
// none, so nothing shows. arbor says the same about its own restarts.
Scope {
    id: root
    readonly property string path: (Quickshell.env("XDG_RUNTIME_DIR") || "/run/user/1000") + "/hearth/restart-reason"
    property string kind: ""
    property string detail: ""

    // Never from a test shell (HEARTH_SESSION_DRYRUN=1): it shares the real
    // runtime directory and would take the live shell's note.
    readonly property bool live: Quickshell.env("HEARTH_SESSION_DRYRUN") !== "1"

    FileView {
        id: reason
        path: root.live ? root.path : ""
        printErrors: false
        onLoaded: {
            const lines = text().split("\n");
            root.kind = (lines[0] || "").trim();
            root.detail = lines.slice(1).join(" ").trim();
            if (root.kind) {
                remover.running = true;
                // Once hearth's own notification server is up.
                announce.restart();
            }
        }
    }
    Process {
        id: remover
        command: ["hearth-sys", "rm", root.path]
    }
    Timer {
        id: announce
        interval: 2500
        onTriggered: {
            const v = Quickshell.env("HEARTH_VERSION") || "";
            const update = root.kind === "update";
            const cmd = ["hearth-sys", "notify"];
            if (update) cmd.push("-e");
            cmd.push("-a", "Hearth", "-i", update ? "system-software-update" : "dialog-warning",
                update ? "Hearth was updated" : "Hearth restarted after a crash",
                update ? "A new version of the desktop shell is running" + (v ? " (" + v + ")" : "") + "."
                       : (root.detail || "It stopped unexpectedly and was started again.") + " Details: journalctl --user -u devloop-hearth");
            Quickshell.execDetached(cmd);
        }
    }
}
