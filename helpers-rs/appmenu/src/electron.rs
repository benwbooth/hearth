//! An Electron app's menu bar from its own code, for hearth-appmenu.
//!
//! Electron exports its menu over dbusmenu only if it can dlopen libdbusmenu,
//! and its in-window menu bar is on AT-SPI only with accessibility forced on.
//! Neither may be injected (no app patching). But the menu itself is data in
//! the app: the `Menu.buildFromTemplate([...])` template in its JavaScript,
//! inside `resources/app.asar` (or an unpacked app directory). This reads it:
//!
//! - the asar archive (header pickle + JSON index), or the app directory;
//! - every object literal with a `submenu: [...]` in the app's own scripts
//!   (not node_modules), with a small bracket- and string-aware scanner;
//! - labels: string literals, translation calls (`t("menu.file")`,
//!   ``n(`icu:mainMenuFile`)``) resolved through the app's English messages
//!   files, and Electron's standard role labels;
//! - items that can run without the app's code: an `accelerator`, or a `role`
//!   with Electron's default key (copy, paste, zoomIn, togglefullscreen...).
//!   Those are sent as keys through arbor send-keys; Electron's menu
//!   accelerators work while its menu bar is hidden too.
//!
//! The scanner works on the script's bytes: every character it looks at
//! is ASCII, which never occurs inside a UTF-8 sequence.

use regex::bytes::Regex as BRegex;
use serde_json::Value;
use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::LazyLock;

/// An entry of a menu: a separator, a runnable item, or a submenu.
#[derive(Debug, Clone, PartialEq)]
pub enum Entry {
    Separator,
    Item { label: String, keys: String },
    Sub { label: String, items: Vec<Entry> },
}

/// One top-level menu: {"title", "items"}.
#[derive(Debug, Clone, PartialEq)]
pub struct Menu {
    pub title: String,
    pub items: Vec<Entry>,
}

fn role_keys(r: &str) -> Option<(&'static str, &'static str)> {
    Some(match r {
        "undo" => ("Undo", "Ctrl+Z"), "redo" => ("Redo", "Ctrl+Shift+Z"),
        "cut" => ("Cut", "Ctrl+X"), "copy" => ("Copy", "Ctrl+C"), "paste" => ("Paste", "Ctrl+V"),
        "pasteandmatchstyle" => ("Paste and Match Style", "Ctrl+Shift+V"),
        "delete" => ("Delete", "Del"), "selectall" => ("Select All", "Ctrl+A"),
        "reload" => ("Reload", "Ctrl+R"), "forcereload" => ("Force Reload", "Ctrl+Shift+R"),
        "toggledevtools" => ("Toggle Developer Tools", "Ctrl+Shift+I"),
        "resetzoom" => ("Actual Size", "Ctrl+0"), "zoomin" => ("Zoom In", "Ctrl++"),
        "zoomout" => ("Zoom Out", "Ctrl+-"), "togglefullscreen" => ("Toggle Full Screen", "F11"),
        "minimize" => ("Minimize", "Ctrl+M"), "close" => ("Close Window", "Ctrl+W"),
        "quit" => ("Quit", "Ctrl+Q"),
        _ => return None,
    })
}

