import QtQuick
import ".."

// A macOS-style push button for windows (Settings, dialogs). `primary`
// fills it with the accent colour (the default action). `tooltip` shows on
// hover.
MouseArea {
    id: root
    property string text
    property string tooltip: ""
    property bool primary: false
    property bool destructive: false
    implicitWidth: Math.max(72, lbl.implicitWidth + 28)
    implicitHeight: 28
    hoverEnabled: true
    cursorShape: Qt.PointingHandCursor
    opacity: enabled ? 1 : 0.4
    Rectangle {
        anchors.fill: parent
        radius: Theme.radius
        color: root.primary ? (root.pressed ? Qt.darker(Theme.accent, 1.2) : root.containsMouse ? Qt.lighter(Theme.accent, 1.15) : Theme.accent)
             : root.pressed ? Theme.buttonPressed : root.containsMouse ? Theme.buttonHover : Theme.buttonBg
        border.color: root.primary ? "transparent" : (root.containsMouse ? Theme.buttonHoverBorder : Theme.border)
        Behavior on color { ColorAnimation { duration: 90 } }
        Behavior on border.color { ColorAnimation { duration: 90 } }
    }
    Label {
        id: lbl
        anchors.centerIn: parent
        text: root.text
        color: root.primary ? Theme.accentText : root.destructive ? Theme.bad : Theme.fg
    }
    Tooltip {
        anchorItem: root
        text: root.tooltip
        hovered: root.containsMouse && !root.pressed
    }
}
