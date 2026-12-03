pragma Singleton
import QtQuick
import Quickshell
import Quickshell.Io

// What's coming up in Matinee (Ben's media server): new episodes, movie
// releases and sports events, for the menu bar's Upcoming item. The Matinee
// app, once signed in, writes this person's private calendar feed address to
// ~/.config/matinee-desktop/calendar-feed.json; the feed is plain JSON
// (Matinee's CalendarEvent list) fetched with XMLHttpRequest, so nothing here
// blocks. Opening an item runs `matinee-desktop --title ID`, which hands it
// to the running window.
//   hearth-ipc call matinee refresh | get | setView month 2026-12-05
Singleton {
    id: root

    readonly property string feedFile: (Quickshell.env("XDG_CONFIG_HOME") || Quickshell.env("HOME") + "/.config")
        + "/matinee-desktop/calendar-feed.json"
    property string feedUrl: ""
    readonly property bool connected: feedUrl !== ""

    property var events: []          // CalendarEvent: kind, title_id, title, subtitle, start, all_day, status, poster, live…
    property bool loading: false
    property string error: ""
    property date updated
    // The days fetched: [from, to) as "YYYY-MM-DD".
    property string from: ""
    property string to: ""

    // The drop-down's view (kept between openings) and the day picked
    // (back to today each time it opens).
    property string view: "month"    // day, week, month
    property date pick: new Date()

    SystemClock { id: clock; precision: SystemClock.Minutes }
    readonly property date now: clock.date

    function pad(n) { return n < 10 ? "0" + n : "" + n; }
    function iso(d) { return d.getFullYear() + "-" + pad(d.getMonth() + 1) + "-" + pad(d.getDate()); }
    function day0(d) { return new Date(d.getFullYear(), d.getMonth(), d.getDate()); }
    function addDays(d, n) { return new Date(d.getFullYear(), d.getMonth(), d.getDate() + n); }
    // The local day an event is on (all-day ones carry a plain date).
    function dayOf(e) { return e.all_day ? e.start.slice(0, 10) : iso(new Date(e.start)); }
    function on(day) {
        return root.events.filter(e => dayOf(e) === day)
            .sort((a, b) => a.all_day !== b.all_day ? (a.all_day ? -1 : 1) : (a.start < b.start ? -1 : a.start > b.start ? 1 : 0));
    }
    // Still to come today (or on now), for the bar's tooltip.
    readonly property var leftToday: {
        const t = iso(now), n = now.getTime();
        return on(t).filter(e => e.all_day || new Date(e.start).getTime() + 60000 * Math.max(30, e.runtime || 0) > n);
    }

    // Makes sure [first, first + days) is loaded (with a week back and
    // seven weeks ahead of today always in), fetching only what's missing.
    function ensure(first, days) {
        if (!root.connected) return;
        const today = day0(now);
        const a = new Date(Math.min(addDays(today, -7).getTime(), day0(first).getTime()));
        const b = new Date(Math.max(addDays(today, 49).getTime(), addDays(first, days).getTime()));
        if (root.from && root.from <= iso(a) && iso(b) <= root.to && !root.error) return;
        fetch(a, b);
    }
    function refresh() {
        if (!root.connected) return;
        const today = day0(now);
        fetch(root.from ? new Date(root.from + "T00:00:00") : addDays(today, -7),
              root.to ? new Date(root.to + "T00:00:00") : addDays(today, 49));
    }
    property int seq: 0
    function fetch(a, b) {
        const today = day0(now);
        const past = Math.max(0, Math.round((today - a) / 86400000));
        const future = Math.max(1, Math.round((b - today) / 86400000));
        const url = root.feedUrl + "?past_days=" + Math.min(365, past) + "&future_days=" + Math.min(365, future);
        const mine = ++root.seq;
        root.loading = true;
        const xhr = new XMLHttpRequest();
        xhr.onreadystatechange = () => {
            if (xhr.readyState !== XMLHttpRequest.DONE || mine !== root.seq) return;
            root.loading = false;
            if (xhr.status === 200) {
                try {
                    root.events = JSON.parse(xhr.responseText) || [];
                    root.from = iso(a);
                    root.to = iso(b);
                    root.error = "";
                    root.updated = new Date();
                } catch (e) { root.error = "Matinee sent something unexpected."; }
            } else if (xhr.status === 404) {
                root.error = "This calendar's address stopped working. Open Matinee (signed in) to connect it again.";
            } else {
                root.error = xhr.status ? "Matinee answered " + xhr.status + "." : "Can't reach Matinee.";
            }
        };
        xhr.open("GET", url);
        xhr.send();
    }

    // devloop's build when there is one (always the newest; the installed
    // package can be older than the last rebuild and not know --title, which
    // opened a second window on the last page), else the installed one. A
    // start while Matinee runs hands the title to its window and quits.
    // Through Launch, so arbor hands it an activation token: without one the
    // running window opened the title but stayed behind the focused one
    // (clicking a row looked like it did nothing, 2026-12-03).
    function run(args) {
        Launch.run(["sh", "-c",
            'd="${XDG_STATE_HOME:-$HOME/.local/state}/devloop/matinee-desktop/bin/matinee-desktop"; [ -x "$d" ] || d=matinee-desktop; exec "$d" "$@"',
            "matinee-desktop"].concat(args), "matinee-desktop");
    }
    function open(titleId) { run(["--title", String(titleId)]); }
    function openApp() { run(["--show"]); }

    // A request that never finishes would leave `loading` on for good.
    Timer {
        interval: 20000
        running: root.loading
        onTriggered: { root.loading = false; root.seq++; root.error = "Matinee didn't answer."; }
    }
    // Fresh every 15 minutes (statuses change as things download), sooner
    // after a failure.
    Timer {
        interval: root.error ? 2 * 60000 : 15 * 60000
        running: root.connected
        repeat: true
        onTriggered: root.refresh()
    }

    FileView {
        path: root.feedFile
        watchChanges: true
        printErrors: false
        onFileChanged: reload()
        onLoaded: {
            let url = "";
            try { url = (JSON.parse(text()) || {}).json || ""; } catch (e) {}
            if (url !== root.feedUrl) {
                root.feedUrl = url;
                root.events = [];
                root.from = root.to = "";
                root.error = "";
                root.ensure(root.now, 1);
            }
        }
        onLoadFailed: { root.feedUrl = ""; root.events = []; root.from = root.to = ""; }
    }

    IpcHandler {
        target: "matinee"
        function refresh(): void { root.refresh(); }
        // `view month 2026-12-05` (tests): the open drop-down's view and day.
        function setView(view: string, day: string): void {
            root.view = view;
            if (day) root.pick = new Date(day + "T12:00:00");
        }
        function get(): string {
            return !root.connected ? "not connected" : root.error ? root.error
                : root.leftToday.length + " left today; " + root.events.length + " from " + root.from + " to " + root.to;
        }
    }
}