fn role_menu(r: &str) -> Option<(&'static str, &'static [Option<&'static str>])> {
    const EDIT: &[Option<&str>] = &[Some("undo"), Some("redo"), None, Some("cut"), Some("copy"),
        Some("paste"), Some("pasteandmatchstyle"), Some("delete"), Some("selectall")];
    const VIEW: &[Option<&str>] = &[Some("reload"), Some("forcereload"), Some("toggledevtools"), None,
        Some("resetzoom"), Some("zoomin"), Some("zoomout"), None, Some("togglefullscreen")];
    const WINDOW: &[Option<&str>] = &[Some("minimize"), Some("close")];
    const FILE: &[Option<&str>] = &[Some("close")];
    Some(match r {
        "editmenu" => ("Edit", EDIT),
        "viewmenu" => ("View", VIEW),
        "windowmenu" => ("Window", WINDOW),
        "filemenu" => ("File", FILE),
        _ => return None,
    })
}

fn role_entries(roles: &[Option<&str>]) -> Vec<Entry> {
    roles.iter().map(|r| match r {
        Some(r) => {
            let (l, k) = role_keys(r).unwrap();
            Entry::Item { label: l.into(), keys: k.into() }
        }
        None => Entry::Separator,
    }).collect()
}

const MAX_JS: u64 = 30 * 1024 * 1024;

// ------------------------------------------------------------ app files

pub trait Files {
    fn names(&self) -> &[String];
    fn size(&self, name: &str) -> u64;
    fn read(&self, name: &str) -> Option<String>;
    fn has(&self, name: &str) -> bool { self.names().iter().any(|n| n == name) }
}

pub struct AsarFiles {
    path: std::path::PathBuf,
    base: u64,
    names: Vec<String>,
    files: HashMap<String, (u64, u64)>, // name -> (offset, size)
}

impl AsarFiles {
    pub fn open(path: &Path) -> anyhow::Result<Self> {
        let mut f = std::fs::File::open(path)?;
        let mut head = [0u8; 8];
        f.read_exact(&mut head)?;
        let hsize = u32::from_le_bytes(head[4..8].try_into()?) as usize;
        let mut h = vec![0u8; hsize];
        f.read_exact(&mut h)?;
        let slen = u32::from_le_bytes(h.get(4..8).ok_or_else(|| anyhow::anyhow!("short header"))?.try_into()?) as usize;
        let index: Value = serde_json::from_slice(h.get(8..8 + slen).ok_or_else(|| anyhow::anyhow!("short header"))?)?;
        let mut me = AsarFiles { path: path.to_owned(), base: 8 + hsize as u64, names: vec![], files: HashMap::new() };
        me.walk(&index, "");
        Ok(me)
    }

    fn walk(&mut self, node: &Value, path: &str) {
        let Some(files) = node.get("files").and_then(Value::as_object) else { return };
        for (k, v) in files {
            let p = format!("{path}/{k}");
            if v.get("files").is_some() {
                self.walk(v, &p);
            } else if v.get("offset").is_some() && !crate::util::truthy(v.get("unpacked")) {
                let off = crate::util::as_int(v.get("offset")).unwrap_or(0) as u64;
                let size = crate::util::as_int(v.get("size")).unwrap_or(0) as u64;
                let name = p.trim_start_matches('/').to_owned();
                if self.files.insert(name.clone(), (off, size)).is_none() {
                    self.names.push(name);
                }
            }
        }
    }
}

impl Files for AsarFiles {
    fn names(&self) -> &[String] { &self.names }
    fn size(&self, name: &str) -> u64 { self.files.get(name).map(|f| f.1).unwrap_or(0) }
    fn read(&self, name: &str) -> Option<String> {
        let (off, size) = *self.files.get(name)?;
        let mut f = std::fs::File::open(&self.path).ok()?;
        f.seek(SeekFrom::Start(self.base + off)).ok()?;
        let mut buf = Vec::with_capacity(size as usize);
        f.take(size).read_to_end(&mut buf).ok()?;
        Some(String::from_utf8_lossy(&buf).into_owned())
    }
}

pub struct DirFiles {
    root: std::path::PathBuf,
    names: Vec<String>,
}

impl DirFiles {
    pub fn open(root: &Path) -> Self {
        // os.walk order: a folder's files, then its subfolders, top-down
        // (no node_modules, no dot folders); stop past 20000 names.
        let mut names = Vec::new();
        let mut stack = vec![root.to_owned()];
        'walk: while let Some(d) = stack.pop() {
            let Ok(rd) = std::fs::read_dir(&d) else { continue };
            let mut dirs = Vec::new();
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                let ft = e.file_type().ok();
                if ft.is_some_and(|t| t.is_symlink()) && e.path().is_dir() {
                    continue; // (os.walk lists it as a folder and doesn't go in)
                }
                if ft.is_some_and(|t| t.is_dir()) {
                    if name != "node_modules" && !name.starts_with('.') {
                        dirs.push(e.path());
                    }
                } else if let Ok(rel) = e.path().strip_prefix(root) {
                    names.push(rel.to_string_lossy().into_owned());
                }
            }
            if names.len() > 20000 {
                break 'walk;
            }
            for d in dirs.into_iter().rev() {
                stack.push(d);
            }
        }
        DirFiles { root: root.to_owned(), names }
    }
}

impl Files for DirFiles {
    fn names(&self) -> &[String] { &self.names }
    fn size(&self, name: &str) -> u64 { std::fs::metadata(self.root.join(name)).map(|m| m.len()).unwrap_or(0) }
    fn read(&self, name: &str) -> Option<String> {
        std::fs::read(self.root.join(name)).ok().map(|b| String::from_utf8_lossy(&b).into_owned())
    }
}

pub fn open_app(path: &str) -> Option<Box<dyn Files>> {
    let p = Path::new(path);
    if path.ends_with(".asar") && p.is_file() {
        return AsarFiles::open(p).ok().map(|a| Box::new(a) as Box<dyn Files>);
    }
    // An app folder (with a package.json, or one app_path found from a
    // script: Aonsoku's lib/aonsoku has only out/ and node_modules/).
    if p.is_dir() {
        return Some(Box::new(DirFiles::open(p)));
    }
    None
}

