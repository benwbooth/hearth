import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts
import "../../widgets"
import "../../services"
import "../.."

// Weather (Open-Meteo): condition icon and temperature in the bar; the
// popup has current details, the next 12 hours and 7 days, a units toggle
// and a place search to set the location.
Indicator {
    id: root
    // Monochrome menu bar: Breeze's symbolic weather glyphs, not silhouettes.
    icon: Weather.icon + (root.menuBarItem && root.monochrome ? "-symbolic" : "")
    text: Weather.current ? Math.round(Weather.current.temp) + "°" : ""
    tooltip: !Weather.hasLocation ? "Weather: set location"
           : Weather.current ? `${Weather.locationName}: ${Math.round(Weather.current.temp)}${Weather.tempUnit}, ${Weather.current.text}`
           : Weather.error ? "Weather unavailable" : "Weather loading…"
    tooltipSub: Weather.current
        ? `High ${Math.round(Weather.current.high)}° · Low ${Math.round(Weather.current.low)}°`
        : Weather.error

    // Denser frosted glass so bright/colorful windows behind the forecast
    // stay a soft ambient glow instead of fighting the numbers and labels.
    popup.tint: Theme.glassColor(
        Theme.dark ? Qt.rgba(0.11, 0.12, 0.14, 1) : Qt.rgba(0.97, 0.975, 0.985, 1),
        Theme.dark ? 0.80 : 0.86)
    popup.realGlassTint: 0.92
    popup.glassParams: ({ blur_radius: 36, saturation: 1.1 })
    popup.padding: 14

    function deg(t) { return Math.round(t) + "°"; }
    function dayName(iso, i) {
        if (i === 0) return "Today";
        const p = iso.split("-");
        return Qt.formatDate(new Date(+p[0], +p[1] - 1, +p[2]), "ddd");
    }
    function clock(iso) { return iso.length >= 16 ? iso.substring(11, 16) : ""; }

    popupContent: ColumnLayout {
        id: pop
        // Search mode until a location is set, or while changing it.
        property bool searching: !Weather.hasLocation
        // High-contrast surface palette over translucent glass. Precipitation
        // uses a dedicated sky/rain blue instead of Theme.accent (dark accents
        // like indigo #5e5ce6 are nearly illegible on dark glass).
        readonly property color fgSecondary: Theme.dark ? "#d2d8e0" : "#444c56"
        readonly property color fgSubtle: Theme.dark ? "#adb6c2" : "#5c6670"
        readonly property color precipColor: Theme.dark ? "#64d2ff" : "#0055b8"
        readonly property color cardBg: Theme.dark ? Qt.rgba(0, 0, 0, 0.28) : Qt.rgba(0, 0, 0, 0.045)
        readonly property color cardBorder: Theme.dark ? Qt.rgba(1, 1, 1, 0.09) : Qt.rgba(0, 0, 0, 0.08)
        readonly property color rowDivider: Theme.dark ? Qt.rgba(1, 1, 1, 0.07) : Qt.rgba(0, 0, 0, 0.07)
        spacing: 10

        // --- Header: place, units, change location ---
        RowLayout {
            Layout.fillWidth: true
            Layout.minimumWidth: 500
            spacing: 4
            Label {
                id: headerTitle
                Layout.fillWidth: true
                text: Weather.hasLocation
                    ? Weather.location.name + (Weather.location.admin1 ? ", " + Weather.location.admin1 : "")
                      + (Weather.location.country ? ", " + Weather.location.country : "")
                    : "Weather"
                font.pointSize: Theme.fontSize + 0.5
                font.weight: Font.DemiBold
                HoverHandler { id: headerHover }
                Tooltip {
                    anchorItem: headerTitle
                    text: headerTitle.text
                    hovered: headerHover.hovered && headerTitle.truncated
                }
            }
            BarButton {
                implicitHeight: 28
                text: Weather.imperial ? "°F" : "°C"
                tooltip: Weather.imperial ? "Switch to metric" : "Switch to °F / mph"
                onClicked: Weather.setImperial(!Weather.imperial)
            }
            BarButton {
                implicitHeight: 28
                visible: Weather.hasLocation
                icon: pop.searching ? "go-previous" : "find-location"
                iconFallback: "edit-find"
                tooltip: pop.searching ? "Back" : "Change location"
                onClicked: pop.searching = !pop.searching
            }
            BarButton {
                implicitHeight: 28
                visible: Weather.hasLocation && !pop.searching
                icon: "view-refresh"
                tooltip: "Refresh"
                onClicked: Weather.refresh()
            }
        }

        // --- Location search ---
        ColumnLayout {
            id: search
            Layout.fillWidth: true
            visible: pop.searching
            spacing: 6
            property var results: []
            property string status: Weather.hasLocation ? "" : "Search for your town or city to show the weather."

            function run() {
                search.status = "Searching…";
                Weather.search(field.text, (res, err) => {
                    search.results = res;
                    search.status = err ? err : res.length === 0 ? "No places found." : "";
                });
            }

            TextField {
                id: field
                Layout.fillWidth: true
                placeholderText: "Place name"
                renderType: Text.NativeRendering
                font.family: Theme.fontFamily
                font.pointSize: Theme.fontSize
                color: Theme.fg
                placeholderTextColor: pop.fgSubtle
                selectByMouse: true
                leftPadding: 8
                background: Rectangle {
                    implicitHeight: 30
                    radius: Theme.radius
                    color: Theme.bg
                    border.color: field.activeFocus ? Theme.accent : Theme.border
                }
                onAccepted: search.run()
                onTextChanged: searchDebounce.restart()
                // Focus once the popup surface is up and has the keyboard.
                Timer {
                    running: pop.searching
                    interval: 150
                    onTriggered: field.forceActiveFocus()
                }
                Connections {
                    target: pop
                    function onSearchingChanged() { if (pop.searching) field.forceActiveFocus(); }
                }
                Keys.onEscapePressed: root.popup.close()
            }
            Timer {
                id: searchDebounce
                interval: 400
                onTriggered: if (field.text.trim().length >= 2) search.run()
            }
            Label {
                Layout.fillWidth: true
                visible: search.status !== ""
                text: search.status
                color: pop.fgSecondary
                wrapMode: Text.Wrap
            }
            Repeater {
                model: search.results
                delegate: MenuItem {
                    required property var modelData
                    Layout.fillWidth: true
                    icon: "mark-location"
                    text: modelData.name + (modelData.admin1 ? ", " + modelData.admin1 : "")
                          + (modelData.country ? ", " + modelData.country : "")
                    onTriggered: {
                        Weather.setLocation(modelData);
                        pop.searching = false;
                    }
                }
            }
        }

        // --- Current conditions ---
        Label {
            visible: !pop.searching && !Weather.current
            text: Weather.error ? "Couldn't load the weather: " + Weather.error : "Loading…"
            color: Weather.error ? Theme.warn : pop.fgSecondary
        }

        RowLayout {
            Layout.fillWidth: true
            visible: !pop.searching && Weather.current !== null
            spacing: 14
            Icon {
                implicitSize: 64
                name: Weather.current ? Weather.current.icon : ""
            }
            ColumnLayout {
                spacing: 2
                Label {
                    text: Weather.current ? root.deg(Weather.current.temp) : ""
                    font.pointSize: 28
                    font.weight: Font.Medium
                }
                Label {
                    text: Weather.current ? Weather.current.text : ""
                    color: pop.fgSecondary
                    font.pointSize: Theme.fontSize + 0.5
                    font.weight: Font.Medium
                }
            }
            Item { Layout.fillWidth: true }
            Column {
                spacing: 3
                Repeater {
                    model: Weather.current ? [
                        ["Feels like", root.deg(Weather.current.feels)],
                        ["High / low", root.deg(Weather.current.high) + " / " + root.deg(Weather.current.low)],
                        ["Humidity", Math.round(Weather.current.humidity) + "%"],
                        ["Wind", Math.round(Weather.current.wind) + " " + Weather.windUnit + " " + Weather.current.windDir],
                        ["Sunrise / set", Weather.daily.length > 0 ? root.clock(Weather.daily[0].sunrise) + " / " + root.clock(Weather.daily[0].sunset) : ""]
                    ] : []
                    delegate: Row {
                        required property var modelData
                        spacing: 10
                        Label {
                            width: 86
                            text: modelData[0]
                            color: pop.fgSecondary
                            font.pointSize: Theme.smallFontSize + 0.5
                        }
                        Label {
                            text: modelData[1]
                            font.pointSize: Theme.smallFontSize + 0.5
                            font.weight: Font.Medium
                        }
                    }
                }
            }
        }

        // --- Next 12 hours ---
        Rectangle {
            Layout.fillWidth: true
            implicitHeight: hours.implicitHeight + 16
            visible: !pop.searching && Weather.hourly.length > 0
            radius: 10
            color: pop.cardBg
            border.width: 1
            border.color: pop.cardBorder

            Row {
                id: hours
                anchors { left: parent.left; right: parent.right; top: parent.top; leftMargin: 6; rightMargin: 6; topMargin: 8 }
                Repeater {
                    model: Weather.hourly.slice(0, 12)
                    delegate: Column {
                        required property var modelData
                        required property int index
                        width: hours.width / 12
                        spacing: 3
                        Label {
                            anchors.horizontalCenter: parent.horizontalCenter
                            text: index === 0 ? "Now" : root.clock(modelData.time).substring(0, 2)
                            color: index === 0 ? Theme.fg : pop.fgSecondary
                            font.pointSize: Theme.smallFontSize
                            font.weight: index === 0 ? Font.DemiBold : Font.Normal
                        }
                        Icon {
                            anchors.horizontalCenter: parent.horizontalCenter
                            implicitSize: 22
                            name: modelData.icon
                        }
                        Label {
                            anchors.horizontalCenter: parent.horizontalCenter
                            text: root.deg(modelData.temp)
                            font.pointSize: Theme.smallFontSize + 0.5
                            font.weight: Font.Medium
                        }
                        Label {
                            anchors.horizontalCenter: parent.horizontalCenter
                            text: modelData.pop > 0 ? modelData.pop + "%" : " "
                            color: pop.precipColor
                            font.pointSize: Theme.smallFontSize
                            font.weight: Font.DemiBold
                        }
                    }
                }
            }
        }

        // --- 7 days ---
        Rectangle {
            Layout.fillWidth: true
            implicitHeight: dailyCol.implicitHeight + 12
            visible: !pop.searching && Weather.daily.length > 0
            radius: 10
            color: pop.cardBg
            border.width: 1
            border.color: pop.cardBorder

            ColumnLayout {
                id: dailyCol
                anchors { left: parent.left; right: parent.right; top: parent.top; leftMargin: 10; rightMargin: 10; topMargin: 6 }
                spacing: 0
                Repeater {
                    model: Weather.daily
                    delegate: ColumnLayout {
                        id: dayRow
                        required property var modelData
                        required property int index
                        Layout.fillWidth: true
                        spacing: 0
                        Rectangle {
                            Layout.fillWidth: true
                            Layout.preferredHeight: 1
                            visible: dayRow.index > 0
                            color: pop.rowDivider
                        }
                        RowLayout {
                            Layout.fillWidth: true
                            Layout.topMargin: 4
                            Layout.bottomMargin: 4
                            spacing: 10
                            Label {
                                Layout.preferredWidth: 52
                                text: root.dayName(dayRow.modelData.date, dayRow.index)
                                font.weight: dayRow.index === 0 ? Font.DemiBold : Font.Medium
                            }
                            Icon {
                                implicitSize: 22
                                name: dayRow.modelData.icon
                            }
                            Label {
                                id: condLabel
                                Layout.fillWidth: true
                                text: dayRow.modelData.text
                                color: pop.fgSecondary
                                HoverHandler { id: condHover }
                                Tooltip {
                                    anchorItem: condLabel
                                    text: condLabel.text
                                    hovered: condHover.hovered && condLabel.truncated
                                }
                            }
                            Label {
                                Layout.preferredWidth: 44
                                horizontalAlignment: Text.AlignRight
                                text: dayRow.modelData.pop > 0 ? dayRow.modelData.pop + "%" : ""
                                color: pop.precipColor
                                font.pointSize: Theme.smallFontSize + 0.5
                                font.weight: Font.DemiBold
                            }
                            Label {
                                Layout.preferredWidth: 38
                                horizontalAlignment: Text.AlignRight
                                text: root.deg(dayRow.modelData.min)
                                color: pop.fgSecondary
                            }
                            Label {
                                Layout.preferredWidth: 38
                                horizontalAlignment: Text.AlignRight
                                text: root.deg(dayRow.modelData.max)
                                font.weight: Font.DemiBold
                            }
                        }
                    }
                }
            }
        }

        Label {
            Layout.fillWidth: true
            visible: !pop.searching && Weather.current !== null
            text: "Open-Meteo · updated " + Qt.formatTime(Weather.updated, "HH:mm")
                  + (Weather.error ? " · " + Weather.error : "")
            color: pop.fgSubtle
            font.pointSize: Theme.smallFontSize
            horizontalAlignment: Text.AlignRight
        }
    }
}
