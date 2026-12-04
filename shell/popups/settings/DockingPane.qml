import QtQuick
import QtQuick.Layouts
import "../../widgets"
import "../../services"
import "../.."

// Settings > Docking (services/Docking.qml does the work): the opt-in switch
// for arbor's docking, its options, tidy-up buttons, the apps that never
// dock, and every docking key and gesture.
ColumnLayout {
    id: pane
    spacing: 14

    // Turning docking off while windows are docked asks what to do with them.
    property bool askFloat: false

    Component.onCompleted: WindowRules.choicesWanted = true
    Component.onDestruction: WindowRules.choicesWanted = false

    Label {
        Layout.fillWidth: true
        text: "Docking puts windows side by side so they never overlap: drag a window by its title bar onto the edge of another window (or of the screen) and the two share the space. A camera zooms out to show all your docked windows at once and back in to one. It's off until you turn it on; then floating windows still work exactly as before."
        color: Theme.fgDim
        wrapMode: Text.Wrap
        elide: Text.ElideNone
    }

    RowLayout {
        Layout.fillWidth: true
        spacing: 10
        PushButton {
            text: Settings.docking.tutorialDone ? "Take the tutorial again" : "Take the tutorial"
            primary: !Settings.docking.tutorialDone
            tooltip: "A hands-on tour: you dock two practice windows, resize them, make tabs, zoom the camera and save a view. About five minutes; you can stop any time."
            onClicked: Docking.tutorialRequested()
        }
        Label {
            Layout.fillWidth: true
            text: "Learn it by doing, one step at a time."
            color: Theme.fgDim
        }
    }

    Label {
        Layout.fillWidth: true
        visible: Docking.available && !Docking.supported
        text: "This version of arbor doesn't report docking yet: restart the window manager (Help → Restart the window manager) after updating, and these controls come alive."
        color: Theme.warn
        wrapMode: Text.Wrap
        elide: Text.ElideNone
    }
    Label {
        Layout.fillWidth: true
        visible: !Docking.available
        text: "Docking needs the arbor window manager."
        color: Theme.fgDim
    }

    SettingsGroup {
        SettingsRow {
            label: "Dock windows"
            note: Settings.docking.enabled
                ? "On: dropping a window on an edge docks it. Turning it off leaves docked windows where they are."
                : "Off: every window floats freely, the way it always has."
            Toggle {
                id: dockToggle
                hoverEnabled: true
                enabled: Docking.available
                checked: Settings.docking.enabled
                onToggled: on => {
                    if (!on && Docking.docked > 0) { pane.askFloat = true; Docking.setEnabled(false, false); }
                    else { pane.askFloat = false; Docking.setEnabled(on, false); }
                }
                Tooltip { anchorItem: dockToggle; hovered: dockToggle.containsMouse; text: "Turn docking on or off (Settings > Docking)." }
            }
        }
        // Asked once, right after turning it off with windows docked.
        SettingsRow {
            visible: pane.askFloat
            label: "Float the windows docked now?"
            note: Docking.docked + " window(s) on this desktop are still docked. Floating them keeps each one where it is, overlapping freely again."
            RowLayout {
                spacing: 8
                PushButton { text: "Leave them"; onClicked: pane.askFloat = false; tooltip: "Keep them docked; new windows float." }
                PushButton { text: "Float them"; primary: true; onClicked: { Docking.floatAll(); pane.askFloat = false; } tooltip: "Float every docked window on this desktop, where it is." }
            }
        }
        SettingsRow {
            label: "Pinch to zoom anywhere"
            note: "Pinching on the touchpad zooms the camera over windows too, without holding Super. Off: pinch with Super, or over empty space."
            Toggle {
                enabled: Settings.docking.enabled
                checked: Settings.docking.pinchAnywhere
                onToggled: on => Settings.set("docking.pinchAnywhere", on)
            }
        }
        SettingsRow {
            label: "Space between docked windows"
            note: "0 puts docked windows edge to edge; you can still drag the line between two of them to resize both."
            ValueSlider {
                implicitWidth: 260
                from: 0; to: 24; step: 1; suffix: " px"
                value: Number(Settings.docking.gaps) || 0
                onMoved: v => Settings.set("docking.gaps", v)
            }
        }
        SettingsRow {
            label: "Camera keys"
            note: "Ctrl+Alt with Space, the arrows, [ ], Return, D, N and the numbers drive the camera (listed below). Off if another app needs those keys."
            Toggle {
                enabled: Settings.docking.enabled
                checked: Settings.docking.keys
                onToggled: on => Settings.set("docking.keys", on)
            }
        }
        SettingsRow {
            label: "File manager for Ctrl+Alt+N"
            note: "Ctrl+Alt+N opens a new window of this app docked beside the window you're in (a command, like grove or dolphin)."
            TextBox {
                implicitWidth: 200
                text: Settings.docking.fileManager
                placeholder: "grove"
                onAccepted: Settings.set("docking.fileManager", text.trim() || "grove")
            }
        }
    }

    Label {
        Layout.fillWidth: true
        visible: Docking.error !== ""
        text: Docking.error
        color: Theme.bad
        wrapMode: Text.Wrap
        elide: Text.ElideNone
    }

    Label { text: "Tidy up this desktop"; font.weight: Font.DemiBold }
    SettingsGroup {
        SettingsRow {
            label: "Arrange Windows"
            note: "Dock every floating window on this desktop into a neat grid (dialogs stay floating)."
            PushButton {
                text: "Arrange"
                enabled: Settings.docking.enabled && Docking.floating > 0
                tooltip: "Dock every floating window on this desktop in a grid."
                onClicked: Docking.arrange()
            }
        }
        SettingsRow {
            label: "Float All Windows"
            note: "Undock every window on this desktop, leaving each one where it is: the way back to ordinary floating windows."
            PushButton {
                text: "Float all"
                enabled: Docking.docked > 0
                tooltip: "Float every docked window on this desktop."
                onClicked: Docking.floatAll()
            }
        }
        SettingsRow {
            label: "Equal sizes"
            note: "Give every docked window on this desktop an equal share of its row or column."
            PushButton {
                text: "Even out"
                enabled: Docking.docked > 1
                tooltip: "Make the docked windows equal in size."
                onClicked: Docking.balance()
            }
        }
    }

    Label { text: "Apps that never dock"; font.weight: Font.DemiBold }
    Label {
        Layout.fillWidth: true
        text: "Their windows always open floating and float when you drop them anywhere (a window rule). The menu bar's docking menu adds the app you're in with \"Don't Arrange\"."
        color: Theme.fgDim
        wrapMode: Text.Wrap
        elide: Text.ElideNone
    }
    SettingsGroup {
        Repeater {
            model: WindowRules.rules.filter(r => r.open === "floating")
            SettingsRow {
                required property var modelData
                label: modelData.name || modelData.appId
                note: modelData.appId
                PushButton {
                    text: "Let it dock"
                    tooltip: "Remove this rule: its windows may dock again."
                    onClicked: Docking.allowArrange(modelData.appId)
                }
            }
        }
        SettingsRow {
            label: "Add an app"
            note: "Pick an open or installed app."
            Dropdown {
                implicitWidth: 240
                listWidth: 340
                options: WindowRules.appChoices
                value: ""
                onPicked: v => {
                    const c = WindowRules.appChoices.find(x => x.value === v);
                    Docking.dontArrange(v, c ? c.label : v, c ? c.icon : "");
                }
            }
        }
    }

    Label { text: "Keys, mouse and touchpad"; font.weight: Font.DemiBold }
    SettingsGroup {
        Repeater {
            model: [
                ["Drag a title bar onto a window's edge", "Dock beside that window"],
                ["Drag onto the screen's edge", "Dock beside everything"],
                ["Drag onto a window's middle and wait", "Join it as a tab"],
                ["Drag a tab away", "Tear it off"],
                ["Drag the gap between windows", "Resize just those two"],
                ["Double-click a title bar", "That window on its own; again to go back"],
                ["Super+D", "Dock or float the window you're in"],
                ["Super+pinch (or pinch on empty space)", "Zoom the camera"],
                ["Super+Shift+drag", "Zoom to the rectangle you draw (Esc cancels)"],
                ["Super+Z / Super+X / Super+A", "Zoom out / in / show all"]
            ].concat(Settings.docking.keys ? Docking.keyTable(Settings.docking.fileManager)
                .filter(k => !/^Mod\+Ctrl\+Alt\+(Shift\+)?[2-9]$/.test(k[0]) && k[0] !== "Mod+Shift+MouseLeft")
                .map(k => [k[0].replace("Mod+", "Super+").replace("Ctrl+Alt+1", "Ctrl+Alt+1…9").replace("BracketLeft", "[").replace("BracketRight", "]"),
                           k[1].replace(" (docking)", "").replace(" (docking camera)", "").replace("saved view 1", "saved view 1…9").replace("as 1", "as 1…9")]) : [])
            SettingsRow {
                required property var modelData
                label: modelData[1]
                note: modelData[0]
            }
        }
    }
}