// ------------------------------------------------------------ translations

fn dirname(p: &str) -> &str {
    p.rfind('/').map(|i| &p[..i]).unwrap_or("")
}

fn str_or<'a>(a: Option<&'a Value>, b: Option<&'a Value>) -> Option<&'a Value> {
    if crate::util::truthy(a) { a } else { b }
}

/// English strings from the app's messages files: flat key -> text.
pub fn translations(files: &dyn Files) -> HashMap<String, String> {
    static EN: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"(^|[/_.-])en([_-](us|gb))?([/_.-]|$)").unwrap());
    let mut out: HashMap<String, String> = HashMap::new();
    for n in files.names() {
        let low = n.to_lowercase();
        if low.contains("node_modules") || !low.ends_with(".json") || files.size(n) > 8_000_000 {
            continue;
        }
        let base = low.rsplit('/').next().unwrap_or(&low);
        if !(EN.is_match(&low) || base == "messages.json" || base == "strings.json") {
            continue;
        }
        let Some(data) = files.read(n).and_then(|t| serde_json::from_str::<Value>(&t).ok()) else { continue };
        if let Value::Array(values) = &data {
            // Keys and strings in two arrays (Signal: _locales/keys.json and
            // _locales/en/values.json): pair them with a keys file above.
            let mut d = dirname(n).to_owned();
            let mut keys: Option<Value> = None;
            while !d.is_empty() && keys.is_none() {
                d = dirname(&d).to_owned();
                let k = if d.is_empty() { "keys.json".to_owned() } else { format!("{d}/keys.json") };
                if files.has(&k) {
                    keys = Some(files.read(&k).and_then(|t| serde_json::from_str(&t).ok())
                        .unwrap_or(Value::Array(vec![])));
                }
            }
            if let Some(Value::Array(keys)) = keys {
                if keys.len() == values.len() {
                    for (k, v) in keys.iter().zip(values) {
                        if let (Some(k), Some(v)) = (k.as_str(), v.as_str()) {
                            out.entry(k.to_owned()).or_insert_with(|| v.to_owned());
                        }
                    }
                }
            }
            continue;
        }
        fn flat(d: &Value, prefix: &str, out: &mut HashMap<String, String>) {
            let Value::Object(m) = d else { return };
            for (k, v) in m {
                let key = if prefix.is_empty() { k.clone() } else { format!("{prefix}.{k}") };
                if let Value::String(s) = v {
                    out.entry(key).or_insert_with(|| s.clone());
                    out.entry(k.clone()).or_insert_with(|| s.clone());
                } else if let Some(Value::String(s)) =
                    v.is_object().then(|| str_or(v.get("messageformat"), v.get("message"))).flatten()
                {
                    out.entry(key).or_insert_with(|| s.clone());
                    out.entry(k.clone()).or_insert_with(|| s.clone());
                } else {
                    flat(v, &key, out);
                }
            }
        }
        flat(&data, "", &mut out);
    }
    out
}

// ------------------------------------------------------------ the scanner

fn skip_string(t: &[u8], mut i: usize) -> usize {
    let q = t[i];
    i += 1;
    while i < t.len() {
        let c = t[i];
        if c == b'\\' {
            i += 2;
            continue;
        }
        if q == b'`' && c == b'$' && i + 1 < t.len() && t[i + 1] == b'{' {
            let mut depth = 1i32;
            i += 2;
            while i < t.len() && depth != 0 {
                if matches!(t[i], b'"' | b'\'' | b'`') {
                    i = skip_string(t, i);
                    continue;
                }
                depth += match t[i] { b'{' => 1, b'}' => -1, _ => 0 };
                i += 1;
            }
            continue;
        }
        if c == q {
            return i + 1;
        }
        i += 1;
    }
    i
}

fn closer(c: u8) -> Option<u8> {
    match c { b'{' => Some(b'}'), b'[' => Some(b']'), b'(' => Some(b')'), _ => None }
}

/// Index after the bracket that closes t[i].
fn match_close(t: &[u8], mut i: usize) -> usize {
    let mut stack = vec![closer(t[i]).unwrap_or(b'}')];
    i += 1;
    while i < t.len() && !stack.is_empty() {
        let c = t[i];
        if matches!(c, b'"' | b'\'' | b'`') {
            i = skip_string(t, i);
            continue;
        }
        if let Some(cl) = closer(c) {
            stack.push(cl);
        } else if matches!(c, b')' | b']' | b'}') {
            if Some(&c) != stack.last() {
                return i + 1;
            }
            stack.pop();
        }
        i += 1;
    }
    i
}

