import QtQuick
import QtQuick.Layouts
import Quickshell
import Quickshell.Io
import Quickshell.Wayland
import "../widgets"
import "../services"
import ".."

// The docking tutorial: a hands-on tour of arbor's docking (the way the
// macOS app TrellisWM works). A guide card under the menu bar explains one
// thing at a time and opens practice windows to try it on; each step
// watches what you do (through arbor's window list and docking state) and
// ticks itself off, so you learn by doing. "Show me" does the step for you,
// Back and Skip move around, Esc-free: closing the card ends the tour.
//
// Opened from Settings > Docking, the menu bar's docking menu, Help, the
// welcome tour, or `hearth-ipc call docking tutorial`.
Scope {
    id: root
    property bool open: false
    property int step: 0
    property bool stepDone: false
    // What a step compares against, taken when it starts (a width, a count).
    property var baseline: null
    // Practice windows that are open ("A", "B", "C", "D").
    property var practice: []
    // Practice windows already moved apart (new floating windows open
    // centred, so B would hide A).
    property var spread: []
    // The guide card's corner: the bottom right, or the bottom left (its ⇄
    // button), out of the way of the windows being dragged.
    property bool cardLeft: false

    Connections {
        target: Docking
        function onTutorialRequested() { root.start(); }
    }

    // Once: the first time hearth runs on an arbor that has docking, the
    // tour opens by itself (its first page turns docking on or says it's
    // on), so nobody has to find it. Not in test shells.
    Timer {
        interval: 6000
        running: Settings.loaded && Docking.supported && !Settings.docking.tutorialOffered
                 && !Settings.docking.tutorialDone && !root.open
                 && Quickshell.env("HEARTH_SESSION_DRYRUN") !== "1"
        onTriggered: {
            Settings.set("docking.tutorialOffered", true);
            root.start();
        }
    }

    // The workspace you were on: the tour runs on an empty one of its own
    // (your floating windows would cover the docked practice windows and
    // the gap between them), and goes back when it ends.
    property var homeWorkspace: null
    function start() {
        if (!root.open) {
            const ws = Compositor.focusedWorkspace;
            root.homeWorkspace = ws ? ws.id : null;
            const busy = ws && Compositor.windowsOn(ws.id).length > 0;
            if (busy) Compositor.focusEmptyWorkspace();
        }
        root.step = 0;
        root.stepDone = false;
        root.open = true;
    }
    function finish() {
        Settings.set("docking.tutorialDone", true);
        root.practice = [];
        root.spread = [];
        if (root.homeWorkspace !== null) Compositor.focusWorkspace(root.homeWorkspace);
        root.homeWorkspace = null;
        root.open = false;
    }

    // --- practice windows and what arbor says about them ---
    readonly property string titlePrefix: "Docking practice "
    function win(letter) { return Compositor.windows.find(w => w.title === root.titlePrefix + letter) || null; }
    function docked(w) { return !!w && !w.floating; }
    function tabbed(a, b) {
        return docked(a) && docked(b) && !!a.at && !!b.at && !!a.size && !!b.size
            && Math.abs(a.at[0] - b.at[0]) < 2 && Math.abs(a.at[1] - b.at[1]) < 2
            && Math.abs(a.size[0] - b.size[0]) < 2 && Math.abs(a.size[1] - b.size[1]) < 2;
    }
    function openPractice(letters) {
        const p = root.practice.slice();
        for (const l of letters) if (p.indexOf(l) < 0) p.push(l);
        root.practice = p;
    }
    function act(name, args) { Compositor.arborAction(name, args || {}); }
    function idOf(letter) { const w = root.win(letter); return w ? Number(w.id) : null; }

    readonly property string keysNote: Settings.docking.keys ? "" : " (The Ctrl+Alt keys are off in Settings > Docking; use the Docking menu instead.)"

    // Every step: title, what it is (body), what to do (todo), the picture
    // (art), enter(), done() and showMe() (null: needs your hands).
    readonly property var steps: [
        { title: "Docking, in five minutes",
          art: "intro",
          body: "Floating windows overlap like sheets of paper on a desk. Docked windows sit side by side and share the screen, never covering each other: drop one on the edge of another and they split the space. A camera can zoom out over your docked windows to show them all, and back in to one.\n\nDocking is optional. Turn it on here (or in Settings > Docking); turning it off later never moves your windows.",
          todo: Docking.enabled ? "Docking is on. Press Next to start." : "Press \"Turn on docking\" to start.",
          enter: () => {}, done: () => Docking.enabled, showMe: null },
        { title: "Two practice windows",
          art: "two",
          body: "These two windows are just for practice; nothing you do to them matters. Both float, like every new window. The tour has a workspace of its own, so your windows stay where they are; it takes you back when it ends.",
          todo: "Wait a moment for Practice A and B to appear.",
          enter: () => root.openPractice(["A", "B"]),
          done: () => !!root.win("A") && !!root.win("B"), showMe: null },
        { title: "Dock a window", setup: "floating",
          art: "dock",
          body: "Drag a window by its title bar (the strip at its top). As it nears the edge of another window, a blue box shows where it will go. Let go and they share the space side by side. Near the edge of the screen, it docks beside everything.",
          todo: "Drag Practice B onto the right edge of Practice A, then let go.",
          enter: () => {},
          done: () => root.docked(root.win("A")) && root.docked(root.win("B")),
          showMe: () => { root.act("MoveWindowToTiling", { id: root.idOf("A") }); root.act("MoveWindowToTiling", { id: root.idOf("B") }); } },
        { title: "Resize both at once", setup: "docked",
          art: "resize",
          body: "Between two docked windows is a gap. Drag it and one window grows while the other shrinks; nothing else moves.",
          todo: "Point at the gap between A and B (the pointer becomes ↔) and drag it sideways.",
          enter: () => { const a = root.win("A"); root.baseline = a && a.size ? a.size[0] : 0; },
          done: () => { const a = root.win("A"); return !!a && !!a.size && root.docked(a) && Math.abs(a.size[0] - root.baseline) > 40; },
          showMe: () => root.act("SetWindowWidth", { id: root.idOf("A"), change: { SetProportion: 35 } }) },
        { title: "Tabs: two windows in one place", setup: "docked",
          art: "tab",
          body: "Hold a window over a docked window, away from its edges, and keep still for half a second: the whole window lights up, and letting go makes them tabs. (When you pick B up, A grows into its space; that's normal.) Click a tab to switch, or press Super+, and Super+.",
          todo: "Drag Practice B over the middle of Practice A, keep still until all of A lights up blue, then let go.",
          enter: () => {},
          done: () => root.tabbed(root.win("A"), root.win("B")), showMe: null },
        { title: "Take a tab out again", setup: "docked",
          art: "untab",
          body: "A and B are tabs now: they share one place and you see one at a time. Pick up the tab you see and A shows again where they were; drop it near A's edge, or the screen's edge, and it docks beside A again.",
          todo: "Drag Practice B by its title bar to the left or right edge of the screen and let go.",
          // Tabs skipped: nothing to take out, go on.
          needsTabs: true,
          enter: () => { if (!root.tabbed(root.win("A"), root.win("B"))) Qt.callLater(() => root.go(root.step + 1)); },
          done: () => root.docked(root.win("A")) && root.docked(root.win("B")) && !root.tabbed(root.win("A"), root.win("B")),
          showMe: () => { root.act("MoveWindowToFloating", { id: root.idOf("B") }); root.act("MoveWindowToTiling", { id: root.idOf("B") }); } },
        { title: "Zoom out to see everything", setup: "docked",
          art: "zoom",
          body: "With many windows docked, each would get too small, so they spread beyond the screen and the camera follows the window you're in. Zoom out to see them all at once: tiny ones show as app icons. With just two windows everything already fits, so the view barely changes; that's fine.",
          todo: "Press Ctrl+Alt+Space; or hold Super and pinch two fingers together on the trackpad; or click the ⤢ button in the Docking menu (its icon is two side-by-side rectangles near the top right of the menu bar; or press \"Open the Docking menu\" below)." + root.keysNote,
          enter: () => {},
          done: () => Docking.showingAll || Docking.zoomed, showMe: () => Docking.showAll() },
        { title: "Step back in", setup: "docked",
          art: "zoomin",
          body: "Double-click a window to see it on its own, or step in a level at a time. Ctrl+Alt+Return shows the window you're in on its own; press it again to go back.",
          todo: "Press Ctrl+Alt+↓ (step in), or double-click Practice A's title bar." + root.keysNote,
          enter: () => {},
          done: () => !Docking.showingAll && !Docking.zoomed, showMe: () => Docking.zoomIn() },
        { title: "Back and forward", setup: "docked",
          art: "back",
          body: "The camera remembers where it has been, like a web browser: Back returns to the previous view and focus, Forward undoes that.",
          todo: "Press Ctrl+Alt+[ (Back), or click the ← button in the Docking menu (its icon is two side-by-side rectangles near the top right of the menu bar; or press \"Open the Docking menu\" below)." + root.keysNote,
          // Back needs somewhere to go back to: after a restart or Skip the
          // camera has no history yet, so make two moves (with two windows
          // they look the same).
          enter: () => { if (!Docking.canGoBack) root.runQueue([() => Docking.showAll(), () => Docking.frameWindow()]); },
          done: () => Docking.canGoForward, showMe: () => Docking.back() },
        { title: "Save a view", setup: "docked",
          art: "save",
          body: "Keep up to nine views you go back to often. A view remembers where the camera is and which window you were in. Numbers of saved views show next to the Docking icon in the menu bar.",
          todo: "Press Ctrl+Alt+Shift+1 to save this view as 1 (Ctrl+Alt+1 brings it back), or click 1 under Saved views in the Docking menu (its icon is two side-by-side rectangles near the top right of the menu bar; or press \"Open the Docking menu\" below)." + root.keysNote,
          enter: () => { root.baseline = Docking.savedViews.length; },
          done: () => Docking.savedViews.length > root.baseline, showMe: () => Docking.saveView(1) },
        { title: "Floating windows stay on top", setup: "docked",
          art: "desktop",
          body: "Windows you don't dock keep floating above the docked ones: dialogs, a calculator, a video. Hide them for a moment to see your docked windows unobstructed; click one of them in the Dock or Alt+Tab to it and they come back.",
          todo: "Practice C floats. Press Ctrl+Alt+D to hide the floating windows, or click the desktop button in the Docking menu (its icon is two side-by-side rectangles near the top right of the menu bar; or press \"Open the Docking menu\" below)." + root.keysNote,
          enter: () => root.openPractice(["C"]),
          done: () => Docking.desktopHidden, showMe: () => Docking.toggleDesktop() },
        { title: "Arrange everything at once", setup: "docked",
          art: "arrange",
          body: "Arrange Windows docks every floating window on this desktop into a neat grid, and evens out the sizes. Dialogs stay floating.",
          todo: "Choose Arrange Windows in the Docking menu (its icon is two side-by-side rectangles near the top right of the menu bar; or press \"Open the Docking menu\" below).",
          enter: () => { root.openPractice(["D"]); if (Docking.desktopHidden) Docking.toggleDesktop(); },
          done: () => root.docked(root.win("C")) && root.docked(root.win("D")), showMe: () => Docking.arrange() },
        { title: "Back to floating", setup: "arranged",
          art: "float",
          body: "Super+D floats the window you're in (or docks it, if it floats). Float All Windows undocks everything on this desktop, each window staying where it is: the way back to ordinary windows at any time.",
          todo: "Choose Float All Windows in the Docking menu (its icon is two side-by-side rectangles near the top right of the menu bar; or press \"Open the Docking menu\" below) (or press Super+D in each practice window).",
          enter: () => {},
          done: () => ["A", "B", "C", "D"].every(l => { const w = root.win(l); return !w || !root.docked(w); }),
          showMe: () => Docking.floatAll() },
        { title: "That's docking",
          art: "done",
          body: "Drag onto an edge: dock. Onto the middle and wait: tab. Drag the gap: resize. Ctrl+Alt+Space: everything. Ctrl+Alt+↑ ↓: step out and in. Ctrl+Alt+[ ]: back and forward. Ctrl+Alt+Shift+1…9 saves a view, Ctrl+Alt+1…9 goes to it. Ctrl+Alt+D: hide the floating windows. Super+D: dock or float.\n\nEverything is in Settings > Docking (with every key), the Docking menu in the menu bar, and Help (search \"dock\").",
          todo: "Press Done to close the practice windows.",
          enter: () => {}, done: () => false, showMe: null }
    ]
    readonly property var cur: steps[Math.max(0, Math.min(step, steps.length - 1))]
    // Point at the Docking menu in the menu bar while a step talks about it.
    Binding {
        target: Docking
        property: "attention"
        value: root.open && !root.stepDone && root.cur.todo.indexOf("Docking menu") >= 0
    }
    readonly property bool last: step >= steps.length - 1

    // Put the practice windows back the way a step starts ("floating": all
    // float side by side; "docked": A and B docked side by side, C and D
    // floating; "arranged": all docked), so a step can be tried again.
    // Actions go one by one (each is its own IPC connection).
    property var queue: []
    function runQueue(list) { root.queue = list; queueTimer.restart(); }
    Timer {
        id: queueTimer
        interval: 180
        repeat: true
        onTriggered: {
            if (!root.queue.length) { stop(); return; }
            // A step that returns false isn't ready yet: try it again next tick.
            if (root.queue[0]() === false) return;
            root.queue = root.queue.slice(1);
        }
    }
    function putBack(kind) {
        const ids = ["A", "B", "C", "D"].filter(l => root.practice.indexOf(l) >= 0).map(l => [l, root.idOf(l)]).filter(x => x[1] !== null);
        const steps = [];
        if (Docking.desktopHidden) steps.push(() => Docking.toggleDesktop());
        for (const [l, id] of ids) steps.push(() => root.act("MoveWindowToFloating", { id: id }));
        if (kind === "floating") {
            steps.push(() => { root.spread = []; });
        } else if (kind === "docked") {
            steps.push(() => { root.spread = []; });
            // Wait until every practice window floats and has been put in place.
            steps.push(() => root.spread.length >= root.practice.length);
            steps.push(() => root.act("MoveWindowToTiling", { id: root.idOf("A") }));
            steps.push(() => root.act("MoveWindowToTiling", { id: root.idOf("B") }));
        } else if (kind === "arranged") {
            steps.push(() => Docking.arrange());
        }
        steps.push(() => { root.stepDone = false; root.baseline = null; root.cur.enter(); });
        root.runQueue(steps);
    }

    function go(n) {
        root.step = Math.max(0, Math.min(n, root.steps.length - 1));
        root.stepDone = false;
        root.baseline = null;
        root.cur.enter();
    }
    // Back: the step before, with the practice windows put back the way it
    // starts (else it could count as done at once, or skip itself). "Take a
    // tab out" needs tabs, which only your drag can make: Back goes to the
    // tabs step instead.
    function back() {
        let n = root.step - 1;
        if (n > 0 && root.steps[n].needsTabs && !root.tabbed(root.win("A"), root.win("B"))) n--;
        root.step = Math.max(0, n);
        root.stepDone = false;
        root.baseline = null;
        advance.stop();
        if (root.cur.setup) root.putBack(root.cur.setup);
        else root.cur.enter();
    }

    // Watch for the step being done (window list and docking state change
    // in bursts while dragging; a short poll is simplest and cheap).
    Timer {
        interval: 250
        repeat: true
        running: root.open && !root.stepDone && root.step > 0 && !root.last
                 && root.spread.length >= root.practice.length && root.queue.length === 0
        onTriggered: {
            let ok = false;
            try { ok = !!root.cur.done(); } catch (e) { ok = false; }
            if (ok) { root.stepDone = true; advance.restart(); }
        }
    }
    // Move each practice window off the centre once it shows up.
    Timer {
        interval: 200
        repeat: true
        running: root.open && root.practice.length > root.spread.length
        onTriggered: {
            const scr = Compositor.focusedScreen;
            const sw = scr ? scr.width : 1920, sh = scr ? scr.height : 1080;
            const off = Math.min(420, sw * 0.12);
            // Where each one goes: x, y of its top left (working area px).
            const at = {
                A: [sw / 2 - off - 560, sh * 0.22], B: [sw / 2 + off, sh * 0.22],
                C: [sw / 2 - 280, sh * 0.12], D: [sw / 2 + off, sh * 0.45]
            };
            const done = root.spread.slice();
            for (const l of root.practice) {
                if (done.indexOf(l) >= 0) continue;
                const w = root.win(l);
                if (!w) continue;
                const id = Number(w.id);
                // arbor remembers where an app's window was: a practice
                // window docked last time would open docked. Float it.
                if (!w.floating) { root.act("MoveWindowToFloating", { id: id }); continue; }
                root.act("SetWindowWidth", { id: id, change: { SetFixed: 560 } });
                root.act("SetWindowHeight", { id: id, change: { SetFixed: 380 } });
                const p = at[l] || [sw / 2 - 280, sh * 0.3];
                root.act("MoveFloatingWindow", { id: id, x: { SetFixed: Math.max(0, p[0]) }, y: { SetFixed: Math.max(0, p[1]) } });
                done.push(l);
            }
            root.spread = done;
        }
    }
    Timer { id: advance; interval: 1100; onTriggered: if (root.stepDone && !root.last) root.go(root.step + 1) }

    // --- the practice windows ---
    Variants {
        model: root.open ? root.practice : []
        delegate: FloatingWindow {
            id: pw
            required property string modelData
            title: root.titlePrefix + modelData
            visible: true
            implicitWidth: 560
            implicitHeight: 380
            color: ({ A: "#2d6cdf", B: "#d9822b", C: "#8e44ad", D: "#16a085" })[modelData] || Theme.bg
            Item {
                anchors.fill: parent
                transform: Translate { x: 0.001; y: 0.001 }
                Column {
                    anchors.centerIn: parent
                    width: parent.width - 40
                    spacing: 10
                    Label {
                        anchors.horizontalCenter: parent.horizontalCenter
                        text: "Practice " + pw.modelData
                        color: "#ffffff"
                        font.pointSize: Theme.fontSize + 16
                        font.weight: Font.Bold
                    }
                    Label {
                        width: parent.width
                        horizontalAlignment: Text.AlignHCenter
                        text: root.cur.todo
                        color: Qt.rgba(1, 1, 1, 0.85)
                        wrapMode: Text.Wrap
                        elide: Text.ElideNone
                    }
                }
            }
        }
    }

    // --- the guide card ---
    LazyLoader {
        active: root.open
        PanelWindow {
            id: card
            screen: Compositor.focusedScreen
            anchors.bottom: true
            anchors.right: !root.cardLeft
            anchors.left: root.cardLeft
            margins.bottom: Math.round(70 * Theme.pt)
            margins.right: Math.round(16 * Theme.pt)
            margins.left: Math.round(16 * Theme.pt)
            exclusionMode: ExclusionMode.Normal
            exclusiveZone: 0
            WlrLayershell.layer: WlrLayer.Overlay
            WlrLayershell.namespace: "hearth-docking-tutorial"
            WlrLayershell.keyboardFocus: WlrKeyboardFocus.None
            color: "transparent"
            implicitWidth: frame.width + 2 * frame.shadowPad
            implicitHeight: frame.height + 2 * frame.shadowPad

            GlassFrame {
                id: frame
                x: shadowPad
                y: shadowPad
                width: Math.round(720 * Theme.pt)
                height: content.implicitHeight + Math.round(32 * Theme.pt)
                radius: Math.round(18 * Theme.pt)
                transform: Translate { x: 0.001; y: 0.001 }

                RowLayout {
                    id: content
                    x: Math.round(16 * Theme.pt)
                    y: Math.round(16 * Theme.pt)
                    width: parent.width - Math.round(32 * Theme.pt)
                    spacing: Math.round(16 * Theme.pt)

                    TutorialArt {
                        id: artBox
                        Layout.alignment: Qt.AlignTop
                        kind: root.cur.art
                        done: root.stepDone
                    }

                    ColumnLayout {
                        Layout.fillWidth: true
                        // Never wider than the card: long button rows wrap below.
                        Layout.maximumWidth: content.width - artBox.width - content.spacing
                        Layout.preferredWidth: Layout.maximumWidth
                        spacing: 8
                        RowLayout {
                            Layout.fillWidth: true
                            Label {
                                Layout.fillWidth: true
                                text: root.cur.title
                                font.pointSize: Theme.fontSize + 3
                                font.weight: Font.Bold
                            }
                            MouseArea {
                                id: flip
                                implicitWidth: Math.round(22 * Theme.pt)
                                implicitHeight: implicitWidth
                                hoverEnabled: true
                                cursorShape: Qt.PointingHandCursor
                                onClicked: root.cardLeft = !root.cardLeft
                                Label { anchors.centerIn: parent; text: "⇄"; color: flip.containsMouse ? Theme.fg : Theme.fgDim }
                                Tooltip { anchorItem: flip; hovered: flip.containsMouse; text: "Move this card to the other side of the screen" }
                            }
                            Label {
                                text: (root.step + 1) + " of " + root.steps.length
                                color: Theme.fgDim
                                font.pointSize: Theme.smallFontSize
                            }
                            CloseBadge {
                                tooltip: "End the tutorial (Settings > Docking starts it again)"
                                onClicked: root.finish()
                            }
                        }
                        Label {
                            Layout.fillWidth: true
                            text: root.cur.body
                            wrapMode: Text.Wrap
                            elide: Text.ElideNone
                        }
                        // What to do now, or that it worked.
                        Rectangle {
                            Layout.fillWidth: true
                            implicitHeight: todoLabel.implicitHeight + 16
                            radius: 8
                            color: root.stepDone ? Qt.rgba(0.15, 0.68, 0.38, 0.22) : Theme.accentDim
                            Behavior on color { ColorAnimation { duration: 200 } }
                            Label {
                                id: todoLabel
                                x: 10
                                y: 8
                                width: parent.width - 20
                                text: root.stepDone ? "✓ Nice, that's it!" : "→ " + root.cur.todo
                                font.weight: Font.DemiBold
                                wrapMode: Text.Wrap
                                elide: Text.ElideNone
                            }
                        }
                        RowLayout {
                            Layout.fillWidth: true
                            spacing: 8
                            PushButton {
                                Layout.alignment: Qt.AlignTop
                                visible: root.step > 0
                                text: "Back"
                                tooltip: "The previous step"
                                onClicked: root.back()
                            }
                            // The rest on the right, wrapping onto another row when they don't fit.
                            Flow {
                                Layout.fillWidth: true
                                Layout.alignment: Qt.AlignTop
                                spacing: 8
                                layoutDirection: Qt.RightToLeft
                                PushButton {
                                    visible: root.last
                                    primary: true
                                    text: "Done"
                                    tooltip: "Close the practice windows and end the tutorial"
                                    onClicked: root.finish()
                                }
                                PushButton {
                                    visible: root.step === 0
                                    primary: true
                                    text: Docking.enabled ? "Next" : "Turn on docking"
                                    tooltip: Docking.enabled ? "Start with two practice windows" : "Turn docking on (Settings > Docking) and start"
                                    onClicked: { if (!Docking.enabled) Docking.setEnabled(true, false); root.go(1); }
                                }
                                PushButton {
                                    visible: root.step > 0 && !root.last && !root.stepDone
                                    text: "Skip"
                                    tooltip: "Go on without doing this step"
                                    onClicked: root.go(root.step + 1)
                                }
                                PushButton {
                                    visible: !!root.cur.showMe && !root.stepDone
                                    text: "Show me"
                                    tooltip: "Do this step for me, so I can see what happens"
                                    onClicked: root.cur.showMe()
                                }
                                PushButton {
                                    visible: !!root.cur.setup && !root.stepDone
                                    text: "Put the windows back"
                                    tooltip: "Arrange the practice windows the way this step starts, to try it again"
                                    onClicked: root.putBack(root.cur.setup)
                                }
                                PushButton {
                                    visible: root.cur.todo.indexOf("Docking menu") >= 0 && !root.stepDone
                                    text: "Open the Docking menu"
                                    tooltip: "Opens the Docking menu in the menu bar (two side-by-side rectangles, near the top right)"
                                    onClicked: ShellState.openIndicator("docking")
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    // A small drawing of each step: windows as boxes, a pointer dragging.
    component TutorialArt: Rectangle {
        id: art
        property string kind: ""
        property bool done: false
        implicitWidth: Math.round(170 * Theme.pt)
        implicitHeight: Math.round(110 * Theme.pt)
        radius: 10
        color: Theme.dark ? "#1b2b3a" : "#cfe3f5"
        border.color: Theme.border
        clip: true
        readonly property real w: width
        readonly property real h: height
        // Box layouts per picture: [x, y, w, h] as fractions, A then B (then C).
        readonly property var boxes: ({
            intro: [[0.08, 0.12, 0.40, 0.76], [0.52, 0.12, 0.40, 0.76]],
            two: [[0.10, 0.14, 0.46, 0.55], [0.40, 0.34, 0.46, 0.55]],
            dock: done ? [[0.06, 0.1, 0.43, 0.8], [0.51, 0.1, 0.43, 0.8]] : [[0.06, 0.1, 0.88, 0.8], [0.55, 0.3, 0.4, 0.45]],
            resize: done ? [[0.06, 0.1, 0.30, 0.8], [0.38, 0.1, 0.56, 0.8]] : [[0.06, 0.1, 0.43, 0.8], [0.51, 0.1, 0.43, 0.8]],
            tab: [[0.06, 0.1, 0.88, 0.8], done ? [0.06, 0.1, 0.88, 0.8] : [0.30, 0.30, 0.40, 0.4]],
            untab: [[0.06, 0.1, 0.43, 0.8], [0.51, 0.1, 0.43, 0.8]],
            zoom: [[0.25, 0.3, 0.24, 0.4], [0.51, 0.3, 0.24, 0.4]],
            zoomin: [[0.06, 0.1, 0.43, 0.8], [0.51, 0.1, 0.43, 0.8]],
            back: [[0.06, 0.1, 0.43, 0.8], [0.51, 0.1, 0.43, 0.8]],
            save: [[0.06, 0.1, 0.43, 0.8], [0.51, 0.1, 0.43, 0.8]],
            desktop: [[0.06, 0.1, 0.43, 0.8], [0.51, 0.1, 0.43, 0.8], [0.30, 0.25, 0.4, 0.5]],
            arrange: [[0.06, 0.1, 0.43, 0.38], [0.51, 0.1, 0.43, 0.38], [0.06, 0.52, 0.43, 0.38], [0.51, 0.52, 0.43, 0.38]],
            float: [[0.08, 0.12, 0.42, 0.5], [0.30, 0.22, 0.42, 0.5], [0.50, 0.38, 0.42, 0.5]],
            done: [[0.06, 0.1, 0.43, 0.8], [0.51, 0.1, 0.43, 0.38], [0.51, 0.52, 0.43, 0.38]]
        })[kind] || []
        readonly property var colors: ["#2d6cdf", "#d9822b", "#8e44ad", "#16a085"]
        Repeater {
            model: art.boxes.length
            Rectangle {
                required property int index
                readonly property var b: art.boxes[index]
                x: b[0] * art.w
                y: b[1] * art.h
                width: b[2] * art.w
                height: b[3] * art.h
                radius: 5
                color: art.colors[index]
                opacity: art.kind === "desktop" && index === 2 && art.done ? 0 : 0.9
                border.color: "#ffffff"
                border.width: art.kind === "tab" && !art.done && index === 0 ? 0 : 1
                Behavior on x { NumberAnimation { duration: 420; easing.type: Easing.OutCubic } }
                Behavior on y { NumberAnimation { duration: 420; easing.type: Easing.OutCubic } }
                Behavior on width { NumberAnimation { duration: 420; easing.type: Easing.OutCubic } }
                Behavior on height { NumberAnimation { duration: 420; easing.type: Easing.OutCubic } }
                Behavior on opacity { NumberAnimation { duration: 300 } }
                Rectangle { width: parent.width; height: Math.min(8, parent.height / 4); radius: 5; color: Qt.rgba(1, 1, 1, 0.35) }
            }
        }
        // The insert hint while a drag is pending.
        Rectangle {
            visible: !art.done && (art.kind === "dock" || art.kind === "tab")
            x: art.kind === "dock" ? 0.51 * art.w : 0.06 * art.w
            y: 0.1 * art.h
            width: (art.kind === "dock" ? 0.43 : 0.88) * art.w
            height: 0.8 * art.h
            radius: 5
            color: Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.25)
            border.color: Theme.accent
            border.width: 2
            SequentialAnimation on opacity {
                running: parent.visible
                loops: Animation.Infinite
                NumberAnimation { from: 0.3; to: 1; duration: 700 }
                NumberAnimation { from: 1; to: 0.3; duration: 700 }
            }
        }
        // A zoom frame for the camera pictures.
        Rectangle {
            visible: art.kind === "zoom" || art.kind === "zoomin"
            anchors.centerIn: parent
            width: (art.kind === "zoom" ? 0.62 : 0.98) * art.w
            height: (art.kind === "zoom" ? 0.62 : 0.98) * art.h
            color: "transparent"
            border.color: "#ffffff"
            border.width: 2
            radius: 6
        }
        // Back/forward and saved-view glyphs.
        Label {
            visible: art.kind === "back" || art.kind === "save"
            anchors.centerIn: parent
            text: art.kind === "back" ? "← →" : "1"
            color: "#ffffff"
            font.pointSize: Theme.fontSize + 14
            font.weight: Font.Bold
        }
        Label {
            visible: art.kind === "done" || art.done
            anchors.right: parent.right
            anchors.bottom: parent.bottom
            anchors.margins: 6
            text: "✓"
            color: "#27ae60"
            font.pointSize: Theme.fontSize + 10
            font.weight: Font.Bold
        }
    }

    IpcHandler {
        target: "dockingTutorial"
        function start(): void { root.start(); }
        function step(n: int): void { root.open = true; root.go(n); }
        function close(): void { root.finish(); }
        function putBack(): void { if (root.cur.setup) root.putBack(root.cur.setup); }
        function back(): void { root.back(); }
        function state(): string {
            return JSON.stringify({ open: root.open, step: root.step, title: root.cur.title, done: root.stepDone,
                                    practice: root.practice.map(l => { const w = root.win(l); return { l: l, id: w ? w.id : null, floating: w ? w.floating : null }; }) });
        }
    }
}
