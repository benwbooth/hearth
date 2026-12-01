import QtQuick
import QtQuick.Layouts
import Quickshell
import "../../widgets"
import "../../services"
import "../.."

// The menu bar's docking control (services/Docking.qml), shown while docking
// is on: the camera's back/forward, the Desktop and "everything" buttons,
// saved views 1-9 (filled when saved: click to go, Save Here keeps the
// current one), and the tidy-up commands. Scroll on it to zoom.
Indicator {
    id: root
    shown: Docking.enabled
    // Blinks while the docking tutorial points at it (Docking.attention).
    property bool blink: false
    Timer {
        running: Docking.attention && !root.popup.open
        interval: 450
        repeat: true
        onTriggered: root.blink = !root.blink
        onRunningChanged: if (!running) root.blink = false
    }
    active: root.popup.open || root.blink
    icon: Docking.showingAll ? "zoom-fit-best" : Docking.zoomed ? "zoom-out" : "view-split-left-right"
    text: Docking.savedViews.length ? Docking.savedViews.join("") : ""
    tooltip: Docking.showingAll ? "Docking: showing everything" : Docking.zoomed ? "Docking: zoomed out" : "Docking"
    tooltipSub: "Back, forward, saved views and tidying up. Scroll to zoom the camera; right-click for Docking Settings"
    onScrolled: delta => { if (delta > 0) Docking.zoomIn(); else Docking.zoomOut(); }
    onRightClicked: Settings.openRequested("docking")

    readonly property var focused: Compositor.focusedWindow
    readonly property string focusedName: {
        const w = root.focused;
        if (!w || !w.appId) return "";
        const e = DesktopEntries.heuristicLookup ? DesktopEntries.heuristicLookup(w.appId) : null;
        return e ? e.name : w.appId;
    }

    // A round icon button for the popup's top row.
    component RoundButton: MouseArea {
        id: rb
        property string iconName
        property string tip
        property bool on: false
        implicitWidth: 34
        implicitHeight: 34
        hoverEnabled: true
        cursorShape: enabled ? Qt.PointingHandCursor : Qt.ArrowCursor
        opacity: enabled ? 1 : 0.35
        Rectangle {
            anchors.fill: parent
            radius: width / 2
            color: rb.on ? Theme.accent : rb.pressed ? Theme.pressed : rb.containsMouse ? Theme.hover : Theme.glassPill
        }
        Icon { anchors.centerIn: parent; implicitSize: 18; name: rb.iconName }
        Tooltip { anchorItem: rb; hovered: rb.containsMouse; text: rb.tip }
    }

    popupContent: ColumnLayout {
        spacing: 2
        Layout.preferredWidth: 320

        MenuHeader { text: "Docking" }

        RowLayout {
            Layout.leftMargin: 8
            Layout.rightMargin: 8
            Layout.bottomMargin: 4
            spacing: 6
            RoundButton { iconName: "go-previous"; enabled: Docking.canGoBack; tip: "Back: where the camera was before (Ctrl+Alt+[)"; onClicked: Docking.back() }
            RoundButton { iconName: "go-next"; enabled: Docking.canGoForward; tip: "Forward (Ctrl+Alt+])"; onClicked: Docking.forward() }
            Item { Layout.fillWidth: true }
            RoundButton { iconName: "zoom-out"; enabled: Docking.docked > 0; tip: "Step out a level (Ctrl+Alt+↑)"; onClicked: Docking.zoomOut() }
            RoundButton { iconName: "zoom-in"; enabled: Docking.zoomed; tip: "Step in a level (Ctrl+Alt+↓)"; onClicked: Docking.zoomIn() }
            RoundButton { iconName: "zoom-fit-best"; on: Docking.showingAll; enabled: Docking.docked > 0; tip: "Show everything docked (Ctrl+Alt+Space)"; onClicked: Docking.showAll() }
            RoundButton { iconName: "user-desktop"; on: Docking.desktopHidden; enabled: Docking.floating > 0 && Docking.docked > 0
                tip: Docking.desktopHidden ? "Show the floating windows again (Ctrl+Alt+D)" : "Hide the floating windows to see the docked ones (Ctrl+Alt+D)"
                onClicked: Docking.toggleDesktop() }
        }

        Label {
            Layout.leftMargin: 10
            text: "Saved views"
            color: Theme.fgDim
            font.pointSize: Theme.smallFontSize
        }
        RowLayout {
            Layout.leftMargin: 8
            Layout.rightMargin: 8
            spacing: 4
            Repeater {
                model: 9
                MouseArea {
                    id: vb
                    required property int index
                    readonly property int n: index + 1
                    readonly property bool saved: Docking.savedViews.indexOf(n) >= 0
                    implicitWidth: 28
                    implicitHeight: 28
                    hoverEnabled: true
                    acceptedButtons: Qt.LeftButton | Qt.RightButton
                    cursorShape: Qt.PointingHandCursor
                    onClicked: mouse => {
                        if (mouse.button === Qt.RightButton) { if (saved) Docking.forgetView(n); }
                        else if (saved) Docking.recallView(n);
                        else Docking.saveView(n);
                    }
                    Rectangle {
                        anchors.fill: parent
                        radius: 6
                        color: vb.saved ? Theme.accentDim : vb.containsMouse ? Theme.hover : "transparent"
                        border.color: vb.saved ? Theme.accent : Theme.border
                    }
                    Label { anchors.centerIn: parent; text: String(vb.n); color: vb.saved ? Theme.fg : Theme.fgDim }
                    Tooltip {
                        anchorItem: vb
                        hovered: vb.containsMouse
                        text: vb.saved ? "Go to view " + vb.n + " (Ctrl+Alt+" + vb.n + "); right-click to forget it"
                                       : "Save what you see now as view " + vb.n + " (Ctrl+Alt+Shift+" + vb.n + ")"
                    }
                }
            }
        }

        MenuSeparator {}
        MenuItem { text: "Arrange Windows"; enabled: Docking.floating > 0; onTriggered: Docking.arrange() }
        MenuItem { text: "Float All Windows"; enabled: Docking.docked > 0; onTriggered: Docking.floatAll() }
        MenuItem { text: "Equal Sizes"; enabled: Docking.docked > 1; onTriggered: Docking.balance() }
        MenuItem { text: "Zoom to a Rectangle…"; shortcut: "Super+Shift+drag"; enabled: Docking.docked > 0; onTriggered: Docking.zoomToRectangle() }
        MenuItem { text: "Split with New File Manager Window"; shortcut: "Ctrl+Alt+N"; onTriggered: Docking.splitWithFileManager() }
        MenuItem {
            visible: !!root.focused && !!root.focused.appId
            text: root.focused && Docking.isArranged(root.focused.appId)
                ? "Don't Arrange " + root.focusedName : "Let " + root.focusedName + " Dock Again"
            onTriggered: {
                const w = root.focused;
                if (!w) return;
                if (Docking.isArranged(w.appId)) Docking.dontArrange(w.appId, root.focusedName, w.appId);
                else Docking.allowArrange(w.appId);
            }
        }
        MenuSeparator {}
        MenuItem { text: "Docking Tutorial…"; onTriggered: Docking.tutorialRequested() }
        MenuItem { text: "Docking Settings…"; onTriggered: Settings.openRequested("docking") }
    }
}