fn strip_bytes(b: &[u8]) -> &[u8] {
    let s = b.iter().position(|c| !c.is_ascii_whitespace()).unwrap_or(b.len());
    let e = b.iter().rposition(|c| !c.is_ascii_whitespace()).map(|e| e + 1).unwrap_or(s);
    &b[s..e.max(s)]
}

/// Top-level `key: value` pairs of an object literal's source.
fn top_props(obj: &[u8]) -> indexmap::IndexMap<String, String> {
    static KEY: LazyLock<BRegex> = LazyLock::new(|| {
        BRegex::new(r#"^\s*(?:,\s*)?([A-Za-z_$][\w$]*|"[^"]*"|'[^']*')\s*:"#).unwrap()
    });
    let mut props = indexmap::IndexMap::new();
    let n = obj.len().saturating_sub(1);
    let mut i = 1;
    let skip_value = |mut j: usize| {
        while j < n && obj[j] != b',' {
            if matches!(obj[j], b'"' | b'\'' | b'`') {
                j = skip_string(obj, j);
            } else if closer(obj[j]).is_some() {
                j = match_close(obj, j);
            } else {
                j += 1;
            }
        }
        j
    };
    while i < n {
        let Some(m) = KEY.captures(&obj[i..]) else {
            // Skip one value (spread, shorthand, method...) up to the next comma.
            i = skip_value(i) + 1;
            continue;
        };
        let g = m.get(1).unwrap();
        let key = String::from_utf8_lossy(g.as_bytes()).trim_matches(|c| c == '"' || c == '\'').to_owned();
        let start = i + m.get(0).unwrap().end();
        let j = skip_value(start);
        let v = strip_bytes(&obj[start.min(j)..j]);
        props.insert(key, String::from_utf8_lossy(v).into_owned());
        i = j + 1;
    }
    props
}

/// Object literals directly in an array literal's source.
fn elements(arr: &[u8]) -> Vec<&[u8]> {
    let mut out = Vec::new();
    let n = arr.len().saturating_sub(1);
    let mut i = 1;
    while i < n {
        let c = arr[i];
        if c == b'{' {
            let j = match_close(arr, i);
            out.push(&arr[i..j.min(arr.len())]);
            i = j;
        } else if matches!(c, b'"' | b'\'' | b'`') {
            i = skip_string(arr, i);
        } else if c == b'[' || c == b'(' {
            i = match_close(arr, i);
        } else {
            i += 1;
        }
    }
    out
}

/// A string literal's text (quotes off, escapes as written), or None.
fn literal(v: &str) -> Option<String> {
    let v = v.trim();
    let b = v.as_bytes();
    if b.len() < 2 {
        return None;
    }
    let q = b[0];
    if !matches!(q, b'"' | b'\'' | b'`') || b[b.len() - 1] != q {
        return None;
    }
    // Inside: escapes or anything but the quote (as the regex
    // `(?:\\.|(?!q).)*` matches: a quote only right after a backslash).
    let inner = &b[1..b.len() - 1];
    for (k, &c) in inner.iter().enumerate() {
        if c == q && (k == 0 || inner[k - 1] != b'\\') {
            return None;
        }
    }
    let s = &v[1..v.len() - 1];
    if s.contains("${") { None } else { Some(s.to_owned()) }
}

/// A label expression: literal, translation call, or None.
fn label_of(v: Option<&String>, tr: &HashMap<String, String>) -> Option<String> {
    static CALL: LazyLock<fancy_regex::Regex> = LazyLock::new(|| {
        fancy_regex::Regex::new(r#"[\w$.]+\(\s*(["'`])([^"'`]+)\1"#).unwrap()
    });
    static TAGGED: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"\.t\s*`([^`$]+)`").unwrap());
    static TERNARY: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r#"(?s)^.+\?\s*(.+?)\s*:\s*(["'`][^"'`]*["'`])\s*$"#).unwrap()
    });
    let v = v?;
    if v.is_empty() {
        return None;
    }
    if let Some(l) = literal(v) {
        return Some(l);
    }
    if let Ok(Some(m)) = CALL.captures(v) {
        let key = m.get(2).unwrap().as_str();
        let cands = [
            key.to_owned(),
            key.replace('|', "."),
            key.rsplit(':').next().unwrap_or(key).to_owned(),
            key.rsplit('.').next().unwrap_or(key).to_owned(),
            key.rsplit('|').next().unwrap_or(key).to_owned(),
        ];
        for k in cands {
            if let Some(t) = tr.get(&k).filter(|t| !t.is_empty()) {
                return Some(t.clone());
            }
        }
    }
    // Tagged template translation: jt("Menu").t`File`.
    if let Some(m) = TAGGED.captures(v) {
        return Some(m[1].to_owned());
    }
    // `__DARWIN__ ? "Preferences…" : "Options…"`: on Linux the else branch.
    if let Some(m) = TERNARY.captures(v) {
        return literal(&m[2]);
    }
    None
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn clean(label: &str) -> String {
    // re.sub(r"&(?=\w)", "", label).replace("&&", "&")
    let chars: Vec<char> = label.chars().collect();
    let mut s = String::new();
    for (i, &c) in chars.iter().enumerate() {
        if c == '&' && chars.get(i + 1).is_some_and(|&n| is_word(n)) {
            continue;
        }
        s.push(c);
    }
    let s = s.replace("&&", "&");
    static BRACES: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"\{[^}]*\}").unwrap());
    let s = BRACES.replace_all(&s, "");
    crate::util::cap_first(s.trim_matches(py_space))
}

