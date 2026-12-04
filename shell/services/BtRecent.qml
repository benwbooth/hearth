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
//
// Keyboards and mice that also work over their charging cable (Apple's Magic
// Keyboard/Trackpad/Mouse, many Logitech ones) never connect over Bluetooth
// while plugged in, so cable use counts too: a paired device whose BlueZ
// Modalias names the same vendor:product as a wired (USB) HID device is
// stamped when that cable device appears or goes, and while it is present.
Singleton {
    id: root

    // address -> ms since epoch. Replaced (not mutated) so bindings update.
    property var stamps: ({})
    // address -> "VVVV:PPPP" USB ids from the device's Modalias.
    property var usbIds: ({})
    // "VVVV:PPPP" -> number of wired HID interfaces present.
    property var wired: ({})
    // Until the saved file is read, stamps are kept only in memory: saving
    // then would replace the file with just the devices connected at
    // startup and lose every other device's history.
    property bool loaded: false

    // BlueZ Modalias with a Bluetooth SIG vendor id: that id -> the same
    // company's USB vendor id (only companies whose devices also work wired).
    readonly property var sigToUsb: ({ "004C": "05AC" })  // Apple

    function lastUsed(d) { return d ? (stamps[d.address] ?? 0) : 0; }
    function onCable(d) {
        const id = d ? usbIds[d.address] : undefined;
        return !!id && (wired[id] ?? 0) > 0;
    }
    function inUse(d) { return !!d && (d.connected || onCable(d)); }
    function touch(d) {
        if (!d || !d.address) return;
        const s = Object.assign({}, stamps);
        s[d.address] = Date.now();
        stamps = s;
        save();
    }
    function save() {
        if (loaded) file.setText(JSON.stringify({ lastUsed: stamps }, null, 2));
    }
    // In use first, then most recently used, then by name.
    function compare(a, b) {
        return (inUse(b) - inUse(a)) || (lastUsed(b) - lastUsed(a))
            || (a.name || "").localeCompare(b.name || "");
    }

    // "usb:v054Cp0F8Ad0315" / "bluetooth:v004Cp0321d0319" -> "054C:0F8A" / "05AC:0321".
    function usbIdOf(modalias) {
        const m = /^(usb|bluetooth):v([0-9A-Fa-f]{4})p([0-9A-Fa-f]{4})/.exec(modalias || "");
        if (!m) return "";
        const v = m[2].toUpperCase(), p = m[3].toUpperCase();
        const vendor = m[1] === "usb" ? v : sigToUsb[v];
        return vendor ? vendor + ":" + p : "";
    }
    // "0003:05AC:0321.002A" (bus 0003 = USB) -> "05AC:0321".
    function wiredIdOf(hidName) {
        const m = /^0003:([0-9A-Fa-f]{4}):([0-9A-Fa-f]{4})\./.exec(hidName || "");
        return m ? (m[1] + ":" + m[2]).toUpperCase() : "";
    }
    function setWired(next) {
        const before = wired;
        wired = next;
        // Stamp each paired device whose cable just came or went.
        for (const d of Bluetooth.devices.values) {
            const id = usbIds[d.address];
            if (id && ((before[id] ?? 0) > 0) !== ((next[id] ?? 0) > 0)) touch(d);
        }
    }
    function cableEvent(hidName, delta) {
        const id = wiredIdOf(hidName);
        if (!id) return;
        const w = Object.assign({}, wired);
        w[id] = Math.max(0, (w[id] ?? 0) + delta);
        if (w[id] === 0) delete w[id];
        setWired(w);
    }

    Instantiator {
        model: Bluetooth.devices
        delegate: QtObject {
            id: dev
            required property var modelData
            property Connections conn: Connections {
                target: dev.modelData
                function onConnectedChanged() { root.touch(dev.modelData); }
            }
            property Process modalias: Process {
                running: !!dev.modelData.dbusPath
                command: ["hearth-sys", "get-property", "--system", "org.bluez",
                    dev.modelData.dbusPath, "org.bluez.Device1", "Modalias"]
                stdout: StdioCollector {
                    onStreamFinished: {
                        let id = "";
                        try { id = root.usbIdOf(JSON.parse(text).data); } catch (e) {}
                        if (!id) return;
                        const u = Object.assign({}, root.usbIds);
                        u[dev.modelData.address] = id;
                        root.usbIds = u;
                        if ((root.wired[id] ?? 0) > 0) root.touch(dev.modelData);
                    }
                }
            }
            Component.onCompleted: if (modelData.connected) root.touch(modelData)
        }
    }

    // Wired HID devices present now, then every add/remove after. The monitor
    // starts first so nothing plugged in between the two is missed.
    Process {
        id: monitor
        running: true
        command: ["udevadm", "monitor", "--kernel", "--subsystem-match=hid"]
        stdout: SplitParser {
            // "KERNEL[123.4] add      /devices/.../0003:05AC:0321.002A (hid)"
            onRead: line => {
                const m = /^KERNEL\[[^\]]*\]\s+(add|remove)\s+\S*\/([0-9A-Fa-f:.]+)\s+\(hid\)/.exec(line);
                if (m) root.cableEvent(m[2], m[1] === "add" ? 1 : -1);
                else if (/^monitor will print/.test(line)) scan.running = true;
            }
        }
    }
    Process {
        id: scan
        command: ["ls", "/sys/bus/hid/devices"]
        stdout: StdioCollector {
            onStreamFinished: {
                const w = {};
                for (const n of text.split("\n")) {
                    const id = root.wiredIdOf(n.trim());
                    if (id) w[id] = (w[id] ?? 0) + 1;
                }
                root.setWired(w);
            }
        }
    }

    FileView {
        id: file
        path: Quickshell.statePath("bluetooth-recent.json")
        blockLoading: true
        printErrors: false
        // Pick up edits made outside the shell (a restored or seeded file);
        // onLoaded merges them with what is in memory.
        watchChanges: true
        onFileChanged: reload()
        onLoaded: {
            try {
                // Keep stamps made before the file loaded (devices connected
                // at startup) over the saved ones.
                root.stamps = Object.assign(JSON.parse(text()).lastUsed || {}, root.stamps);
            } catch (e) {}
            root.loaded = true;
            root.save();
        }
        onLoadFailed: { root.loaded = true; root.save(); }
    }
}
