pragma Singleton
import QtQuick
import Quickshell
import Quickshell.Io
import Quickshell.Services.SystemTray
import ".."

// Input sources (README "Input sources"): typing Chinese, Japanese, Korean...
// through fcitx5, installed by the NixOS module hearth.inputMethod
// (nix/input-method.nix) and run as the user unit hearth-input-method.
//
// What hearth keeps where:
// - the sources: fcitx5's input method group (its profile), read and set
//   over its D-Bus controller (`busctl`). The group is arbor's first keyboard
//   layout (keyboard-<layout>, "typing as usual") plus the input methods
//   added in Settings; arbor keeps switching layouts itself.
// - the switch keys and per-window sources: ~/.config/fcitx5/config (fcitx5
//   reads only the first config it finds, so hearth edits the user's in
//   place, keeping what else is there).
// - the look of the candidate window: a theme written from hearth's own
//   colours, accent and font (~/.local/share/fcitx5/themes/hearth) and
//   selected in ~/.config/fcitx5/conf/classicui.conf.
// - on/off: ~/.config/hearth/input-method-off (the unit's
//   ConditionPathExists), plus starting/stopping the unit.
// Settings' own options: settings.json `inputMethod`.
//
// The source in use follows fcitx5's status icon (StatusNotifierItem
// "Fcitx", left out of the tray): it changes with every switch, then
// CurrentInputMethod says which.
Singleton {
    id: root

    readonly property var defaults: ({
        switchKey: "Control+space",       // last source and back (macOS: previous input source)
        nextKey: "Control+Alt+space",     // step through the sources (macOS: next source in Input menu)
        perWindow: false,                 // each window remembers its own source
        showName: true,                   // fcitx5 shows the new source's name by the text when it changes
        vertical: false                   // candidates in a column instead of a row
    })
    readonly property var cfg: { void Settings.data; return Object.assign({}, defaults, Settings.data.inputMethod || {}); }
    function set(key, value) {
        const c = Object.assign({}, Settings.data.inputMethod || {});
        c[key] = value;
        Settings.set("inputMethod", c);
    }

    // --- state ---
    property bool installed: false       // fcitx5 on PATH (the NixOS module)
    property bool hasUnit: false         // hearth-input-method.service exists
    property bool off: false             // turned off in Settings
    property bool running: false         // fcitx5 answers on the bus
    property string group: "Default"
    property string groupLayout: ""      // the group's keyboard layout ("us")
    property var items: []               // the group: ["keyboard-us", "pinyin", ...]
    property var available: []           // [{ name, title, nativeName, icon, label, lang }]
    property string current: ""          // the input method in use
    readonly property var byName: { const m = {}; for (const a of available) m[a.name] = a; return m; }
    // The added input methods (not keyboard layouts), in the group's order.
    readonly property var methods: items.filter(n => !n.startsWith("keyboard-"))
    readonly property bool typingWithMethod: running && current !== "" && !current.startsWith("keyboard-")
    // Every input method fcitx5 has besides keyboard layouts, for "Add".
    readonly property var choices: available.filter(a => !a.name.startsWith("keyboard-"))
        .slice().sort((a, b) => (langName(a.lang) + a.title).localeCompare(langName(b.lang) + b.title))

    // "Control+Alt+space" -> "Ctrl+Alt+Space" (menus and Help).
    function prettyKey(k) {
        return String(k || "").replace("Control", "Ctrl").replace("space", "Space").replace("Shift_L", "Shift").replace(/^Shift$/, "Left Shift");
    }
    function info(name) { return byName[name] || { name: name, title: name, nativeName: "", icon: "", label: "", lang: "" }; }
    // A short label for the menu bar, like macOS's: 拼 for Pinyin, あ for
    // Mozc, 한 for Hangul (fcitx5's own label), else the layout's code.
    function shortLabel(name) {
        const i = info(name);
        if (name.startsWith("keyboard-")) return name.slice(9).split("-")[0].toUpperCase();
        return i.label || i.title.slice(0, 2);
    }
    // "zh_CN" -> "Chinese (Simplified)"; fcitx5 gives language codes only.
    readonly property var langs: ({
        "zh_CN": "Chinese (Simplified)", "zh_TW": "Chinese (Traditional)", "zh_HK": "Chinese (Hong Kong)", "zh": "Chinese",
        "ja": "Japanese", "ko": "Korean", "vi": "Vietnamese", "th": "Thai", "hi": "Hindi", "ar": "Arabic",
        "fa": "Persian", "he": "Hebrew", "ru": "Russian", "uk": "Ukrainian", "el": "Greek", "am": "Amharic",
        "bn": "Bengali", "ta": "Tamil", "te": "Telugu", "mr": "Marathi", "gu": "Gujarati", "pa": "Punjabi",
        "kn": "Kannada", "ml": "Malayalam", "ne": "Nepali", "si": "Sinhala", "my": "Burmese", "km": "Khmer",
        "lo": "Lao", "bo": "Tibetan", "ug": "Uyghur", "mn": "Mongolian", "": "Other"
    })
    function langName(code) {
        const c = String(code || "");
        return langs[c] || langs[c.split("_")[0]] || c;
    }

    // --- fcitx5's controller ---
    readonly property var busctl: ["busctl", "--user", "--json=short", "call", "org.fcitx.Fcitx5", "/controller", "org.fcitx.Fcitx.Controller1"]
    // call(method, [signature, args...], cb(ok, data))
    function call(method, args, cb) {
        const p = callProc.createObject(root, { command: busctl.concat([method]).concat(args || []), cb: cb || null });
        p.running = true;
    }
    Component {
        id: callProc
        Process {
            property var cb: null
            stdout: StdioCollector { id: out }
            stderr: StdioCollector { id: err }
            onExited: code => {
                let data = null;
                if (code === 0 && out.text.trim()) {
                    try { data = JSON.parse(out.text).data; } catch (e) {}
                }
                if (cb) cb(code === 0, data, err.text.trim());
                destroy();
            }
        }
    }

    function refresh() {
        call("CurrentInputMethod", [], (ok, d) => {
            root.running = ok;
            if (!ok) return;
            root.current = d[0];
            if (!root.available.length) root.refreshAvailable();
        });
        call("CurrentInputMethodGroup", [], (ok, d) => {
            if (!ok) return;
            root.group = d[0] || "Default";
            call("InputMethodGroupInfo", ["s", root.group], (ok2, g) => {
                if (!ok2) return;
                root.groupLayout = g[0];
                root.items = g[1].map(it => it[0]);
                root.syncKeyboard();
            });
        });
    }
    function refreshAvailable() {
        call("AvailableInputMethods", [], (ok, d) => {
            if (!ok) return;
            root.available = d[0].map(a => ({ name: a[0], title: a[1], nativeName: a[2], icon: a[3], label: a[4], lang: a[5] }));
        });
    }

    function select(name) {
        call("SetCurrentIM", ["s", name], () => root.refresh());
        root.current = name;
    }
    // The group: arbor's first layout, then the input methods.
    readonly property string keyboardItem: {
        const l = Keyboard.layouts[0] || { layout: "us", variant: "" };
        return "keyboard-" + l.layout + (l.variant ? "-" + l.variant : "");
    }
    function setMethods(list) {
        const all = [root.keyboardItem].concat(list.filter(n => !n.startsWith("keyboard-")));
        const layout = (Keyboard.layouts[0] || { layout: "us" }).layout;
        // busctl: SIGNATURE then the values, an array as its length + items.
        const args = ["ssa(ss)", root.group, layout, String(all.length)];
        for (const n of all) args.push(n, "");
        root.items = all;
        call("SetInputMethodGroupInfo", args, ok => {
            if (ok) call("Save", [], null);
            root.refresh();
        });
    }
    function addMethod(name) { if (root.methods.indexOf(name) < 0) setMethods(root.methods.concat([name])); }
    function removeMethod(name) { setMethods(root.methods.filter(n => n !== name)); }
    function moveMethod(i, d) {
        const l = root.methods.slice();
        const j = i + d;
        if (j < 0 || j >= l.length) return;
        const t = l[i]; l[i] = l[j]; l[j] = t;
        setMethods(l);
    }
    // Keep the group's keyboard entry on arbor's layout (Settings > Keyboard
    // changes it; fcitx5 starts with a guess from the locale).
    property string syncedFor: ""     // once per layout: no loop if fcitx5 disagrees
    function syncKeyboard() {
        if (!root.running || !Keyboard.layouts.length || !root.items.length) return;
        if (root.items[0] === root.keyboardItem && root.items.filter(n => n.startsWith("keyboard-")).length === 1) return;
        if (root.syncedFor === root.keyboardItem) return;
        root.syncedFor = root.keyboardItem;
        setMethods(root.methods);
    }
    Connections {
        target: Keyboard
        function onLayoutsChanged() { root.syncKeyboard(); }
    }

    // Switch to the next / previous source (the menu bar item's scroll wheel).
    function step(d) {
        if (!root.items.length) return;
        const i = root.items.indexOf(root.current);
        root.select(root.items[(i + d + root.items.length) % root.items.length]);
    }

    // --- on / off ---
    readonly property string configHome: Quickshell.env("XDG_CONFIG_HOME") || Quickshell.env("HOME") + "/.config"
    readonly property string dataHome: Quickshell.env("XDG_DATA_HOME") || Quickshell.env("HOME") + "/.local/share"
    readonly property string offFile: configHome + "/hearth/input-method-off"
    function setEnabled(on) {
        root.off = !on;
        const unit = "hearth-input-method.service";
        if (on) {
            Quickshell.execDetached(["sh", "-c", 'rm -f "$1"; if [ "$2" = 1 ]; then systemctl --user start "$3"; else fcitx5 -d --replace; fi',
                                     "sh", root.offFile, root.hasUnit ? "1" : "0", unit]);
            startCheck.restart();
        } else {
            Quickshell.execDetached(["sh", "-c", 'mkdir -p "$(dirname "$1")" && touch "$1"; if [ "$2" = 1 ]; then systemctl --user stop "$3"; else busctl --user call org.fcitx.Fcitx5 /controller org.fcitx.Fcitx.Controller1 Exit; fi',
                                     "sh", root.offFile, root.hasUnit ? "1" : "0", unit]);
            root.running = false;
            root.current = "";
        }
    }
    Timer { id: startCheck; interval: 1500; repeat: true; property int tries: 0
        onTriggered: { root.refresh(); if (root.running || ++tries > 10) { stop(); tries = 0; root.writeAll(); } } }

    Process {
        id: probe
        command: ["sh", "-c", 'command -v fcitx5 >/dev/null && echo installed; [ -e "$1" ] && echo off; systemctl --user cat hearth-input-method.service >/dev/null 2>&1 && echo unit; true', "sh", root.offFile]
        running: true
        stdout: StdioCollector {
            onStreamFinished: {
                root.installed = text.indexOf("installed") >= 0;
                root.off = text.indexOf("off") >= 0;
                root.hasUnit = text.indexOf("unit") >= 0;
                if (root.installed) root.refresh();
            }
        }
    }

    // fcitx5's status icon: it appears when fcitx5 starts and changes with
    // every switch of source.
    readonly property var trayItem: SystemTray.items.values.find(i => i.id === "Fcitx") || null
    onTrayItemChanged: if (root.installed) { root.refresh(); if (trayItem) writeSoon.restart(); }
    Connections {
        target: root.trayItem
        function onIconChanged() { refreshSoon.restart(); }
        function onTooltipTitleChanged() { refreshSoon.restart(); }
    }
    Timer { id: refreshSoon; interval: 60; onTriggered: root.refresh() }
    // Without the status icon (no tray watcher on this bus), look now and then.
    Timer {
        interval: 3000
        repeat: true
        running: root.installed && !root.off && !root.trayItem
        onTriggered: root.refresh()
    }

    // --- ~/.config/fcitx5/config and conf/classicui.conf ---
    // A small INI editor: sections in order, each { name, lines: [[key, value]] };
    // set() replaces a section's keys, keeping every other section as it is.
    function parseIni(text) {
        const out = [];
        let cur = { name: "", lines: [] };
        out.push(cur);
        for (const raw of String(text || "").split("\n")) {
            const line = raw.trim();
            if (!line || line.startsWith("#")) continue;
            const m = line.match(/^\[(.*)\]$/);
            if (m) { cur = { name: m[1], lines: [] }; out.push(cur); continue; }
            const i = line.indexOf("=");
            if (i > 0) cur.lines.push([line.slice(0, i), line.slice(i + 1)]);
        }
        return out;
    }
    function iniSet(ini, section, key, value) {
        let s = ini.find(x => x.name === section);
        if (!s) { s = { name: section, lines: [] }; ini.push(s); }
        const l = s.lines.find(x => x[0] === key);
        if (l) l[1] = value; else s.lines.push([key, value]);
    }
    function iniList(ini, section, values) {
        let s = ini.find(x => x.name === section);
        if (!s) { s = { name: section, lines: [] }; ini.push(s); }
        s.lines = values.map((v, i) => [String(i), v]);
    }
    function iniText(ini) {
        return ini.filter(s => s.name || s.lines.length)
            .map(s => (s.name ? "[" + s.name + "]\n" : "") + s.lines.map(l => l[0] + "=" + l[1]).join("\n"))
            .join("\n\n") + "\n";
    }
    function quote(v) { return '"' + String(v).replace(/\\/g, "\\\\").replace(/"/g, '\\"') + '"'; }

    FileView { id: configFile; path: root.configHome + "/fcitx5/config"; blockLoading: true; printErrors: false }
    FileView { id: classicFile; path: root.configHome + "/fcitx5/conf/classicui.conf"; blockLoading: true; printErrors: false }

    function writeConfig() {
        configFile.reload();
        const ini = parseIni(configFile.text());
        const c = root.cfg;
        // The extra trigger keys of Japanese and Korean keyboards stay.
        iniList(ini, "Hotkey/TriggerKeys", (c.switchKey ? [c.switchKey] : []).concat(["Zenkaku_Hankaku", "Hangul"]));
        iniList(ini, "Hotkey/EnumerateForwardKeys", c.nextKey ? [c.nextKey] : []);
        // Super+Space is Search: no group keys (one group).
        iniList(ini, "Hotkey/EnumerateGroupForwardKeys", []);
        iniList(ini, "Hotkey/EnumerateGroupBackwardKeys", []);
        iniSet(ini, "Hotkey", "EnumerateWithTriggerKeys", "True");
        iniSet(ini, "Behavior", "ShareInputState", c.perWindow ? "No" : "All");
        iniSet(ini, "Behavior", "ShowInputMethodInformation", c.showName ? "True" : "False");
        iniSet(ini, "Behavior", "CompactInputMethodInformation", "True");
        // Cloud pinyin sends what you type to an online service.
        const dis = (ini.find(x => x.name === "Behavior/DisabledAddons") || { lines: [] }).lines.map(l => l[1]);
        if (dis.indexOf("cloudpinyin") < 0) dis.push("cloudpinyin");
        iniList(ini, "Behavior/DisabledAddons", dis);
        writeFile(configFile.path, iniText(ini), () => { if (root.running) call("ReloadConfig", [], null); });
    }

    // --- the candidate window's theme ---
    function hex(c) {
        const h = v => ("0" + Math.round(Math.max(0, Math.min(1, v)) * 255).toString(16)).slice(-2);
        return "#" + h(c.r) + h(c.g) + h(c.b);
    }
    function hexA(c, a) {
        const h = v => ("0" + Math.round(Math.max(0, Math.min(1, v)) * 255).toString(16)).slice(-2);
        return hex(c) + h(a === undefined ? c.a : a);
    }
    readonly property string themeDir: dataHome + "/fcitx5/themes/hearth"
    // Rounded glass panel (nine-sliced by fcitx5 through the margins), the
    // accent pill for the chosen candidate, and page arrows.
    readonly property var themeFiles: {
        const dark = Theme.dark;
        const panel = dark ? Qt.rgba(0.15, 0.155, 0.17, 1) : Qt.rgba(0.975, 0.975, 0.98, 1);
        const rim = dark ? Qt.rgba(1, 1, 1, 0.16) : Qt.rgba(0, 0, 0, 0.14);
        const dim = Theme.fgDim;
        const svg = body => '<svg xmlns="http://www.w3.org/2000/svg" ' + body + '</svg>\n';
        return {
            "panel.svg": svg('width="40" height="40" viewBox="0 0 40 40"><rect x="0.5" y="0.5" width="39" height="39" rx="11" fill="'
                + hex(panel) + '" fill-opacity="0.97" stroke="' + hex(rim) + '" stroke-opacity="' + rim.a.toFixed(2) + '"/>'),
            "highlight.svg": svg('width="24" height="24" viewBox="0 0 24 24"><rect width="24" height="24" rx="6" fill="' + hex(Theme.accent) + '"/>'),
            "prev.svg": svg('width="14" height="14" viewBox="0 0 14 14"><path d="M9 2.5 4.5 7 9 11.5" fill="none" stroke="' + hex(dim)
                + '" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/>'),
            "next.svg": svg('width="14" height="14" viewBox="0 0 14 14"><path d="M5 2.5 9.5 7 5 11.5" fill="none" stroke="' + hex(dim)
                + '" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/>'),
            "theme.conf": [
                "# Written by hearth (services/InputMethods.qml) from its colours; changes here are replaced.",
                "[Metadata]", "Name=Hearth", "Version=1", "Author=hearth", "Description=Hearth's colours and accent", "ScaleWithDPI=True", "",
                "[InputPanel]",
                "NormalColor=" + hex(Theme.fg),
                "HighlightCandidateColor=" + hex(Theme.accentText),
                "HighlightColor=" + hex(Theme.accentText),
                "HighlightBackgroundColor=" + hexA(Theme.accent, 0.85),
                "CandidateLabelColor=" + hex(dim),
                "HighlightCandidateLabelColor=" + hexA(Theme.accentText, 0.75),
                "CandidateCommentColor=" + hex(dim),
                "HighlightCandidateCommentColor=" + hexA(Theme.accentText, 0.75),
                "EnableBlur=False", "FullWidthHighlight=False", "PageButtonAlignment=Last Candidate", "",
                "[InputPanel/Background]", "Image=panel.svg", "",
                "[InputPanel/Background/Margin]", "Left=12", "Right=12", "Top=12", "Bottom=12", "",
                "[InputPanel/ContentMargin]", "Left=7", "Right=7", "Top=6", "Bottom=6", "",
                "[InputPanel/TextMargin]", "Left=7", "Right=7", "Top=4", "Bottom=5", "",
                "[InputPanel/Highlight]", "Image=highlight.svg", "",
                "[InputPanel/Highlight/Margin]", "Left=7", "Right=7", "Top=7", "Bottom=7", "",
                "[InputPanel/PrevPage]", "Image=prev.svg", "",
                "[InputPanel/PrevPage/ClickMargin]", "Left=4", "Right=2", "Top=4", "Bottom=4", "",
                "[InputPanel/NextPage]", "Image=next.svg", "",
                "[InputPanel/NextPage/ClickMargin]", "Left=2", "Right=4", "Top=4", "Bottom=4", "",
                "[Menu]", "NormalColor=" + hex(Theme.fg), "HighlightCandidateColor=" + hex(Theme.accentText), "Spacing=0", "",
                "[Menu/Background]", "Image=panel.svg", "",
                "[Menu/Background/Margin]", "Left=12", "Right=12", "Top=12", "Bottom=12", "",
                "[Menu/ContentMargin]", "Left=6", "Right=6", "Top=6", "Bottom=6", "",
                "[Menu/Highlight]", "Image=highlight.svg", "",
                "[Menu/Highlight/Margin]", "Left=7", "Right=7", "Top=7", "Bottom=7", "",
                "[Menu/Separator]", "Color=" + hexA(rim), "",
                "[Menu/TextMargin]", "Left=8", "Right=8", "Top=5", "Bottom=5", ""
            ].join("\n")
        };
    }
    function writeTheme() {
        const files = root.themeFiles;
        let pending = Object.keys(files).length;
        for (const name in files) writeFile(root.themeDir + "/" + name, files[name], () => { if (--pending === 0) root.writeClassic(); });
    }
    function writeClassic() {
        classicFile.reload();
        const ini = parseIni(classicFile.text());
        const font = Theme.fontFamily + " " + Math.round(Theme.fontSize + 3);
        iniSet(ini, "", "Theme", "hearth");
        iniSet(ini, "", "DarkTheme", "hearth");
        iniSet(ini, "", "UseDarkTheme", "False");
        iniSet(ini, "", "UseAccentColor", "False");
        iniSet(ini, "", "Font", quote(font));
        iniSet(ini, "", "MenuFont", quote(Theme.fontFamily + " " + Math.round(Theme.fontSize + 1)));
        iniSet(ini, "", "Vertical Candidate List", root.cfg.vertical ? "True" : "False");
        iniSet(ini, "", "WheelForPaging", "True");
        writeFile(classicFile.path, iniText(ini), () => { if (root.running) call("ReloadAddonConfig", ["s", "classicui"], null); });
    }
    function writeAll() { if (root.installed && !root.off) { writeConfig(); writeTheme(); } }

    // Everything the files are made of; a change rewrites them (after
    // Settings has loaded, and only when fcitx5 is installed).
    readonly property string fingerprint: JSON.stringify([root.cfg, root.themeFiles, Theme.fontFamily, Theme.fontSize])
    onFingerprintChanged: if (Settings.loaded) writeSoon.restart()
    onInstalledChanged: if (installed) writeSoon.restart()
    Timer { id: writeSoon; interval: 400; onTriggered: root.writeAll() }

    // writeFile(path, text, done): through a temp file, folders made first.
    function writeFile(path, text, done) {
        const p = writeProc.createObject(root, { done: done || null });
        p.command = ["sh", "-c", 'mkdir -p "$(dirname "$1")" && printf %s "$2" > "$1.tmp" && mv -f "$1.tmp" "$1"', "sh", path, text];
        p.running = true;
    }
    Component {
        id: writeProc
        Process {
            property var done: null
            onExited: code => { if (code !== 0) console.warn("InputMethod: writing failed"); if (done) done(); destroy(); }
        }
    }

    IpcHandler {
        target: "input-method"
        function status(): string {
            return JSON.stringify({ installed: root.installed, off: root.off, running: root.running, current: root.current,
                                    items: root.items, group: root.group, layout: root.groupLayout });
        }
        function select(name: string): void { root.select(name); }
        function add(name: string): void { root.addMethod(name); }
        function remove(name: string): void { root.removeMethod(name); }
        function next(): void { root.step(1); }
        function enable(): void { root.setEnabled(true); }
        function disable(): void { root.setEnabled(false); }
        function refresh(): void { root.refresh(); }
    }
}
