import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts
import Quickshell
import "../../widgets"
import "../../services"
import "../.."

// Upcoming (Matinee): every new episode, movie release and sports event on
// the way, in a drop-down with Day, Week and Month views. Each row has the
// poster, the title, the episode (S02E05 · Name) or the league's event and
// the time; clicking one opens it in the Matinee app. Shows once the Matinee
// app has signed in on this computer (services/Matinee.qml).
Indicator {
    id: root
    shown: Matinee.connected
    // Matinee's film strip (assets/matinee.svg, one colour like the bar's
    // other icons), so it reads as Matinee rather than a calendar.
    icon: Quickshell.shellDir + "/assets/matinee.svg"
    iconFallback: "matinee"
    tooltip: Matinee.error ? "Upcoming: " + Matinee.error
        : Matinee.leftToday.length === 0 ? "Upcoming: nothing more on today"
        : "Upcoming: " + (Matinee.leftToday.length === 1 ? "1 thing" : Matinee.leftToday.length + " things") + " on today"
    tooltipSub: Matinee.leftToday.length
        ? "Next: " + Matinee.leftToday[0].title + (Matinee.leftToday[0].all_day ? "" : " at " + root.timeOf(Matinee.leftToday[0]))
        : "Click for the week's new episodes, movies and sports"

    function timeOf(e) { return e.all_day ? "All day" : Qt.formatTime(new Date(e.start), ClockFormat.h24 ? "HH:mm" : "h:mm AP"); }
    function dayLabel(d, long) {
        const t = Matinee.iso(Matinee.now);
        const date = new Date(d + "T12:00:00");
        const rest = Qt.formatDate(date, long ? "d MMMM" : "d MMM");
        if (d === t) return "Today" + (long ? ", " + rest : "");
        if (d === Matinee.iso(Matinee.addDays(Matinee.now, 1))) return "Tomorrow" + (long ? ", " + rest : "");
        if (d === Matinee.iso(Matinee.addDays(Matinee.now, -1))) return "Yesterday" + (long ? ", " + rest : "");
        return Qt.formatDate(date, "dddd") + ", " + rest;
    }
    function stateColor(s, live) {
        return live ? Theme.bad : s === "downloaded" ? Theme.good : s === "missing" ? Theme.warn : s === "airing" ? Theme.accent : Theme.fgDim;
    }
    function stateText(s, live) {
        return live ? "Live now" : ({ downloaded: "Ready", missing: "Missing", upcoming: "Coming", airing: "On air", unmonitored: "Not followed" })[s] || s;
    }
    // Posters small: TMDB's 185 px size and TheTVDB's thumbnails (the feed
    // has the originals, up to a few MB each).
    function thumb(u) {
        if (!u) return "";
        if (u.indexOf("image.tmdb.org/t/p/") >= 0) return u.replace(/\/t\/p\/[^/]+\//, "/t/p/w185/");
        if (u.indexOf("artworks.thetvdb.com/banners/") >= 0 && !/_t\.(jpg|png)$/.test(u)) return u.replace(/\.(jpg|png)$/, "_t.$1");
        return u;
    }
    function kindIcon(k) {
        return ({ episode: "video-television", cinema: "video-x-generic", digital: "video-x-generic", physical: "media-optical", sports: "trophy" })[k] || "view-calendar";
    }
    function kindText(k) {
        return ({ episode: "New episode", cinema: "Movie in cinemas", digital: "Movie out to stream or buy", physical: "Movie out on disc", sports: "Sports event" })[k] || "";
    }

    popupContent: ColumnLayout {
        id: pop
        spacing: 8
        // The view and the day picked (Week runs seven days from it; Month
        // shows its month with it selected).
        readonly property string mode: Matinee.view
        readonly property date anchor: Matinee.pick
        readonly property var range: mode === "month"
            ? { from: weekStart(new Date(anchor.getFullYear(), anchor.getMonth(), 1)), days: 42 }
            : { from: Matinee.day0(anchor), days: mode === "day" ? 1 : 7 }
        function weekStart(d) { const x = Matinee.day0(d); x.setDate(x.getDate() - ((x.getDay() + 6) % 7)); return x; }
        onRangeChanged: Matinee.ensure(range.from, range.days)
        Component.onCompleted: { Matinee.pick = Matinee.now; Matinee.ensure(range.from, range.days); Matinee.refresh(); }
        function step(dir) {
            if (mode === "day") Matinee.pick = Matinee.addDays(anchor, dir);
            else if (mode === "week") Matinee.pick = Matinee.addDays(anchor, 7 * dir);
            else Matinee.pick = new Date(anchor.getFullYear(), anchor.getMonth() + dir, Math.min(anchor.getDate(), 28));
        }
        readonly property string heading: mode === "day" ? root.dayLabel(Matinee.iso(anchor), true)
            : mode === "week" ? Qt.formatDate(range.from, "d MMM") + " – " + Qt.formatDate(Matinee.addDays(range.from, 6), "d MMM yyyy")
            : Qt.formatDate(anchor, "MMMM yyyy")
        // The week's days that have something on.
        readonly property var weekDays: {
            const out = [];
            if (mode !== "week") return out;
            const evs = Matinee.events; // (dependency)
            for (let i = 0; i < 7; i++) {
                const d = Matinee.iso(Matinee.addDays(range.from, i));
                const items = Matinee.on(d);
                if (items.length) out.push({ day: d, items: items });
            }
            return out;
        }
        readonly property var dayItems: { const evs = Matinee.events; return mode === "week" ? [] : Matinee.on(Matinee.iso(anchor)); }
        readonly property bool loaded: Matinee.from !== "" && Matinee.from <= Matinee.iso(range.from) && Matinee.iso(Matinee.addDays(range.from, range.days)) <= Matinee.to

        // --- header: the view, back/today/on ---
        RowLayout {
            Layout.fillWidth: true
            Layout.minimumWidth: 440
            spacing: 4
            Segmented {
                options: [{ value: "day", label: "Day" }, { value: "week", label: "Week" }, { value: "month", label: "Month" }]
                value: pop.mode
                onPicked: v => Matinee.view = v
                Tooltip { anchorItem: parent; text: "Day: one day. Week: seven days from the day picked. Month: the month, pick a day to list it."; hovered: segHover.hovered }
                HoverHandler { id: segHover }
            }
            Item { Layout.fillWidth: true }
            BarButton {
                implicitHeight: 26
                icon: "go-previous"
                tooltip: pop.mode === "month" ? "The month before" : pop.mode === "week" ? "The week before" : "The day before"
                onClicked: pop.step(-1)
            }
            BarButton {
                implicitHeight: 26
                text: "Today"
                tooltip: "Back to today"
                onClicked: Matinee.pick = Matinee.now
            }
            BarButton {
                implicitHeight: 26
                icon: "go-next"
                tooltip: pop.mode === "month" ? "The next month" : pop.mode === "week" ? "The next week" : "The next day"
                onClicked: pop.step(1)
            }
        }
        Label {
            Layout.fillWidth: true
            text: pop.heading
            font.weight: Font.DemiBold
            font.pointSize: Theme.fontSize + 1
        }

        // --- month grid: a dot per event, coloured by state ---
        GridLayout {
            id: grid
            visible: pop.mode === "month"
            Layout.fillWidth: true
            columns: 7
            rowSpacing: 0
            columnSpacing: 0
            Repeater {
                model: ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]
                Label {
                    required property var modelData
                    Layout.fillWidth: true
                    Layout.preferredWidth: 1
                    horizontalAlignment: Text.AlignHCenter
                    text: modelData
                    color: Theme.fgDim
                    font.pointSize: Theme.smallFontSize
                }
            }
            Repeater {
                model: pop.mode === "month" ? 42 : 0
                delegate: MouseArea {
                    id: cell
                    required property int index
                    readonly property date day: Matinee.addDays(pop.range.from, index)
                    readonly property string key: Matinee.iso(day)
                    readonly property bool inMonth: day.getMonth() === pop.anchor.getMonth()
                    readonly property bool today: key === Matinee.iso(Matinee.now)
                    readonly property bool picked: key === Matinee.iso(pop.anchor)
                    readonly property var evs: { const e = Matinee.events; return Matinee.on(key); }
                    Layout.fillWidth: true
                    Layout.preferredWidth: 1
                    Layout.preferredHeight: 38
                    hoverEnabled: true
                    cursorShape: Qt.PointingHandCursor
                    onClicked: Matinee.pick = day
                    onDoubleClicked: { Matinee.pick = day; Matinee.view = "day"; }
                    Rectangle {
                        anchors.fill: parent
                        anchors.margins: 2
                        radius: Theme.radius
                        color: cell.picked ? Theme.selected : cell.containsMouse ? Theme.hover : "transparent"
                        border.width: cell.today ? 1 : 0
                        border.color: Theme.accent
                    }
                    Label {
                        anchors.horizontalCenter: parent.horizontalCenter
                        y: 5
                        text: cell.day.getDate()
                        font.weight: cell.today || cell.picked ? Font.DemiBold : Font.Normal
                        color: cell.today ? Theme.accent : cell.inMonth ? Theme.fg : Theme.fgDim
                        opacity: cell.inMonth ? 1 : 0.6
                    }
                    Row {
                        anchors.horizontalCenter: parent.horizontalCenter
                        anchors.bottom: parent.bottom
                        anchors.bottomMargin: 6
                        spacing: 3
                        Repeater {
                            model: cell.evs.slice(0, 4)
                            Rectangle { required property var modelData; width: 5; height: 5; radius: 2.5; color: root.stateColor(modelData.status, modelData.live) }
                        }
                    }
                    Tooltip {
                        anchorItem: cell
                        hovered: cell.containsMouse
                        text: root.dayLabel(cell.key, true)
                        subtext: cell.evs.length === 0 ? "Nothing on" : cell.evs.length === 1 ? cell.evs[0].title : cell.evs.length + " things on: click to list them, double-click for the Day view"
                    }
                }
            }
        }
        Rectangle {
            Layout.fillWidth: true
            Layout.preferredHeight: 1
            visible: pop.mode === "month"
            color: Theme.border
        }
        Label {
            visible: pop.mode === "month"
            text: root.dayLabel(Matinee.iso(pop.anchor), true)
            color: Theme.fgDim
            font.weight: Font.DemiBold
            font.pointSize: Theme.smallFontSize
        }

        // --- the list ---
        Item {
            Layout.fillWidth: true
            Layout.preferredHeight: pop.mode === "month" ? 190 : 430
            ListView {
                id: list
                anchors.fill: parent
                clip: true
                spacing: 2
                boundsBehavior: Flickable.StopAtBounds
                model: pop.mode === "week" ? pop.weekDays : [{ day: "", items: pop.dayItems }]
                delegate: Column {
                    required property var modelData
                    width: list.width
                    spacing: 2
                    Label {
                        visible: pop.mode === "week"
                        topPadding: 4
                        leftPadding: 6
                        text: root.dayLabel(modelData.day, false)
                        color: modelData.day === Matinee.iso(Matinee.now) ? Theme.accent : Theme.fgDim
                        font.weight: Font.DemiBold
                        font.pointSize: Theme.smallFontSize
                    }
                    Repeater {
                        model: modelData.items
                        delegate: EventRow { required property var modelData; ev: modelData; width: list.width }
                    }
                }
                ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }
            }
            Label {
                anchors.centerIn: parent
                width: parent.width - 40
                horizontalAlignment: Text.AlignHCenter
                wrapMode: Text.Wrap
                visible: Matinee.error !== "" || (pop.loaded && (pop.mode === "week" ? pop.weekDays.length === 0 : pop.dayItems.length === 0))
                text: Matinee.error !== "" ? Matinee.error
                    : pop.mode === "week" ? "Nothing on these seven days." : "Nothing on this day."
                color: Matinee.error !== "" ? Theme.warn : Theme.fgDim
            }
            Label {
                anchors.centerIn: parent
                visible: !pop.loaded && Matinee.error === ""
                text: "Loading…"
                color: Theme.fgDim
            }
        }

        // --- bottom: what the colours mean, the app ---
        Rectangle { Layout.fillWidth: true; Layout.preferredHeight: 1; color: Theme.border }
        RowLayout {
            Layout.fillWidth: true
            spacing: 10
            Repeater {
                model: [["downloaded", "Ready", "Downloaded: ready to play"], ["missing", "Missing", "Out already, not downloaded yet"],
                        ["upcoming", "Coming", "Not out yet"]]
                Row {
                    id: legend
                    required property var modelData
                    spacing: 4
                    Rectangle { width: 7; height: 7; radius: 3.5; color: root.stateColor(legend.modelData[0], false); anchors.verticalCenter: parent.verticalCenter }
                    Label { text: legend.modelData[1]; color: Theme.fgDim; font.pointSize: Theme.smallFontSize }
                    HoverHandler { id: legendHover }
                    Tooltip { anchorItem: legend; text: legend.modelData[2]; hovered: legendHover.hovered }
                }
            }
            Item { Layout.fillWidth: true }
            BarButton {
                implicitHeight: 26
                icon: "view-refresh"
                tooltip: "Check again" + (Matinee.updated.getTime() ? " (last " + Qt.formatTime(Matinee.updated, ClockFormat.h24 ? "HH:mm" : "h:mm AP") + ")" : "")
                onClicked: Matinee.refresh()
            }
            BarButton {
                implicitHeight: 26
                text: "Open Matinee"
                tooltip: "Open the Matinee app"
                onClicked: { root.popup.close(); Matinee.openApp(); }
            }
        }
    }

    // One event: poster (or what kind it is), title, episode or event, time, state.
    component EventRow: MouseArea {
        id: row
        property var ev: ({})
        height: 56
        hoverEnabled: true
        cursorShape: Qt.PointingHandCursor
        onClicked: { root.popup.close(); Matinee.open(row.ev.title_id); }
        Rectangle {
            anchors.fill: parent
            radius: Theme.radius
            color: row.containsMouse ? Theme.hover : "transparent"
        }
        Rectangle {
            id: art
            x: 6
            anchors.verticalCenter: parent.verticalCenter
            width: 32
            height: 48
            radius: 3
            color: Theme.hover
            clip: true
            Image {
                id: poster
                anchors.fill: parent
                visible: status === Image.Ready
                source: root.thumb(row.ev.poster)
                sourceSize.width: 96
                fillMode: Image.PreserveAspectCrop
                asynchronous: true
                cache: true
            }
            Icon {
                anchors.centerIn: parent
                visible: !poster.visible
                implicitSize: 20
                name: root.kindIcon(row.ev.kind)
                fallback: "view-calendar"
            }
        }
        ColumnLayout {
            anchors.left: art.right
            anchors.leftMargin: 10
            anchors.right: when.left
            anchors.rightMargin: 8
            anchors.verticalCenter: parent.verticalCenter
            spacing: 1
            Label { Layout.fillWidth: true; text: row.ev.title || ""; font.weight: Font.DemiBold; elide: Text.ElideRight }
            Label { Layout.fillWidth: true; visible: text !== ""; text: row.ev.subtitle || ""; color: Theme.fgDim; font.pointSize: Theme.smallFontSize; elide: Text.ElideRight }
        }
        Column {
            id: when
            anchors.right: parent.right
            anchors.rightMargin: 8
            anchors.verticalCenter: parent.verticalCenter
            spacing: 2
            Label { anchors.right: parent.right; text: root.timeOf(row.ev); color: row.ev.all_day ? Theme.fgDim : Theme.fg; font.pointSize: Theme.smallFontSize }
            Row {
                anchors.right: parent.right
                spacing: 4
                Rectangle { width: 7; height: 7; radius: 3.5; color: root.stateColor(row.ev.status, row.ev.live); anchors.verticalCenter: parent.verticalCenter }
                Label { text: root.stateText(row.ev.status, row.ev.live); color: Theme.fgDim; font.pointSize: Theme.smallFontSize - 0.5 }
            }
        }
        Tooltip {
            anchorItem: row
            hovered: row.containsMouse
            text: (row.ev.title || "") + (row.ev.subtitle ? " · " + row.ev.subtitle : "")
            subtext: root.kindText(row.ev.kind) + " · " + root.dayLabel(Matinee.dayOf(row.ev), true) + (row.ev.all_day ? "" : " at " + root.timeOf(row.ev))
                + " · " + root.stateText(row.ev.status, row.ev.live) + ". Click to open it in Matinee."
        }
    }
}
