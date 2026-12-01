pragma Singleton
import QtQuick
import Quickshell
import Quickshell.Io
import Quickshell.Bluetooth

// When each Bluetooth device was last used (connected), by address, saved in
// the state dir so device lists can put the ones you use first. BlueZ keeps
// no such time where a user can read it (/var/lib/bluetooth is root-only),
// so hearth notes it itself: a device is stamped when it connects, while it
// is connected at startup, and when it disconnects (in use until then).
Singleton {
    id: root

    // address -> ms since epoch. Replaced (not mutated) so bindings update.
    property var stamps: ({})

    function lastUsed(d) { return d ? (stamps[d.address] ?? 0) : 0; }
    function touch(d) {
        if (!d || !d.address) return;
        const s = Object.assign({}, stamps);
        s[d.address] = Date.now();
        stamps = s;
        file.setText(JSON.stringify({ lastUsed: stamps }, null, 2));
    }
    // Connected first, then most recently used, then by name.
    function compare(a, b) {
        return (b.connected - a.connected) || (lastUsed(b) - lastUsed(a))
            || (a.name || "").localeCompare(b.name || "");
    }

    Instantiator {
        model: Bluetooth.devices
        delegate: Connections {
            required property var modelData
            target: modelData
            function onConnectedChanged() { root.touch(modelData); }
            Component.onCompleted: if (modelData.connected) root.touch(modelData)
        }
    }

    FileView {
        id: file
        path: Quickshell.statePath("bluetooth-recent.json")
        blockLoading: true
        printErrors: false
        onLoaded: {
            try {
                // Keep stamps made before the file loaded (devices connected
                // at startup) over the saved ones.
                root.stamps = Object.assign(JSON.parse(text()).lastUsed || {}, root.stamps);
            } catch (e) {}
        }
    }
}
