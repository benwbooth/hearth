//! What the Python helper took from GLib/GIO, done the same way: desktop
//! entries by id (GDesktopAppInfo's lookup, validity and localised keys),
//! content type descriptions from shared-mime-info, markup escaping, file
//! URIs, and urllib's quoting.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

// --- locale -------------------------------------------------------------------

/// g_get_language_names(): the LC_MESSAGES locale and its variants, most
/// wanted first, always ending in "C".
pub fn language_names() -> Vec<String> {
    let value = ["LANGUAGE", "LC_ALL", "LC_MESSAGES", "LANG"].iter()
        .find_map(|v| std::env::var(v).ok().filter(|s| !s.is_empty()))
        .unwrap_or_else(|| "C".into());
    let mut out: Vec<String> = Vec::new();
    for lang in value.split(':').filter(|s| !s.is_empty()) {
        for v in locale_variants(lang) {
            if !out.contains(&v) { out.push(v); }
        }
    }
    if !out.iter().any(|s| s == "C") { out.push("C".into()); }
    out
}

/// g_get_locale_variants: lang_TERRITORY.CODESET@MODIFIER and every part
/// left out, in GLib's order.
fn locale_variants(locale: &str) -> Vec<String> {
    let (rest, modifier) = match locale.split_once('@') { Some((a, b)) => (a, Some(b)), None => (locale, None) };
    let (rest, codeset) = match rest.split_once('.') { Some((a, b)) => (a, Some(b)), None => (rest, None) };
    let (lang, territory) = match rest.split_once('_') { Some((a, b)) => (a, Some(b)), None => (rest, None) };
    const CODESET: u8 = 1; const TERRITORY: u8 = 2; const MODIFIER: u8 = 4;
    let mask = codeset.map_or(0, |_| CODESET) | territory.map_or(0, |_| TERRITORY) | modifier.map_or(0, |_| MODIFIER);
    let mut out = Vec::new();
    for j in 0..=mask {
        let i = mask - j;
        if i & !mask != 0 { continue; }
        let mut s = lang.to_owned();
        if i & TERRITORY != 0 { s.push('_'); s.push_str(territory.unwrap()); }
        if i & CODESET != 0 { s.push('.'); s.push_str(codeset.unwrap()); }
        if i & MODIFIER != 0 { s.push('@'); s.push_str(modifier.unwrap()); }
        out.push(s);
    }
    out
}

// --- XDG data dirs ---------------------------------------------------------------

/// $XDG_DATA_HOME then $XDG_DATA_DIRS (GLib's defaults when unset).
pub fn data_dirs() -> Vec<PathBuf> {
    let mut dirs = vec![hearth_common::data_home()];
    let sys = hearth_common::env("XDG_DATA_DIRS").unwrap_or_else(|| "/usr/local/share/:/usr/share/".into());
    dirs.extend(sys.split(':').filter(|s| !s.is_empty()).map(PathBuf::from));
    dirs
}

// --- desktop entries ------------------------------------------------------------------

/// A desktop entry's [Desktop Entry] group (GKeyFile: later keys win,
/// values unescaped).
#[derive(Debug, Clone, Default)]
pub struct AppInfo {
    pub id: String,
    pub path: PathBuf,
    keys: HashMap<String, String>,
}

fn unescape(v: &str) -> String {
    let mut out = String::new();
    let mut it = v.chars();
    while let Some(c) = it.next() {
        if c != '\\' { out.push(c); continue; }
        match it.next() {
            Some('s') => out.push(' '), Some('n') => out.push('\n'), Some('t') => out.push('\t'),
            Some('r') => out.push('\r'), Some('\\') => out.push('\\'),
            Some(o) => { out.push('\\'); out.push(o); }
            None => out.push('\\'),
        }
    }
    out
}

/// The [Desktop Entry] keys when it is the file's first group.
fn read_entry(path: &Path) -> Option<HashMap<String, String>> {
    let text = std::fs::read_to_string(path).ok()?;
    let mut keys = HashMap::new();
    let mut group: Option<String> = None;
    for line in text.lines() {
        let l = line.trim_start();
        if l.is_empty() || l.starts_with('#') { continue; }
        if l.starts_with('[') {
            let name = l.trim_end().strip_prefix('[')?.strip_suffix(']')?.to_owned();
            if group.is_none() && name != "Desktop Entry" { return None; }
            group = Some(name);
            continue;
        }
        match group.as_deref() {
            None => return None,
            Some("Desktop Entry") => {}
            Some(_) => continue,
        }
        let Some((k, v)) = l.split_once('=') else { continue };
        keys.insert(k.trim().to_owned(), unescape(v.trim_start()));
    }
    group.is_some().then_some(keys)
}

