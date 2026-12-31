pragma Singleton
import QtQuick
import Quickshell
import Quickshell.Io

// "Claude opened a window behind": a banner when a window opens without
// focus (arbor keeps the window in use focused: focus-stealing prevention,
// or a fullscreen video in front), so a dialog or a file picker isn't lost
// behind it. Click it (or Show) to bring the window to the front; it goes
// away by itself once the window is focused or closed. Not transient: over
// a fullscreen video no banner shows, and it waits in Notification Center.
//
// Settings > Notifications > "Windows that open behind":
//   "new" (default)  new windows only (arbor's WindowOpenedBehind event);
//   "all"            also an app asking to come to the front (its window
//                    marked urgent; without this only the Dock bounces);
//   "off"            nothing.
// At most one banner per app every 30 s.
Singleton {
    id: root

    readonly property string mode: Settings.notifications.behind || "new"
    readonly property int cooldownMs: 30000
    property var lastShown: ({})   // appId -> ms
    property var open: ({})        // window id -> notice object
    property var wasUrgent: ({})   // window id -> bool ("all" mode)

    function windowById(id) { return Compositor.windows.find(w => String(w.id) === String(id)) || null; }

    Connections {
        target: Compositor
        ignoreUnknownSignals: true
        function onWindowOpenedBehind(id) { if (root.mode !== "off") root.pending(id, 0); }
        function onWindowsChanged() { root.check(); }
    }

    // The event can come before the window's details: look for it a few times.
    function pending(id, tries) {
        const w = windowById(id);
        if (w) { notice(w); return; }
        if (tries < 10) retry.createObject(root, { wid: id, tries: tries + 1 });
    }
    Component {
        id: retry
        Timer {
            property var wid
            property int tries
            interval: 100
            running: true
            onTriggered: { root.pending(wid, tries); destroy(); }
        }
    }

    function check() {
        const ws = Compositor.windows;
        // Focused or gone: its banner goes.
        for (const id in open) {
            const w = ws.find(x => String(x.id) === id);
            if (!w || w.focused) { open[id].close(); delete open[id]; }
        }
        // "all": a window that just asked for attention.
        const u = {};
        for (const w of ws) {
            u[w.id] = !!w.urgent;
            if (mode === "all" && w.urgent && !w.focused && !wasUrgent[w.id]) notice(w);
        }
        wasUrgent = u;
    }

    function notice(w) {
        // hearth's own windows (Settings, Help) open where it puts them.
        if (!w || w.focused || open[String(w.id)] || w.appId === "org.quickshell") return;
        const key = w.appId || String(w.id);
        const now = Date.now();
        if (lastShown[key] && now - lastShown[key] < cooldownMs) return;
        lastShown[key] = now;
        const e = w.appId ? DesktopEntries.heuristicLookup(w.appId) : null;
        const name = e && e.name ? e.name : (w.appId || "An app");
        const icon = e && e.icon ? e.icon : "window";
        const title = (w.title || "").trim();
        open[String(w.id)] = noticeComp.createObject(root, {
            wid: w.id,
            command: ["hearth-sys", "notify", "-a", name, "-i", icon, "-p", "-w",
                      "-A", "default=Show", "-A", "show=Show",
                      name + " opened a window behind",
                      (title && title !== name ? "“" + title + "”. " : "") + "Click to bring it to the front."]
        });
    }

    Component {
        id: noticeComp
        Process {
            id: p
            property var wid
            property int nid: 0
            property bool dismissed: false
            property bool _dismissPending: false
            property int _dismissTries: 0
            running: true
            stdout: SplitParser {
                onRead: line => {
                    const t = line.trim();
                    if (!p.nid && /^\d+$/.test(t)) {
                        p.nid = Number(t);
                        if (p.dismissed) p.tryDismiss();
                        return;
                    }
                    if (!p.dismissed && (t === "default" || t === "show")) Compositor.focusWindow(p.wid);
                }
            }
            property Connections _notifWatch: Connections {
                target: Notifications
                enabled: p._dismissPending
                function onAllChanged() {
                    Qt.callLater(() => { if (p && p._dismissPending) p.tryDismiss(); });
                }
            }
            property Timer _dismissRetry: Timer {
                interval: 50
                repeat: true
                running: p._dismissPending
                onTriggered: {
                    p._dismissTries++;
                    if (p.tryDismiss() || p._dismissTries >= 20) p._dismissPending = false;
                }
            }
            function tryDismiss() {
                const n = p.nid ? Notifications.byId(p.nid) : null;
                if (n) {
                    p._dismissPending = false;
                    Notifications.dismiss(n);
                    return true;
                }
                if (p.dismissed && p.nid > 0 && p._dismissTries < 20) p._dismissPending = true;
                return false;
            }
            function close() {
                p.dismissed = true;
                p.tryDismiss();
            }
            onExited: {
                p._dismissPending = false;
                if (root.open[String(p.wid)] === p) delete root.open[String(p.wid)];
                Qt.callLater(() => p.destroy());
            }
        }
    }
}
