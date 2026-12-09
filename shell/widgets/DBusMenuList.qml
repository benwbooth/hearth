import QtQuick
import Quickshell
import "../services"
import ".."

// One global-menu (dbusmenu) menu in its own glass pane: items,
// separators, check/radio items, shortcuts, and submenus that cascade to
// the right. Submenus are drawn in the same surface (the popup grows to
// fit), not as separate popups, so clicks in them never fall outside the
// menu's focus grab. Always reads the live tree (AppMenu.find), so updates
// while open show at once. `done()` fires after an item is activated.
//
// Submenus open after Theme.submenuDelayMs of hover (at once by keyboard)
// in one frame (no animation). While the pointer heads for an open submenu (inside
// the triangle from where it was to the submenu's near corners, macOS's
// "safe triangle"), crossing other rows doesn't switch submenus.
//
// With `qsMenu` set (a Quickshell QsMenuHandle: a tray icon's
// `modelData.menu`, or one of its entries for a submenu) the items come
// from Quickshell's own dbusmenu client (QsMenuOpener) instead of the
// AppMenu service: tray (StatusNotifierItem) menus, bar/Tray.qml.
Item {
    id: root
    property int itemId: 0
    property var qsMenu: null
    QsMenuOpener {
        id: opener
        menu: root.qsMenu
    }
    // A Quickshell entry as the AppMenu tree's item shape.
    function qsItem(e, i) {
        return {
            id: i + 1, entry: e, visible: true,
            label: e.text.replace(/&(.)/g, "$1"),
            type: e.isSeparator ? "separator" : "",
            enabled: e.enabled,
            icon: e.icon || "",
            toggleType: e.buttonType === QsMenuButtonType.CheckBox ? "checkmark"
                      : e.buttonType === QsMenuButtonType.RadioButton ? "radio" : "",
            toggleState: e.checkState === Qt.Checked ? 1 : e.checkState === Qt.PartiallyChecked ? 2 : 0,
            shortcut: "", submenu: e.hasChildren, children: []
        };
    }
    property var hostPopup: null    // unused; kept for callers
    // The row whose submenu this is (keyboard Left goes back to it).
    property Item ownerItem: null
    signal done()
    readonly property var node: {
        if (root.qsMenu) {
            const kids = opener.children ? opener.children.values : [];
            return { children: kids.map((e, i) => root.qsItem(e, i)) };
        }
        void AppMenu.tree;
        return AppMenu.find(root.itemId);
    }
    // Items hearth adds (each with `run`, done here, not by the app): the
    // bold app menu's Hide / Hide Others / Show All, put before the app's
    // last "Quit…" item (with a separator), else at the end.
    property var extraItems: []
    readonly property var items: {
        // (Never a submenu that opened onto nothing: AppMenu.dead.)
        const base = node ? (node.children || []).filter(i => i.visible && (root.qsMenu || !AppMenu.dead(i))) : [];
        if (!extraItems.length) return base;
        let at = base.length;
        for (let i = base.length - 1; i >= 0; i--)
            if (/^quit\b/i.test(base[i].label)) { at = i; break; }
        const sep = { id: -2999, label: "", type: "separator", visible: true, enabled: true,
                      toggleType: "", toggleState: -1, icon: "", shortcut: "", submenu: false, children: [] };
        const before = base.slice(0, at), after = base.slice(at);
        const pre = before.length && before[before.length - 1].type !== "separator" ? [sep] : [];
        const post = after.length ? [Object.assign({}, sep, { id: -2998 })] : [];
        return before.concat(pre, extraItems, post, after);
    }
    readonly property bool anyGutter: items.some(i => i.toggleType !== "" || (i.icon && i.icon !== ""))
    // The open submenu: its id and the row that owns it.
    property int openSub: -1
    property Item openSubRow: null
    // Keyboard navigation: this menu's rows are one level.
    readonly property Item levelItem: col

    implicitWidth: pane.width + (sub.item ? sub.item.implicitWidth - overlap : 0)
    implicitHeight: Math.max(pane.height, sub.item ? sub.y + sub.item.implicitHeight : 0)
    readonly property real overlap: Math.round(3 * Theme.pt)

    Component.onCompleted: {
        col.forceLayout();
        if (!root.qsMenu) Qt.callLater(() => AppMenu.open(root.itemId));
    }
    onItemsChanged: col.forceLayout()
    Component.onDestruction: if (!root.qsMenu) AppMenu.close(root.itemId)

    onOpenSubChanged: {
        if (openSub < 0) sub.source = "";
        else sub.setSource("DBusMenuList.qml", { itemId: openSub, ownerItem: openSubRow, qsMenu: openSubEntry });
    }
    // Lay out this level now (see the Loader below).
    function settle() { col.forceLayout(); }
    function showSub(row) {
        if (!row || !row.modelData.submenu) { openSubRow = null; openSub = -1; return; }
        if (openSub === row.modelData.id) return;
        openSub = -1;
        openSubRow = row.entryItem;
        openSubY = row.y;
        openSubEntry = row.modelData.entry || null;
        openSub = row.modelData.id;
    }
    property real openSubY: 0
    property var openSubEntry: null

    // --- safe triangle ---
    // While a submenu is open, moving diagonally towards it across other
    // rows must not swap it out. The triangle runs from where the pointer
    // was ~50 ms ago (single motion events are a pixel apart: too noisy) to
    // the submenu's left corners, and only counts while the pointer really
    // moves right. Moving straight down the menu used to count (on the
    // triangle's edge), so the next submenu waited until the pointer
    // stopped (Ben, 2026-12-02: "submenus open too slowly").
    property point lastPos: Qt.point(0, 0)
    property point anchorPos: Qt.point(0, 0)
    property var trail: []          // [{ x, y, t }] the last ~150 ms of motion
    property var pendingRow: null
    property real pendingSince: 0
    Timer {
        id: subTimer
        interval: Theme.submenuDelayMs
        onTriggered: root.decide()
    }
    function track(p) {
        const now = Date.now();
        const tr = trail.filter(q => now - q.t < 150);
        tr.push({ x: p.x, y: p.y, t: now });
        trail = tr;
        lastPos = p;
        let a = tr[0];
        for (const q of tr) if (now - q.t >= 50) a = q;
        anchorPos = Qt.point(a.x, a.y);
    }
    function sign(p1, p2, p3) { return (p1.x - p3.x) * (p2.y - p3.y) - (p2.x - p3.x) * (p1.y - p3.y); }
    function inTriangle(p, a, b, c) {
        const d1 = sign(p, a, b), d2 = sign(p, b, c), d3 = sign(p, c, a);
        const neg = d1 < 0 || d2 < 0 || d3 < 0, pos = d1 > 0 || d2 > 0 || d3 > 0;
        return !(neg && pos);
    }
    function headingToSub() {
        if (!sub.item) return false;
        const a = anchorPos;
        if (lastPos.x - a.x < 2) return false;   // not moving towards it
        const tl = Qt.point(sub.x, sub.y - 4), bl = Qt.point(sub.x, sub.y + sub.item.implicitHeight + 4);
        return inTriangle(lastPos, a, tl, bl);
    }
    function rowHovered(row) {
        pendingRow = row;
        pendingSince = Date.now();
        if (openSub >= 0 && row.modelData.id === openSub) { subTimer.stop(); return; }
        if (openSub >= 0 && headingToSub()) { subTimer.interval = 90; subTimer.restart(); return; }
        // A submenu already open and the pointer not heading for it: switch
        // (or close it) at once. Only the first one waits for the hover.
        if (openSub >= 0) { subTimer.stop(); decide(); return; }
        subTimer.interval = row.modelData.submenu ? Theme.submenuDelayMs : 50;
        subTimer.restart();
    }
    function decide() {
        const row = pendingRow;
        if (!row) return;
        // Still heading for the open submenu: look again shortly, but never
        // hold the hovered row back for more than 300 ms in all.
        if (openSub >= 0 && row.modelData.id !== openSub && headingToSub()
                && Date.now() - pendingSince < 300) {
            subTimer.interval = 60;
            subTimer.restart();
            return;
        }
        if (!row.entryItem.containsMouse) return;
        showSub(row);
    }

    GlassFrame {
        id: pane
        width: col.width + 2 * Theme.menuPadding
        height: col.implicitHeight + 2 * Theme.menuPadding

        HoverHandler {
            onPointChanged: root.track(pane.mapToItem(root, point.position.x, point.position.y))
        }

        Column {
            id: col
            readonly property bool menuLevel: true
            readonly property Item ownerItem: root.ownerItem
            readonly property bool menuGutter: root.anyGutter
            x: Theme.menuPadding
            y: Theme.menuPadding
            width: Math.max(Math.round(200 * Theme.pt), widest)
            readonly property real widest: {
                let w = 0;
                for (let i = 0; i < children.length; i++) w = Math.max(w, children[i].implicitWidth || 0);
                return w;
            }

            Repeater {
                model: ScriptModel {
                    values: root.items
                    objectProp: "id"
                }
                delegate: Item {
                    id: row
                    required property var modelData
                    readonly property bool sep: modelData.type === "separator"
                    readonly property Item entryItem: entry
                    readonly property bool menuGutter: root.anyGutter
                    width: col.width
                    implicitWidth: sep ? 0 : entry.implicitWidth
                    height: sep ? sepItem.implicitHeight : entry.implicitHeight

                    MenuSeparator { id: sepItem; visible: row.sep; width: parent.width }

                    MenuItem {
                        id: entry
                        visible: !row.sep
                        width: parent.width
                        enabled: row.modelData.enabled
                        text: row.modelData.label
                        icon: row.modelData.icon || ""
                        // Pixmaps from tray apps: their grey/white parts in
                        // the menu's text colour.
                        adaptiveIcon: !!row.modelData.entry
                        checkable: row.modelData.toggleType !== ""
                        radio: row.modelData.toggleType === "radio"
                        checked: row.modelData.toggleState === 1
                        shortcut: row.modelData.shortcut || ""
                        hasSubmenu: !!row.modelData.submenu
                        hoverOpensSubmenu: false
                        submenuLevel: root.openSub === row.modelData.id && sub.item ? sub.item.levelItem : null
                        // Keep the submenu's row highlighted while it's open.
                        highlighted: root.openSub === row.modelData.id
                        onOpenSubmenu: root.showSub(row)
                        onCloseSubmenu: if (root.openSub === row.modelData.id) root.showSub(null)
                        onContainsMouseChanged: if (containsMouse) root.rowHovered(row)
                        onTriggered: {
                            if (row.modelData.run) row.modelData.run();
                            else if (row.modelData.entry) row.modelData.entry.triggered();
                            else AppMenu.click(row.modelData.id);
                            root.done();
                        }
                    }
                }
            }
        }
    }

    Loader {
        id: sub
        x: pane.width - root.overlap
        // The submenu's first row level with its parent row.
        y: Math.max(0, root.openSubY)
        // No slide or fade, like macOS: the submenu is there in one frame.
        // (Animating it also left arbor's glass behind the content by a
        // frame each step: shapes reach arbor over IPC, not with the buffer.)
        // Laid out at once: positioners otherwise place the new rows in the
        // frame's polish step, after afterAnimating, where the glass shape
        // for that frame was already measured (at the empty size), so the
        // submenu took two frames to look right.
        onLoaded: { item.done.connect(root.done); item.settle(); }
    }
}
