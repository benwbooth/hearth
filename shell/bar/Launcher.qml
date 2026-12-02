import QtQuick
import Quickshell
import "../widgets"
import "../services"
import ".."

// App launcher button (classic panel): opens the Launchpad, every
// installed app in a full-screen grid (popups/LaunchpadWindow.qml).
// Right-click opens Search (apps, files, calculator, clipboard history,
// emoji...).
BarButton {
    id: root
    icon: "start-here-kde-symbolic"
    iconFallback: "start-here"
    iconSize: 26
    tooltip: "All apps (Launchpad) · right-click: Search"
    onClicked: mouse => { if (mouse.button === Qt.RightButton) Search.toggle(); else Launchpad.toggle(); }
}