impl AppInfo {
    pub fn get(&self, key: &str) -> Option<&str> { self.keys.get(key).map(String::as_str) }

    /// g_key_file_get_locale_string: the first translation for the
    /// current language names, else the plain key.
    pub fn locale_string(&self, key: &str) -> Option<&str> {
        for lang in language_names() {
            if lang == "C" { continue; }
            if let Some(v) = self.get(&format!("{key}[{lang}]")) { return Some(v); }
        }
        self.get(key)
    }

    pub fn boolean(&self, key: &str) -> bool { self.get(key).map(str::trim) == Some("true") }

    pub fn name(&self) -> String { self.locale_string("Name").unwrap_or("").to_owned() }

    /// get_display_name(): X-GNOME-FullName when there is one, else Name.
    pub fn display_name(&self) -> String {
        self.locale_string("X-GNOME-FullName").map(str::to_owned).unwrap_or_else(|| self.name())
    }

    pub fn description(&self) -> String { self.locale_string("Comment").unwrap_or("").to_owned() }

    /// The Python helper's app_icon(): a themed icon's (first) name, an
    /// icon file's path. GIO drops .png/.xpm/.svg from themed names.
    pub fn icon(&self) -> String {
        let Some(icon) = self.locale_string("Icon").filter(|s| !s.is_empty()) else { return String::new() };
        if icon.starts_with('/') { return icon.to_owned(); }
        for ext in [".png", ".xpm", ".svg"] {
            if let Some(stem) = icon.strip_suffix(ext) { return stem.to_owned(); }
        }
        icon.to_owned()
    }

    /// g_desktop_app_info_new_from_filename's checks: an Application whose
    /// TryExec and Exec programs exist.
    fn load(id: &str, path: &Path) -> Option<AppInfo> {
        let keys = read_entry(path)?;
        let info = AppInfo { id: id.to_owned(), path: path.to_owned(), keys };
        if info.get("Type") != Some("Application") { return None; }
        if let Some(t) = info.get("TryExec").filter(|s| !s.is_empty()) {
            hearth_common::which(t)?;
        }
        if let Some(exec) = info.get("Exec").filter(|s| !s.is_empty()) {
            let argv = shlex::split(exec)?;
            hearth_common::which(argv.first()?)?;
        }
        Some(info)
    }
}

/// The file a desktop id names under one applications dir: `a-b.desktop`
/// may be applications/a/b.desktop.
fn find_in(apps: &Path, id: &str) -> Option<PathBuf> {
    let direct = apps.join(id);
    if direct.is_file() { return Some(direct); }
    fn walk(dir: &Path, prefix: &str, id: &str) -> Option<PathBuf> {
        for e in std::fs::read_dir(dir).ok()?.flatten() {
            let rel = format!("{prefix}{}", e.file_name().to_string_lossy());
            let p = e.path();
            if p.is_dir() {
                if id.starts_with(&format!("{rel}-")) {
                    if let Some(f) = walk(&p, &format!("{rel}-"), id) { return Some(f); }
                }
            } else if rel == id {
                return Some(p);
            }
        }
        None
    }
    if !id.contains('-') { return None; }
    walk(apps, "", id)
}

/// GDesktopAppInfo.new(id): the first data dir that has the id; a Hidden
/// entry hides the id, an invalid one lets later dirs answer.
pub fn app_info_for_desktop_id(desktop_id: &str) -> Option<AppInfo> {
    if desktop_id.contains('/') { return None; }
    for dir in data_dirs() {
        let Some(path) = find_in(&dir.join("applications"), desktop_id) else { continue };
        if read_entry(&path).is_some_and(|k| k.get("Hidden").map(|s| s.trim()) == Some("true")) {
            return None;
        }
        if let Some(info) = AppInfo::load(desktop_id, &path) { return Some(info); }
    }
    None
}

/// The Python helper's app_info(app_id).
pub fn app_info(app_id: &str) -> Option<AppInfo> {
    if app_id.is_empty() { return None; }
    app_info_for_desktop_id(&format!("{app_id}.desktop"))
}

/// What the sheets call an app: its name, else the last part of its id.
pub fn app_label(app_id: &str) -> String {
    if let Some(info) = app_info(app_id) {
        let d = info.display_name();
        return if d.is_empty() { info.name() } else { d };
    }
    if !app_id.is_empty() { return app_id.rsplit('.').next().unwrap_or(app_id).to_owned(); }
    "An app".into()
}

