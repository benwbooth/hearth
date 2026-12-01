pragma Singleton
import QtQuick
import Quickshell

// How hearth writes the date and time, from Settings > Menu Bar > Clock
// (and Settings > Date & Time): the menu bar clock (bar/Clock.qml) and the
// lock screen's date and big clock (lock/LockSurface.qml) use the same
// format.
//
// Either the switches (24-hour, weekday, date, date format short/long/
// numeric/ISO, seconds, time zone) or a custom format in Qt's letters
// ("ddd d MMM  HH:mm"). The lock screen shows the date and the time apart:
// for a custom format, its date letters (d M y) and its time letters
// (H h m s AP t) each with what's between them.
Singleton {
    id: root
    readonly property var mb: Settings.menubar
    readonly property string custom: String(BarItems.opt("clock", "format") || "").trim()
    readonly property string dateStyle: BarItems.opt("clock", "dateStyle") || "short"
    readonly property bool h24: !!mb.clock24h
    readonly property bool seconds: custom ? /s/.test(stripQuoted(custom)) : !!mb.showSeconds
    readonly property bool showZone: !!mb.showTimeZone
    readonly property bool dayFirst: { const f = Qt.locale().dateFormat(Locale.ShortFormat); return f.indexOf("d") < f.indexOf("M"); }

    function stripQuoted(f) { return f.replace(/'[^']*'/g, ""); }

    // The date the switches make ("Fri Nov 20", "Friday, November 20",
    // "Fri 2026-11-20"...), "" when both weekday and date are off.
    function dateText(d) {
        const parts = [];
        if (mb.showWeekday) parts.push(Qt.formatDate(d, dateStyle === "long" ? (mb.showDate ? "dddd," : "dddd") : "ddd"));
        if (mb.showDate) parts.push(dateStyle === "numeric" ? Qt.formatDate(d, Qt.locale().dateFormat(Locale.ShortFormat))
                                  : dateStyle === "iso" ? Qt.formatDate(d, "yyyy-MM-dd")
                                  : Qt.formatDate(d, dateStyle === "long" ? (dayFirst ? "d MMMM" : "MMMM d") : (dayFirst ? "d MMM" : "MMM d")));
        return parts.join(" ");
    }
    // The time ("13:05", "1:05 PM", with seconds or the zone as set).
    // `ampm` false leaves AM/PM off (the lock screen's big clock).
    function timeText(d, ampm) {
        const f = h24 ? (mb.showSeconds ? "HH:mm:ss" : "HH:mm")
                      : (mb.showSeconds ? "h:mm:ss" : "h:mm") + (ampm === false ? "" : " AP");
        return Qt.formatTime(d, f) + (showZone ? " " + zone(d) : "");
    }
    // The time zone's abbreviation ("PST"), or its offset where it has none.
    function zone(d) { return Qt.formatDateTime(d, "t"); }

    // The menu bar's one line: "Fri Nov 20  13:05".
    function line(d) {
        if (custom) return Qt.formatDateTime(d, custom);
        const date = dateText(d);
        return (date ? date + "  " : "") + timeText(d);
    }

    // A custom format split into its date part and its time part.
    function part(f, keep) {
        // Tokens: 'quoted', runs of one letter, anything else.
        const toks = f.match(/'[^']*'|AP|ap|([A-Za-z])\1*|[^A-Za-z']+/g) || [];
        const isDate = t => /^[dMy]/.test(t);
        const isTime = t => /^([Hhmsz]|AP|ap|A|a|t)/.test(t) && t[0] !== "'";
        const mine = keep === "date" ? isDate : isTime;
        const idx = toks.map((t, i) => mine(t) ? i : -1).filter(i => i >= 0);
        if (!idx.length) return "";
        // From the first of its letters to the last, without the other's.
        const other = keep === "date" ? isTime : isDate;
        return toks.slice(idx[0], idx[idx.length - 1] + 1).filter(t => !other(t)).join("")
            .replace(/\s{3,}/g, "  ").replace(/^[\s,:\-\/.]+|[\s,:\-\/.]+$/g, "");
    }
    // The lock screen's date line.
    function lockDate(d) { return custom ? Qt.formatDateTime(d, part(custom, "date")) : dateText(d); }
    // The lock screen's big clock (no AM/PM: macOS's doesn't have one).
    function lockTime(d, h24Override) {
        if (custom) {
            const f = part(custom, "time").replace(/\s*(AP|ap|A|a)\b/g, "");
            return Qt.formatTime(d, f || (h24 ? "HH:mm" : "h:mm"));
        }
        const f = (h24Override !== undefined ? h24Override : h24) ? (mb.showSeconds ? "HH:mm:ss" : "HH:mm")
                                                                   : (mb.showSeconds ? "h:mm:ss" : "h:mm");
        return Qt.formatTime(d, f);
    }
}
