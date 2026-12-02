import QtQuick
import "../widgets"
import "../services"
import ".."

// The magnifier in the menu bar: opens Search (popups/SearchWindow.qml).
BarButton {
    icon: "search"
    iconFallback: "edit-find"
    tooltip: "Search apps, files and settings; calculate"
    tooltipSub: Search.shortcutText
    active: Search.open
    onClicked: mouse => { if (mouse.button === Qt.LeftButton) Search.toggle(); }
}
