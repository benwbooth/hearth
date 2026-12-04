import QtQuick
import QtQuick.Layouts
import Quickshell
import Quickshell.Wayland
import "../widgets"
import "../services"
import ".."

// Search (services/Search.qml, README "Search"), laid out like Vicinae: one
// panel centred on the focused screen, the field across its top, results
// grouped below it (Top Hit, Applications, Commands, System Settings,
// Actions, Documents, Folders, Images, Other, the calculator, web
// suggestions, Ask hearth) with what each one is on its right, and a footer
// naming where you are, what Enter does and Ctrl+K for the rest.
//
// Keys: ↑ ↓ choose, Ctrl+↑ Ctrl+↓ (or Super) jump between groups, Enter opens,
// Ctrl+Enter shows the file in the file manager, Ctrl+C copies a file's path or a
// result, Ctrl+K (or a right-click) lists everything you can do with the
// result, Esc closes that list, clears the field, then closes.
//
// An empty field shows your Favorites, then every app. A mode's keyword and
// a space ("clip ", "win ", "media ") lists clipboard history, open windows
// or media players instead (services/Search.qml's `modes`); modes with text
// or pictures to show get a detail pane beside the list.
//
// Motion: a quick fade with a slight grow (180 ms) in, 120 ms out.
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
        readonly property color tint: Theme.glassColor(Theme.dark ? Qt.rgba(0.12, 0.125, 0.14, 1) : Qt.rgba(0.97, 0.97, 0.975, 1), 0.9)
        readonly property int panelW: Math.round(760 * pt)
        readonly property int panelH: Math.round(470 * pt)
        readonly property int fieldH: Math.round(54 * pt)
        readonly property int footerH: Math.round(40 * pt)
        readonly property int rowH: Math.round(40 * pt)
        readonly property int headerH: Math.round(28 * pt)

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
            if (!q.trim()) {
                const favs = Search.favoriteResults, fk = favs.map(r => r.key);
                const e = [];
                if (favs.length) e.push({ title: "Favorites", items: favs });
                if (c.apps) e.push({ title: "Applications", items: Search.allApps.filter(r => fk.indexOf(r.key) < 0) });
                return e;
            }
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
            if (a) a.run(); else Quickshell.execDetached(["hearth-clipboard", "copy-text", r.title]);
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
                    stage.scale = 0.97;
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

        // A click outside the panel closes Search.
        MouseArea {
            anchors.fill: parent
            onPressed: Search.open = false
        }

        // Rows and their group headers in one list (a ListView only makes
        // the rows on screen: the empty field lists every app).
        readonly property var entries: {
            const out = [];
            let n = 0;
            for (const g of groups) {
                out.push({ header: g.title });
                for (const r of g.items) out.push({ r: r, i: n++ });
            }
            return out;
        }
        function entryOf(i) {
            for (let k = 0; k < entries.length; k++) if (!entries[k].header && entries[k].i === i) return k;
            return -1;
        }
        function reveal() {
            const k = entryOf(sel);
            if (k < 0) return;
            // A group's first row brings its header along.
            if (k > 0 && entries[k - 1].header) list.positionViewAtIndex(k - 1, ListView.Contain);
            list.positionViewAtIndex(k, ListView.Contain);
        }
        onSelChanged: reveal()
        onEntriesChanged: Qt.callLater(reveal)

        // What kind of thing a row is, on its right (Vicinae's accessory).
        function accessory(r) {
            switch (r.kind) {
            case "app": return "Application";
            case "settings": return "Settings";
            case "action": return r.item && r.item.keys ? r.item.keys : "Action";
            case "cmd": case "system": case "mode": case "script": return "Command";
            case "file": return ({ folder: "Folder", image: "Image", document: "Document", pdf: "PDF", music: "Music", video: "Video" })[r.file.kind] || "File";
            case "calc": return "Calculator";
            case "web": return "Suggestion";
            case "ask": return "Assistant";
            case "quicklink": return "Quicklink";
            case "snippet": return "Snippet";
            case "window": return "Window";
            case "bookmark": return "Bookmark";
            case "process": return "Process";
            case "media": return "Media";
            }
            return "";
        }
        // Modes whose results need room to show (text, glyphs, previews)
        // get a detail pane beside the list, like Vicinae's clipboard view;
        // so does any search that found files (for the whole list, so the
        // layout doesn't jump as the selection moves between apps and files).
        readonly property bool detail: mode ? ["clip", "emoji", "snip", "font", "calc", "media"].indexOf(mode.mode.key) >= 0
                                            : flat.some(r => r.kind === "file")
        readonly property var primary: current ? Search.actionsFor(current)[0] : null

        component Keycap: Rectangle {
            property alias text: capLabel.text
            implicitWidth: Math.max(implicitHeight, capLabel.implicitWidth + Math.round(10 * win.pt))
            implicitHeight: Math.round(22 * win.pt)
            radius: Math.round(5 * win.pt)
            color: Qt.rgba(Theme.fg.r, Theme.fg.g, Theme.fg.b, 0.1)
            Label {
                id: capLabel
                anchors.centerIn: parent
                color: Theme.fgSecondary
                font.pointSize: Theme.smallFontSize
            }
        }

        Item {
            id: stage
            width: win.panelW
            height: win.panelH
            x: Math.round((win.width - width) / 2)
            y: Math.round((win.height - height) * 0.42)
            opacity: 0
            transform: Translate { x: 0.001; y: 0.001 }

            ParallelAnimation {
                id: openAnim
                NumberAnimation { target: stage; property: "opacity"; to: 1; duration: 140; easing.type: Easing.OutCubic }
                NumberAnimation { target: stage; property: "scale"; from: 0.97; to: 1; duration: 180; easing.type: Easing.OutCubic }
            }
            ParallelAnimation {
                id: closeAnim
                NumberAnimation { target: stage; property: "opacity"; to: 0; duration: 120; easing.type: Easing.InCubic }
                NumberAnimation { target: stage; property: "scale"; to: 0.98; duration: 120; easing.type: Easing.InCubic }
            }

            // Swallow clicks inside so they don't close it.
            MouseArea { anchors.fill: parent; onPressed: mouse => { mouse.accepted = true; win.actsOpen = false; } }

            GlassFrame {
                id: panel
                anchors.fill: parent
                tint: win.tint
                // Vicinae-solid: the full tint even over arbor's real glass.
                realGlassTint: 1
                radius: Math.round(12 * win.pt)
                clip: true

                // --- the field ---
                Item {
                    id: fieldRow
                    width: parent.width
                    height: win.fieldH

                    TextInput {
                        id: field
                        x: Math.round(20 * win.pt)
                        width: parent.width - 2 * x
                        anchors.verticalCenter: parent.verticalCenter
                        renderType: Text.NativeRendering
                        color: Theme.fg
                        selectionColor: Theme.accentDim
                        selectedTextColor: Theme.fg
                        font.family: Theme.fontFamily
                        font.pointSize: Theme.fontSize + 4
                        clip: true
                        onTextEdited: { if (win.prompt) return; Search.search(text); win.sel = 0; win.actsOpen = false; }

                        Label {
                            anchors.fill: parent
                            visible: !field.text
                            text: win.prompt ? "Type, then Enter (Esc cancels)" : "Search for anything…"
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
                                if (field.text) { field.text = ""; Search.search(""); win.sel = 0; } else Search.open = false;
                                e.accepted = true;
                            }
                            else if (cmd && e.key === Qt.Key_C && !field.selectedText) { win.copy(win.current); e.accepted = true; }
                        }
                    }
                }
                Rectangle { y: fieldRow.height; width: parent.width; height: 1; color: Theme.menuSeparator }

                // --- results ---
                ListView {
                    id: list
                    x: Math.round(8 * win.pt)
                    y: fieldRow.height + 1 + Math.round(6 * win.pt)
                    width: (win.detail ? Math.round(parent.width * 0.4) : parent.width) - 2 * x
                    height: footer.y - y - Math.round(6 * win.pt)
                    clip: true
                    boundsBehavior: Flickable.StopAtBounds
                    model: win.entries
                    delegate: MouseArea {
                        id: row
                        required property var modelData
                        readonly property bool header: !!modelData.header
                        readonly property var r: modelData.r || null
                        readonly property bool on: !header && modelData.i === win.sel
                        width: list.width
                        height: header ? win.headerH : win.rowH
                        hoverEnabled: !header
                        acceptedButtons: header ? Qt.NoButton : (Qt.LeftButton | Qt.RightButton)
                        onPositionChanged: if (!header && !win.actsOpen) win.sel = modelData.i
                        onClicked: mouse => {
                            if (mouse.button === Qt.RightButton) { win.sel = modelData.i; win.openActions(r); }
                            else Search.activate(r);
                        }

                        Label {
                            visible: row.header
                            x: Math.round(10 * win.pt)
                            anchors.bottom: parent.bottom
                            anchors.bottomMargin: Math.round(4 * win.pt)
                            text: row.modelData.header || ""
                            color: Theme.fgSecondary
                            font.pointSize: Theme.smallFontSize
                            font.weight: Font.DemiBold
                        }

                        Rectangle {
                            anchors.fill: parent
                            visible: row.on
                            radius: Math.round(8 * win.pt)
                            color: Qt.rgba(Theme.fg.r, Theme.fg.g, Theme.fg.b, Theme.dark ? 0.1 : 0.08)
                        }
                        Item {
                            id: rowIcon
                            visible: !row.header
                            x: Math.round(10 * win.pt)
                            width: Math.round(24 * win.pt)
                            height: width
                            anchors.verticalCenter: parent.verticalCenter
                            Icon {
                                anchors.fill: parent
                                implicitSize: parent.width
                                name: row.r ? row.r.icon : ""
                                fallback: row.r && row.r.kind === "file" ? "text-x-generic" : "application-x-executable"
                                visible: !!row.r && !row.r.image && !row.r.glyph
                            }
                            Label {
                                anchors.centerIn: parent
                                visible: !!row.r && !!row.r.glyph
                                text: row.r && row.r.glyph || ""
                                font.pointSize: Theme.fontSize + 4
                                renderType: Text.QtRendering
                            }
                            Image {
                                anchors.fill: parent
                                visible: !!row.r && !!row.r.image
                                source: row.r && row.r.image || ""
                                sourceSize: Qt.size(64, 64)
                                asynchronous: true
                                fillMode: Image.PreserveAspectCrop
                            }
                        }
                        Label {
                            id: rowTitle
                            visible: !row.header
                            anchors.left: rowIcon.right
                            anchors.leftMargin: Math.round(12 * win.pt)
                            anchors.verticalCenter: parent.verticalCenter
                            width: Math.min(implicitWidth, rowAcc.x - x - Math.round(12 * win.pt))
                            text: row.r ? row.r.title : ""
                            color: Theme.fg
                            font.pointSize: Theme.fontSize + 1
                        }
                        Label {
                            visible: !row.header && text !== ""
                            anchors.left: rowTitle.right
                            anchors.leftMargin: Math.round(10 * win.pt)
                            anchors.right: rowAcc.left
                            anchors.rightMargin: Math.round(12 * win.pt)
                            anchors.verticalCenter: parent.verticalCenter
                            // Apps say what they are on the right; their
                            // comment would only repeat it.
                            text: row.r && row.r.kind !== "app" ? (row.r.subtitle || "") : ""
                            elide: Text.ElideMiddle
                            color: Theme.fgSecondary
                        }
                        Label {
                            id: rowAcc
                            visible: !row.header
                            anchors.right: parent.right
                            anchors.rightMargin: Math.round(12 * win.pt)
                            anchors.verticalCenter: parent.verticalCenter
                            text: row.r && !win.detail ? win.accessory(row.r) : ""
                            color: Theme.fgSecondary
                        }
                    }
                }
                ScrollAssist { flickable: list }

                Rectangle {
                    visible: win.detail
                    x: list.x + list.width + Math.round(8 * win.pt)
                    y: list.y
                    width: 1
                    height: list.height
                    color: Theme.menuSeparator
                }

                // --- detail (modes only) ---
                Item {
                    id: preview
                    visible: win.detail
                    x: list.x + list.width + Math.round(24 * win.pt)
                    y: list.y + Math.round(10 * win.pt)
                    width: parent.width - x - Math.round(24 * win.pt)
                    height: list.height - Math.round(20 * win.pt)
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
                                verticalAlignment: Text.AlignVCenter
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
                                if (r.kind === "calc") return "Enter copies the result";
                                if (r.kind === "clip") return r.clip.pinned ? "Pinned · Enter copies it" : "Enter copies it";
                                if (r.kind === "media") return r.body || r.player.identity;
                                if (r.kind === "emoji") return r.subtitle;
                                if (r.kind === "snippet") return (r.snippet.keyword ? "Keyword “" + r.snippet.keyword + "” · " : "") + "Enter " + (Search.cfg.pasteOnEnter ? "pastes" : "copies") + " it";
                                if (r.kind === "font") return "Ctrl+C copies the name";
                                if (r.kind === "file") return "";
                                if (r.kind === "app") return (r.entry.comment || r.entry.genericName || "Application");
                                if (r.kind === "settings") return "Opens " + r.title + " in Settings";
                                if (r.kind === "action") return r.item.keys ? "Shortcut: " + r.item.keys : "Runs this action";
                                if (r.kind === "web") return "Opens a web search in your browser";
                                if (r.kind === "ask") return "The assistant answers in the voice panel. Change the model in Settings > AI.";
                                if (r.kind === "mode") return "Lists " + r.title.toLowerCase() + " here; type “" + r.mode + " ” and then what to look for";
                                if (r.kind === "system") return r.act === "lock" || r.act === "suspend" ? "Right away" : "Asks first";
                                if (r.kind === "quicklink") return r.query ? "Opens " + Search.qlUrl(r.ql, r.query) : r.ql.url;
                                if (r.kind === "bookmark") return r.url;
                                if (r.kind === "script") return r.script.path;
                                return r.subtitle || "";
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
                            maximumLineCount: 12
                            textFormat: Text.PlainText
                        }
                    }
                }

                // --- footer: where you are, Enter's action, Actions ---
                Rectangle {
                    id: footer
                    y: parent.height - height
                    width: parent.width
                    height: win.footerH
                    color: Qt.rgba(0, 0, 0, Theme.dark ? 0.14 : 0.035)
                    Rectangle { width: parent.width; height: 1; color: Theme.menuSeparator }

                    Icon {
                        id: footIcon
                        x: Math.round(16 * win.pt)
                        anchors.verticalCenter: parent.verticalCenter
                        implicitSize: Math.round(18 * win.pt)
                        name: win.mode ? (win.mode.mode.icon || "search") : "search"
                        fallback: "edit-find"
                    }
                    Label {
                        anchors.left: footIcon.right
                        anchors.leftMargin: Math.round(8 * win.pt)
                        anchors.right: footRight.left
                        anchors.rightMargin: Math.round(12 * win.pt)
                        anchors.verticalCenter: parent.verticalCenter
                        color: Theme.fgSecondary
                        text: win.prompt ? win.prompt.title
                            : win.mode ? win.mode.mode.title
                            : !Search.filesDone ? "Searching files…"
                            : Search.filesError === "noindex" && win.q.trim() ? "Files aren't indexed yet (Settings > Search)"
                            : "Search"
                    }
                    Row {
                        id: footRight
                        anchors.right: parent.right
                        anchors.rightMargin: Math.round(12 * win.pt)
                        anchors.verticalCenter: parent.verticalCenter
                        spacing: Math.round(6 * win.pt)
                        visible: !!win.current && !win.prompt
                        Label {
                            anchors.verticalCenter: parent.verticalCenter
                            text: win.primary ? win.primary.title : "Open"
                            color: Theme.fg
                        }
                        Keycap { anchors.verticalCenter: parent.verticalCenter; text: "↵" }
                        Rectangle {
                            anchors.verticalCenter: parent.verticalCenter
                            width: 1
                            height: Math.round(16 * win.pt)
                            color: Theme.menuSeparator
                        }
                        Label {
                            anchors.verticalCenter: parent.verticalCenter
                            text: "Actions"
                            color: Theme.fgSecondary
                        }
                        Keycap { anchors.verticalCenter: parent.verticalCenter; text: "Ctrl" }
                        Keycap { anchors.verticalCenter: parent.verticalCenter; text: "K" }
                    }
                }
            }

            // --- the action panel (Ctrl+K), bottom right above the footer ---
            GlassFrame {
                id: actPanel
                visible: win.actsOpen
                realGlassTint: 1
                tint: Theme.glassColor(Theme.dark ? Qt.rgba(0.14, 0.145, 0.16, 1) : Qt.rgba(0.98, 0.98, 0.985, 1), 0.97)
                width: Math.round(300 * win.pt)
                height: actCol.implicitHeight + 2 * Math.round(6 * win.pt)
                radius: Math.round(10 * win.pt)
                x: stage.width - width - Math.round(10 * win.pt)
                y: Math.max(win.fieldH, stage.height - win.footerH - height - Math.round(8 * win.pt))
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
                            height: Math.round(34 * win.pt)
                            hoverEnabled: true
                            onPositionChanged: win.actSel = index
                            onClicked: win.runAct(index)
                            Rectangle {
                                anchors.fill: parent
                                radius: Math.round(6 * win.pt)
                                visible: actRow.on
                                color: Qt.rgba(Theme.fg.r, Theme.fg.g, Theme.fg.b, Theme.dark ? 0.1 : 0.08)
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
                                anchors.leftMargin: Math.round(10 * win.pt)
                                anchors.right: actKeys.left
                                anchors.rightMargin: Math.round(6 * win.pt)
                                anchors.verticalCenter: parent.verticalCenter
                                text: actRow.modelData.title
                                color: Theme.fg
                            }
                            Keycap {
                                id: actKeys
                                visible: text !== ""
                                anchors.right: parent.right
                                anchors.rightMargin: Math.round(8 * win.pt)
                                anchors.verticalCenter: parent.verticalCenter
                                text: actRow.index === 0 ? "↵" : (actRow.modelData.keys || "")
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
