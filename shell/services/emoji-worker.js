// Search's emoji picker (services/Search.qml, "emoji " mode), off the UI
// thread: parses Unicode's emoji-test.txt (every fully-qualified emoji, its
// name and group) and CLDR's English annotations (the words people search
// for: "laugh" finds 😂), then filters as you type.
//
// Messages in:  { cmd: "load", tests: TEXT, names: XML }
//               { cmd: "find", id, q, recent: [EMOJI...] }
// Messages out: { type: "loaded", count }
//               { type: "found", id, items: [{ e, name, group, words }] }

let all = [];

function load(tests, names) {
    const words = {};
    const re = /<annotation cp="([^"]+)"(?: type="tts")?>([^<]*)<\/annotation>/g;
    let m;
    while ((m = re.exec(names || "")) !== null) {
        const cp = m[1];
        words[cp] = (words[cp] ? words[cp] + " | " : "") + m[2];
    }
    const out = [];
    let group = "";
    for (const line of (tests || "").split("\n")) {
        if (line.startsWith("# group:")) { group = line.slice(8).trim(); continue; }
        if (!line || line[0] === "#") continue;
        const i = line.indexOf("; fully-qualified");
        if (i < 0) continue;
        const hash = line.indexOf("#", i);
        if (hash < 0) continue;
        // "# 😀 E1.0 grinning face"
        const rest = line.slice(hash + 1).trim();
        const sp = rest.indexOf(" ");
        const e = rest.slice(0, sp);
        const name = rest.slice(sp + 1).replace(/^E\d+\.\d+\s+/, "");
        // Skin-tone variants share the base emoji's words.
        const base = e.replace(/[\u{1F3FB}-\u{1F3FF}]/gu, "");
        const w = (words[e] || words[base] || words[e.replace(/️/g, "")] || "").toLowerCase();
        out.push({ e: e, name: name, group: group, words: w, tone: base !== e });
    }
    all = out;
    return out.length;
}

function find(q, recent) {
    q = (q || "").trim().toLowerCase();
    if (!q) {
        const rec = (recent || []).map(e => all.find(x => x.e === e)).filter(x => x);
        const rest = all.filter(x => !x.tone && rec.indexOf(x) < 0);
        return rec.concat(rest).slice(0, 400);
    }
    const scored = [];
    for (const x of all) {
        if (x.tone && q.indexOf("skin") < 0 && q.indexOf("tone") < 0) continue;
        const n = x.name.toLowerCase();
        let s = 0;
        if (n === q) s = 100;
        else if (n.startsWith(q)) s = 90;
        else if (n.split(/[\s:,-]+/).some(w => w.startsWith(q))) s = 75;
        else if (x.words.split(" | ").some(w => w === q)) s = 70;
        else if (x.words.split(/[\s|]+/).some(w => w.startsWith(q))) s = 55;
        else if (n.indexOf(q) >= 0) s = 40;
        if (s) {
            if ((recent || []).indexOf(x.e) >= 0) s += 15;
            scored.push({ x: x, s: s });
        }
    }
    scored.sort((a, b) => b.s - a.s);
    return scored.slice(0, 200).map(y => y.x);
}

WorkerScript.onMessage = function (msg) {
    if (msg.cmd === "load") {
        WorkerScript.sendMessage({ type: "loaded", count: load(msg.tests, msg.names) });
    } else if (msg.cmd === "find") {
        WorkerScript.sendMessage({ type: "found", id: msg.id, items: find(msg.q, msg.recent) });
    }
};
