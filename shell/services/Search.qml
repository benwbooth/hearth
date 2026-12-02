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
        if (!text.trim() || modeOf(text)) { filesDone = true; return; }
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

    function appMatches(text) {
        const q = text.trim().toLowerCase();
        if (!q) return [];
        const out = [];
        for (const e of DesktopEntries.applications.values) {
            if (e.noDisplay) continue;
            let s = score(e.name, q);
            if (!s) s = Math.max(score(e.genericName, q) * 0.7, (e.keywords || []).some(k => k.toLowerCase().startsWith(q)) ? 45 : 0,
                                 score(e.id.replace(/\.desktop$/, "").split(".").pop(), q) * 0.8);
            if (s > 0) out.push({ kind: "app", entry: e, title: e.name, subtitle: e.genericName || e.comment || "", icon: e.icon || "application-x-executable",
                                  score: s + boost("app:" + e.id), key: "app:" + e.id });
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
    // A mode's keyword and a space ("clip ", "win ", "media ") turn the
    // results into that list, filtered by the rest of the text. Typing the
    // keyword (or the mode's name) offers the mode as a Command; Enter on
    // it types the keyword in.
    readonly property var modes: [
        { key: "clip", title: "Clipboard History", icon: "klipper-symbolic", words: "clipboard copy paste history pins pinned" },
        { key: "win", title: "Switch Windows", icon: "preferences-system-windows", words: "windows switch focus open running" },
        { key: "media", title: "Media Players", icon: "multimedia-player", words: "music player play pause song track next previous" }
    ]
    readonly property var modeKeys: modes.map(m => m.key)
    // { mode, rest } when the text starts with a mode's keyword and a space.
    function modeOf(text) {
        const m = /^(\w+) ([\s\S]*)$/.exec(text || "");
        if (!m || modeKeys.indexOf(m[1].toLowerCase()) < 0) return null;
        return { mode: modes.find(x => x.key === m[1].toLowerCase()), rest: m[2] };
    }
    // The window types this into the field.
    signal fieldTextRequested(string text)
    signal actionsRequested()
    signal actionRequested(string title)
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
    function modeResult(m) {
        return { kind: "mode", mode: m.key, title: m.title, subtitle: "Type “" + m.key + " ”", icon: m.icon, key: "mode:" + m.key };
    }
    function systemResult(c) {
        return { kind: "system", act: c.act, title: c.title, subtitle: "System", icon: c.icon, key: "system:" + c.act };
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
        return out.sort((a, b) => b.score - a.score).slice(0, 5);
    }

    function appResult(e) {
        return { kind: "app", entry: e, title: e.name, subtitle: e.genericName || e.comment || "", icon: e.icon || "application-x-executable", key: "app:" + e.id };
    }
    function entryFor(w) { return w.appId ? DesktopEntries.heuristicLookup(w.appId) : null; }
    function playerIcon(p) {
        const e = (p.desktopEntry && DesktopEntries.byId(p.desktopEntry)) || DesktopEntries.heuristicLookup(p.desktopEntry || p.identity);
        return (e && e.icon) || p.desktopEntry || "multimedia-player";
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
        return [];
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
    function canFavorite(r) { return !!r && !!r.key && ["app", "settings", "file", "mode", "system", "action"].indexOf(r.kind) >= 0; }
    function toggleFavorite(r) {
        const f = isFavorite(r.key) ? favorites.filter(x => x.key !== r.key)
                : favorites.concat([r.kind === "file" ? { key: r.key, file: r.file } : r.kind === "action" ? { key: r.key, title: r.title } : { key: r.key }]);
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
    // Favorites as results (ones whose app or pane is gone are skipped).
    readonly property var favoriteResults: {
        const out = [];
        for (const f of favorites) {
            const [kind, ...restParts] = f.key.split(":");
            const id = restParts.join(":");
            let r = null;
            if (kind === "app") { const e = DesktopEntries.byId(id); if (e) r = appResult(e); }
            else if (kind === "pane") { const p = panes.find(x => x.id === id); if (p) r = { kind: "settings", pane: p.id, title: p.label, subtitle: "Settings", icon: p.icon, key: f.key }; }
            else if (kind === "mode") { const m = modes.find(x => x.key === id); if (m) r = modeResult(m); }
            else if (kind === "system") { const c = systemCmds.find(x => x.act === id); if (c) r = systemResult(c); }
            else if (kind === "file" && f.file) r = { kind: "file", file: f.file, title: f.file.name, subtitle: f.file.dir, key: f.key,
                                                      icon: f.file.kind === "folder" ? "folder" : (f.file.mime || "text/plain").replace("/", "-"),
                                                      image: f.file.kind === "image" ? "file://" + f.file.path : "" };
            else if (kind === "action") { const h = Help.search(f.title || id).find(x => x.title === (f.title || id)); if (h) r = { kind: "action", item: h, title: h.title, subtitle: h.keys || "Action", icon: "system-run", key: f.key }; }
            if (r) out.push(r);
        }
        return out;
    }

    // --- what you can do with a result (Ctrl+K; the first is Enter's) ---
    // [{ title, icon, keys, run, keep }]: `keep` leaves Search open.
    function actionsFor(r) {
        if (!r) return [];
        const a = [];
        const add = (title, icon, run, extra) => a.push(Object.assign({ title: title, icon: icon, run: run, keys: "", keep: false }, extra || {}));
        const copy = t => Quickshell.execDetached(["wl-copy", "--", String(t)]);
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
            add("Copy Result", "edit-copy", () => copy(r.result), { keys: "Ctrl+C" });
            add("Copy Expression", "edit-copy", () => copy(r.expr + " = " + r.result));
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
            add("Copy", "edit-copy", () => Clipboard.copy(it), { keys: "Ctrl+C" });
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
        }
        if (canFavorite(r)) {
            if (isFavorite(r.key)) {
                add("Remove from Favorites", "starred", () => toggleFavorite(r), { keep: true });
                const i = favorites.findIndex(x => x.key === r.key);
                if (i > 0) add("Move Up in Favorites", "go-up", () => moveFavorite(r, -1), { keep: true });
                if (i < favorites.length - 1) add("Move Down in Favorites", "go-down", () => moveFavorite(r, 1), { keep: true });
            } else add("Add to Favorites", "non-starred", () => toggleFavorite(r), { keep: true });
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
        // Runs the selected result's action with this title ("Add to Favorites").
        function action(title: string): void { root.actionRequested(title); }
        function results(): string {
            return JSON.stringify({ query: root.query, files: root.files.map(f => f.name), calc: root.calc, web: root.web.map(w => w.text),
                                    apps: root.appMatches(root.query).map(a => a.title) });
        }
    }
    // Text an IPC `search` asked for; the window types it in when it opens.
    property string pendingText: ""
}
