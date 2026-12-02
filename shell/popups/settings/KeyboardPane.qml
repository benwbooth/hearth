import QtQuick
import QtQuick.Layouts
import "../../widgets"
import "../../services"
import "../.."

// Settings > Keyboard (services/Keyboard.qml).
ColumnLayout {
    id: pane
    spacing: 14

    Label {
        visible: !Compositor.isArbor
        Layout.fillWidth: true
        text: "These settings work under the arbor compositor."
        color: Theme.warn
    }

    Label { text: "Layouts"; font.weight: Font.DemiBold }
    Label {
        Layout.fillWidth: true
        text: "Which letters your keys type. With more than one, switch between them with the key below (the first one is used at startup)."
        color: Theme.fgDim
        wrapMode: Text.Wrap
        elide: Text.ElideNone
    }
    SettingsGroup {
        Repeater {
            model: Keyboard.layouts
            SettingsRow {
                id: lr
                required property var modelData
                required property int index
                label: Keyboard.describe(modelData)
                note: (modelData.variant ? `${modelData.layout} (${modelData.variant})` : modelData.layout)
                      + (index === 0 ? " · used at startup" : "")
                tip: "Keyboard layout " + (index + 1) + ". Use the arrows to change the order, × to remove it."
                Row {
                    spacing: 6
                    PushButton { text: "↑"; implicitWidth: 34; enabled: lr.index > 0; tooltip: "Move up"; onClicked: Keyboard.moveLayout(lr.index, -1) }
                    PushButton { text: "↓"; implicitWidth: 34; enabled: lr.index < Keyboard.layouts.length - 1; tooltip: "Move down"; onClicked: Keyboard.moveLayout(lr.index, 1) }
                    PushButton { text: "×"; implicitWidth: 34; enabled: Keyboard.layouts.length > 1; tooltip: "Remove this layout"; onClicked: Keyboard.removeLayout(lr.index) }
                }
            }
        }
        SettingsDivider {}
        SettingsRow {
            label: "Add a layout"
            note: "Pick a language or keyboard style; type to search."
            Dropdown {
                implicitWidth: 260
                placeholder: "Add…"
                options: Keyboard.choices
                searchable: true
                listWidth: 380
                onPicked: v => Keyboard.addLayout(v)
            }
        }
        SettingsDivider {}
        SettingsRow {
            label: "Switch layouts with"
            note: Keyboard.layouts.length > 1 ? "Press these keys together to go to the next layout." : "Add a second layout to use this."
            enabled: Keyboard.layouts.length > 1
            Dropdown {
                implicitWidth: 200
                options: [
                    { value: "grp:win_space_toggle", label: "Super+Space" },
                    { value: "grp:alt_shift_toggle", label: "Alt+Shift" },
                    { value: "grp:ctrl_shift_toggle", label: "Ctrl+Shift" },
                    { value: "grp:shifts_toggle", label: "Both Shift keys" },
                    { value: "grp:menu_toggle", label: "Menu key" },
                    { value: "", label: "No shortcut" }
                ]
                value: Keyboard.cfg.switchKey
                onPicked: v => Keyboard.set("switchKey", v)
            }
        }
    }

    // --- Input sources (services/InputMethods.qml) ---
    Label { text: "Input Sources"; font.weight: Font.DemiBold }
    Label {
        Layout.fillWidth: true
        text: "Input methods type languages that have more characters than keys: Chinese (Pinyin, Wubi, Cangjie…), "
            + "Japanese (Mozc), Korean (Hangul). Type the sounds or parts of a word, then pick the characters from the "
            + "small window by the text (Space takes the first, a number picks one). Switch sources with "
            + "Ctrl+Space or the Input menu in the menu bar."
        color: Theme.fgDim
        wrapMode: Text.Wrap
        elide: Text.ElideNone
    }
    Label {
        visible: !InputMethods.installed
        Layout.fillWidth: true
        text: "Input methods aren't installed. Add `imports = [ hearth.nixosModules.inputMethod ];` and "
            + "`hearth.inputMethod.enable = true;` to your NixOS configuration and rebuild; then they can be set up here."
        color: Theme.warn
        wrapMode: Text.Wrap
        elide: Text.ElideNone
    }
    SettingsGroup {
        visible: InputMethods.installed
        SettingsRow {
            label: "Use input methods"
            note: InputMethods.off ? "Off: keys type only the keyboard layout."
                : InputMethods.running ? "On. Ctrl+Space switches to the last source and back."
                : "Starting…"
            tip: "Runs fcitx5, which turns what you type into characters of the chosen language."
            Toggle {
                checked: !InputMethods.off
                onToggled: c => InputMethods.setEnabled(c)
            }
        }
        Repeater {
            model: InputMethods.running ? InputMethods.methods : []
            delegate: Column {
                id: mr
                required property var modelData
                required property int index
                readonly property var im: InputMethods.info(modelData)
                width: parent ? parent.width : 0
                SettingsDivider {}
                SettingsRow {
                    label: mr.im.title
                    note: InputMethods.langName(mr.im.lang) + (mr.im.label ? " · shown as " + mr.im.label : "")
                    tip: "An input method in the Input menu. Use the arrows to change the order, × to remove it."
                    Row {
                        spacing: 6
                        PushButton { text: "↑"; implicitWidth: 34; enabled: mr.index > 0; tooltip: "Move up"; onClicked: InputMethods.moveMethod(mr.index, -1) }
                        PushButton { text: "↓"; implicitWidth: 34; enabled: mr.index < InputMethods.methods.length - 1; tooltip: "Move down"; onClicked: InputMethods.moveMethod(mr.index, 1) }
                        PushButton { text: "×"; implicitWidth: 34; tooltip: "Remove this input method"; onClicked: InputMethods.removeMethod(mr.modelData) }
                    }
                }
            }
        }
        SettingsDivider { visible: InputMethods.running }
        SettingsRow {
            visible: InputMethods.running
            label: "Add an input method"
            note: "Pick a language's input method; type to search (\"pinyin\", \"japanese\", \"korean\")."
            Dropdown {
                implicitWidth: 260
                placeholder: "Add…"
                searchable: true
                listWidth: 420
                options: InputMethods.choices.filter(a => InputMethods.methods.indexOf(a.name) < 0).map(a => ({
                    value: a.name,
                    label: a.title + (a.nativeName && a.nativeName !== a.title ? " " + a.nativeName : ""),
                    note: InputMethods.langName(a.lang)
                }))
                onPicked: v => InputMethods.addMethod(v)
            }
        }
        SettingsDivider {}
        SettingsRow {
            label: "Switch to the last source and back"
            note: "Press once to go to the input source you used before; keep holding Ctrl and press Space again to step through all of them. Apps lose this shortcut while input methods are on."
            Dropdown {
                implicitWidth: 220
                options: [
                    { value: "Control+space", label: "Ctrl+Space (like a Mac)" },
                    { value: "Control+Shift+space", label: "Ctrl+Shift+Space" },
                    { value: "Alt+Shift_L", label: "Alt+Shift" },
                    { value: "Shift_L", label: "Left Shift alone" },
                    { value: "", label: "No shortcut" }
                ]
                value: InputMethods.cfg.switchKey
                onPicked: v => InputMethods.set("switchKey", v)
            }
        }
        SettingsDivider {}
        SettingsRow {
            label: "Go to the next source"
            note: "Steps through every source in the Input menu's order."
            Dropdown {
                implicitWidth: 220
                options: [
                    { value: "Control+Alt+space", label: "Ctrl+Alt+Space (like a Mac)" },
                    { value: "Control+Shift+space", label: "Ctrl+Shift+Space" },
                    { value: "", label: "No shortcut" }
                ]
                value: InputMethods.cfg.nextKey
                onPicked: v => InputMethods.set("nextKey", v)
            }
        }
        SettingsDivider {}
        SettingsRow {
            label: "Each window keeps its own source"
            note: "On: a window goes back to the source you last used in it. Off: one source for every window, as on a Mac."
            Toggle {
                checked: !!InputMethods.cfg.perWindow
                onToggled: c => InputMethods.set("perWindow", c)
            }
        }
        SettingsDivider {}
        SettingsRow {
            label: "Show the source's name when it changes"
            note: "A small label by the text says which source you switched to."
            Toggle {
                checked: !!InputMethods.cfg.showName
                onToggled: c => InputMethods.set("showName", c)
            }
        }
        SettingsDivider {}
        SettingsRow {
            label: "Candidates in a column"
            note: "List the characters to choose from top to bottom instead of in a row."
            Toggle {
                checked: !!InputMethods.cfg.vertical
                onToggled: c => InputMethods.set("vertical", c)
            }
        }
        SettingsDivider {}
        SettingsRow {
            label: "Try an input method here"
            note: "Pick one in the Input menu (or press Ctrl+Space), then type: “nihao” in Pinyin, “nihongo” in Mozc."
            TextBox { implicitWidth: 300; placeholder: "Type here" }
        }
    }

    Label { text: "Typing"; font.weight: Font.DemiBold }
    SettingsGroup {
        SettingsRow {
            label: "Delay until repeat"
            note: "How long to hold a key before it starts repeating."
            ValueSlider {
                implicitWidth: 300
                from: 150; to: 1000; step: 25; suffix: " ms"
                value: Keyboard.cfg.repeatDelay
                onMoved: v => Keyboard.set("repeatDelay", v)
            }
        }
        SettingsDivider {}
        SettingsRow {
            label: "Key repeat rate"
            note: "How fast a held key repeats, in characters per second."
            ValueSlider {
                implicitWidth: 300
                from: 5; to: 60; step: 1; suffix: " /s"
                value: Keyboard.cfg.repeatRate
                onMoved: v => Keyboard.set("repeatRate", v)
            }
        }
        SettingsDivider {}
        SettingsRow {
            label: "Try it here"
            note: "Hold a key to test the repeat settings."
            TextBox { implicitWidth: 300; placeholder: "Type here" }
        }
        SettingsDivider {}
        SettingsRow {
            label: "Num Lock on at startup"
            note: "The number pad types numbers (not arrows) right after you log in."
            Toggle {
                checked: !!Keyboard.cfg.numlock
                onToggled: c => Keyboard.set("numlock", c)
            }
        }
    }

    Label {
        visible: Keyboard.error !== ""
        Layout.fillWidth: true
        text: Keyboard.error
        color: Theme.bad
        wrapMode: Text.Wrap
        elide: Text.ElideNone
    }
    RowLayout {
        Layout.fillWidth: true
        Item { Layout.fillWidth: true }
        PushButton {
            text: "Use the Defaults"
            enabled: Keyboard.customized
            tooltip: "Forget the keyboard settings made here and use the ones from arbor's config."
            onClicked: Keyboard.reset()
        }
    }
}
