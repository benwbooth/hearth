pragma Singleton
import QtQuick
import Quickshell
import Quickshell.Io
import Quickshell.Wayland
import Quickshell.Services.UPower
import Quickshell.Services.Mpris

// Search (README "Search"): search apps, files, folders, pictures,
// settings and actions, calculate and convert, from one field. Super+Space
// or the magnifier in the menu bar opens popups/SearchWindow.qml.
//
// Apps, settings panes and actions are matched here (in memory); files,
// the calculator and web suggestions come from helpers/hearth-search as
// JSON lines, so typing never waits on the index. Each keystroke sends a
// new query id; older answers are dropped.
//
//   hearth-ipc call search toggle | open | close | search "TEXT"
Singleton {
    id: root

    readonly property var defaults: ({
        folders: ["~/Desktop", "~/Documents", "~/Downloads", "~/Pictures", "~/Music", "~/Videos"],
        excludeNames: ["node_modules", ".git", "target", "__pycache__", ".venv", "result", ".direnv", ".cache"],
        excludePaths: [],
        contents: true,                 // index what's inside documents, not just names
        hidden: false,                  // include hidden files and folders
        web: false,                     // web suggestions (asks DuckDuckGo as you type)
        ask: true,                      // "Ask hearth" row: the assistant answers (Settings > AI)
        onlyWhenIdle: true,             // index only while nobody uses the computer
        idleMinutes: 3,                 // ...after this long without input
        indexOnBattery: false,
        pasteOnEnter: false,            // Enter pastes clips, snippets and emoji into the window you were in
        snippets: [],                   // [{ name, keyword, text }]
        quicklinks: null,               // [{ name, keyword, url ("{query}"), fallback }]; null: the defaults
        aliases: [],                    // [{ alias, key, file?, title? }]
        categories: { apps: true, documents: true, folders: true, images: true, settings: true, actions: true, calculator: true, other: true }
    })
    readonly property var cfg: {
        void Settings.data;
        const d = Settings.data.search || {};
        return Object.assign({}, defaults, d, { categories: Object.assign({}, defaults.categories, d.categories || {}) });
    }

    property bool open: false
    property string query: ""
    property int qid: 0
    property var files: []
    property bool filesDone: true
    property string filesError: ""
    property var calc: []
    property var web: []
    property var preview: ({})          // last preview answer
    property var status: ({})

    readonly property string shortcutText: {
        const e = Binds.effective.find(b => !b.off && /"search" "toggle"/.test(b.action));
        return e ? Binds.pretty(e.key) : "Super+Space";
    }

    signal toggleRequested()
    function toggle() { open = !open; }

    function send(obj) {
        if (!proc.running) proc.running = true;
        proc.write(JSON.stringify(obj) + "\n");
    }

    function search(text) {
        query = text;
        qid++;
        files = [];
        calc = [];
        web = [];
        filesError = "";
        const m = modeOf(text);
        activeMode = m ? (m.quicklink ? "ql" : m.mode.key) : "";
        if (activeMode === "emoji") findEmoji();
        if (!text.trim() || m) { filesDone = true; return; }
        filesDone = false;
        send({ id: qid, q: text, web: !!cfg.web });
    }
    function requestPreview(item) {
        if (!item || !item.path) return;
        send({ cmd: "preview", id: qid, path: item.path, mime: item.mime || "" });
    }
    function requestStatus() { send({ cmd: "status" }); }
    function reindex() { send({ cmd: "reindex" }); }

    Process {
        id: proc
        command: ["hearth-search"]
        stdinEnabled: true
        stdout: SplitParser {
            onRead: line => {
                let m;
                try { m = JSON.parse(line); } catch (e) { return; }
                root.handle(m);
            }
        }
        stderr: SplitParser { onRead: line => { if (!/rclinit|^:\d:/.test(line)) console.warn(line); } }
    }

    function handle(m) {
        if (m.type === "status") { root.status = m; return; }
        if (m.id !== root.qid) return;
        if (m.type === "files") {
            if (m.items && m.items.length) root.files = root.files.concat(m.items);
            if (m.done) { root.filesDone = true; root.filesError = m.error || ""; }
        } else if (m.type === "calc") {
            root.calc = m.items;
        } else if (m.type === "web") {
            root.web = m.items;
        } else if (m.type === "preview") {
            root.preview = m;
        }
    }

    // Settings > Search changed: rewrite recoll's config (the indexer
    // picks it up by itself).
    readonly property string indexKey: JSON.stringify([cfg.folders, cfg.excludeNames, cfg.excludePaths, cfg.contents, cfg.hidden])
    onIndexKeyChanged: if (Settings.loaded) configureSoon.restart()
    Timer { id: configureSoon; interval: 800; onTriggered: root.send({ cmd: "configure" }) }

    // --- indexing only while idle ---
    // The indexer (hearth-indexer.service) is frozen through systemd's cgroup
    // freezer while you use the computer: no CPU, no disk, and its memory
    // stays as it is. It thaws after `idleMinutes` without input, unless an
    // app holds an idle inhibitor (a video, a game), something is full
    // screen or the laptop is on battery. "Index now" in Settings thaws it
    // until you close the pane.
    IdleMonitor {
        id: idleMon
        enabled: root.cfg.onlyWhenIdle !== false
        timeout: Math.max(30, Number(root.cfg.idleMinutes || 3) * 60)
        respectInhibitors: true
    }
    property bool forceIndex: false
    readonly property bool onBattery: UPower.onBattery
    readonly property bool indexAllowed: forceIndex || (cfg.onlyWhenIdle === false
        ? !(onBattery && !cfg.indexOnBattery)
        : idleMon.isIdle && !Wallpaper.fullscreenAny && !(onBattery && !cfg.indexOnBattery))
    readonly property string indexPausedWhy: indexAllowed ? ""
        : onBattery && !cfg.indexOnBattery ? "on battery"
        : Wallpaper.fullscreenAny ? "something is full screen"
        : "you're using the computer"
    onIndexAllowedChanged: gate.restart()
    Timer { id: gate; interval: 1500; running: true; onTriggered: root.applyGate() }
    function applyGate() {
        if (Quickshell.env("HEARTH_SEARCH_NO_SYSTEMD")) return;
        Quickshell.execDetached(["systemctl", "--user", indexAllowed ? "thaw" : "freeze", "hearth-indexer.service"]);
    }
    Component.onDestruction: Quickshell.execDetached(["systemctl", "--user", "thaw", "hearth-indexer.service"])

    // --- in-memory matches ---

    // 0 = no match; higher is better. Start of the name > start of a word >
    // anywhere; initials ("vsc" -> Visual Studio Code) count too.
    function score(text, q) {
        if (!text) return 0;
        const t = text.toLowerCase();
        if (t === q) return 100;
        if (t.startsWith(q)) return 90;
        const words = t.split(/[\s\-_.]+/);
        if (words.some(w => w.startsWith(q))) return 75;
        const initials = words.map(w => w[0] || "").join("");
        if (q.length >= 2 && initials.startsWith(q)) return 70;
        if (t.includes(q)) return 50;
        return 0;
    }

    // Launch counts (state dir), so apps you open often come first.
    property var usage: ({})
    FileView {
        id: usageFile
        path: Quickshell.statePath("search-usage.json")
        printErrors: false
        onLoaded: { try { root.usage = JSON.parse(text()); } catch (e) {} }
        // Counts kept before the rename (spotlight-usage.json).
        onLoadFailed: legacyUsage.path = Quickshell.statePath("spotlight-usage.json")
    }
    FileView {
        id: legacyUsage
        printErrors: false
        onLoaded: { try { root.usage = JSON.parse(text()); usageFile.setText(text()); } catch (e) {} }
    }
    function used(key) {
        const u = Object.assign({}, usage);
        u[key] = (u[key] || 0) + 1;
        usage = u;
        usageFile.setText(JSON.stringify(u));
    }
    function boost(key) { return Math.min(25, Math.log2(1 + (usage[key] || 0)) * 6); }

    // Every app by name, for the empty field (under Favorites, like Vicinae).
    // From AppIndex's plain objects: reading DesktopEntry properties here
    // directly froze the shell for seconds (see AppIndex.qml).
    readonly property var allApps: AppIndex.apps
        .filter(a => !a.noDisplay)
        .map(a => ({ kind: "app", entry: a.entry, title: a.name, subtitle: a.genericName || a.comment, icon: a.icon || "application-x-executable",
                     score: 0, key: "app:" + a.id }))
        .sort((a, b) => a.title.localeCompare(b.title))

    function appMatches(text) {
        const q = text.trim().toLowerCase();
        if (!q) return [];
        const out = [];
        for (const a of AppIndex.apps) {
            if (a.noDisplay) continue;
            let s = score(a.name, q);
            if (!s) s = Math.max(score(a.genericName, q) * 0.7, a.keywords.some(k => k.toLowerCase().startsWith(q)) ? 45 : 0,
                                 score(a.id.replace(/\.desktop$/, "").split(".").pop(), q) * 0.8);
            if (s > 0) out.push({ kind: "app", entry: a.entry, title: a.name, subtitle: a.genericName || a.comment, icon: a.icon || "application-x-executable",
                                  score: s + boost("app:" + a.id), key: "app:" + a.id });
        }
        return out.sort((a, b) => b.score - a.score).slice(0, 8);
    }

    // Settings panes (popups/SettingsWindow.qml) with words people search for.
    readonly property var panes: [
        { id: "users", label: "Users & Accounts", icon: "system-users", words: "account picture avatar name password" },
        { id: "appearance", label: "Appearance", icon: "preferences-desktop-theme-global", words: "dark light mode accent colour color theme transparency glass font cursor pointer" },
        { id: "menubar", label: "Menu Bar", icon: "preferences-desktop", words: "clock date top bar icons" },
        { id: "dock", label: "Desktop & Dock", icon: "preferences-system-windows", words: "dock magnification hide size launchpad apps grid" },
        { id: "layout", label: "Layout", icon: "view-split-top-bottom", words: "panel mac classic" },
        { id: "wallpaper", label: "Wallpaper", icon: "preferences-desktop-wallpaper", words: "background desktop picture slideshow" },
        { id: "lockscreen", label: "Lock Screen", icon: "system-lock-screen", words: "password lock fingerprint" },
        { id: "hotcorners", label: "Hot Corners", icon: "preferences-desktop-screensaver", words: "corner" },
        { id: "bluetooth", label: "Bluetooth", icon: "preferences-system-bluetooth", words: "headphones keyboard mouse pair airpods speaker wireless" },
        { id: "printers", label: "Printers", icon: "printer", words: "printer printers scanner print queue add printer airprint ipp everywhere cups driver test page paper size duplex two-sided default printer" },
        { id: "displays", label: "Displays", icon: "preferences-desktop-display", words: "monitor screen resolution scale refresh hdr arrange" },
        { id: "keyboard", label: "Keyboard", icon: "preferences-desktop-keyboard", words: "layout repeat input language" },
        { id: "shortcuts", label: "Keyboard Shortcuts", icon: "preferences-desktop-keyboard-shortcut", words: "keys binds hotkeys" },
        { id: "mouse", label: "Mouse & Touchpad", icon: "preferences-desktop-mouse", words: "trackpad scroll pointer speed" },
        { id: "windowrules", label: "Window Rules", icon: "preferences-system-windows-actions", words: "app window float" },
        { id: "power", label: "Sleep & Power", icon: "preferences-system-power-management", words: "battery idle suspend energy" },
        { id: "night", label: "Night Light", icon: "redshift-status-on", words: "blue light warm" },
        { id: "sound", label: "Sound", icon: "audio-volume-high", words: "volume chime feedback pop beep" },
        { id: "notifications", label: "Notifications", icon: "preferences-desktop-notification", words: "do not disturb alerts" },
        { id: "clipboard", label: "Clipboard", icon: "klipper-symbolic", words: "copy paste history" },
        { id: "screenshots", label: "Screenshots", icon: "camera-photo", words: "screen capture record" },
        { id: "search", label: "Search", icon: "search", words: "search index files folders" },
        { id: "ai", label: "AI", icon: Quickshell.shellDir + "/assets/ai.svg", words: "models ollama llama vram gpu claude codex gemini" },
        { id: "voice", label: "Voice Assistant", icon: "audio-input-microphone", words: "siri speech microphone whisper voice piper" }
    ]
    function paneMatches(text) {
        const q = text.trim().toLowerCase();
        if (q.length < 2) return [];
        const out = [];
        for (const p of panes) {
            const s = Math.max(score(p.label, q), p.words.split(" ").some(w => w.startsWith(q)) ? 55 : 0);
            if (s > 0) out.push({ kind: "settings", pane: p.id, title: p.label, subtitle: "Settings", icon: p.icon, score: s, key: "pane:" + p.id });
        }
        return out.sort((a, b) => b.score - a.score).slice(0, 4);
    }
    function actionMatches(text) {
        if (text.trim().length < 3) return [];
        return Help.search(text).filter(r => r.kind === "action" && (r.item.run || r.item.guide))
            .slice(0, 4).map(r => ({ kind: "action", item: r, title: r.title, subtitle: r.keys || "Action", icon: "system-run", score: 40, key: "action:" + r.title }));
    }

    // --- commands and keyword modes (like Vicinae's) ---
    // A mode's keyword and a space ("clip ", "emoji ", "kill "...) turn the
    // results into that list, filtered by the rest of the text. Typing the
    // keyword (or the mode's name) offers the mode as a Command; Enter on
    // it types the keyword in. A quicklink's keyword works the same way
    // ("gh nixpkgs" searches GitHub).
    readonly property var modes: [
        { key: "clip", title: "Clipboard History", icon: "klipper-symbolic", words: "clipboard copy paste history pins pinned" },
        { key: "win", title: "Switch Windows", icon: "preferences-system-windows", words: "windows switch focus open running" },
        { key: "media", title: "Media Players", icon: "multimedia-player", words: "music player play pause song track next previous" },
        { key: "emoji", title: "Emoji & Symbols", icon: "face-smile", words: "emoji emoticon smiley symbols faces" },
        { key: "snip", title: "Snippets", icon: "edit-paste", words: "snippets text templates insert" },
        { key: "calc", title: "Calculator History", icon: "accessories-calculator", words: "calculator history sums results" },
        { key: "kill", title: "Processes", icon: "utilities-system-monitor", words: "processes kill quit force task manager running" },
        { key: "font", title: "Fonts", icon: "preferences-desktop-font", words: "fonts typefaces families" },
        { key: "bm", title: "Browser Bookmarks", icon: "bookmarks", words: "bookmarks browser brave chrome chromium links" }
    ]
    readonly property var modeKeys: modes.map(m => m.key)
    // { mode, rest, quicklink? } when the text starts with a mode's (or a
    // quicklink's) keyword and a space.
    function modeOf(text) {
        const m = /^(\S+) ([\s\S]*)$/.exec(text || "");
        if (!m) return null;
        const k = m[1].toLowerCase();
        if (modeKeys.indexOf(k) >= 0) return { mode: modes.find(x => x.key === k), rest: m[2] };
        const ql = quicklinks.find(x => x.keyword && x.keyword.toLowerCase() === k && x.url.indexOf("{query}") >= 0);
        if (ql) return { mode: { key: "ql", title: ql.name, icon: "internet-web-browser" }, rest: m[2], quicklink: ql };
        return null;
    }
    // The mode the field is in ("" for none); lists load when it's entered.
    property string activeMode: ""
    onActiveModeChanged: loadMode(activeMode)
    function loadMode(k) {
        if (k === "emoji") loadEmoji();
        else if (k === "font" && !fontFamilies.length && !fcProc.running) fcProc.running = true;
        else if (k === "bm" && !bmProc.running) bmProc.running = true;
    }
    // The window types this into the field.
    signal fieldTextRequested(string text)
    signal actionsRequested()
    signal actionRequested(string title)
    // Ask for a line of text in the field (an alias); done(text) on Enter.
    signal promptRequested(string title, string initial, var done)
    function enterMode(key) { fieldTextRequested(key + " "); }
    // From anywhere (Help, a result that closes Search): open Search in a
    // mode once the current action is done.
    function openMode(key) {
        Qt.callLater(() => {
            if (root.open) { enterMode(key); return; }
            root.pendingText = key + " ";
            root.open = true;
        });
    }

    readonly property var systemCmds: [
        { act: "lock", title: "Lock Screen", icon: "system-lock-screen", words: "lock screen" },
        { act: "suspend", title: "Sleep", icon: "system-suspend", words: "sleep suspend standby" },
        { act: "hibernate", title: "Hibernate…", icon: "system-suspend-hibernate", words: "hibernate", hibernate: true },
        { act: "reboot", title: "Restart…", icon: "system-reboot", words: "restart reboot" },
        { act: "poweroff", title: "Shut Down…", icon: "system-shutdown", words: "shut down shutdown power off turn off" },
        { act: "logout", title: "Log Out…", icon: "system-log-out", words: "log out logout sign out" }
    ]
    readonly property string scriptsDir: (Quickshell.env("XDG_CONFIG_HOME") || Quickshell.env("HOME") + "/.config") + "/hearth/scripts"
    readonly property var extraCmds: [
        { id: "manage", title: "Snippets, Quicklinks & Aliases…", icon: "preferences-system", words: "snippets quicklinks aliases manage create new add edit",
          run: () => Settings.openRequested("search") },
        { id: "scripts", title: "Open Scripts Folder", icon: "folder", words: "scripts script commands folder",
          run: () => { Quickshell.execDetached(["mkdir", "-p", root.scriptsDir]); Launch.open(root.scriptsDir); } }
    ]
    function modeResult(m) {
        return { kind: "mode", mode: m.key, title: m.title, subtitle: "Type “" + m.key + " ”", icon: m.icon, key: "mode:" + m.key };
    }
    function systemResult(c) {
        return { kind: "system", act: c.act, title: c.title, subtitle: "System", icon: c.icon, key: "system:" + c.act };
    }
    function cmdResult(c) { return { kind: "cmd", cmd: c, title: c.title, subtitle: "Command", icon: c.icon, key: "cmd:" + c.id }; }
    function scriptResult(s) {
        return { kind: "script", script: s, title: s.title, subtitle: "Script", icon: "text-x-script", key: "script:" + s.path };
    }
    function commandMatches(text) {
        const q = text.trim().toLowerCase();
        if (q.length < 2) return [];
        const out = [];
        const words = w => w.split(" ").some(x => x.startsWith(q)) ? 60 : 0;
        for (const m of modes) {
            const s = Math.max(m.key.startsWith(q) ? 92 : 0, score(m.title, q), words(m.words));
            if (s > 0) out.push(Object.assign(modeResult(m), { score: s + boost("mode:" + m.key) }));
        }
        for (const c of systemCmds) {
            if (c.hibernate && !Session.canHibernate) continue;
            const s = Math.max(score(c.title, q), words(c.words));
            if (s > 0) out.push(Object.assign(systemResult(c), { score: s + boost("system:" + c.act) }));
        }
        for (const c of extraCmds) {
            const s = Math.max(score(c.title, q), words(c.words));
            if (s > 0) out.push(Object.assign(cmdResult(c), { score: s - 10 + boost("cmd:" + c.id) }));
        }
        for (const sc of scripts) {
            const s = score(sc.title, q);
            if (s > 0) out.push(Object.assign(scriptResult(sc), { score: s + boost("script:" + sc.path) }));
        }
        for (const ql of quicklinks) {
            const s = Math.max(ql.keyword && ql.keyword.toLowerCase().startsWith(q) ? 85 : 0, score(ql.name, q));
            if (s > 0) out.push(Object.assign(qlResult(ql, ""), { score: s + boost("ql:" + ql.keyword) }));
        }
        return out.sort((a, b) => b.score - a.score).slice(0, 6);
    }

    function appResult(e) {
        return { kind: "app", entry: e, title: e.name, subtitle: e.genericName || e.comment || "", icon: e.icon || "application-x-executable", key: "app:" + e.id };
    }
    function entryFor(w) { return w.appId ? DesktopEntries.heuristicLookup(w.appId) : null; }
    function playerIcon(p) {
        const e = (p.desktopEntry && DesktopEntries.byId(p.desktopEntry)) || DesktopEntries.heuristicLookup(p.desktopEntry || p.identity);
        return (e && e.icon) || p.desktopEntry || "multimedia-player";
    }
    function modeItemsFor(m) {
        if (!m) return [];
        if (m.quicklink) return [qlResult(m.quicklink, m.rest.trim())];
        return modeItems(m.mode.key, m.rest);
    }
    function modeItems(mode, rest) {
        const q = rest.trim().toLowerCase();
        const hit = (...xs) => !q || xs.some(x => x && String(x).toLowerCase().indexOf(q) >= 0);
        if (mode === "clip") {
            return Clipboard.items.filter(it => hit(it.text)).slice(0, 300).map(it => ({
                kind: "clip", clip: it, title: it.text.replace(/\s+/g, " ").trim().slice(0, 300) || " ",
                subtitle: it.pinned ? "Pinned" : it.url ? "Link" : it.path ? "File" : "",
                icon: it.image ? "image-x-generic" : it.url ? "text-html" : it.path ? "text-x-generic" : "edit-paste",
                image: it.image && it.thumb ? "file://" + it.thumb : "", body: it.image ? "" : it.text }));
        }
        if (mode === "win") {
            return Compositor.windowsByRecency().map(w => ({ w: w, e: entryFor(w) }))
                .filter(x => hit(x.w.title, x.w.appId, x.e && x.e.name))
                .map(x => ({ kind: "window", win: x.w, title: x.w.title || (x.e ? x.e.name : x.w.appId),
                             subtitle: x.e ? x.e.name : x.w.appId, icon: x.e && x.e.icon ? x.e.icon : x.w.appId || "application-x-executable" }));
        }
        if (mode === "media") {
            return Mpris.players.values.filter(p => hit(p.trackTitle, p.trackArtist, p.trackAlbum, p.identity))
                .map(p => ({ kind: "media", player: p, title: p.trackTitle || p.identity,
                             subtitle: [p.trackArtist, p.identity].filter(x => x).join(" — ") + (p.isPlaying ? " · playing" : ""),
                             icon: playerIcon(p), bigImage: p.trackArtUrl || "",
                             body: [p.trackArtist, p.trackAlbum].filter(x => x).join(" — ") }));
        }
        if (mode === "emoji") {
            return emojiFound.map(x => ({ kind: "emoji", emoji: x.e, glyph: x.e, title: x.name.charAt(0).toUpperCase() + x.name.slice(1),
                                          subtitle: x.group, icon: "face-smile", body: x.words.split(" | ").slice(0, 8).join(", ") }));
        }
        if (mode === "snip") return snippets.filter(s => hit(s.name, s.keyword, s.text)).map(snippetResult);
        if (mode === "calc") {
            return calcHistory.filter(c => hit(c.expr, c.result)).map(c => ({ kind: "calc", hist: true, title: c.result, result: c.result, expr: c.expr,
                                                                              subtitle: c.expr, icon: "accessories-calculator" }));
        }
        if (mode === "kill") {
            return procs.filter(p => hit(p.name, p.pid)).slice(0, 200).map(p => ({
                kind: "process", proc: p, title: p.name, icon: procIcon(p.name),
                subtitle: p.cpu.toFixed(p.cpu < 10 ? 1 : 0) + "% CPU · " + memText(p.rss) + " · PID " + p.pid }));
        }
        if (mode === "font") {
            return fontFamilies.filter(f => hit(f)).slice(0, 300).map(f => ({ kind: "font", family: f, title: f, subtitle: "", icon: "preferences-desktop-font" }));
        }
        if (mode === "bm") {
            return bookmarks.filter(b => hit(b.name, b.url)).slice(0, 300).map(b => ({
                kind: "bookmark", url: b.url, title: b.name || b.url, subtitle: b.url.replace(/^https?:\/\/(www\.)?/, "").replace(/\/.*$/, "") + " · " + b.browser,
                icon: b.icon, body: b.url }));
        }
        return [];
    }

    // --- emoji (Unicode's list, CLDR's words; services/emoji-worker.js) ---
    property var emojiFound: []
    property bool emojiReady: false
    property string emojiError: ""
    property int emojiQid: 0
    property var emojiRecent: []
    property string emojiTestText: ""
    property string emojiNameText: ""
    FileView {
        id: emojiTestFile
        printErrors: false
        onLoaded: { root.emojiTestText = text(); root.feedEmoji(); }
        onLoadFailed: root.emojiError = "The emoji list isn't installed (HEARTH_EMOJI_TEST)."
    }
    FileView {
        id: emojiNameFile
        printErrors: false
        onLoaded: { root.emojiNameText = text(); root.feedEmoji(); }
        onLoadFailed: { root.emojiNameText = " "; root.feedEmoji(); }
    }
    FileView {
        id: emojiRecentFile
        path: Quickshell.statePath("search-emoji-recent.json")
        printErrors: false
        onLoaded: { try { root.emojiRecent = JSON.parse(text()); } catch (e) {} }
    }
    function loadEmoji() {
        if (emojiTestFile.path) { findEmoji(); return; }
        const t = Quickshell.env("HEARTH_EMOJI_TEST"), n = Quickshell.env("HEARTH_EMOJI_NAMES");
        if (!t) { emojiError = "The emoji list isn't installed (HEARTH_EMOJI_TEST)."; return; }
        emojiTestFile.path = t;
        if (n) emojiNameFile.path = n; else emojiNameText = " ";
    }
    function feedEmoji() {
        if (!emojiTestText || !emojiNameText) return;
        emojiWorker.sendMessage({ cmd: "load", tests: emojiTestText, names: emojiNameText });
        emojiTestText = ""; emojiNameText = "";
    }
    function findEmoji() {
        const m = modeOf(query);
        if (!emojiReady || !m || m.mode.key !== "emoji") return;
        emojiWorker.sendMessage({ cmd: "find", id: ++emojiQid, q: m.rest, recent: emojiRecent });
    }
    function usedEmoji(e) {
        emojiRecent = [e].concat(emojiRecent.filter(x => x !== e)).slice(0, 24);
        emojiRecentFile.setText(JSON.stringify(emojiRecent));
    }
    WorkerScript {
        id: emojiWorker
        source: "emoji-worker.js"
        onMessage: m => {
            if (m.type === "loaded") { root.emojiReady = true; root.findEmoji(); }
            else if (m.type === "found" && m.id === root.emojiQid) root.emojiFound = m.items;
        }
    }

    // --- snippets and quicklinks (Settings > Search) ---
    readonly property var snippets: Array.isArray(cfg.snippets) ? cfg.snippets : []
    function expand(t) {
        const d = new Date();
        return String(t).replace(/\{date\}/g, d.toLocaleDateString(Qt.locale(), Locale.ShortFormat))
            .replace(/\{time\}/g, d.toLocaleTimeString(Qt.locale(), Locale.ShortFormat))
            .replace(/\{datetime\}/g, d.toLocaleString(Qt.locale(), Locale.ShortFormat))
            .replace(/\{isodate\}/g, d.toISOString().slice(0, 10));
    }
    function snippetResult(s) {
        return { kind: "snippet", snippet: s, title: s.name, subtitle: s.keyword ? "“" + s.keyword + "”" : "Snippet",
                 icon: "edit-paste", body: s.text, key: "snip:" + s.name };
    }
    function snippetMatches(text) {
        const q = text.trim().toLowerCase();
        if (!q) return [];
        return snippets.map(s => ({ s: s, sc: s.keyword && s.keyword.toLowerCase() === q ? 110 : Math.max(score(s.name, q), s.keyword && s.keyword.toLowerCase().startsWith(q) ? 80 : 0) }))
            .filter(x => x.sc > 0).sort((a, b) => b.sc - a.sc).slice(0, 5)
            .map(x => Object.assign(snippetResult(x.s), { score: x.sc }));
    }
    readonly property var defaultQuicklinks: [
        { name: "DuckDuckGo", keyword: "ddg", url: "https://duckduckgo.com/?q={query}", fallback: true },
        { name: "Wikipedia", keyword: "wiki", url: "https://en.wikipedia.org/w/index.php?search={query}", fallback: true },
        { name: "GitHub", keyword: "gh", url: "https://github.com/search?q={query}", fallback: false },
        { name: "YouTube", keyword: "yt", url: "https://www.youtube.com/results?search_query={query}", fallback: false },
        { name: "NixOS Packages", keyword: "nixpkgs", url: "https://search.nixos.org/packages?channel=unstable&query={query}", fallback: false },
        { name: "NixOS Options", keyword: "nixopt", url: "https://search.nixos.org/options?channel=unstable&query={query}", fallback: false },
        { name: "Maps", keyword: "maps", url: "https://www.openstreetmap.org/search?query={query}", fallback: false }
    ]
    readonly property var quicklinks: Array.isArray(cfg.quicklinks) ? cfg.quicklinks : defaultQuicklinks
    function qlUrl(ql, q) { return ql.url.replace(/\{query\}/g, encodeURIComponent(q || "")); }
    function qlResult(ql, q) {
        const needs = ql.url.indexOf("{query}") >= 0;
        return { kind: "quicklink", ql: ql, query: q, title: q ? ql.name + ": " + q : ql.name,
                 subtitle: q || !needs ? ql.url.replace(/^https?:\/\/(www\.)?/, "").replace(/\/.*$/, "") : "Type “" + ql.keyword + " ” and what to look for",
                 icon: "internet-web-browser", key: "ql:" + ql.keyword };
    }
    // "Search With" rows at the end of any search (quicklinks marked fallback).
    function fallbackResults(text) {
        const q = text.trim();
        if (!q) return [];
        return quicklinks.filter(x => x.fallback && x.url.indexOf("{query}") >= 0)
            .map(x => Object.assign(qlResult(x, q), { title: "Search " + x.name + " for “" + q + "”" }));
    }

    // --- calculator history (results you copied) ---
    property var calcHistory: []
    FileView {
        id: calcFile
        path: Quickshell.statePath("search-calc-history.json")
        printErrors: false
        onLoaded: { try { root.calcHistory = JSON.parse(text()); } catch (e) {} }
    }
    function addCalc(expr, result) {
        if (!expr) return;
        calcHistory = [{ expr: expr, result: result, at: Date.now() }].concat(calcHistory.filter(c => c.expr !== expr)).slice(0, 100);
        calcFile.setText(JSON.stringify(calcHistory));
    }
    function removeCalc(expr) {
        calcHistory = calcHistory.filter(c => c.expr !== expr);
        calcFile.setText(JSON.stringify(calcHistory));
    }

    // --- processes (yours, busiest first; refreshed while "kill " is open) ---
    property var procs: []
    property var procIcons: ({})
    function procIcon(name) {
        if (procIcons[name] !== undefined) return procIcons[name];
        const e = DesktopEntries.heuristicLookup(name);
        const i = (e && e.icon) || "application-x-executable";
        procIcons[name] = i;
        return i;
    }
    function memText(kb) { return kb >= 1048576 ? (kb / 1048576).toFixed(1) + " GB" : Math.round(kb / 1024) + " MB"; }
    Process {
        id: psProc
        command: ["ps", "-u", Quickshell.env("USER") || "", "-o", "pid=,pcpu=,rss=,comm=", "--sort=-pcpu"]
        stdout: StdioCollector {
            onStreamFinished: {
                const out = [];
                for (const line of text.split("\n")) {
                    const m = /^\s*(\d+)\s+([\d.]+)\s+(\d+)\s+(.+)$/.exec(line);
                    if (m && m[4] !== "ps") out.push({ pid: Number(m[1]), cpu: Number(m[2]), rss: Number(m[3]), name: m[4].trim() });
                }
                root.procs = out;
            }
        }
    }
    Timer {
        interval: 2000
        repeat: true
        triggeredOnStart: true
        running: root.open && root.activeMode === "kill"
        onTriggered: if (!psProc.running) psProc.running = true
    }
    function signalProc(p, sig) {
        Quickshell.execDetached(["kill", "-" + sig, String(p.pid)]);
        procs = procs.filter(x => x.pid !== p.pid);
    }

    // --- fonts (fontconfig) ---
    property var fontFamilies: []
    Process {
        id: fcProc
        command: ["fc-list", "--format", "%{family[0]}\n"]
        stdout: StdioCollector {
            onStreamFinished: root.fontFamilies = Array.from(new Set(text.split("\n").map(s => s.trim()).filter(s => s))).sort((a, b) => a.localeCompare(b))
        }
    }

    // --- bookmarks (Chromium-family browsers keep them as JSON; reread on entry) ---
    readonly property var bookmarkFiles: {
        const c = Quickshell.env("XDG_CONFIG_HOME") || Quickshell.env("HOME") + "/.config";
        return [["Brave", c + "/BraveSoftware/Brave-Browser/Default/Bookmarks", "brave-browser"],
                ["Chrome", c + "/google-chrome/Default/Bookmarks", "google-chrome"],
                ["Chromium", c + "/chromium/Default/Bookmarks", "chromium"],
                ["Vivaldi", c + "/vivaldi/Default/Bookmarks", "vivaldi"],
                ["Edge", c + "/microsoft-edge/Default/Bookmarks", "microsoft-edge"]];
    }
    property var bookmarks: []
    Process {
        id: bmProc
        command: ["sh", "-c", 'while [ $# -gt 0 ]; do [ -r "$2" ] && jq -c --arg b "$1" --arg i "$3" \'[.. | objects | select(.type=="url") | {name, url, browser: $b, icon: $i}]\' "$2"; shift 3; done', "sh"]
            .concat(root.bookmarkFiles.reduce((a, x) => a.concat(x), []))
        stdout: StdioCollector {
            onStreamFinished: {
                let out = [];
                for (const line of text.split("\n")) { try { if (line) out = out.concat(JSON.parse(line)); } catch (e) {} }
                root.bookmarks = out;
            }
        }
    }

    // --- script commands (executables in ~/.config/hearth/scripts) ---
    // A line "# title: Name" (or Raycast's "# @raycast.title Name") names one;
    // otherwise its file name does. Read again each time Search opens.
    property var scripts: []
    Process {
        id: scriptScan
        command: ["sh", "-c", 'd="$1"; [ -d "$d" ] || exit 0; for f in "$d"/*; do [ -f "$f" ] && [ -x "$f" ] || continue; t=$(awk \'match($0, /(@raycast\\.title|title:)[ \\t]*/) { print substr($0, RSTART + RLENGTH); exit }\' "$f"); printf "%s\\t%s\\n" "$f" "$t"; done', "sh", root.scriptsDir]
        stdout: StdioCollector {
            onStreamFinished: root.scripts = text.split("\n").filter(l => l).map(l => {
                const [path, title] = l.split("\t");
                return { path: path, title: (title || "").trim() || path.split("/").pop().replace(/\.[a-z]+$/, "").replace(/[-_]/g, " ") };
            })
        }
    }
    onOpenChanged: if (open && !scriptScan.running) scriptScan.running = true

    // --- pasting into the window you were in (wtype: a virtual keyboard) ---
    // Terminals paste with Ctrl+Shift+V. While Search has the keyboard no
    // window is focused: the one before it is the most recently used.
    function paste(text, clipItem) {
        if (clipItem) Clipboard.copy(clipItem);
        else Quickshell.execDetached(["wl-copy", "--", String(text)]);
        const w = Compositor.focusedWindow || Compositor.windowsByRecency()[0];
        const term = w && /term|tessera|ghostty|konsole|foot|kitty|alacritty|wezterm|tilix/i.test(w.appId || "");
        Quickshell.execDetached(["sh", "-c", term ? "sleep 0.3; wtype -M ctrl -M shift v -m shift -m ctrl" : "sleep 0.3; wtype -M ctrl v -m ctrl"]);
    }

    // --- aliases: a short word that finds a result first (Settings > Search) ---
    readonly property var aliases: Array.isArray(cfg.aliases) ? cfg.aliases : []
    function aliasOf(key) { const a = aliases.find(x => x.key === key); return a ? a.alias : ""; }
    function savedEntry(r) {
        return r.kind === "file" ? { key: r.key, file: r.file } : r.kind === "action" ? { key: r.key, title: r.title } : { key: r.key };
    }
    function setAlias(r, alias) {
        alias = (alias || "").trim();
        const rest = aliases.filter(x => x.key !== r.key && x.alias.toLowerCase() !== alias.toLowerCase());
        Settings.set("search.aliases", alias ? rest.concat([Object.assign({ alias: alias }, savedEntry(r))]) : rest);
    }
    function aliasMatches(text) {
        const q = text.trim().toLowerCase();
        if (!q) return [];
        const out = [];
        for (const a of aliases) {
            const al = a.alias.toLowerCase();
            const s = al === q ? 130 : al.startsWith(q) ? 100 : 0;
            if (!s) continue;
            const r = resultFor(a);
            if (r) out.push(Object.assign(r, { score: s, subtitle: "“" + a.alias + "” · " + (r.subtitle || "") }));
        }
        return out.sort((x, y) => y.score - x.score);
    }

    // --- favorites: shown when the field is empty ---
    // [{ key, file? }] in the state dir; files keep what they need to show.
    property var favorites: []
    FileView {
        id: favFile
        path: Quickshell.statePath("search-favorites.json")
        printErrors: false
        onLoaded: { try { root.favorites = JSON.parse(text()); } catch (e) {} }
    }
    function isFavorite(key) { return !!key && favorites.some(f => f.key === key); }
    function canFavorite(r) { return !!r && !!r.key && ["app", "settings", "file", "mode", "system", "action", "cmd", "script", "snippet", "quicklink"].indexOf(r.kind) >= 0; }
    function toggleFavorite(r) {
        const f = isFavorite(r.key) ? favorites.filter(x => x.key !== r.key) : favorites.concat([savedEntry(r)]);
        favorites = f;
        favFile.setText(JSON.stringify(f));
    }
    function moveFavorite(r, d) {
        const f = favorites.slice();
        const i = f.findIndex(x => x.key === r.key), j = i + d;
        if (i < 0 || j < 0 || j >= f.length) return;
        const t = f[i]; f[i] = f[j]; f[j] = t;
        favorites = f;
        favFile.setText(JSON.stringify(f));
    }
    // A saved { key, file?, title? } as a result again (null if it's gone).
    function resultFor(f) {
        const i = f.key.indexOf(":");
        const kind = f.key.slice(0, i), id = f.key.slice(i + 1);
        if (kind === "app") { const e = DesktopEntries.byId(id); return e ? appResult(e) : null; }
        if (kind === "pane") { const p = panes.find(x => x.id === id); return p ? { kind: "settings", pane: p.id, title: p.label, subtitle: "Settings", icon: p.icon, key: f.key } : null; }
        if (kind === "mode") { const m = modes.find(x => x.key === id); return m ? modeResult(m) : null; }
        if (kind === "system") { const c = systemCmds.find(x => x.act === id); return c ? systemResult(c) : null; }
        if (kind === "cmd") { const c = extraCmds.find(x => x.id === id); return c ? cmdResult(c) : null; }
        if (kind === "script") { const s = scripts.find(x => x.path === id); return s ? scriptResult(s) : null; }
        if (kind === "snip") { const s = snippets.find(x => x.name === id); return s ? snippetResult(s) : null; }
        if (kind === "ql") { const q = quicklinks.find(x => x.keyword === id); return q ? qlResult(q, "") : null; }
        if (kind === "file" && f.file) return { kind: "file", file: f.file, title: f.file.name, subtitle: f.file.dir, key: f.key,
                                                icon: f.file.kind === "folder" ? "folder" : (f.file.mime || "text/plain").replace("/", "-"),
                                                image: f.file.kind === "image" ? "file://" + f.file.path : "" };
        if (kind === "action") { const h = Help.search(f.title || id).find(x => x.title === (f.title || id)); return h ? { kind: "action", item: h, title: h.title, subtitle: h.keys || "Action", icon: "system-run", key: f.key } : null; }
        return null;
    }
    // Favorites as results (ones whose app or pane is gone are skipped).
    readonly property var favoriteResults: favorites.map(f => resultFor(f)).filter(r => r)

    // --- what you can do with a result (Ctrl+K; the first is Enter's) ---
    // [{ title, icon, keys, run, keep }]: `keep` leaves Search open.
    function actionsFor(r) {
        if (!r) return [];
        const a = [];
        const add = (title, icon, run, extra) => a.push(Object.assign({ title: title, icon: icon, run: run, keys: "", keep: false }, extra || {}));
        const copy = t => Quickshell.execDetached(["wl-copy", "--", String(t)]);
        // Copy and Paste for text you insert: Enter does whichever
        // Settings > Search says, Shift+Enter the other.
        const insert = (copyRun, pasteRun) => {
            const c = { title: "Copy", icon: "edit-copy", run: copyRun, keys: "", keep: false };
            const p = { title: "Paste into App", icon: "edit-paste", run: pasteRun, keys: "", keep: false };
            const pair = cfg.pasteOnEnter ? [p, c] : [c, p];
            pair[1].keys = "Shift+Enter";
            if (!c.keys) c.keys = "Ctrl+C";
            a.push(pair[0], pair[1]);
        };
        switch (r.kind) {
        case "app": {
            add("Open", "document-open", () => Launch.app(r.entry));
            for (const da of (r.entry.actions || []))
                add(da.name, da.icon || "system-run", () => da.execute());
            const id = r.entry.id;
            if (Pins.isPinned(id)) add("Remove from Dock", "list-remove", () => Pins.unpin(id), { keep: true });
            else add("Add to Dock", "list-add", () => Pins.pin(id), { keep: true });
            add("Copy Name", "edit-copy", () => copy(r.entry.name), { keys: "Ctrl+C" });
            break;
        }
        case "file": {
            const f = r.file;
            add("Open", "document-open", () => Launch.open(f.path));
            add("Show in Folder", "folder-open", () => reveal(r), { keys: "Ctrl+Enter" });
            add("Copy Path", "edit-copy", () => copy(f.path), { keys: "Ctrl+C" });
            add("Copy File", "edit-copy", () => Quickshell.execDetached(["wl-copy", "--type", "text/uri-list", "file://" + f.path]));
            add("Move to Trash", "user-trash", () => { Quickshell.execDetached(["gio", "trash", "--", f.path]); root.files = root.files.filter(x => x.path !== f.path); },
                { keep: true, danger: true });
            break;
        }
        case "settings": add("Open in Settings", "preferences-system", () => Settings.openRequested(r.pane)); break;
        case "action":
            add("Run", "system-run", () => Help.activate(r.item));
            if (r.item.keys) add("Copy Shortcut", "edit-copy", () => copy(r.item.keys));
            break;
        case "calc":
            add("Copy Result", "edit-copy", () => { copy(r.result); addCalc(r.expr, r.result); }, { keys: "Ctrl+C" });
            add("Copy Expression", "edit-copy", () => { copy(r.expr + " = " + r.result); addCalc(r.expr, r.result); });
            if (r.hist) add("Delete from History", "edit-delete", () => removeCalc(r.expr), { keep: true, danger: true });
            else add("Calculator History", "accessories-calculator", () => enterMode("calc"), { keep: true });
            break;
        case "web":
            add("Search the Web", "internet-web-browser", () => Launch.open("https://duckduckgo.com/?q=" + encodeURIComponent(r.title)));
            add("Copy", "edit-copy", () => copy(r.title), { keys: "Ctrl+C" });
            break;
        case "ask": add("Ask", "audio-input-microphone", () => Voice.ask(r.query)); break;
        case "mode": add("Open " + r.title, r.icon, () => enterMode(r.mode), { keep: true }); break;
        case "system": add(r.title.replace("…", ""), r.icon, () => r.act === "lock" ? Session.run("lock") : Session.request(r.act)); break;
        case "clip": {
            const it = r.clip;
            insert(() => Clipboard.copy(it), () => paste("", it));
            if (it.url || it.path) add(it.url ? "Open Link" : "Open File", "document-open", () => Clipboard.open(it));
            add(it.pinned ? "Unpin" : "Pin", it.pinned ? "window-unpin" : "pin", () => Clipboard.pin(it), { keep: true });
            add("Delete", "edit-delete", () => Clipboard.remove(it), { keep: true, danger: true });
            break;
        }
        case "window": {
            const w = r.win;
            add("Switch to Window", "go-jump", () => Compositor.focusWindow(w.id));
            add("Minimize", "window-minimize", () => Compositor.minimize(w.id), { keep: true });
            add("Close Window", "window-close", () => Compositor.closeWindow(w.id), { keep: true, danger: true });
            add("Copy Title", "edit-copy", () => copy(w.title), { keys: "Ctrl+C" });
            break;
        }
        case "media": {
            const p = r.player;
            add(p.isPlaying ? "Pause" : "Play", p.isPlaying ? "media-playback-pause" : "media-playback-start", () => p.togglePlaying(), { keep: true });
            if (p.canGoNext) add("Next Track", "media-skip-forward", () => p.next(), { keep: true });
            if (p.canGoPrevious) add("Previous Track", "media-skip-backward", () => p.previous(), { keep: true });
            if (p.canRaise) add("Show " + p.identity, "go-jump", () => p.raise());
            if (p.trackTitle) add("Copy Track", "edit-copy", () => copy([p.trackArtist, p.trackTitle].filter(x => x).join(" — ")), { keys: "Ctrl+C" });
            break;
        }
        case "emoji":
            insert(() => { copy(r.emoji); usedEmoji(r.emoji); }, () => { paste(r.emoji); usedEmoji(r.emoji); });
            add("Copy Name", "edit-copy", () => copy(r.title), { keys: "Ctrl+C" });
            break;
        case "snippet":
            insert(() => copy(expand(r.snippet.text)), () => paste(expand(r.snippet.text)));
            add("Edit Snippets…", "document-edit", () => Settings.openRequested("search"));
            break;
        case "quicklink": {
            const ql = r.ql;
            if (!r.query && ql.url.indexOf("{query}") >= 0) add("Search " + ql.name + "…", "internet-web-browser", () => enterMode(ql.keyword), { keep: true });
            else add("Open in Browser", "internet-web-browser", () => Launch.open(qlUrl(ql, r.query)));
            add("Copy Link", "edit-copy", () => copy(qlUrl(ql, r.query)), { keys: "Ctrl+C" });
            add("Edit Quicklinks…", "document-edit", () => Settings.openRequested("search"));
            break;
        }
        case "process": {
            const p = r.proc;
            add("Quit Process", "process-stop", () => signalProc(p, "TERM"), { keep: true, danger: true });
            add("Force Quit", "process-stop", () => signalProc(p, "KILL"), { keep: true, danger: true });
            add("Copy PID", "edit-copy", () => copy(p.pid), { keys: "Ctrl+C" });
            break;
        }
        case "font":
            add("Copy Name", "edit-copy", () => copy(r.family), { keys: "Ctrl+C" });
            break;
        case "bookmark":
            add("Open in Browser", "internet-web-browser", () => Launch.open(r.url));
            add("Copy Link", "edit-copy", () => copy(r.url), { keys: "Ctrl+C" });
            break;
        case "cmd": add(r.title.replace("…", ""), r.icon, r.cmd.run); break;
        case "script":
            add("Run Script", "system-run", () => Launch.run([r.script.path]));
            add("Show in Folder", "folder-open", () => { Quickshell.execDetached(["busctl", "--user", "call", "org.freedesktop.FileManager1", "/org/freedesktop/FileManager1",
                                                                              "org.freedesktop.FileManager1", "ShowItems", "ass", "1", "file://" + r.script.path, ""]); });
            add("Copy Path", "edit-copy", () => copy(r.script.path), { keys: "Ctrl+C" });
            break;
        }
        if (canFavorite(r)) {
            if (isFavorite(r.key)) {
                add("Remove from Favorites", "starred", () => toggleFavorite(r), { keep: true });
                const i = favorites.findIndex(x => x.key === r.key);
                if (i > 0) add("Move Up in Favorites", "go-up", () => moveFavorite(r, -1), { keep: true });
                if (i < favorites.length - 1) add("Move Down in Favorites", "go-down", () => moveFavorite(r, 1), { keep: true });
            } else add("Add to Favorites", "non-starred", () => toggleFavorite(r), { keep: true });
            const al = aliasOf(r.key);
            add(al ? "Change Alias “" + al + "”…" : "Set Alias…", "tag", () => promptRequested("Alias for " + r.title + ": type a short word, then Enter", al, t => setAlias(r, t)), { keep: true });
            if (al) add("Remove Alias", "edit-clear", () => setAlias(r, ""), { keep: true });
        }
        return a;
    }
    function runAction(r, act) {
        if (!r || !act) return;
        if (r.key) used(r.key);
        act.run();
        if (!act.keep) root.open = false;
    }
    // --- running a result: its first action ---
    function activate(r) { runAction(r, actionsFor(r)[0]); }
    // Cmd+Return / Ctrl+Return: show the file in grove (FileManager1).
    function reveal(r) {
        let path = "";
        if (r && r.kind === "file") path = r.file.path;
        else if (r && r.kind === "app" && r.entry) path = "";
        if (!path) return false;
        Quickshell.execDetached(["busctl", "--user", "call", "org.freedesktop.FileManager1", "/org/freedesktop/FileManager1",
                                 "org.freedesktop.FileManager1", "ShowItems", "ass", "1", "file://" + path, ""]);
        root.open = false;
        return true;
    }

    IpcHandler {
        target: "search"
        function toggle(): void { root.toggle(); }
        function open(): void { root.open = true; }
        function close(): void { root.open = false; }
        function search(text: string): void {
            root.pendingText = text;
            if (root.open) root.toggleRequested(); else root.open = true;
        }
        // Ctrl+K on the selected result (tests and scripts).
        function showActions(): void { root.actionsRequested(); }
        // Opens Search in a mode: clip, win, media, emoji, snip, calc, kill, font, bm.
        function mode(key: string): void { root.openMode(key); }
        // Runs the selected result's action with this title ("Add to Favorites").
        function action(title: string): void { root.actionRequested(title); }
        function results(): string {
            return JSON.stringify({ query: root.query, files: root.files.map(f => f.name), calc: root.calc, web: root.web.map(w => w.text),
                                    mode: root.modeItemsFor(root.modeOf(root.query)).map(x => x.title),
                                    apps: root.appMatches(root.query).map(a => a.title) });
        }
    }
    // Text an IPC `search` asked for; the window types it in when it opens.
    property string pendingText: ""
}