/// Python's str.strip() whitespace.
pub fn py_space(c: char) -> bool {
    c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
}

fn keys_of(accel: &str) -> String {
    if accel.is_empty() {
        return String::new();
    }
    accel.split('+').map(|p| {
        let low = p.to_lowercase();
        let m = match low.as_str() {
            "cmdorctrl" | "commandorcontrol" | "control" | "ctrl" | "command" | "cmd" => "Ctrl",
            "shift" => "Shift", "alt" | "option" => "Alt", "super" | "meta" => "Meta",
            "plus" => "+", "space" => "Space", "return" | "enter" => "Return",
            "escape" | "esc" => "Esc", "delete" => "Del", "backspace" => "Backspace",
            "num0" => "KP_0", "numadd" => "KP_Add", "numsub" => "KP_Subtract",
            "nummult" => "KP_Multiply", "numdiv" => "KP_Divide", "numdec" => "KP_Decimal",
            _ => return crate::util::upper_if_one(p),
        };
        m.to_owned()
    }).collect::<Vec<_>>().join("+")
}

fn lit_prop(props: &indexmap::IndexMap<String, String>, k: &str) -> Option<String> {
    literal(props.get(k).map(String::as_str).unwrap_or(""))
}

fn item_of(obj: &[u8], tr: &HashMap<String, String>, depth: u32) -> Option<Entry> {
    let props = top_props(obj);
    if lit_prop(&props, "type").as_deref() == Some("separator") {
        return Some(Entry::Separator);
    }
    let role = lit_prop(&props, "role").unwrap_or_default().to_lowercase();
    let label = label_of(props.get("label"), tr).filter(|l| !l.is_empty());
    let rmenu = role_menu(&role);
    if let Some(sub) = props.get("submenu").filter(|s| s.starts_with('[') && depth < 3) {
        let mut items: Vec<Entry> = elements(sub.as_bytes()).into_iter()
            .filter_map(|o| item_of(o, tr, depth + 1)).collect();
        if let (Some((_, roles)), true) = (rmenu, items.is_empty()) {
            items = role_entries(roles);
        }
        if label.is_some() || rmenu.is_some() {
            return Some(Entry::Sub { label: clean(&label.unwrap_or_else(|| rmenu.unwrap().0.into())), items });
        }
        return None;
    }
    if let Some((title, roles)) = rmenu {
        return Some(Entry::Sub { label: clean(&label.unwrap_or_else(|| title.into())), items: role_entries(roles) });
    }
    let mut keys = keys_of(&lit_prop(&props, "accelerator").unwrap_or_default());
    if keys.is_empty() {
        if let Some((_, k)) = role_keys(&role) {
            keys = k.into();
        }
    }
    let label = label.or_else(|| role_keys(&role).map(|(l, _)| l.to_owned()));
    match label {
        Some(l) if !keys.is_empty() => Some(Entry::Item { label: clean(&l), keys }),
        _ => None, // nothing to show, or nothing hearth could run
    }
}

fn tidy(items: Vec<Entry>) -> Vec<Entry> {
    let mut out: Vec<Entry> = Vec::new();
    let mut seen: HashMap<String, usize> = HashMap::new();
    for it in items {
        if let Entry::Item { label, keys } = &it {
            // The same command twice (a numpad binding next to the main
            // one): keep one, the main keyboard's.
            if let Some(&pi) = seen.get(label) {
                if let Entry::Item { keys: pk, .. } = &mut out[pi] {
                    if pk.contains("KP_") && !keys.contains("KP_") {
                        *pk = keys.clone();
                    }
                }
                continue;
            }
            seen.insert(label.clone(), out.len());
        }
        if it == Entry::Separator && (out.is_empty() || out.last() == Some(&Entry::Separator)) {
            continue;
        }
        out.push(it);
    }
    while out.last() == Some(&Entry::Separator) {
        out.pop();
    }
    out
}

