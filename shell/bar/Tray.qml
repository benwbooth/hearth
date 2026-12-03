import QtQuick
import Quickshell
import Quickshell.Services.SystemTray
import "../widgets"
import "../services"
import ".."

// App tray icons (StatusNotifierItem) and the ⌃ chevron with its dropdown:
// passive app icons, and in the menu bar whatever doesn't fit or was put
// there (Settings > Menu Bar: "Only in the ⌃ menu"). hearth's own
// indicators are separate items (bar/MenuBar.qml, bar/PanelIndicators.qml).
// The menu bar takes the chevron out (`chevron`) and puts it where the item
// list says; MenuBar.qml decides `sniOverflow` and `menuRows`.
Row {
    id: root
    spacing: 0

    // Set by the menu bar: overflowed items' keys (BarButton.overflowed
    // reads these two).
    property var overflowKeys: []
    readonly property Item overflowAnchor: more
    readonly property Item chevron: more
    // How many app icons, from the left, are in the dropdown.
    property int sniOverflow: 0
    // Rows below the app icons in the dropdown, in bar order: [{ key, item }].
    property var menuRows: []
    // Settings > Menu Bar > App icons: "bar" | "overflow" | "hidden".
    readonly property string iconsShow: BarItems.show("trayicons")

    // fcitx5's own icon ("Fcitx") is left out: the Input menu (bar/indicators/
    // InputSources.qml) shows the input source instead.
    readonly property var items: SystemTray.items.values.filter(i => i.id !== "Fcitx")
    // Your order (Ctrl-drag an icon, saved as menubar.trayOrder by title or
    // id, lowercased): apps you haven't placed yet come first, at the left,
    // like a new app's icon on macOS.
    function orderKey(sni) { return String(sni.title || sni.id || "").toLowerCase(); }
    readonly property var savedOrder: Settings.menubar.trayOrder || []
    function sorted(list) {
        const rank = sni => savedOrder.indexOf(orderKey(sni));
        const fresh = list.filter(i => rank(i) < 0);
        return fresh.concat(list.filter(i => rank(i) >= 0).sort((a, b) => rank(a) - rank(b)));
    }
    readonly property var shownItems: iconsShow === "hidden" ? [] : sorted(items.filter(i => i.status !== Status.Passive))
    readonly property var hiddenItems: iconsShow === "hidden" ? [] : sorted(items.filter(i => i.status === Status.Passive))
    readonly property int sniInMenu: iconsShow === "overflow" ? shownItems.length : Math.min(sniOverflow, shownItems.length)
    readonly property var barItems: shownItems.slice(sniInMenu)
    readonly property var menuShown: shownItems.slice(0, sniInMenu)
    readonly property var menuItems: menuShown.concat(hiddenItems)
    // Width of the icons left in the bar and of the chevron, for the fit.
    readonly property real chevronWidth: more.implicitWidth

    // --- Ctrl-drag to rearrange (like Cmd-drag on a Mac) ---
    // In the bar and in the dropdown's grid: the icon follows the pointer,
    // the others slide out of its way, and on release the new order is
    // saved. One drag at a time (`drag`: the TrayDrag of the bar or of the
    // dropdown).
    property TrayDrag drag: null
    TrayDrag { id: barDrag; rep: barRep; list: root.barItems }
    // Saves the whole order with group[from] moved to group[to] (`group`:
    // the bar's icons or the dropdown's).
    function save(group, from, to) {
        if (to === from || to < 0) return;
        const g = group.slice();
        g.splice(to, 0, g.splice(from, 1)[0]);
        // (The dropdown's icons come first; icons that would show and the
        // passive ones are sorted apart, so mixing them in `g` is harmless.)
        const all = group === barItems ? menuShown.concat(g, hiddenItems) : g.concat(barItems);
        const keys = all.map(orderKey);
        // Apps that aren't running now keep their place after the others.
        const order = keys.concat(savedOrder.filter(k => keys.indexOf(k) < 0));
        // Later: the new order rebuilds the icons, the released one included.
        Qt.callLater(() => Settings.set("menubar.trayOrder", order));
    }
    component TrayDrag: QtObject {
        id: td
        required property Repeater rep
        required property var list
        property int index: -1
        property real dx: 0
        property real dy: 0
        // Where the dragged icon would land: the icon nearest its centre
        // (its own place included).
        readonly property int dropIndex: {
            if (index < 0) return -1;
            const me = rep.itemAt(index);
            if (!me) return index;
            const cx = me.x + dx + me.width / 2, cy = me.y + dy + me.height / 2;
            let best = index, bestD = Infinity;
            for (let j = 0; j < rep.count; j++) {
                const it = rep.itemAt(j);
                if (!it) continue;
                const d = Math.hypot(it.x + it.width / 2 - cx, it.y + it.height / 2 - cy);
                if (d < bestD) { bestD = d; best = j; }
            }
            return best;
        }
        // An icon between the dragged one's place and its drop place moves
        // one place towards it (as a point offset, so it works in a grid).
        function shift(j) {
            if (index < 0 || j === index) return Qt.point(0, 0);
            let k = j;
            if (index < dropIndex && j > index && j <= dropIndex) k = j - 1;
            else if (dropIndex < index && j >= dropIndex && j < index) k = j + 1;
            const a = rep.itemAt(j), b = rep.itemAt(k);
            return a && b ? Qt.point(b.x - a.x, b.y - a.y) : Qt.point(0, 0);
        }
        function start(i) { dx = 0; dy = 0; index = i; root.drag = td; }
        function end(apply) {
            const from = index, to = dropIndex;
            index = -1; dx = 0; dy = 0;
            if (root.drag === td) root.drag = null;
            if (apply) root.save(list, from, to);
        }
    }

    Repeater {
        id: barRep
        model: root.barItems
        delegate: TrayItem {}
    }

    Indicator {
        id: more
        implicitWidth: 26
        icon: "arrow-up"
        ipcName: "more"
        tooltip: root.menuRows.length > 0 ? "More menu bar items" : "Show hidden icons"
        tooltipSub: root.menuRows.length > 0 ? "App icons and items that don't fit the menu bar" : ""
        shown: root.menuItems.length > 0 || root.menuRows.length > 0
        popupContent: Column {
            id: list
            spacing: 6
            width: Math.max(grid.implicitWidth, root.menuRows.length > 0 ? 400 : 0)
            Grid {
                id: grid
                visible: root.menuItems.length > 0
                columns: 6
                spacing: 2
                Repeater {
                    id: menuRep
                    model: root.menuItems
                    delegate: TrayItem { inMenu: true; drag: menuDrag }
                }
                // The dropdown's own drag (in two directions).
                TrayDrag {
                    id: menuDrag
                    rep: menuRep
                    list: root.menuItems
                }
            }
            Rectangle {
                visible: grid.visible && root.menuRows.length > 0
                width: parent.width
                height: 1
                color: Theme.border
            }
            Repeater {
                model: root.menuRows
                delegate: OverflowRow { width: list.width }
            }
        }
    }

    // An app's tray menu, in hearth's own glass menu (the same as the
    // global menu's: widgets/DBusMenuList.qml reading the item's dbusmenu
    // through Quickshell), below its icon, or below the chevron for icons
    // in the dropdown. One for all tray icons.
    BarPopup {
        id: trayMenu
        property var sni: null
        anchorItem: more
        align: "start"
        padding: 0
        bare: true
        function show(sni, anchor) {
            if (open && trayMenu.sni === sni) { close(); return; }
            open = false;
            trayMenu.sni = sni;
            trayMenu.anchorItem = anchor;
            open = true;
        }
        Connections {
            target: TrayWindows
            function onMenuRequested(sni) {
                const i = root.barItems.indexOf(sni);
                const btn = i >= 0 ? barRep.itemAt(i) : null;
                trayMenu.show(sni, btn || more);
            }
        }
        Loader {
            // Kept while the menu fades out.
            active: trayMenu.visible && !!trayMenu.sni
            sourceComponent: DBusMenuList {
                qsMenu: trayMenu.sni ? trayMenu.sni.menu : null
                onDone: trayMenu.close()
            }
        }
    }

    // A menu bar item in the dropdown: the workspace map itself, the system
    // monitor's numbers (click: treetop), or an indicator's icon, name and
    // value (click: its popup, under the chevron; right/middle click and
    // the wheel work like on the bar).
    component OverflowRow: MouseArea {
        id: row
        required property var modelData
        readonly property var target: modelData.item
        readonly property string key: modelData.key
        readonly property bool isMap: key === "workspaces"
        readonly property bool isMonitor: key.startsWith("treetop.")
        implicitHeight: isMap ? mapRow.implicitHeight + 8 : 32
        hoverEnabled: true
        acceptedButtons: isMap ? Qt.NoButton : Qt.LeftButton | Qt.RightButton | Qt.MiddleButton
        onClicked: mouse => {
            if (isMonitor) { target.toggleTreetop(); more.popup.close(); return; }
            if (mouse.button === Qt.LeftButton) {
                more.popup.close();
                const t = target;
                if (key === "notifications") Notifications.toggleCenter();
                else if (key === "search") Search.toggle();
                else if (t.overflowActivate) Qt.callLater(() => t.overflowActivate());
            } else if (mouse.button === Qt.RightButton && target.rightClicked) target.rightClicked();
            else if (mouse.button === Qt.MiddleButton && key === "notifications") Notifications.toggleDnd();
            else if (mouse.button === Qt.MiddleButton && target.middleClicked) target.middleClicked();
        }
        WheelNotches { id: rowNotches }
        onWheel: w => {
            if (!target.scrolled) return;
            const n = rowNotches.feed(w);
            for (let i = 0; i < Math.min(Math.abs(n), 5); i++) target.scrolled(n > 0 ? 120 : -120);
        }

        Rectangle {
            anchors.fill: parent
            radius: Theme.radius
            color: row.containsMouse && !row.isMap ? Theme.hover : "transparent"
        }
        Row {
            id: mapRow
            visible: row.isMap
            x: 8
            anchors.verticalCenter: parent.verticalCenter
            spacing: 10
            Label { text: "Workspaces"; color: Theme.fgDim; anchors.verticalCenter: parent.verticalCenter }
            Workspaces {
                screen: root.QsWindow.window ? root.QsWindow.window.screen : null
                fg: Theme.fg
                anchors.verticalCenter: parent.verticalCenter
            }
        }
        Row {
            visible: !row.isMap
            x: 8
            anchors.verticalCenter: parent.verticalCenter
            spacing: 10
            Icon {
                anchors.verticalCenter: parent.verticalCenter
                implicitSize: 18
                name: row.isMonitor ? "utilities-system-monitor" : (row.target.icon || "")
                fallback: row.isMonitor ? "application-x-executable" : (row.target.iconFallback || "application-x-executable")
            }
            Label {
                anchors.verticalCenter: parent.verticalCenter
                text: row.isMonitor ? BarItems.label(row.key) : String(row.target.tooltip || BarItems.label(row.key))
                elide: Text.ElideRight
                width: Math.max(40, Math.min(implicitWidth, row.width - 8 - 28 - value.implicitWidth - 24))
            }
        }
        Label {
            id: value
            visible: !row.isMap
            anchors.right: parent.right
            anchors.rightMargin: 10
            anchors.verticalCenter: parent.verticalCenter
            color: Theme.fgDim
            text: row.isMonitor ? row.target.compactText : String(row.target.text || "")
        }
        Tooltip {
            anchorItem: row
            hovered: row.containsMouse && !row.isMap
            text: row.isMonitor ? "Open treetop" : String(row.target.tooltip || "")
            subtext: row.isMonitor ? "" : String(row.target.tooltipSub || "")
        }
    }

    component TrayItem: BarButton {
        id: item
        required property var modelData
        // In the chevron's dropdown: a left click there also closes it.
        property bool inMenu: false
        implicitWidth: Theme.menuBarItemWidth
        icon: modelData.icon
        // Apps' own tray icons are usually full-colour pictures that turn
        // into blobs as silhouettes: only their symbolic/panel icons go
        // monochrome.
        monochrome: Settings.menubar.monochromeIcons !== false && /symbolic|panel|tray|indicator|-mono/i.test(String(modelData.icon))
        // Everything else goes monochrome too (shaders/trayicon.frag: a logo's
        // marks in the text colour, its tile dropped), except the apps in
        // Settings > Menu Bar > "Show in colour" (treetop's graphs by default).
        readonly property string colorKey: String(modelData.title || modelData.id || "").toLowerCase()
        readonly property bool keepColor: (Settings.menubar.colorTrayApps || ["treetop"]).indexOf(colorKey) >= 0
        adaptive: Settings.menubar.monochromeIcons !== false && !monochrome && !keepColor
        toneOnly: 1
        exactMono: true
        tooltip: modelData.tooltipTitle || modelData.title || modelData.id
        tooltipSub: modelData.tooltipDescription

        // Below the icon, like macOS, so the menu never covers the tray
        // (from the dropdown: below the chevron, as the dropdown closes).
        function showMenu() { trayMenu.show(modelData, inMenu ? more : item); }

        // Ctrl-drag: rearrange (root.TrayDrag). Ctrl+click does nothing
        // else, so a drag that ends where it started doesn't open the app.
        required property int index
        property TrayDrag drag: barDrag
        property bool ctrlPress: false
        property point pressAt: Qt.point(0, 0)
        readonly property bool dragged: drag.index === index
        readonly property point shift: drag.shift(index)
        z: dragged ? 2 : 0
        opacity: dragged ? 0.85 : 1
        transform: Translate {
            x: item.dragged ? item.drag.dx : item.shift.x
            y: item.dragged ? item.drag.dy : item.shift.y
            Behavior on x { enabled: !item.dragged; NumberAnimation { duration: 150; easing.type: Easing.OutCubic } }
            Behavior on y { enabled: !item.dragged; NumberAnimation { duration: 150; easing.type: Easing.OutCubic } }
        }
        onPressed: mouse => {
            ctrlPress = mouse.button === Qt.LeftButton && Compositor.ctrlHeld(mouse);
            if (!ctrlPress) return;
            // (On the screen: the icon itself moves under the pointer.)
            pressAt = mapToGlobal(mouse.x, mouse.y);
            drag.start(index);
        }
        onPositionChanged: mouse => {
            if (!dragged) return;
            const g = mapToGlobal(mouse.x, mouse.y);
            drag.dx = g.x - pressAt.x;
            // In the bar only sideways.
            if (inMenu) drag.dy = g.y - pressAt.y;
        }
        onReleased: if (dragged) drag.end(true)
        onCanceled: if (dragged) drag.end(false)

        // Like macOS: a click opens the app's menu; a right-click brings
        // the app's window to the front, or minimizes it when it already is
        // (services/TrayWindows.qml). Settings > Menu Bar > "Click opens
        // the app" swaps them. An app with no menu opens on either.
        function openApp() {
            TrayWindows.toggle(modelData);
            if (inMenu) more.popup.close();
        }
        onClicked: mouse => {
            if (ctrlPress) { ctrlPress = false; return; }
            if (mouse.button === Qt.MiddleButton) { modelData.secondaryActivate(); return; }
            const appClick = !!Settings.menubar.trayClickOpensApp === (mouse.button === Qt.LeftButton);
            if (modelData.hasMenu && (!appClick || modelData.onlyMenu)) showMenu();
            else openApp();
        }
        onWheel: w => modelData.scroll(w.angleDelta.y !== 0 ? w.angleDelta.y : w.angleDelta.x,
                                       w.angleDelta.y === 0)
    }
}
