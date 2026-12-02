import QtQuick
import QtQuick.Layouts
import Quickshell
import "../../widgets"
import "../../services"
import "../.."

// The Input menu, like macOS's: the keyboard layouts (arbor) and input
// methods (fcitx5, services/InputMethods.qml) you can type with, the one in
// use checked and shown in the bar as a short label (US, 拼, あ, 한). Shown
// once there is something to choose between: an input method, or more than
// one layout. Scroll on it to switch; Control+Space switches anywhere.
Indicator {
    id: root

    readonly property var layouts: Compositor.keyboardLayouts.names.length
        ? Compositor.keyboardLayouts.names : Keyboard.layouts.map(l => Keyboard.describe(l))
    readonly property int layoutIndex: Compositor.keyboardLayouts.names.length ? Compositor.keyboardLayouts.current : Keyboard.currentIndex
    readonly property var methods: InputMethods.running ? InputMethods.methods : []
    readonly property bool method: InputMethods.typingWithMethod
    readonly property string layoutCode: {
        const l = Keyboard.layouts[root.layoutIndex];
        return l ? l.layout.toUpperCase() : "";
    }

    shown: Compositor.isArbor && (methods.length > 0 || layouts.length > 1)
    icon: ""
    text: method ? InputMethods.shortLabel(InputMethods.current) : (layoutCode || "⌨")
    tooltip: method ? InputMethods.info(InputMethods.current).title : (layouts[layoutIndex] || "Keyboard")
    tooltipSub: "Input sources: click to choose" + (InputMethods.running && InputMethods.cfg.switchKey
        ? "; " + InputMethods.prettyKey(InputMethods.cfg.switchKey) + " switches" : "")
    onScrolled: delta => {
        if (root.methods.length) InputMethods.step(delta < 0 ? 1 : -1);
        else Compositor.arborAction("SwitchLayout", { layout: delta < 0 ? "Next" : "Prev" });
    }
    onRightClicked: Settings.openRequested("keyboard")

    function chooseLayout(i) {
        Compositor.arborAction("SwitchLayout", { layout: { Index: i } });
        // Typing as usual again: fcitx5's keyboard entry.
        if (InputMethods.running && root.method) InputMethods.select(InputMethods.keyboardItem);
    }

    // The popup reads fresh state as it opens.
    Connections {
        target: root.popup
        function onOpenChanged() { if (root.popup.open) InputMethods.refresh(); }
    }

    popupContent: ColumnLayout {
        spacing: 0

        MenuHeader { text: root.layouts.length > 1 ? "Keyboard Layouts" : "Keyboard"; Layout.fillWidth: true }
        Repeater {
            model: root.layouts
            delegate: MenuItem {
                required property var modelData
                required property int index
                Layout.fillWidth: true
                Layout.minimumWidth: 260
                checkable: true
                radio: true
                checked: !root.method && index === root.layoutIndex
                text: modelData
                onTriggered: root.chooseLayout(index)
            }
        }
        MenuHeader { visible: root.methods.length > 0; text: "Input Methods"; Layout.fillWidth: true }
        Repeater {
            model: root.methods
            delegate: MenuItem {
                required property var modelData
                readonly property var im: InputMethods.info(modelData)
                Layout.fillWidth: true
                checkable: true
                radio: true
                checked: InputMethods.current === modelData
                text: im.title + (im.label && im.label !== im.title ? "   " + im.label : "")
                onTriggered: InputMethods.select(modelData)
            }
        }
        MenuSeparator { Layout.fillWidth: true }
        MenuItem {
            Layout.fillWidth: true
            visible: InputMethods.installed && InputMethods.off
            text: "Turn On Input Methods"
            onTriggered: InputMethods.setEnabled(true)
        }
        MenuItem {
            Layout.fillWidth: true
            text: "Input Sources Settings…"
            onTriggered: Settings.openRequested("keyboard")
        }
    }
}