fn score(menus: &[(String, Vec<Entry>)]) -> usize {
    menus.iter().map(|m| m.1.len()).sum()
}

fn is_script(n: &str) -> bool {
    n.ends_with(".js") || n.ends_with(".cjs") || n.ends_with(".mjs")
}

static SUBMENU: LazyLock<BRegex> = LazyLock::new(|| BRegex::new(r"submenu\s*:\s*\[").unwrap());

/// The app's menus: [{"title", "items": [{"label", "keys"} | "separator"]}].
pub fn menus_for(path: &str) -> Vec<Menu> {
    let m = menus_in(path);
    if !m.is_empty() {
        return m;
    }
    if !path.ends_with(".asar") {
        // An unpacked app folder: no siblings to look at.
        return if uses_menu_api(path) { m } else { default_menu() };
    }
    // A loader archive (Obsidian's app.asar loads obsidian.asar, where the
    // menu template is): the other archives beside it.
    let Some(dir) = Path::new(path).parent() else { return m };
    let mut others: Vec<String> = std::fs::read_dir(dir).into_iter().flatten().flatten()
        .map(|e| e.path().to_string_lossy().into_owned())
        .filter(|p| p.ends_with(".asar") && p != path && !p.ends_with("/default_app.asar"))
        .collect();
    others.sort();
    if let Some(m) = others.iter().map(|p| menus_in(p)).find(|m| !m.is_empty()) {
        return m;
    }
    // An app that never sets a menu shows Electron's default one (File,
    // Edit, View, Window: Aonsoku, Podman Desktop, Stretchly, ytDownloader
    // over dbusmenu in the menu survey); under Wayland nothing exports it.
    if std::iter::once(path.to_owned()).chain(others).all(|p| !uses_menu_api(&p)) {
        return default_menu();
    }
    vec![]
}

/// Whether the app's own scripts set the app's menu (a window's own
/// setMenu(null), Stretchly's break windows, or a tray menu from
/// buildFromTemplate leaves the default in place).
fn uses_menu_api(path: &str) -> bool {
    let Some(files) = open_app(path) else { return true }; // unreadable: assume so
    files.names().iter().any(|n| {
        is_script(n) && !n.contains("node_modules") && files.size(n) <= MAX_JS
            && files.read(n).is_some_and(|t| ["setApplicationMenu"]
                .iter().any(|k| t.contains(k)))
    })
}

/// Electron's own menu for an app that sets none (its Linux default:
/// lib/browser/default-menu.ts), with the items hearth can run.
fn default_menu() -> Vec<Menu> {
    let file: &[Option<&str>] = &[Some("quit")];
    let edit: &[Option<&str>] = &[Some("undo"), Some("redo"), None, Some("cut"), Some("copy"), Some("paste"),
        Some("delete"), None, Some("selectall")];
    let view: &[Option<&str>] = &[Some("reload"), Some("forcereload"), Some("toggledevtools"), None,
        Some("resetzoom"), Some("zoomin"), Some("zoomout"), None, Some("togglefullscreen")];
    let window: &[Option<&str>] = &[Some("minimize"), Some("close")];
    [("File", file), ("Edit", edit), ("View", view), ("Window", window)].iter()
        .map(|(t, r)| Menu { title: (*t).to_owned(), items: role_entries(r) }).collect()
}

fn menus_in(path: &str) -> Vec<Menu> {
    let Some(files) = open_app(path) else { return vec![] };
    let tr = translations(files.as_ref());
    let mut best: Vec<(String, Vec<Entry>)> = Vec::new();
    for n in files.names() {
        if !is_script(n) || n.contains("node_modules") || files.size(n) > MAX_JS {
            continue;
        }
        let Some(text) = files.read(n) else { continue };
        if !text.contains("submenu")
            || (!text.contains("buildFromTemplate") && !text.contains("setApplicationMenu") && !text.contains("Menu"))
        {
            continue;
        }
        let t = text.as_bytes();
        // Arrays of top-level menus: an array whose elements have submenus.
        for m in SUBMENU.find_iter(t) {
            // The enclosing array of this menu object = a candidate template.
            let mut i = m.start();
            let mut depth = 0i32;
            while i > 0 {
                i -= 1;
                let c = t[i];
                if matches!(c, b')' | b']' | b'}') {
                    depth += 1;
                } else if matches!(c, b'(' | b'[' | b'{') {
                    if depth == 0 {
                        if c == b'{' {
                            // the menu object; its parent should be the array
                            let mut j = i;
                            let mut d2 = 0i32;
                            while j > 0 {
                                j -= 1;
                                if matches!(t[j], b')' | b']' | b'}') {
                                    d2 += 1;
                                } else if matches!(t[j], b'(' | b'[' | b'{') {
                                    if d2 == 0 {
                                        break;
                                    }
                                    d2 -= 1;
                                }
                            }
                            if t[j] == b'[' {
                                let arr = &t[j..match_close(t, j).min(t.len())];
                                let menus: Vec<(String, Vec<Entry>)> = elements(arr).into_iter()
                                    .filter_map(|o| item_of(o, &tr, 0))
                                    .filter_map(|e| match e { Entry::Sub { label, items } => Some((label, items)), _ => None })
                                    .collect();
                                if menus.len() >= 2 && score(&menus) > score(&best) {
                                    best = menus;
                                }
                            }
                        }
                        break;
                    }
                    depth -= 1;
                }
            }
        }
    }
    if best.is_empty() {
        best = loose(files.as_ref(), &tr);
    }
    let mut out = Vec::new();
    for (label, items) in best {
        let items = tidy(items.into_iter().filter(|it| match it {
            Entry::Separator | Entry::Item { .. } => true,
            Entry::Sub { items, .. } => !items.is_empty(),
        }).collect());
        if !items.is_empty() {
            out.push(Menu { title: label, items });
        }
    }
    out
}