pub fn app_icon(info: Option<&AppInfo>) -> String { info.map(AppInfo::icon).unwrap_or_default() }

// --- content types ------------------------------------------------------------------

fn unalias(ctype: &str) -> String {
    for dir in data_dirs() {
        let Ok(text) = std::fs::read_to_string(dir.join("mime/aliases")) else { continue };
        for line in text.lines() {
            if let Some((a, b)) = line.split_once(' ') {
                if a == ctype { return b.trim().to_owned(); }
            }
        }
    }
    ctype.to_owned()
}

fn xml_unescape(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let ch = rest.find(';').and_then(|end| {
            let ent = &rest[1..end];
            let c = match ent {
                "amp" => Some('&'), "lt" => Some('<'), "gt" => Some('>'), "quot" => Some('"'), "apos" => Some('\''),
                e if e.starts_with("#x") => u32::from_str_radix(&e[2..], 16).ok().and_then(char::from_u32),
                e if e.starts_with('#') => e[1..].parse().ok().and_then(char::from_u32),
                _ => None,
            };
            c.map(|c| (c, end))
        });
        match ch {
            Some((c, end)) => { out.push(c); rest = &rest[end + 1..]; }
            None => { out.push('&'); rest = &rest[1..]; }
        }
    }
    out.push_str(rest);
    out
}

/// The <comment> of a shared-mime-info type file for the best language
/// (GIO's language_level: earlier language names win, plain is "C").
fn comment_from_xml(xml: &str, langs: &[String]) -> Option<String> {
    let level = |lang: &str| langs.iter().position(|l| l == lang).map_or(0, |j| langs.len() - j);
    let mut best: Option<(usize, String)> = None;
    let mut rest = xml;
    while let Some(i) = rest.find("<comment") {
        rest = &rest[i + 8..];
        let Some(close) = rest.find('>') else { break };
        let attrs = &rest[..close];
        if !(attrs.is_empty() || attrs.starts_with(char::is_whitespace)) { continue; }
        let lang = attrs.find("xml:lang=").and_then(|j| {
            let a = &attrs[j + 9..];
            let q = a.chars().next()?;
            let a = &a[1..];
            a.find(q).map(|e| a[..e].to_owned())
        }).unwrap_or_else(|| "C".into());
        let body = &rest[close + 1..];
        let Some(end) = body.find("</comment>") else { break };
        let text = xml_unescape(&body[..end]);
        let l = level(&lang);
        if l > best.as_ref().map_or(0, |b| b.0) { best = Some((l, text)); }
        rest = &body[end..];
    }
    best.map(|b| b.1)
}

/// Gio.content_type_get_description.
pub fn content_type_description(ctype: &str) -> String {
    let t = unalias(ctype);
    let langs = language_names();
    for dir in data_dirs() {
        let Ok(xml) = std::fs::read_to_string(dir.join("mime").join(format!("{t}.xml"))) else { continue };
        if let Some(c) = comment_from_xml(&xml, &langs) { return c; }
        break;
    }
    format!("{t} type")
}

// --- GLib text helpers -----------------------------------------------------------

/// GLib.markup_escape_text.
pub fn markup_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        let n = c as u32;
        match c {
            '&' => out.push_str("&amp;"), '<' => out.push_str("&lt;"), '>' => out.push_str("&gt;"),
            '\'' => out.push_str("&apos;"), '"' => out.push_str("&quot;"),
            _ if (0x1..=0x8).contains(&n) || n == 0xb || n == 0xc || (0xe..=0x1f).contains(&n)
                || (0x7f..=0x84).contains(&n) || (0x86..=0x9f).contains(&n) => out.push_str(&format!("&#x{n:x};")),
            _ => out.push(c),
        }
    }
    out
}

/// GLib.filename_to_uri(path): file:// and the path, escaped as GLib does.
pub fn filename_to_uri(path: &str) -> String {
    let mut out = String::from("file://");
    for b in path.bytes() {
        let ok = b.is_ascii_alphanumeric() || b"!$&'()*+,-./:=@_~".contains(&b);
        if ok { out.push(b as char) } else { out.push_str(&format!("%{b:02X}")) }
    }
    out
}

