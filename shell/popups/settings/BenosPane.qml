import QtQuick
import QtQuick.Layouts
import Quickshell
import "../../widgets"
import "../../services"
import "../.."

// Settings > benOS: system dashboard for benOS (updates, switch, generations,
// store maintenance, and sync). Hidden on NixOS.
ColumnLayout {
    id: pane
    spacing: 14

    property bool showAllGens: false
    readonly property var st: Benos.status || ({})
    readonly property var gens: st.generations || []
    readonly property var shownGens: showAllGens ? gens : gens.slice(0, 8)
    readonly property var storeInfo: st.store || ({})
    readonly property bool hasBen: !!st.benAvailable

    Component.onCompleted: Benos.refresh()

    Label {
        Layout.fillWidth: true
        text: "Manage your benOS system generations, updates, store garbage collection, and declarative home & Flatpak sync."
        color: Theme.fgDim
        wrapMode: Text.Wrap
        elide: Text.ElideNone
    }

    // --- System overview ---
    SettingsGroup {
        SettingsRow {
            label: (pane.st.prettyName || "benOS") + (pane.st.currentGeneration ? (" · Generation #" + pane.st.currentGeneration) : "")
            note: {
                const parts = [];
                if (pane.st.kernel) parts.push("Linux " + pane.st.kernel);
                if (pane.st.daemonRunning) parts.push("ben-daemon active");
                else if (pane.hasBen) parts.push("ben CLI ready");
                else parts.push("ben CLI not found on PATH");
                return parts.join(" · ");
            }
            Row {
                spacing: 8
                PushButton {
                    text: Benos.loading ? "Refreshing…" : "Refresh"
                    enabled: !Benos.loading
                    tooltip: "Re-read system generations, store size, and configuration status."
                    onClicked: Benos.refresh()
                }
            }
        }
        SettingsDivider {}
        SettingsRow {
            label: "System configuration"
            note: {
                if (!pane.st.configDir) return "No ben.tsh found in /etc/benos or ~/src/benos-config.";
                let s = pane.st.configDir;
                if (pane.st.gitBranch) {
                    s += " (" + pane.st.gitBranch;
                    if (pane.st.gitDirty > 0) s += ", " + pane.st.gitDirty + " uncommitted)";
                    else s += ", clean)";
                }
                return s;
            }
            Row {
                spacing: 8
                PushButton {
                    text: "Check"
                    enabled: pane.hasBen && !Benos.busy && !!pane.st.configDir
                    tooltip: "Run `ben check` to validate all .tsh files and evaluate system configs."
                    onClicked: Benos.runAction("check")
                }
                PushButton {
                    text: "Open Folder"
                    enabled: !!pane.st.configDir
                    tooltip: "Open your benOS configuration folder in the file manager."
                    onClicked: Benos.openConfigDir()
                }
            }
        }
    }

    // --- Updates & Switch ---
    Label {
        text: "Updates & System Switch"
        font.weight: Font.DemiBold
        color: Theme.fgDim
    }
    SettingsGroup {
        SettingsRow {
            label: "Software updates"
            note: "Check locked recipes, GitHub releases, AppImages, and Flatpaks for newer versions."
            Row {
                spacing: 8
                PushButton {
                    text: "Check Updates"
                    enabled: pane.hasBen && !Benos.busy
                    tooltip: "Run `ben outdated` to see available updates."
                    onClicked: Benos.runAction("outdated")
                }
                PushButton {
                    text: "Update Lockfile"
                    enabled: pane.hasBen && !Benos.busy
                    tooltip: "Run `ben update` to refresh locked inputs in ben.lock."
                    onClicked: Benos.runAction("update")
                }
            }
        }
        SettingsDivider {}
        SettingsRow {
            label: "Rebuild & switch"
            note: "Build a new system generation from your ben.tsh configuration and activate it."
            Row {
                spacing: 8
                PushButton {
                    text: "Dry Run"
                    enabled: pane.hasBen && !Benos.busy
                    tooltip: "Preview `ben switch --dry-run` without changing profiles or /etc."
                    onClicked: Benos.runAction("switch", { dryRun: true })
                }
                PushButton {
                    text: "Switch System"
                    primary: true
                    enabled: pane.hasBen && !Benos.busy
                    tooltip: "Build and activate a new benOS generation (asks for administrator password)."
                    onClicked: Benos.runAction("switch", { dryRun: false })
                }
            }
        }
        SettingsDivider {}
        SettingsRow {
            label: "Home & Flatpak sync"
            note: "Sync declarative dotfiles, session environment, and Flatpak apps from your config."
            Row {
                spacing: 8
                PushButton {
                    text: "Sync Home"
                    enabled: pane.hasBen && !Benos.busy
                    tooltip: "Run `ben home sync` to update user dotfiles and environment."
                    onClicked: Benos.runAction("home-sync")
                }
                PushButton {
                    text: "Sync Flatpaks"
                    enabled: pane.hasBen && !Benos.busy
                    tooltip: "Run `ben flatpak sync` to reconcile installed Flatpak apps and overrides."
                    onClicked: Benos.runAction("flatpak-sync")
                }
            }
        }
    }

    // --- Live output drawer ---
    Rectangle {
        visible: Benos.busy || Benos.logLines.length > 0 || Benos.lastResult !== null
        Layout.fillWidth: true
        implicitHeight: outCol.implicitHeight + 20
        radius: Theme.popupRadius
        color: Theme.bgAlt
        border.color: Benos.lastResult && !Benos.lastResult.ok ? Theme.bad
                    : Benos.lastResult && Benos.lastResult.ok ? Theme.good
                    : Theme.border

        ColumnLayout {
            id: outCol
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.top: parent.top
            anchors.margins: 12
            spacing: 8

            RowLayout {
                Layout.fillWidth: true
                spacing: 8
                Label {
                    Layout.fillWidth: true
                    text: Benos.activeCommand || ("ben " + Benos.activeAction)
                    font.family: Theme.monoFamily
                    font.pointSize: Theme.smallFontSize
                    color: Theme.fgDim
                }
                Rectangle {
                    radius: 8
                    color: Benos.busy ? Theme.accentDim
                         : (Benos.lastResult && Benos.lastResult.ok) ? Qt.rgba(Theme.good.r, Theme.good.g, Theme.good.b, 0.2)
                         : Qt.rgba(Theme.bad.r, Theme.bad.g, Theme.bad.b, 0.2)
                    implicitWidth: statusLbl.implicitWidth + 14
                    implicitHeight: 20
                    Label {
                        id: statusLbl
                        anchors.centerIn: parent
                        font.pointSize: Theme.smallFontSize - 1
                        font.weight: Font.DemiBold
                        text: Benos.busy ? "Running…"
                            : (Benos.lastResult && Benos.lastResult.ok) ? "Done"
                            : ("Failed (" + (Benos.lastResult ? Benos.lastResult.code : 1) + ")")
                        color: Benos.busy ? Theme.accent
                             : (Benos.lastResult && Benos.lastResult.ok) ? Theme.good
                             : Theme.bad
                    }
                }
                PushButton {
                    visible: Benos.busy
                    text: "Stop"
                    destructive: true
                    tooltip: "Cancel the running ben command."
                    onClicked: Benos.cancel()
                }
                PushButton {
                    visible: !Benos.busy
                    text: "Clear"
                    tooltip: "Clear the command output log."
                    onClicked: Benos.clearLog()
                }
            }

            Rectangle {
                Layout.fillWidth: true
                implicitHeight: Math.min(240, Math.max(64, logCol.implicitHeight + 16))
                radius: Theme.radius
                color: Theme.dark ? Qt.rgba(0, 0, 0, 0.35) : Qt.rgba(0, 0, 0, 0.05)
                border.color: Theme.border
                clip: true

                ScrollAssist { flickable: logFlick }
                Flickable {
                    id: logFlick
                    anchors.fill: parent
                    anchors.margins: 8
                    contentWidth: width
                    contentHeight: logCol.implicitHeight
                    boundsBehavior: Flickable.StopAtBounds
                    onContentHeightChanged: {
                        if (contentHeight > height) contentY = contentHeight - height;
                    }

                    Column {
                        id: logCol
                        width: logFlick.width
                        spacing: 2
                        Repeater {
                            model: Benos.logLines
                            Label {
                                required property var modelData
                                width: logCol.width
                                text: modelData.text
                                font.family: Theme.monoFamily
                                font.pointSize: Theme.smallFontSize
                                color: modelData.stream === "stderr" ? Theme.warn : Theme.fg
                                wrapMode: Text.WrapAnywhere
                                elide: Text.ElideNone
                            }
                        }
                    }
                }
            }
        }
    }

    // --- Generations ---
    Label {
        text: "System Generations" + (pane.gens.length > 0 ? (" (" + pane.gens.length + ")") : "")
        font.weight: Font.DemiBold
        color: Theme.fgDim
    }
    SettingsGroup {
        SettingsRow {
            visible: pane.gens.length === 0
            label: "No generations found"
            note: "System generations appear under " + (pane.st.benRoot || "/ben") + "/profiles/system-* after your first switch."
        }
        Repeater {
            model: pane.shownGens
            Column {
                required property var modelData
                required property int index
                width: parent ? parent.width : 400
                SettingsDivider { visible: index > 0 }
                SettingsRow {
                    label: "Generation #" + modelData.number + (modelData.current ? " (Current)" : "")
                    note: (modelData.date ? (modelData.date + " · ") : "") + (modelData.target || "")
                    Row {
                        spacing: 8
                        Rectangle {
                            visible: !!modelData.current
                            anchors.verticalCenter: parent.verticalCenter
                            radius: 8
                            color: Theme.accentDim
                            implicitWidth: curLbl.implicitWidth + 14
                            implicitHeight: 22
                            Label {
                                id: curLbl
                                anchors.centerIn: parent
                                text: "Active"
                                font.pointSize: Theme.smallFontSize - 1
                                font.weight: Font.DemiBold
                                color: Theme.accent
                            }
                        }
                        PushButton {
                            visible: !modelData.current
                            text: "Roll Back"
                            enabled: pane.hasBen && !Benos.busy
                            tooltip: "Switch the system profile back to generation #" + modelData.number + "."
                            onClicked: Benos.runAction("rollback", { gen: modelData.number })
                        }
                    }
                }
            }
        }
        SettingsDivider { visible: pane.gens.length > 8 }
        SettingsRow {
            visible: pane.gens.length > 8
            label: pane.showAllGens ? "Showing all " + pane.gens.length + " generations" : "Showing latest 8 of " + pane.gens.length + " generations"
            PushButton {
                text: pane.showAllGens ? "Show Fewer" : "Show All"
                onClicked: pane.showAllGens = !pane.showAllGens
            }
        }
    }

    // --- Store & Maintenance ---
    Label {
        text: "Store & Maintenance"
        font.weight: Font.DemiBold
        color: Theme.fgDim
    }
    SettingsGroup {
        SettingsRow {
            label: "Content-addressed store"
            note: {
                const path = pane.storeInfo.path || "/ben/store";
                const count = pane.storeInfo.count || 0;
                const bytes = pane.storeInfo.bytes || 0;
                const prefix = pane.storeInfo.exact ? "" : "~";
                return path + " · " + count + " paths" + (bytes > 0 ? (" · " + prefix + Benos.formatBytes(bytes)) : "");
            }
            Row {
                spacing: 8
                PushButton {
                    text: "Preview GC"
                    enabled: pane.hasBen && !Benos.busy
                    tooltip: "Run `ben gc --dry-run` to see unreachable store paths that can be freed."
                    onClicked: Benos.runAction("gc", { dryRun: true })
                }
                PushButton {
                    text: "Clean Store"
                    enabled: pane.hasBen && !Benos.busy
                    tooltip: "Run `ben gc` to remove unreachable store paths (asks for administrator password)."
                    onClicked: Benos.runAction("gc", { dryRun: false })
                }
                PushButton {
                    text: "Verify"
                    enabled: pane.hasBen && !Benos.busy
                    tooltip: "Run `ben store verify` to check BLAKE3 hashes of store paths."
                    onClicked: Benos.runAction("verify")
                }
            }
        }
    }
}