/// No array of top-level menus (Bitwarden builds each in its own getter,
/// Teams for Linux exports one): every labelled object with a submenu that
/// isn't inside another, with at least one item hearth can run; at most
/// eight.
fn loose(files: &dyn Files, tr: &HashMap<String, String>) -> Vec<(String, Vec<Entry>)> {
    let mut found = Vec::new();
    for n in files.names() {
        if !is_script(n) || n.contains("node_modules") || files.size(n) > MAX_JS {
            continue;
        }
        let Some(text) = files.read(n) else { continue };
        if !text.contains("submenu") {
            continue;
        }
        let t = text.as_bytes();
        let mut spans: Vec<(usize, usize)> = Vec::new();
        for m in SUBMENU.find_iter(t) {
            let mut i = m.start();
            let mut depth = 0i32;
            while i > 0 {
                i -= 1;
                let c = t[i];
                if matches!(c, b')' | b']' | b'}') {
                    depth += 1;
                } else if matches!(c, b'(' | b'[' | b'{') {
                    if depth == 0 {
                        break;
                    }
                    depth -= 1;
                }
            }
            if t[i] != b'{' {
                continue;
            }
            let end = match_close(t, i);
            if spans.iter().any(|&(a, b)| a <= i && end <= b) {
                continue; // inside a menu already taken
            }
            spans.retain(|&(a, b)| !(i <= a && b <= end));
            spans.push((i, end));
        }
        for (a, b) in spans {
            if let Some(Entry::Sub { label, items }) = item_of(&t[a..b.min(t.len())], tr, 0) {
                if items.iter().any(|x| matches!(x, Entry::Item { .. })) {
                    found.push((label, items));
                }
            }
        }
        if found.len() >= 8 {
            break;
        }
    }
    found.truncate(8);
    found
}

/// The running app's asar or directory, from its command line or next
/// to its executable (bundled Electron).
pub fn app_path(pid: i64) -> String {
    let Ok(raw) = std::fs::read(format!("/proc/{pid}/cmdline")) else { return String::new() };
    let raw = String::from_utf8_lossy(&raw).into_owned();
    let mut args: Vec<String> = raw.split('\0').map(str::to_owned).collect();
    if args.iter().filter(|a| !a.is_empty()).count() == 1 && args[0].contains(' ') {
        // Chromium rewrites its process title: one string, spaces between.
        args = args[0].split(' ').map(str::to_owned).collect();
    }
    // A Flatpak's paths are inside its sandbox: reach them through the
    // process's root.
    let root = if Path::new(&format!("/proc/{pid}/root/.flatpak-info")).exists() {
        format!("/proc/{pid}/root")
    } else {
        String::new()
    };
    for a in args.iter().skip(1) {
        if !a.starts_with('/') {
            continue;
        }
        let p = format!("{root}{a}");
        if a.ends_with(".asar") && Path::new(&p).is_file() {
            return p;
        }
        if Path::new(&p).is_dir() && Path::new(&p).join("package.json").exists() {
            return p;
        }
        // A script given to a shared Electron (Aonsoku: electron
        // .../lib/aonsoku/out/main/index.js): its app folder, the nearest
        // one above with a package.json.
        if a.ends_with(".js") && Path::new(&p).is_file() {
            let mut d = Path::new(&p).parent();
            for _ in 0..6 {
                let Some(dir) = d else { break };
                if dir.join("package.json").is_file() || dir.join("node_modules").is_dir() {
                    return dir.to_string_lossy().into_owned();
                }
                d = dir.parent();
            }
            // (none: the script's own folder)
            return Path::new(&p).parent().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
        }
    }
    let Ok(exe) = std::fs::read_link(format!("/proc/{pid}/exe")) else { return String::new() };
    let dir = exe.parent().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
    for cand in [format!("{dir}/resources/app.asar"), format!("{dir}/resources/app")] {
        if Path::new(&format!("{root}{cand}")).exists() {
            return format!("{root}{cand}");
        }
    }
    String::new()
}

