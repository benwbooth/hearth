import QtQuick
import QtQuick.Layouts
import Quickshell
import Quickshell.Io
import "../../widgets"
import "../../services"
import "../.."

// Settings > Date & Time: the time zone (systemd-timedated, through
// timedatectl: polkit asks for an administrator's password or finger), and
// how the clock writes the time (services/ClockFormat.qml: the menu bar and
// the lock screen). The zone can only change when the system configuration
// leaves it to timedated (hearth.nixosModules.datetime).
ColumnLayout {
    id: pane
    spacing: 14

    readonly property var mb: Settings.menubar
    function setMb(key, v) { Settings.set("menubar." + key, v); }

    property string zone: ""
    property var zones: []
    property string zoneError: ""
    property bool changing: false
    property string filter: ""
    readonly property var matches: {
        const f = filter.trim().toLowerCase().replace(/\s+/g, "_");
        if (!f) return [];
        return zones.filter(z => z.toLowerCase().indexOf(f) >= 0).slice(0, 8);
    }
    // "America/Los_Angeles" -> "Los Angeles (America)".
    function nice(z) {
        const p = z.split("/");
        return p.length > 1 ? p[p.length - 1].replace(/_/g, " ") + " (" + p.slice(0, -1).join(" / ").replace(/_/g, " ") + ")" : z;
    }

    Process {
        id: readZone
        running: true
        command: ["hearth-sys", "timezone"]
        stdout: StdioCollector { onStreamFinished: pane.zone = text.trim() }
    }
    Process {
        id: listZones
        running: true
        command: ["hearth-sys", "timezones"]
        stdout: StdioCollector { onStreamFinished: pane.zones = text.split("\n").filter(z => z) }
    }
    Process {
        id: setZone
        property string want: ""
        command: ["hearth-sys", "set-timezone", want]
        stderr: StdioCollector { id: setErr }
        onExited: code => {
            pane.changing = false;
            if (code === 0) {
                pane.zoneError = "";
                pane.filter = "";
                search.text = "";
            } else {
                const e = setErr.text.trim();
                pane.zoneError = /not supported|NixOS|read-only/i.test(e)
                    ? "The system configuration fixes the time zone (time.timeZone). Turn on hearth.dateTime instead (hearth's nixosModules.datetime), rebuild, and it can change here."
                    : e || "The time zone didn't change.";
            }
            readZone.running = true;
        }
    }
    function choose(z) {
        if (changing || !z) return;
        changing = true;
        zoneError = "";
        setZone.want = z;
        setZone.running = true;
    }

    Label {
        Layout.fillWidth: true
        text: "The time zone, and how the menu bar and the lock screen show the date and time."
        color: Theme.fgDim
        wrapMode: Text.Wrap
        elide: Text.ElideNone
    }

    SettingsGroup {
        SettingsRow {
            label: "Time zone"
            note: (pane.zone ? "Now: " + pane.nice(pane.zone) + " · " + ClockFormat.zone(new Date()) + ". " : "")
                + "Type a city or region below and pick it. Changing it asks for an administrator's password or fingerprint."
            Label { text: pane.changing ? "Changing…" : pane.zone; color: Theme.fgDim }
        }
        Item {
            width: parent ? parent.width : 400
            implicitHeight: zoneCol.implicitHeight + 16
            Column {
                id: zoneCol
                x: 12
                y: 4
                width: parent.width - 24
                spacing: 2
                TextBox {
                    id: search
                    width: parent.width
                    placeholder: "Search time zones (Paris, Tokyo, New York…)"
                    onTextChanged: pane.filter = text
                    onAccepted: if (pane.matches.length) pane.choose(pane.matches[0])
                }
                Repeater {
                    model: pane.matches
                    delegate: MouseArea {
                        id: zr
                        required property string modelData
                        width: zoneCol.width
                        height: 28
                        hoverEnabled: true
                        cursorShape: Qt.PointingHandCursor
                        onClicked: pane.choose(modelData)
                        Rectangle { anchors.fill: parent; radius: Theme.radius; color: zr.containsMouse ? Theme.hover : "transparent" }
                        Label {
                            x: 8
                            anchors.verticalCenter: parent.verticalCenter
                            text: pane.nice(zr.modelData)
                            font.weight: zr.modelData === pane.zone ? Font.Bold : Font.Normal
                        }
                        Label {
                            anchors.right: parent.right
                            anchors.rightMargin: 8
                            anchors.verticalCenter: parent.verticalCenter
                            text: zr.modelData
                            color: Theme.fgDim
                        }
                    }
                }
                Label {
                    visible: pane.filter.trim() !== "" && pane.matches.length === 0 && pane.zones.length > 0
                    text: "No time zone matches."
                    color: Theme.fgDim
                }
                Label {
                    visible: pane.zoneError !== ""
                    width: parent.width
                    text: pane.zoneError
                    color: "#e0453a"
                    wrapMode: Text.Wrap
                    elide: Text.ElideNone
                }
            }
        }
        SettingsDivider {}
        SettingsRow {
            label: "Show the time zone"
            note: "Its abbreviation after the time in the menu bar (13:05 PST), and under the date on the lock screen."
            Toggle { checked: !!pane.mb.showTimeZone; onToggled: c => pane.setMb("showTimeZone", c) }
        }
    }

    SettingsGroup {
        SettingsRow {
            label: "24-hour time"
            note: "13:00 instead of 1:00 PM, in the menu bar and on the lock screen."
            Toggle { checked: !!pane.mb.clock24h; onToggled: c => pane.setMb("clock24h", c) }
        }
        SettingsDivider {}
        SettingsRow {
            label: "Date format"
            note: "Short: Fri Nov 20. Long: Friday, November 20. Numeric: your region's short date. ISO 8601: 2026-11-20."
            Segmented {
                options: [{ value: "short", label: "Short" }, { value: "long", label: "Long" }, { value: "numeric", label: "Numeric" }, { value: "iso", label: "ISO" }]
                value: BarItems.opt("clock", "dateStyle") || "short"
                onPicked: v => BarItems.setOpt("clock", "dateStyle", v)
            }
        }
        SettingsDivider {}
        SettingsRow {
            label: "Show seconds"
            Toggle { checked: !!pane.mb.showSeconds; onToggled: c => pane.setMb("showSeconds", c) }
        }
        SettingsDivider {}
        SettingsRow {
            label: "More clock options"
            note: "The day of the week, your own format (yyyy-MM-dd HH:mm…), the calendar: Menu Bar > Clock. Now: " + ClockFormat.line(new Date())
            PushButton { text: "Clock Options…"; onClicked: BarItems.openSettings("clock") }
        }
    }
}
