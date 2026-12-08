import QtQuick
import Quickshell
import "../widgets"
import "../services"
import ".."

// The menu bar's leftmost button (macOS's Apple menu): about, settings,
// the launcher, and the session actions from services/Session.qml.
BarButton {
    id: root
    // The logo (Settings > Menu Bar): benOS mark (default), NixOS snowflake,
    // a penguin, or "none" for a plain menu glyph.
    readonly property string logo: Settings.menubar.logo || "benos"
    icon: logo === "none" ? "application-menu" : ""
    tooltip: "System menu: settings, sleep, restart, shut down, lock and log out"
    active: menu.open
    implicitWidth: Math.round(32 * Theme.pt)
    menuPopup: menu
    onClicked: if (!menuPress) menu.toggle()

    Logo {
        // BarButton's default property puts children on its icon, which is
        // hidden here.
        parent: root
        anchors.centerIn: parent
        visible: root.logo !== "none"
        name: root.logo
        color: root.menuBarItem ? Theme.barFg : Theme.fg
        size: root.hostHeight > 34 ? 22 : Math.round(14 * Theme.pt)
    }

    BarPopup {
        id: menu
        menuBarMenu: true
        align: "start"
        anchorItem: root
        padding: Theme.menuPadding
        Column {
            width: Math.round(220 * Theme.pt)
            MenuItem {
                text: "About This Computer"
                onTriggered: { menu.close(); About.openRequested(); }
            }
            MenuSeparator {}
            MenuItem {
                text: "System Settings…"
                onTriggered: { menu.close(); Settings.openRequested(""); }
            }
            MenuItem {
                text: "Search…"
                shortcut: Binds.menuShortcut(/"search" "toggle"/)
                onTriggered: { menu.close(); Search.open = true; }
            }
            MenuSeparator {}
            MenuItem { text: "Sleep"; onTriggered: { menu.close(); Session.run("suspend"); } }
            MenuItem {
                text: "Hibernate…"
                visible: Session.canHibernate
                onTriggered: { menu.close(); Session.request("hibernate"); }
            }
            MenuItem { text: "Restart…"; onTriggered: { menu.close(); Session.request("reboot"); } }
            MenuItem { text: "Shut Down…"; onTriggered: { menu.close(); Session.request("poweroff"); } }
            MenuSeparator {}
            MenuItem { text: "Lock Screen"; shortcut: Binds.menuShortcut(/"session" "lock"/); onTriggered: { menu.close(); Session.run("lock"); } }
            MenuItem { text: "Log Out…"; shortcut: Binds.menuShortcut(/"session" "open"/); onTriggered: { menu.close(); Session.request("logout"); } }
        }
    }
}
