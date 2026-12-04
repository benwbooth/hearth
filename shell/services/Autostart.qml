pragma Singleton
import QtQuick
import Quickshell
import Quickshell.Io

// "Open at Login" for dock/taskbar apps: a copy of the app's .desktop file
// in ~/.config/autostart (the freedesktop autostart spec; Plasma, hearth's
// session and most desktops start these at login).
Singleton {
    id: root
    property var ids: []
    readonly property string dir: (Quickshell.env("XDG_CONFIG_HOME") || (Quickshell.env("HOME") + "/.config")) + "/autostart"

    function isOn(id) { return ids.indexOf(id) >= 0; }
    function set(id, on) {
        // Optimistic, then re-read what's really there.
        ids = on ? ids.concat([id]) : ids.filter(x => x !== id);
        writer.command = ["hearth-sys", "autostart", on ? "on" : "off", id];
        writer.running = true;
    }
    function refresh() { lister.running = true; }

    Process {
        id: writer
        onExited: root.refresh()
    }
    Process {
        id: lister
        command: ["hearth-sys", "ls", root.dir, ".desktop"]
        stdout: StdioCollector { onStreamFinished: root.ids = text.split("\n").filter(s => s !== "") }
    }
    Component.onCompleted: refresh()
}