/// The menus as JSON (the Python module's own output, for comparisons).
pub fn to_json(menus: &[Menu]) -> Value {
    fn e(x: &Entry) -> Value {
        match x {
            Entry::Separator => Value::from("separator"),
            Entry::Item { label, keys } => serde_json::json!({"label": label, "keys": keys}),
            Entry::Sub { label, items } => serde_json::json!({"label": label, "items": items.iter().map(e).collect::<Vec<_>>()}),
        }
    }
    Value::Array(menus.iter().map(|m| serde_json::json!({"title": m.title, "items": m.items.iter().map(e).collect::<Vec<_>>()})).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn literals() {
        assert_eq!(literal(" 'File' "), Some("File".into()));
        assert_eq!(literal(r#""a\"b""#), Some(r#"a\"b"#.into()));
        assert_eq!(literal(r#""a"b""#), None);
        assert_eq!(literal(r#""a\""#), Some(r#"a\"#.into()));
        assert_eq!(literal("`x${y}`"), None);
        assert_eq!(literal("foo"), None);
    }

    #[test]
    fn labels() {
        let mut tr = HashMap::new();
        tr.insert("mainMenuFile".to_owned(), "&File".to_owned());
        assert_eq!(label_of(Some(&"n(`icu:mainMenuFile`)".into()), &tr), Some("&File".into()));
        assert_eq!(label_of(Some(&"x.t`Edit`".into()), &tr), Some("Edit".into()));
        assert_eq!(label_of(Some(&r#"__DARWIN__ ? "Preferences…" : "Options…""#.into()), &tr), Some("Options…".into()));
        assert_eq!(clean("&File"), "File");
        assert_eq!(clean("Save && Quit"), "Save & Quit");
        assert_eq!(clean("open {count} items"), "Open  items");
    }

    #[test]
    fn keys() {
        assert_eq!(keys_of("CmdOrCtrl+Shift+n"), "Ctrl+Shift+N");
        assert_eq!(keys_of("CommandOrControl+Plus"), "Ctrl++");
        assert_eq!(keys_of("numadd"), "KP_Add");
    }

    #[test]
    fn template() {
        let js = r#"
        const t = [
          { label: 'File', submenu: [
              { label: 'New Window', accelerator: 'CmdOrCtrl+Shift+N', click: () => f({a: [1,2]}) },
              { type: 'separator' },
              { label: "Weird, \"quoted\"", click() {} },
              { role: 'quit' },
          ]},
          { role: 'editMenu' },
          { label: t('menu.view'), submenu: [ { role: 'zoomIn' }, { role: 'zoomIn', accelerator: 'numadd' } ] },
        ];
        Menu.setApplicationMenu(Menu.buildFromTemplate(t));
        "#;
        let dir = std::env::temp_dir().join(format!("hearth-electron-test-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("dist")).unwrap();
        std::fs::write(dir.join("package.json"), "{}").unwrap();
        std::fs::write(dir.join("dist/main.js"), js).unwrap();
        std::fs::create_dir_all(dir.join("locales")).unwrap();
        std::fs::write(dir.join("locales/en.json"), r#"{"menu": {"view": "View"}}"#).unwrap();
        let menus = menus_for(dir.to_str().unwrap());
        std::fs::remove_dir_all(&dir).unwrap();
        let j = to_json(&menus);
        assert_eq!(j, serde_json::json!([
            {"title": "File", "items": [
                {"label": "New Window", "keys": "Ctrl+Shift+N"}, "separator", {"label": "Quit", "keys": "Ctrl+Q"}]},
            {"title": "Edit", "items": [
                {"label": "Undo", "keys": "Ctrl+Z"}, {"label": "Redo", "keys": "Ctrl+Shift+Z"}, "separator",
                {"label": "Cut", "keys": "Ctrl+X"}, {"label": "Copy", "keys": "Ctrl+C"},
                {"label": "Paste", "keys": "Ctrl+V"}, {"label": "Paste and Match Style", "keys": "Ctrl+Shift+V"},
                {"label": "Delete", "keys": "Del"}, {"label": "Select All", "keys": "Ctrl+A"}]},
            {"title": "View", "items": [{"label": "Zoom In", "keys": "Ctrl++"}]},
        ]));
    }
}