/// Gio.File.new_for_uri(uri).get_path(): a file: URI's path, else None.
pub fn uri_path(uri: &str) -> Option<String> {
    let scheme_end = uri.find(':')?;
    if !uri[..scheme_end].eq_ignore_ascii_case("file") { return None; }
    let rest = &uri[scheme_end + 1..];
    let rest = match rest.strip_prefix("//") {
        Some(r) => r.find('/').map_or("", |i| &r[i..]), // drop the host (file://localhost/x)
        None => rest,
    };
    let rest = rest.split(['?', '#']).next().unwrap_or("");
    let bytes = percent_decode(rest);
    if bytes.contains(&0) { return None; }
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

fn percent_decode(s: &str) -> Vec<u8> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            let hex = std::str::from_utf8(&b[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok());
            if let Some(v) = hex.filter(|_| b[i + 1].is_ascii_hexdigit() && b[i + 2].is_ascii_hexdigit()) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    out
}

/// urllib.parse.unquote (UTF-8, errors replaced).
pub fn unquote(s: &str) -> String { String::from_utf8_lossy(&percent_decode(s)).into_owned() }

/// urllib.parse.quote(s, safe=...).
pub fn quote(s: &str, safe: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"_.-~".contains(&b) || safe.as_bytes().contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// urllib.parse.urlsplit's scheme, netloc and path.
pub fn urlsplit(url: &str) -> (String, String, String) {
    let url: String = url.trim_matches(|c: char| c <= ' ').chars().filter(|c| !matches!(c, '\t' | '\r' | '\n')).collect();
    let mut rest = url.as_str();
    let mut scheme = String::new();
    if let Some(i) = rest.find(':') {
        let s = &rest[..i];
        if !s.is_empty() && s.chars().next().unwrap().is_ascii_alphabetic()
            && s.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c)) {
            scheme = s.to_ascii_lowercase();
            rest = &rest[i + 1..];
        }
    }
    let mut netloc = String::new();
    if let Some(r) = rest.strip_prefix("//") {
        let end = r.find(['/', '?', '#']).unwrap_or(r.len());
        netloc = r[..end].to_owned();
        rest = &r[end..];
    }
    let path = rest.split(['?', '#']).next().unwrap_or("").to_owned();
    (scheme, netloc, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn variants() {
        assert_eq!(locale_variants("en_US.UTF-8"), vec!["en_US.UTF-8", "en_US", "en.UTF-8", "en"]);
        assert_eq!(locale_variants("de"), vec!["de"]);
        assert_eq!(locale_variants("sr_RS@latin"), vec!["sr_RS@latin", "sr@latin", "sr_RS", "sr"]);
    }

    #[test]
    fn escapes() {
        // Checked against GLib 2.88 through PyGObject.
        assert_eq!(filename_to_uri("/a b/c#?%[]é!$&'()*+,;=:@~"),
            "file:///a%20b/c%23%3F%25%5B%5D%C3%A9!$&'()*+,%3B=:@~");
        assert_eq!(markup_escape("<a&'\"\x01\x7fé>"), "&lt;a&amp;&apos;&quot;&#x1;&#x7f;é&gt;");
        assert_eq!(markup_escape("\u{85}\u{9f}\u{80}\x0b~\n\t"), "\u{85}&#x9f;&#x80;&#xb;~\n\t");
        assert_eq!(uri_path("file:///a%20b/c").as_deref(), Some("/a b/c"));
        assert_eq!(uri_path("file://localhost/q").as_deref(), Some("/q"));
        assert_eq!(uri_path("http://x/y"), None);
        assert_eq!(quote("a b@c/é", "@"), "a%20b@c%2F%C3%A9");
        assert_eq!(unquote("a%20b%zz%4"), "a b%zz%4");
    }

    #[test]
    fn split() {
        assert_eq!(urlsplit("https://example.com/a?b#c"), ("https".into(), "example.com".into(), "/a".into()));
        assert_eq!(urlsplit("/home/x/a.txt"), ("".into(), "".into(), "/home/x/a.txt".into()));
        assert_eq!(urlsplit("file:///x/y%20z"), ("file".into(), "".into(), "/x/y%20z".into()));
    }

    #[test]
    fn mime_comment() {
        let xml = r#"<mime-type type="text/plain"><comment>Plain text document</comment>
            <comment xml:lang="de">Einfaches Textdokument</comment><comment xml:lang="en_GB">Plain &amp; text</comment></mime-type>"#;
        let langs: Vec<String> = ["en_GB", "en", "C"].iter().map(|s| s.to_string()).collect();
        assert_eq!(comment_from_xml(xml, &langs).as_deref(), Some("Plain & text"));
        let langs: Vec<String> = ["fr", "C"].iter().map(|s| s.to_string()).collect();
        assert_eq!(comment_from_xml(xml, &langs).as_deref(), Some("Plain text document"));
    }
}
