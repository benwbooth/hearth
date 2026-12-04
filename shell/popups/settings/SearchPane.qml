import QtQuick
import QtQuick.Layouts
import QtQuick.Dialogs
import Quickshell
import "../../widgets"
import "../../services"
import "../.."

// Settings > Search (services/Search.qml): what Search shows, which
// folders the indexer (recoll, hearth-indexer.service) reads, what it
// leaves out, and snippets, quicklinks, aliases and script commands.
ColumnLayout {
    id: pane
    spacing: 14

    readonly property var cfg: Search.cfg
    property string editingSnippet: ""      // name of the snippet in the form
    property string editingQuicklink: ""    // keyword of the quicklink in the form
    readonly property string home: Quickshell.env("HOME")
    function tilde(p) { return p.startsWith(home) ? "~" + p.slice(home.length) : p; }
    function localPath(url) { return decodeURIComponent(String(url).replace(/^file:\/\//, "")); }

    Component.onCompleted: Search.requestStatus()
    Component.onDestruction: Search.forceIndex = false
    Timer { interval: 3000; running: true; repeat: true; onTriggered: Search.requestStatus() }
    readonly property var st: Search.status

    Label {
        Layout.fillWidth: true
        text: "Search finds apps, documents, folders, pictures and settings, and does sums and conversions as you type. Press " + Search.shortcutText + " or click the magnifier in the menu bar."
        color: Theme.fgDim
        wrapMode: Text.Wrap
        elide: Text.ElideNone
    }

    SettingsGroup {
        SettingsRow {
            label: "Index"
            note: {
                if (pane.st.indexer === "active" && pane.st.phase && pane.st.phase !== "idle" && pane.st.phase !== "done" && pane.st.total)
                    return `Indexing: ${pane.st.files} of ${pane.st.total} files…`;
                if (pane.st.indexer === "active") return pane.st.hasIndex ? "Up to date, and watching for changes." : "Starting: the first pass begins a minute after login.";
                if (pane.st.indexer === "inactive" || pane.st.indexer === "failed")
                    return "The indexer isn't running, so only apps and settings are found. Turn on services.hearth-ai in the NixOS config, or start it below.";
                return "Checking…";
            }
            tip: "hearth uses recoll to index files: one thread at the lowest priority, capped at 25% of a core and 512 MB, frozen while you work. After the first pass it only reads files that changed."
            RowLayout {
                PushButton {
                    text: Search.forceIndex ? "Indexing now" : "Index Now"
                    enabled: !Search.forceIndex
                    tooltip: "Index right away, even while you use the computer (until you leave this pane)"
                    onClicked: Search.forceIndex = true
                }
                PushButton {
                    text: pane.st.indexer === "active" ? "Rebuild" : "Start"
                    tooltip: pane.st.indexer === "active" ? "Read every file again (takes a while for big folders)" : "Start the indexer now (hearth-indexer.service)"
                    onClicked: Search.reindex()
                }
            }
        }
        SettingsDivider {}
        SettingsRow {
            label: "Only index while I'm away"
            note: Search.indexAllowed ? "Indexing is allowed right now." : "Paused: " + Search.indexPausedWhy + ". New files show up after you've been away " + (pane.cfg.idleMinutes || 3) + " minutes."
            tip: "While you use the computer the indexer is frozen (no CPU, no disk). It runs after a few minutes without keyboard or mouse input, but not while a video or game is playing or something is full screen."
            Toggle { checked: pane.cfg.onlyWhenIdle !== false; onToggled: c => Settings.set("search.onlyWhenIdle", c) }
        }
        SettingsDivider {}
        SettingsRow {
            label: "Away for"
            note: "How long without input before indexing starts."
            enabled: pane.cfg.onlyWhenIdle !== false
            Dropdown {
                implicitWidth: 160
                options: [1, 2, 3, 5, 10, 15].map(n => ({ value: n, label: n + (n === 1 ? " minute" : " minutes") }))
                value: Number(pane.cfg.idleMinutes) || 3
                onPicked: v => Settings.set("search.idleMinutes", v)
            }
        }
        SettingsDivider {}
        SettingsRow {
            label: "Index on battery"
            note: "Off: a laptop on battery never indexes."
            Toggle { checked: !!pane.cfg.indexOnBattery; onToggled: c => Settings.set("search.indexOnBattery", c) }
        }
    }

    Label { text: "Search results"; font.weight: Font.DemiBold }
    SettingsGroup {
        Repeater {
            model: [
                { key: "apps", label: "Applications", note: "Apps installed on this computer." },
                { key: "documents", label: "Documents", note: "Text, PDFs, office files: by name and by what's inside." },
                { key: "folders", label: "Folders", note: "Folders whose names match." },
                { key: "images", label: "Images", note: "Pictures and photos, with thumbnails." },
                { key: "settings", label: "System Settings", note: "Settings panes, like Wallpaper or Displays." },
                { key: "actions", label: "Actions", note: "Things hearth can do right away: lock, screenshot, next wallpaper…" },
                { key: "calculator", label: "Calculator and conversions", note: "Type 2^10, 15% of 80, 5 ft to m, 72F in C or 100 USD in EUR." },
                { key: "other", label: "Other files", note: "Music, videos and everything else." }
            ]
            Column {
                id: cat
                required property var modelData
                required property int index
                width: parent ? parent.width : 0
                spacing: 0
                SettingsDivider { visible: cat.index > 0 }
                SettingsRow {
                    label: cat.modelData.label
                    note: cat.modelData.note
                    Toggle {
                        checked: pane.cfg.categories[cat.modelData.key] !== false
                        onToggled: c => Settings.set("search.categories." + cat.modelData.key, c)
                    }
                }
            }
        }
    }
    SettingsGroup {
        SettingsRow {
            label: "Ask hearth"
            note: "Offer to hand what you typed to the assistant (Settings > AI chooses the model)."
            Toggle { checked: pane.cfg.ask !== false; onToggled: c => Settings.set("search.ask", c) }
        }
        SettingsDivider {}
        SettingsRow {
            label: "Web suggestions"
            note: "Show search suggestions from the web as you type."
            tip: "Off by default: with this on, what you type in Search is sent to DuckDuckGo's suggestion service. Nothing else leaves your computer."
            Toggle { checked: !!pane.cfg.web; onToggled: c => Settings.set("search.web", c) }
        }
        SettingsDivider {}
        SettingsRow {
            label: "Keyboard shortcut"
            note: Search.shortcutText + " opens Search."
            PushButton { text: "Change…"; tooltip: "Settings > Keyboard Shortcuts"; onClicked: Settings.openRequested("shortcuts") }
        }
    }

    Label { text: "Folders to search"; font.weight: Font.DemiBold }
    SettingsGroup {
        Repeater {
            model: pane.cfg.folders
            Column {
                id: fr
                required property var modelData
                required property int index
                width: parent ? parent.width : 0
                spacing: 0
                SettingsDivider { visible: fr.index > 0 }
                SettingsRow {
                    label: fr.modelData
                    PushButton {
                        text: "Remove"
                        tooltip: "Stop indexing this folder (its files disappear from Search)"
                        onClicked: Settings.set("search.folders", pane.cfg.folders.filter(f => f !== fr.modelData))
                    }
                }
            }
        }
        SettingsDivider {}
        SettingsRow {
            label: "Add a folder"
            note: "Everything inside it, including subfolders, becomes searchable."
            PushButton { text: "Add Folder…"; onClicked: addDialog.open() }
        }
        SettingsDivider {}
        SettingsRow {
            label: "Search inside files"
            note: "Index the text in documents, not just their names. Off: smaller index, names only."
            Toggle { checked: pane.cfg.contents !== false; onToggled: c => Settings.set("search.contents", c) }
        }
        SettingsDivider {}
        SettingsRow {
            label: "Include hidden files"
            note: "Files and folders whose names start with a dot (settings of apps, mostly)."
            Toggle { checked: !!pane.cfg.hidden; onToggled: c => Settings.set("search.hidden", c) }
        }
    }

    Label { text: "Privacy"; font.weight: Font.DemiBold }
    Label {
        Layout.fillWidth: true
        text: "Search never shows or indexes these, even inside the folders above."
        color: Theme.fgDim
        wrapMode: Text.Wrap
    }
    SettingsGroup {
        Repeater {
            model: pane.cfg.excludePaths
            Column {
                id: xr
                required property var modelData
                required property int index
                width: parent ? parent.width : 0
                spacing: 0
                SettingsDivider { visible: xr.index > 0 }
                SettingsRow {
                    label: xr.modelData
                    PushButton {
                        text: "Remove"
                        onClicked: Settings.set("search.excludePaths", pane.cfg.excludePaths.filter(f => f !== xr.modelData))
                    }
                }
            }
        }
        SettingsDivider { visible: pane.cfg.excludePaths.length > 0 }
        SettingsRow {
            label: "Leave out a folder"
            PushButton { text: "Add Folder…"; onClicked: excludeDialog.open() }
        }
        SettingsDivider {}
        SettingsRow {
            label: "Leave out names"
            note: "Files or folders with these names anywhere, separated by spaces (wildcards like *.tmp work)."
            TextBox {
                implicitWidth: 320
                text: pane.cfg.excludeNames.join(" ")
                onAccepted: Settings.set("search.excludeNames", text.split(/\s+/).filter(s => s))
                input.onEditingFinished: Settings.set("search.excludeNames", text.split(/\s+/).filter(s => s))
            }
        }
    }

    // ---- Snippets, quicklinks, aliases, scripts (Search's modes) ----
    Label { text: "Snippets"; font.weight: Font.DemiBold }
    Label {
        Layout.fillWidth: true
        text: "Text you use often. Find one by its name or keyword in Search (or type “snip ”). {date}, {time}, {datetime} and {isodate} are filled in when you use it."
        color: Theme.fgDim
        wrapMode: Text.Wrap
    }
    SettingsGroup {
        SettingsRow {
            label: "Enter pastes"
            note: "Enter pastes snippets, clipboard items and emoji into the window you were in. Off: Enter copies, Shift+Enter pastes."
            Toggle { checked: !!pane.cfg.pasteOnEnter; onToggled: c => Settings.set("search.pasteOnEnter", c) }
        }
        Repeater {
            model: Search.snippets
            Column {
                id: sr
                required property var modelData
                required property int index
                width: parent ? parent.width : 0
                spacing: 0
                SettingsDivider {}
                SettingsRow {
                    label: sr.modelData.name + (sr.modelData.keyword ? "  “" + sr.modelData.keyword + "”" : "")
                    note: sr.modelData.text.replace(/\s+/g, " ").slice(0, 90)
                    RowLayout {
                        PushButton {
                            text: "Edit"
                            onClicked: { snipName.text = sr.modelData.name; snipKey.text = sr.modelData.keyword || ""; snipText.text = sr.modelData.text; pane.editingSnippet = sr.modelData.name; }
                        }
                        PushButton {
                            text: "Remove"
                            destructive: true
                            onClicked: Settings.set("search.snippets", Search.snippets.filter(x => x.name !== sr.modelData.name))
                        }
                    }
                }
            }
        }
        SettingsDivider {}
        SettingsRow {
            label: pane.editingSnippet ? "Edit snippet" : "New snippet"
            note: "Name, an optional short keyword, and the text."
            ColumnLayout {
                spacing: 6
                RowLayout {
                    TextBox { id: snipName; implicitWidth: 200; placeholder: "Name (e.g. Home address)" }
                    TextBox { id: snipKey; implicitWidth: 110; placeholder: "Keyword" }
                }
                Rectangle {
                    implicitWidth: 316
                    implicitHeight: 84
                    radius: Theme.radius
                    color: Theme.bgRaised
                    border.color: snipText.activeFocus ? Theme.accent : Theme.border
                    TextEdit {
                        id: snipText
                        anchors.fill: parent
                        anchors.margins: 8
                        wrapMode: TextEdit.Wrap
                        renderType: Text.NativeRendering
                        color: Theme.fg
                        selectionColor: Theme.accentDim
                        font.family: Theme.fontFamily
                        font.pointSize: Theme.fontSize
                        clip: true
                        Label { visible: !snipText.text; text: "Text"; color: Theme.fgSecondary }
                    }
                }
                RowLayout {
                    PushButton {
                        text: pane.editingSnippet ? "Save" : "Add Snippet"
                        primary: true
                        enabled: snipName.text.trim() !== "" && snipText.text !== ""
                        onClicked: {
                            const s = { name: snipName.text.trim(), keyword: snipKey.text.trim(), text: snipText.text };
                            const rest = Search.snippets.filter(x => x.name !== s.name && x.name !== pane.editingSnippet);
                            Settings.set("search.snippets", rest.concat([s]));
                            snipName.text = ""; snipKey.text = ""; snipText.text = ""; pane.editingSnippet = "";
                        }
                    }
                    PushButton {
                        visible: pane.editingSnippet !== ""
                        text: "Cancel"
                        onClicked: { snipName.text = ""; snipKey.text = ""; snipText.text = ""; pane.editingSnippet = ""; }
                    }
                }
            }
        }
    }

    Label { text: "Quicklinks"; font.weight: Font.DemiBold }
    Label {
        Layout.fillWidth: true
        text: "A keyword, a space and what to look for opens a web page: “gh nixpkgs” searches GitHub. {query} in the address is replaced by what you type. Ones marked “Search With” are offered at the end of every search."
        color: Theme.fgDim
        wrapMode: Text.Wrap
    }
    SettingsGroup {
        Repeater {
            model: Search.quicklinks
            Column {
                id: qr
                required property var modelData
                required property int index
                width: parent ? parent.width : 0
                spacing: 0
                SettingsDivider { visible: qr.index > 0 }
                SettingsRow {
                    label: qr.modelData.name + "  “" + qr.modelData.keyword + "”"
                    note: qr.modelData.url
                    RowLayout {
                        PushButton {
                            text: qr.modelData.fallback ? "✓ Search With" : "Search With"
                            tooltip: "Offer it at the end of every search"
                            onClicked: Settings.set("search.quicklinks", Search.quicklinks.map(x => x.keyword === qr.modelData.keyword ? Object.assign({}, x, { fallback: !x.fallback }) : x))
                        }
                        PushButton {
                            text: "Edit"
                            onClicked: { qlName.text = qr.modelData.name; qlKey.text = qr.modelData.keyword; qlUrl.text = qr.modelData.url; pane.editingQuicklink = qr.modelData.keyword; }
                        }
                        PushButton {
                            text: "Remove"
                            destructive: true
                            onClicked: Settings.set("search.quicklinks", Search.quicklinks.filter(x => x.keyword !== qr.modelData.keyword))
                        }
                    }
                }
            }
        }
        SettingsDivider {}
        SettingsRow {
            label: pane.editingQuicklink ? "Edit quicklink" : "New quicklink"
            note: "Name, keyword and address, e.g. https://crates.io/search?q={query}"
            ColumnLayout {
                spacing: 6
                RowLayout {
                    TextBox { id: qlName; implicitWidth: 200; placeholder: "Name (e.g. Crates)" }
                    TextBox { id: qlKey; implicitWidth: 110; placeholder: "Keyword" }
                }
                TextBox { id: qlUrl; implicitWidth: 316; placeholder: "https://…{query}" }
                RowLayout {
                    PushButton {
                        text: pane.editingQuicklink ? "Save" : "Add Quicklink"
                        primary: true
                        enabled: qlName.text.trim() !== "" && /^\S+$/.test(qlKey.text.trim()) && /^[a-z][a-z0-9+.-]*:/i.test(qlUrl.text.trim())
                        onClicked: {
                            const old = Search.quicklinks.find(x => x.keyword === pane.editingQuicklink);
                            const q = { name: qlName.text.trim(), keyword: qlKey.text.trim(), url: qlUrl.text.trim(), fallback: old ? !!old.fallback : false };
                            const rest = Search.quicklinks.filter(x => x.keyword !== q.keyword && x.keyword !== pane.editingQuicklink);
                            Settings.set("search.quicklinks", rest.concat([q]));
                            qlName.text = ""; qlKey.text = ""; qlUrl.text = ""; pane.editingQuicklink = "";
                        }
                    }
                    PushButton {
                        visible: pane.editingQuicklink !== ""
                        text: "Cancel"
                        onClicked: { qlName.text = ""; qlKey.text = ""; qlUrl.text = ""; pane.editingQuicklink = ""; }
                    }
                    PushButton {
                        text: "Restore Defaults"
                        tooltip: "DuckDuckGo, Wikipedia, GitHub, YouTube, NixOS packages and options, Maps"
                        onClicked: Settings.set("search.quicklinks", null)
                    }
                }
            }
        }
    }

    Label { text: "Aliases"; font.weight: Font.DemiBold }
    Label {
        Layout.fillWidth: true
        text: "A short word that finds something first: give Firefox the alias “ff”. Set one with Ctrl+K > Set Alias… on any app, file, setting or command in Search."
        color: Theme.fgDim
        wrapMode: Text.Wrap
    }
    SettingsGroup {
        Repeater {
            model: Search.aliases
            Column {
                id: ar
                required property var modelData
                required property int index
                width: parent ? parent.width : 0
                spacing: 0
                SettingsDivider { visible: ar.index > 0 }
                SettingsRow {
                    readonly property var res: Search.resultFor(ar.modelData)
                    label: "“" + ar.modelData.alias + "”  " + (res ? res.title : ar.modelData.key)
                    note: res ? (res.subtitle || "") : "Not found any more"
                    PushButton {
                        text: "Remove"
                        onClicked: Settings.set("search.aliases", Search.aliases.filter(x => x.alias !== ar.modelData.alias))
                    }
                }
            }
        }
        SettingsDivider { visible: Search.aliases.length > 0 }
        SettingsRow {
            label: "Script commands"
            note: "Programs and scripts in ~/.config/hearth/scripts show up in Search as commands. A line “# title: Name” names one (Raycast's “@raycast.title” works too)."
            PushButton {
                text: "Open Folder"
                onClicked: { Quickshell.execDetached(["hearth-sys", "mkdir", Search.scriptsDir]); Launch.open(Search.scriptsDir); }
            }
        }
    }

    FolderDialog {
        id: addDialog
        title: "Choose a folder to search"
        currentFolder: "file://" + pane.home
        onAccepted: {
            const p = pane.tilde(pane.localPath(selectedFolder));
            if (pane.cfg.folders.indexOf(p) < 0) Settings.set("search.folders", pane.cfg.folders.concat([p]));
        }
    }
    FolderDialog {
        id: excludeDialog
        title: "Choose a folder Search should leave out"
        currentFolder: "file://" + pane.home
        onAccepted: {
            const p = pane.tilde(pane.localPath(selectedFolder));
            if (pane.cfg.excludePaths.indexOf(p) < 0) Settings.set("search.excludePaths", pane.cfg.excludePaths.concat([p]));
        }
    }
}
