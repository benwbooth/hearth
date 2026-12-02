import QtQuick
import QtQuick.Layouts
import Quickshell
import Quickshell.Wayland
import "../widgets"
import "../services"
import ".."

// Search (services/Search.qml, README "Search"): a liquid-glass
// search field centred near the top of the focused screen, results grouped
// below it (Top Hit, Applications, System Settings, Actions, Documents,
// Folders, Images, Other, the calculator, web suggestions, Ask hearth) with
// a preview of the selected one.
//
// Keys: ↑ ↓ choose, Ctrl+↑ Ctrl+↓ (or Super) jump between groups, Enter opens,
// Ctrl+Enter shows the file in the file manager, Ctrl+C copies a file's path or a
// result, Ctrl+K (or a right-click) lists everything you can do with the
// result, Esc closes that list, clears the field, then closes.
//
// An empty field shows your Favorites. A mode's keyword and a space
// ("clip ", "win ", "media ") lists clipboard history, open windows or
// media players instead (services/Search.qml's `modes`).
//
// Motion after macOS 26's Spotlight: the field springs open from 92% with
// a short overshoot while it fades in (340 ms), the results pane slides
// open under it (220 ms ease-out) and everything fades out quickly (160 ms)
// when it closes.
Scope {
    id: root

    PanelWindow {
        id: win
        // Mapped while open and while the close animation runs.
        visible: Search.open || stage.opacity > 0.01
        screen: Compositor.focusedScreen
        anchors { top: true; bottom: true; left: true; right: true }
        exclusionMode: ExclusionMode.Ignore
        WlrLayershell.layer: WlrLayer.Overlay
        WlrLayershell.namespace: "hearth-search"
        WlrLayershell.keyboardFocus: Search.open ? WlrKeyboardFocus.Exclusive : WlrKeyboardFocus.None
        color: "transparent"

        readonly property real pt: Theme.pt
        // Denser than menus: Search floats over anything, text must read.
        readonly property color tint: Theme.glassColor(Theme.dark ? Qt.rgba(0.13, 0.135, 0.15, 1) : Qt.rgba(0.97, 0.97, 0.975, 1), 0.8)
        readonly property int fieldW: Math.round(680 * pt)
        readonly property int fieldH: Math.round(48 * pt)
        readonly property int rowH: Math.round(28 * pt)
        readonly property int headerH: Math.round(24 * pt)

        // --- results ---
        property int sel: 0
        readonly property string q: Search.query
        readonly property var c: Search.cfg.categories
        readonly property var mode: Search.modeOf(q)
        readonly property var modeHits: mode ? Search.modeItemsFor(mode) : []
        readonly property var aliasHits: mode ? [] : Search.aliasMatches(q)
        readonly property var snippetHits: mode ? [] : Search.snippetMatches(q)
        readonly property var apps: c.apps && !mode ? Search.appMatches(q) : []
        readonly property var settingsHits: c.settings && !mode ? Search.paneMatches(q) : []
        readonly property var cmdHits: mode ? [] : Search.commandMatches(q)
        // Help's own power actions ("Shut down…") are Commands already.
        function plain(t) { return t.toLowerCase().replace(/[:…].*$/, "").trim(); }
        readonly property var actionHits: {
            if (!c.actions || mode) return [];
            const sys = Search.systemCmds.map(x => win.plain(x.title));
            return Search.actionMatches(q).filter(r => sys.indexOf(win.plain(r.title)) < 0);
        }
        readonly property var fileHits: {
            const fs = Search.files.slice().sort((a, b) => b.score - a.score);
            return fs.map(f => ({ kind: "file", file: f, title: f.name, key: "file:" + f.path,
                                  subtitle: win.prettyDir(f.dir), icon: win.fileIcon(f), score: f.score,
                                  image: f.kind === "image" ? "file://" + f.path : "" }));
        }
        readonly property var calcHits: c.calculator ? Search.calc.map(x => ({ kind: "calc", title: x.result, result: x.result, expr: x.expr,
                                                                     subtitle: x.kind === "conversion" ? "Conversion" : "Calculator",
                                                                     icon: x.kind === "conversion" ? "accessories-calculator" : "accessories-calculator" })) : []
        readonly property var webHits: Search.cfg.web ? Search.web.map(w => ({ kind: "web", title: w.text, subtitle: "Search the web", icon: "internet-web-browser" })) : []

        // The best match across groups, shown first (like macOS's Top Hit).
        readonly property var topHit: {
            if (calcHits.length) return calcHits[0];
            const cands = [];
            if (aliasHits.length) cands.push({ r: aliasHits[0], s: aliasHits[0].score });
            if (snippetHits.length) cands.push({ r: snippetHits[0], s: snippetHits[0].score - 6 });
            if (apps.length) cands.push({ r: apps[0], s: apps[0].score });
            if (cmdHits.length) cands.push({ r: cmdHits[0], s: cmdHits[0].score - 4 });
            if (settingsHits.length) cands.push({ r: settingsHits[0], s: settingsHits[0].score - 8 });
            if (fileHits.length) cands.push({ r: fileHits[0], s: Math.min(110, fileHits[0].score * 0.55) });
            if (!cands.length) return null;
            return cands.reduce((a, b) => b.s > a.s ? b : a).r;
        }
        function without(list) { return topHit ? list.filter(r => r !== topHit) : list; }
        function files(kinds, max) {
            return without(fileHits).filter(r => kinds.indexOf(r.file.kind) >= 0).slice(0, max);
        }
        readonly property var groups: {
            if (prompt) return [{ title: prompt.title, items: [] }];
            if (mode) return [{ title: modeHits.length ? mode.mode.title : mode.mode.title + ": " + win.emptyText(mode.mode.key), items: modeHits }];
            if (!q.trim()) return Search.favoriteResults.length ? [{ title: "Favorites", items: Search.favoriteResults }] : [];
            const g = [];
            const add = (title, items) => { if (items.length) g.push({ title: title, items: items }); };
            if (topHit) add("Top Hit", [topHit]);
            add("Aliases", without(aliasHits));
            add("Applications", without(apps).slice(0, 5));
            add("Commands", without(cmdHits));
            add("Snippets", without(snippetHits));
            add("System Settings", without(settingsHits));
            const filterOnly = /^(\s*\w+:\S+)+\s*$/.test(q);
            if (!filterOnly) add("Actions", actionHits);
            if (c.documents) add("Documents", files(["document", "pdf"], 6));
            if (c.folders) add("Folders", files(["folder"], 4));
            if (c.images) add("Images", files(["image"], 6));
            if (c.other) add("Other", files(["music", "video", "other"], 4));
            add("Web Suggestions", webHits);
            if (!filterOnly) add("Search With", Search.fallbackResults(q));
            if (Search.cfg.ask && q.trim().length > 2 && !filterOnly)
                add("Ask", [{ kind: "ask", query: q.trim(), title: "Ask hearth “" + q.trim() + "”", subtitle: "Assistant (" + win.assistantName() + ")", icon: "audio-input-microphone" }]);
            return g;
        }
        readonly property var flat: {
            const out = [];
            for (const g of groups) for (const r of g.items) out.push(r);
            return out;
        }
        readonly property var current: flat.length ? flat[Math.min(sel, flat.length - 1)] : null
        onFlatChanged: if (sel >= flat.length) sel = Math.max(0, flat.length - 1)
        // Lists are rebuilt whenever anything in them changes (a window's
        // title, the clipboard): the panel stays while it's the same result.
        function ident(r) {
            return !r ? "" : r.key || (r.win ? "w:" + r.win.id : r.clip ? "c:" + r.clip.key : r.player ? "p:" + r.player.dbusName : r.kind + ":" + r.title);
        }
        onCurrentChanged: {
            previewTimer.restart();
            if (actsOpen && ident(current) !== ident(actsFor)) actsOpen = false;
        }

        function emptyText(k) {
            if (k === "emoji") return Search.emojiError || (Search.emojiReady ? "nothing found" : "loading…");
            if (k === "kill" && !Search.procs.length) return "loading…";
            if (k === "font" && !Search.fontFamilies.length) return "loading…";
            if (k === "bm" && !Search.bookmarks.length) return "none found (Brave, Chrome, Chromium, Vivaldi, Edge)";
            if (k === "snip" && !Search.snippets.length) return "none yet (Ctrl+K on a result > Snippets… or Settings > Search)";
            if (k === "calc" && !Search.calcHistory.length) return "empty (results you copy are kept here)";
            return "nothing found";
        }

        // --- a line of text asked for in the field (an alias) ---
        property var prompt: null           // { title, done, saved }
        function startPrompt(title, initial, done) {
            actsOpen = false;
            prompt = { title: title, done: done, saved: field.text };
            field.text = initial;
            field.selectAll();
            field.forceActiveFocus();
        }
        function endPrompt(accept) {
            const p = prompt;
            if (!p) return;
            prompt = null;
            if (accept) p.done(field.text);
            field.text = p.saved;
            Search.search(p.saved);
        }

        // --- the action panel (Ctrl+K) ---
        property bool actsOpen: false
        property var acts: []
        property var actsFor: null
        property int actSel: 0
        function openActions(r) {
            acts = Search.actionsFor(r);
            actsFor = r;
            actSel = 0;
            actsOpen = acts.length > 0;
        }
        function runAct(i) {
            const r = actsFor, a = acts[i];
            actsOpen = false;
            Search.runAction(r, a);
        }
        Timer {
            id: previewTimer
            interval: 90
            onTriggered: if (win.current && win.current.kind === "file") Search.requestPreview(win.current.file)
        }

        function assistantName() {
            const a = Ai.cfg.assistant;
            return a.model || a.provider;
        }
        function prettyDir(d) {
            const home = Quickshell.env("HOME");
            return d && home && d.startsWith(home) ? "~" + d.slice(home.length) : d;
        }
        function fileIcon(f) {
            if (f.kind === "folder") return "folder";
            return (f.mime || "text/plain").replace("/", "-");
        }
        function groupStart(i) {
            let n = 0;
            for (const g of groups) { if (i < n + g.items.length) return n; n += g.items.length; }
            return 0;
        }
        function jumpGroup(dir) {
            let n = 0;
            const starts = groups.map(g => { const s = n; n += g.items.length; return s; });
            const cur = starts.filter(s => s <= sel).length - 1;
            const next = Math.max(0, Math.min(starts.length - 1, cur + dir));
            if (starts.length) sel = starts[next];
        }
        // Ctrl+C: the result's own copy action, else its title.
        function copy(r) {
            if (!r) return;
            const a = Search.actionsFor(r).find(x => x.keys === "Ctrl+C") || Search.actionsFor(r).find(x => x.title === "Copy");
            if (a) a.run(); else Quickshell.execDetached(["wl-copy", "--", r.title]);
        }

        Connections {
            target: Search
            function onOpenChanged() {
                if (Search.open) {
                    field.text = Search.pendingText;
                    Search.pendingText = "";
                    field.selectAll();
                    field.forceActiveFocus();
                    Search.search(field.text);
                    win.sel = 0;
                    win.actsOpen = false;
                    win.prompt = null;
                    stage.scale = 0.92;
                    openAnim.restart();
                } else {
                    closeAnim.restart();
                }
            }
            function onPromptRequested(title, initial, done) { win.startPrompt(title, initial, done); }
            function onActionsRequested() { if (win.current) win.openActions(win.current); }
            function onActionRequested(title) {
                const r = win.current, a = Search.actionsFor(r).find(x => x.title === title);
                if (a) { win.actsOpen = false; Search.runAction(r, a); }
            }
            function onFieldTextRequested(t) {
                field.text = t;
                Search.search(t);
                win.sel = 0;
                win.actsOpen = false;
            }
            function onToggleRequested() {
                if (Search.pendingText) { field.text = Search.pendingText; Search.pendingText = ""; Search.search(field.text); }
            }
        }

        // A click outside the field and results closes Search.
        MouseArea {
            anchors.fill: parent
            onPressed: Search.open = false
        }

        Item {
            id: stage
            width: win.fieldW
            height: col.height
            x: Math.round((win.width - width) / 2)
            y: Math.round(win.height * 0.22)
            opacity: 0
            transformOrigin: Item.Top
            transform: Translate { x: 0.001; y: 0.001 }

            ParallelAnimation {
                id: openAnim
                NumberAnimation { target: stage; property: "opacity"; to: 1; duration: 180; easing.type: Easing.OutCubic }
                NumberAnimation { target: stage; property: "scale"; from: 0.92; to: 1; duration: 340; easing.type: Easing.OutBack; easing.overshoot: 1.3 }
            }
            ParallelAnimation {
                id: closeAnim
                NumberAnimation { target: stage; property: "opacity"; to: 0; duration: 160; easing.type: Easing.InCubic }
                NumberAnimation { target: stage; property: "scale"; to: 0.97; duration: 160; easing.type: Easing.InCubic }
            }

            // Swallow clicks inside so they don't close it.
            MouseArea { anchors.fill: parent; onPressed: mouse => { mouse.accepted = true; win.actsOpen = false; } }

            Column {
                id: col
                width: parent.width
                spacing: Math.round(10 * win.pt)

                // --- the field ---
                GlassFrame {
                    id: fieldGlass
                    tint: win.tint
                    width: parent.width
                    height: win.fieldH
                    radius: height / 2

                    Icon {
                        id: mag
                        x: Math.round(16 * win.pt)
                        anchors.verticalCenter: parent.verticalCenter
                        implicitSize: Math.round(22 * win.pt)
                        name: "search"
                        fallback: "edit-find"
                    }
                    TextInput {
                        id: field
                        anchors.left: mag.right
                        anchors.leftMargin: Math.round(10 * win.pt)
                        anchors.right: hitIcon.left
                        anchors.rightMargin: Math.round(10 * win.pt)
                        anchors.verticalCenter: parent.verticalCenter
                        renderType: Text.NativeRendering
                        color: Theme.fg
                        selectionColor: Theme.accentDim
                        selectedTextColor: Theme.fg
                        font.family: Theme.fontFamily
                        font.pointSize: Theme.fontSize + 8
                        font.weight: Font.Normal
                        clip: true
                        onTextEdited: { if (win.prompt) return; Search.search(text); win.sel = 0; win.actsOpen = false; }

                        Label {
                            anchors.fill: parent
                            visible: !field.text
                            text: win.prompt ? "Type, then Enter (Esc cancels)" : "Search"
                            color: Theme.fgSecondary
                            font: field.font
                        }

                        Keys.onPressed: e => {
                            const cmd = (e.modifiers & (Qt.ControlModifier | Qt.MetaModifier)) !== 0;
                            if (win.prompt) {
                                if (e.key === Qt.Key_Return || e.key === Qt.Key_Enter) { win.endPrompt(true); e.accepted = true; }
                                else if (e.key === Qt.Key_Escape) { win.endPrompt(false); e.accepted = true; }
                                return;
                            }
                            if (win.actsOpen) {
                                if (e.key === Qt.Key_Down) win.actSel = Math.min(win.acts.length - 1, win.actSel + 1);
                                else if (e.key === Qt.Key_Up) win.actSel = Math.max(0, win.actSel - 1);
                                else if (e.key === Qt.Key_Return || e.key === Qt.Key_Enter) win.runAct(win.actSel);
                                else if (e.key === Qt.Key_Escape || (cmd && e.key === Qt.Key_K)) win.actsOpen = false;
                                else { win.actsOpen = false; return; }
                                e.accepted = true;
                                return;
                            }
                            if (cmd && e.key === Qt.Key_K) { if (win.current) win.openActions(win.current); e.accepted = true; }
                            else if (e.key === Qt.Key_Down) { if (cmd) win.jumpGroup(1); else win.sel = Math.min(win.flat.length - 1, win.sel + 1); e.accepted = true; }
                            else if (e.key === Qt.Key_Up) { if (cmd) win.jumpGroup(-1); else win.sel = Math.max(0, win.sel - 1); e.accepted = true; }
                            else if (e.key === Qt.Key_Tab) { win.jumpGroup(1); e.accepted = true; }
                            else if (e.key === Qt.Key_Backtab) { win.jumpGroup(-1); e.accepted = true; }
                            else if ((e.key === Qt.Key_Return || e.key === Qt.Key_Enter) && (e.modifiers & Qt.ShiftModifier)) {
                                const r = win.current, a = Search.actionsFor(r).find(x => x.keys === "Shift+Enter");
                                if (a) Search.runAction(r, a);
                                e.accepted = true;
                            }
                            else if (e.key === Qt.Key_Return || e.key === Qt.Key_Enter) {
                                if (cmd) { if (!Search.reveal(win.current)) Search.activate(win.current); }
                                else Search.activate(win.current);
                                e.accepted = true;
                            }
                            else if (e.key === Qt.Key_Escape) {
                                if (field.text) { field.text = ""; Search.search(""); } else Search.open = false;
                                e.accepted = true;
                            }
                            else if (cmd && e.key === Qt.Key_C && !field.selectedText) { win.copy(win.current); e.accepted = true; }
                        }
                    }
                    // The top hit's icon at the end of the field, like macOS.
                    Icon {
                        id: hitIcon
                        anchors.right: parent.right
                        anchors.rightMargin: Math.round(14 * win.pt)
                        anchors.verticalCenter: parent.verticalCenter
                        implicitSize: Math.round(26 * win.pt)
                        visible: !!win.topHit && win.topHit.kind !== "calc" && !win.prompt
                        opacity: visible ? 1 : 0
                        name: win.topHit ? win.topHit.icon : ""
                        fallback: "text-x-generic"
                        Behavior on opacity { NumberAnimation { duration: 120 } }
                    }
                }

                // --- results and preview ---
                GlassFrame {
                    id: pane
                    tint: win.tint
                    width: parent.width
                    // At least tall enough for the preview, at most 440 pt.
                    readonly property real want: win.groups.length
                        ? Math.max(Math.round(300 * win.pt), Math.min(Math.round(440 * win.pt), list.contentHeight + 2 * Math.round(6 * win.pt))) : 0
                    height: want
                    visible: height > 1
                    radius: Math.round(22 * win.pt)
                    opacity: win.groups.length ? 1 : 0
                    Behavior on height { NumberAnimation { duration: 220; easing.type: Easing.OutCubic } }
                    Behavior on opacity { NumberAnimation { duration: 120 } }
                    clip: true

                    Flickable {
                        id: list
                        x: Math.round(6 * win.pt)
                        y: Math.round(6 * win.pt)
                        width: Math.round(parent.width * 0.5) - x
                        height: parent.height - 2 * y
                        contentHeight: rows.implicitHeight
                        clip: true
                        boundsBehavior: Flickable.StopAtBounds

                        Column {
                            id: rows
                            width: list.width
                            Repeater {
                                model: win.groups
                                Column {
                                    id: grp
                                    required property var modelData
                                    required property int index
                                    width: rows.width
                                    readonly property int base: { let n = 0; for (let i = 0; i < index; i++) n += win.groups[i].items.length; return n; }
                                    Label {
                                        x: Math.round(10 * win.pt)
                                        height: win.headerH
                                        text: grp.modelData.title
                                        color: Theme.fgSecondary
                                        font.pointSize: Theme.smallFontSize
                                        font.weight: Font.DemiBold
                                    }
                                    Repeater {
                                        model: grp.modelData.items
                                        MouseArea {
                                            id: row
                                            required property var modelData
                                            required property int index
                                            readonly property int flatIndex: grp.base + index
                                            readonly property bool on: flatIndex === win.sel
                                            width: rows.width
                                            height: win.rowH
                                            hoverEnabled: true
                                            acceptedButtons: Qt.LeftButton | Qt.RightButton
                                            onPositionChanged: if (!win.actsOpen) win.sel = flatIndex
                                            onClicked: mouse => {
                                                if (mouse.button === Qt.RightButton) { win.sel = flatIndex; win.openActions(modelData); }
                                                else Search.activate(modelData);
                                            }
                                            onOnChanged: if (on) {
                                                const y = row.mapToItem(rows, 0, 0).y;
                                                if (y < list.contentY) list.contentY = Math.max(0, y - win.headerH);
                                                else if (y + height > list.contentY + list.height) list.contentY = y + height - list.height;
                                            }
                                            Rectangle {
                                                anchors.fill: parent
                                                radius: Math.round(8 * win.pt)
                                                color: row.on ? Theme.accent : "transparent"
                                            }
                                            Item {
                                                id: rowIcon
                                                x: Math.round(8 * win.pt)
                                                width: Math.round(20 * win.pt)
                                                height: width
                                                anchors.verticalCenter: parent.verticalCenter
                                                Icon {
                                                    anchors.fill: parent
                                                    implicitSize: parent.width
                                                    name: row.modelData.icon
                                                    fallback: row.modelData.kind === "file" ? "text-x-generic" : "application-x-executable"
                                                    visible: !row.modelData.image && !row.modelData.glyph
                                                }
                                                Label {
                                                    anchors.centerIn: parent
                                                    visible: !!row.modelData.glyph
                                                    text: row.modelData.glyph || ""
                                                    font.pointSize: Theme.fontSize + 2
                                                    renderType: Text.QtRendering
                                                }
                                                Image {
                                                    anchors.fill: parent
                                                    visible: !!row.modelData.image
                                                    source: row.modelData.image || ""
                                                    sourceSize: Qt.size(64, 64)
                                                    asynchronous: true
                                                    fillMode: Image.PreserveAspectCrop
                                                }
                                            }
                                            Label {
                                                id: rowTitle
                                                anchors.left: rowIcon.right
                                                anchors.leftMargin: Math.round(8 * win.pt)
                                                anchors.verticalCenter: parent.verticalCenter
                                                width: Math.min(implicitWidth, row.width - x - Math.round(12 * win.pt) - Math.min(rowSub.implicitWidth, row.width * 0.35))
                                                text: row.modelData.title
                                                color: row.on ? Theme.accentText : Theme.fg
                                            }
                                            Label {
                                                id: rowSub
                                                anchors.left: rowTitle.right
                                                anchors.leftMargin: Math.round(6 * win.pt)
                                                anchors.right: parent.right
                                                anchors.rightMargin: Math.round(10 * win.pt)
                                                anchors.verticalCenter: parent.verticalCenter
                                                text: row.modelData.kind === "file" ? "— " + row.modelData.subtitle : row.modelData.subtitle ? "— " + row.modelData.subtitle : ""
                                                elide: Text.ElideMiddle
                                                color: row.on ? Qt.rgba(1, 1, 1, 0.75) : Theme.fgSecondary
                                            }
                                        }
                                    }
                                }
                            }
                            Label {
                                visible: !Search.filesDone && !win.prompt
                                x: Math.round(10 * win.pt)
                                height: win.rowH
                                text: "Searching files…"
                                color: Theme.fgSecondary
                            }
                            Label {
                                visible: Search.filesDone && Search.filesError === "noindex" && !win.prompt && !win.mode
                                x: Math.round(10 * win.pt)
                                width: rows.width - 2 * x
                                height: win.rowH
                                text: "Files aren't indexed yet (Settings > Search)."
                                color: Theme.fgSecondary
                            }
                        }
                    }

                    Rectangle {
                        x: list.x + list.width + Math.round(6 * win.pt)
                        y: Math.round(14 * win.pt)
                        width: 1
                        height: parent.height - 2 * y
                        color: Theme.menuSeparator
                    }

                    Label {
                        anchors.bottom: parent.bottom
                        anchors.bottomMargin: Math.round(10 * win.pt)
                        x: preview.x
                        width: preview.width
                        horizontalAlignment: Text.AlignHCenter
                        visible: !win.actsOpen
                        text: {
                            const r = win.current;
                            if (!r) return "";
                            const first = Search.actionsFor(r)[0];
                            return "Enter " + (first ? first.title : "Open") + "   Ctrl+K Actions";
                        }
                        color: Theme.fgSecondary
                        font.pointSize: Theme.smallFontSize
                    }

                    // --- preview ---
                    Item {
                        id: preview
                        // The action panel covers it (glass shows what's under).
                        opacity: win.actsOpen ? 0 : 1
                        x: list.x + list.width + Math.round(14 * win.pt)
                        y: Math.round(14 * win.pt)
                        width: parent.width - x - Math.round(14 * win.pt)
                        height: parent.height - 2 * y - Math.round(24 * win.pt)
                        clip: true
                        readonly property var r: win.current
                        readonly property var f: r && r.kind === "file" ? r.file : null
                        readonly property var pv: f && Search.preview.path === f.path ? Search.preview : ({})

                        Column {
                            width: parent.width
                            spacing: Math.round(8 * win.pt)
                            visible: !!preview.r

                            Item {
                                width: parent.width
                                height: Math.min(Math.round(170 * win.pt), preview.height * 0.5)
                                Image {
                                    id: bigImg
                                    anchors.fill: parent
                                    visible: status === Image.Ready
                                    fillMode: Image.PreserveAspectFit
                                    asynchronous: true
                                    sourceSize: Qt.size(640, 640)
                                    source: !preview.f ? (preview.r && (preview.r.bigImage || preview.r.image) ? (preview.r.bigImage || preview.r.image) : "")
                                          : preview.f.kind === "image" ? "file://" + preview.f.path
                                          : preview.pv.thumb ? "file://" + preview.pv.thumb : ""
                                }
                                Label {
                                    anchors.fill: parent
                                    visible: !!(preview.r && (preview.r.glyph || preview.r.kind === "font"))
                                    horizontalAlignment: Text.AlignHCenter
                                    verticalAlignment: Text.AlignVCenter
                                    wrapMode: Text.Wrap
                                    elide: Text.ElideNone
                                    renderType: Text.QtRendering
                                    text: !preview.r ? "" : preview.r.glyph ? preview.r.glyph : "Aa Bb Cc\nThe quick brown fox jumps over the lazy dog\n0123456789"
                                    font.family: preview.r && preview.r.kind === "font" ? preview.r.family : Theme.fontFamily
                                    font.pointSize: preview.r && preview.r.glyph ? 72 : Theme.fontSize + 6
                                    fontSizeMode: Text.Fit
                                    minimumPointSize: 9
                                }
                                Icon {
                                    anchors.centerIn: parent
                                    visible: !bigImg.visible && preview.r && preview.r.kind !== "calc" && !preview.r.glyph && preview.r.kind !== "font"
                                    implicitSize: Math.round(96 * win.pt)
                                    name: preview.r ? preview.r.icon : ""
                                    fallback: "text-x-generic"
                                }
                                Label {
                                    anchors.fill: parent
                                    visible: preview.r && preview.r.kind === "calc"
                                    horizontalAlignment: Text.AlignHCenter
                                    wrapMode: Text.Wrap
                                    elide: Text.ElideNone
                                    font.pointSize: Theme.fontSize + 14
                                    font.weight: Font.Light
                                    text: preview.r && preview.r.kind === "calc" ? preview.r.result : ""
                                    fontSizeMode: Text.Fit
                                    minimumPointSize: 10
                                }
                            }
                            Label {
                                width: parent.width
                                horizontalAlignment: Text.AlignHCenter
                                text: preview.r ? (preview.r.kind === "calc" ? preview.r.expr : preview.r.title) : ""
                                font.weight: Font.DemiBold
                                font.pointSize: Theme.fontSize + 1
                                wrapMode: Text.Wrap
                                maximumLineCount: 2
                            }
                            Label {
                                width: parent.width
                                horizontalAlignment: Text.AlignHCenter
                                color: Theme.fgSecondary
                                wrapMode: Text.Wrap
                                maximumLineCount: 3
                                text: {
                                    const r = preview.r;
                                    if (!r) return "";
                                    if (r.kind === "app") return (r.entry.comment || r.entry.genericName || "Application");
                                    if (r.kind === "settings") return "Opens " + r.title + " in Settings";
                                    if (r.kind === "action") return r.item.keys ? "Shortcut: " + r.item.keys : "Runs this action";
                                    if (r.kind === "calc") return "Enter copies the result";
                                    if (r.kind === "web") return "Opens a web search in your browser";
                                    if (r.kind === "ask") return "The assistant answers in the voice panel. Change the model in Settings > AI.";
                                    if (r.kind === "mode") return "Lists " + r.title.toLowerCase() + " here; type “" + r.mode + " ” and then what to look for";
                                    if (r.kind === "system") return r.act === "lock" || r.act === "suspend" ? "Right away" : "Asks first";
                                    if (r.kind === "window") return r.subtitle;
                                    if (r.kind === "clip") return r.clip.pinned ? "Pinned · Enter copies it" : "Enter copies it";
                                    if (r.kind === "media") return r.body || r.player.identity;
                                    if (r.kind === "emoji") return r.subtitle;
                                    if (r.kind === "snippet") return (r.snippet.keyword ? "Keyword “" + r.snippet.keyword + "” · " : "") + "Enter " + (Search.cfg.pasteOnEnter ? "pastes" : "copies") + " it";
                                    if (r.kind === "quicklink") return r.query ? "Opens " + Search.qlUrl(r.ql, r.query) : r.ql.url;
                                    if (r.kind === "process") return r.subtitle + ". Enter asks it to quit; Ctrl+K > Force Quit stops it at once.";
                                    if (r.kind === "font") return "Ctrl+C copies the name";
                                    if (r.kind === "bookmark") return r.url;
                                    if (r.kind === "cmd") return "Command";
                                    if (r.kind === "script") return r.script.path;
                                    return "";
                                }
                                visible: text !== ""
                            }
                            // File details, Finder-style.
                            Grid {
                                visible: !!preview.f
                                columns: 2
                                columnSpacing: Math.round(8 * win.pt)
                                rowSpacing: 2
                                anchors.horizontalCenter: parent.horizontalCenter
                                Repeater {
                                    model: preview.f ? [
                                        ["Kind", preview.f.kind === "folder" ? "Folder" : (preview.f.mime || "")],
                                        ["Size", preview.f.kind === "folder" ? (preview.pv.items !== undefined ? preview.pv.items + (preview.pv.items === 1 ? " item" : " items") : "") : win.size(preview.f.size)],
                                        ["Modified", preview.f.mtime ? new Date(preview.f.mtime * 1000).toLocaleString(Qt.locale(), Locale.ShortFormat) : ""],
                                        ["Where", win.prettyDir(preview.f.dir)]
                                    ].filter(x => x[1]).reduce((a, x) => a.concat(x), []) : []
                                    Label {
                                        required property var modelData
                                        required property int index
                                        text: modelData
                                        color: index % 2 === 0 ? Theme.fgSecondary : Theme.fg
                                        horizontalAlignment: index % 2 === 0 ? Text.AlignRight : Text.AlignLeft
                                        font.pointSize: Theme.smallFontSize
                                        width: index % 2 === 0 ? Math.round(60 * win.pt) : preview.width - Math.round(76 * win.pt)
                                        elide: Text.ElideMiddle
                                    }
                                }
                            }
                            Label {
                                width: parent.width
                                visible: text !== ""
                                text: preview.f ? (preview.f.snippet || preview.pv.text || "")
                                    : preview.r && (preview.r.kind === "clip" || preview.r.kind === "emoji") ? (preview.r.body || "")
                                    : preview.r && preview.r.kind === "snippet" ? Search.expand(preview.r.snippet.text) : ""
                                color: Theme.fgDim
                                font.pointSize: Theme.smallFontSize
                                wrapMode: Text.Wrap
                                elide: Text.ElideRight
                                maximumLineCount: 8
                                textFormat: Text.PlainText
                            }
                        }
                    }
                }

            }

            // --- the action panel (Ctrl+K), over the results' bottom right ---
            GlassFrame {
                id: actPanel
                visible: win.actsOpen
                // Nearly opaque: it sits over the preview.
                tint: Theme.glassColor(Theme.dark ? Qt.rgba(0.11, 0.115, 0.13, 1) : Qt.rgba(0.98, 0.98, 0.985, 1), 0.97)
                width: Math.round(290 * win.pt)
                height: actCol.implicitHeight + 2 * Math.round(6 * win.pt)
                radius: Math.round(14 * win.pt)
                x: stage.width - width - Math.round(10 * win.pt)
                y: Math.max(fieldGlass.height + Math.round(6 * win.pt), pane.y + pane.height - height - Math.round(34 * win.pt))
                z: 10
                MouseArea { anchors.fill: parent; onPressed: mouse => mouse.accepted = true }
                Column {
                    id: actCol
                    x: Math.round(6 * win.pt)
                    y: Math.round(6 * win.pt)
                    width: parent.width - 2 * x
                    Label {
                        x: Math.round(8 * win.pt)
                        height: win.headerH
                        width: parent.width - 2 * x
                        text: win.actsFor ? win.actsFor.title : ""
                        color: Theme.fgSecondary
                        font.pointSize: Theme.smallFontSize
                        font.weight: Font.DemiBold
                        verticalAlignment: Text.AlignVCenter
                    }
                    Repeater {
                        model: win.acts
                        MouseArea {
                            id: actRow
                            required property var modelData
                            required property int index
                            readonly property bool on: index === win.actSel
                            width: actCol.width
                            height: win.rowH
                            hoverEnabled: true
                            onPositionChanged: win.actSel = index
                            onClicked: win.runAct(index)
                            Rectangle {
                                anchors.fill: parent
                                radius: Math.round(8 * win.pt)
                                color: actRow.on ? Theme.accent : "transparent"
                            }
                            Icon {
                                id: actIcon
                                x: Math.round(8 * win.pt)
                                anchors.verticalCenter: parent.verticalCenter
                                implicitSize: Math.round(16 * win.pt)
                                name: actRow.modelData.icon
                                fallback: "system-run"
                            }
                            Label {
                                anchors.left: actIcon.right
                                anchors.leftMargin: Math.round(8 * win.pt)
                                anchors.right: actKeys.left
                                anchors.rightMargin: Math.round(6 * win.pt)
                                anchors.verticalCenter: parent.verticalCenter
                                text: actRow.modelData.title
                                color: actRow.on ? Theme.accentText : Theme.fg
                            }
                            Label {
                                id: actKeys
                                anchors.right: parent.right
                                anchors.rightMargin: Math.round(10 * win.pt)
                                anchors.verticalCenter: parent.verticalCenter
                                text: actRow.index === 0 ? "Enter" : actRow.modelData.keys
                                color: actRow.on ? Qt.rgba(1, 1, 1, 0.75) : Theme.fgSecondary
                                font.pointSize: Theme.smallFontSize
                            }
                        }
                    }
                }
            }
        }

        function size(b) {
            if (!b) return "";
            const u = ["bytes", "KB", "MB", "GB", "TB"];
            let i = 0;
            while (b >= 1000 && i < u.length - 1) { b /= 1000; i++; }
            return (i === 0 ? b : b.toFixed(b >= 100 ? 0 : 1)) + " " + u[i];
        }
    }
}
