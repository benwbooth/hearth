//! hearth-wallpaper: the wallpaper engine's worker (services/Wallpaper.qml).
//!
//! Everything slow or networked runs here, in a separate process, so the shell's
//! UI thread never waits: picture-of-the-day providers, downloads, smart crops,
//! dynamic-wallpaper schedules (GNOME XML, macOS .heic, hearth's dynamic.json),
//! Wallpaper Engine project scans, video posters, Shadertoy compiles, API keys
//! and the lock/login-screen export. Each command prints one JSON object (or
//! array) on stdout; errors print {"error": "..."} and exit 1.
//!
//! Network fetches go through curl, pictures through vips/vipsheader, as
//! before (same redirects, retries and error texts). API keys: secret-tool
//! (the Secret Service), else a 0600 file.

use chrono::{DateTime, Datelike, Duration as CDuration, FixedOffset, Local, Timelike, Utc};
use hearth_common::py;
use regex::Regex;
use serde_json::{Map, Value, json};
use sha1::Digest;
use std::collections::HashSet;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::LazyLock;

const USAGE: &str = include_str!("wallpaper_usage.txt");
const UA: &str = "hearth-wallpaper/1.0 (+https://github.com/benwbooth/hearth; desktop wallpaper)";
const IMAGE_EXT: &[&str] = &[".jpg", ".jpeg", ".png", ".webp", ".jxl", ".avif", ".heic", ".bmp", ".tif", ".tiff", ".svg"];
const VIDEO_EXT: &[&str] = &[".mp4", ".webm", ".mkv", ".mov", ".m4v", ".avi"];
const HISTORY_MAX: usize = 40;

/// What the Python helper raised: Fail("...") is shown as is; others came
/// out as "Type: message".
#[derive(Debug)]
struct Fail(String);
type R<T> = Result<T, Fail>;

fn fail<T>(m: impl Into<String>) -> R<T> { Err(Fail(m.into())) }

impl From<std::io::Error> for Fail {
    fn from(e: std::io::Error) -> Fail {
        let ty = match e.kind() {
            std::io::ErrorKind::NotFound => "FileNotFoundError",
            std::io::ErrorKind::PermissionDenied => "PermissionError",
            _ => "OSError",
        };
        let msg = e.to_string();
        let msg = match (e.raw_os_error(), msg.rfind(" (os error")) {
            (Some(n), Some(i)) => format!("[Errno {n}] {}", &msg[..i]),
            _ => msg,
        };
        Fail(format!("{ty}: {msg}"))
    }
}

/// An OS error about a file, as Python words it ("...: 'path'").
fn ioerr(e: std::io::Error, path: &str) -> Fail {
    let Fail(m) = Fail::from(e);
    Fail(format!("{m}: {}", pyrepr(path)))
}

/// repr() of a str: single quotes unless it holds one and no double quote.
fn pyrepr(s: &str) -> String {
    let q = if s.contains('\'') && !s.contains('"') { '"' } else { '\'' };
    let mut o = String::from(q);
    for c in s.chars() {
        match c { '\\' => o.push_str("\\\\"), '\n' => o.push_str("\\n"), '\t' => o.push_str("\\t"), '\r' => o.push_str("\\r"),
            c if c == q => { o.push('\\'); o.push(c) }, c => o.push(c) }
    }
    o.push(q);
    o
}

fn index_error() -> Fail { Fail("IndexError: list index out of range".into()) }

macro_rules! re {
    ($name:ident, $pat:expr) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($pat).unwrap());
    };
}

fn out(v: &Value) {
    use std::io::Write;
    let mut o = std::io::stdout().lock();
    let _ = writeln!(o, "{}", py::dumps(v));
    let _ = o.flush();
}

fn lower_ends(s: &str, exts: &[&str]) -> bool {
    let l = s.to_lowercase();
    exts.iter().any(|e| l.ends_with(e))
}

/// Python's `str(v)` when truthy, else "" (`v.get(k) or ""`).
fn s(v: &Value, k: &str) -> String {
    match v.get(k) { Some(x) if py::truthy(x) => py::str(x), _ => String::new() }
}

fn expanduser(p: &str) -> String {
    if p == "~" { return hearth_common::home().to_string_lossy().into_owned(); }
    match p.strip_prefix("~/") {
        Some(rest) => hearth_common::home().join(rest).to_string_lossy().into_owned(),
        None => p.to_string(),
    }
}

fn basename(p: &str) -> &str { p.rsplit('/').next().unwrap_or(p) }
fn dirname(p: &str) -> &str { match p.rfind('/') { Some(0) => "/", Some(i) => &p[..i], None => "" } }
fn join(a: &str, b: &str) -> String {
    if b.starts_with('/') || a.is_empty() { b.to_string() }
    else if a.ends_with('/') { format!("{a}{b}") } else { format!("{a}/{b}") }
}
/// os.path.splitext: (root, ext), a leading dot not an extension.
fn splitext(p: &str) -> (&str, &str) {
    let base_start = p.rfind('/').map(|i| i + 1).unwrap_or(0);
    let base = &p[base_start..];
    let lead = base.len() - base.trim_start_matches('.').len();
    match base[lead..].rfind('.') {
        Some(i) => p.split_at(base_start + lead + i),
        None => (p, ""),
    }
}
fn exists(p: &str) -> bool { !p.is_empty() && Path::new(p).exists() }
fn makedirs(p: &str) -> R<()> { if !p.is_empty() { std::fs::create_dir_all(p)?; } Ok(()) }

/// os.path.getmtime as Python's float, and str() of it (cache keys).
fn mtime(p: &str) -> R<f64> {
    let m = std::fs::metadata(p).map_err(|e| ioerr(e, p))?;
    Ok(m.mtime() as f64 + m.mtime_nsec() as f64 * 1e-9)
}

fn sha1_hex(s: &str) -> String {
    sha1::Sha1::digest(s.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

fn now_iso() -> String { Local::now().format("%Y-%m-%dT%H:%M:%S").to_string() }

fn read_json(p: &str) -> R<Value> {
    let b = std::fs::read(p).map_err(|e| ioerr(e, p))?;
    serde_json::from_slice(&b).map_err(|e| Fail(format!("JSONDecodeError: {e}")))
}

/// Writes `text` to `path` through `path.tmp` (os.replace).
fn write_atomic(path: &str, text: &str) -> R<()> {
    let tmp = format!("{path}.tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

// ---------------------------------------------------------------- urls

/// urllib.parse.quote: %XX for all but letters, digits, "_.-~" and `safe`.
fn quote(s: &str, safe: &str) -> String {
    let mut o = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"_.-~".contains(&b) || safe.as_bytes().contains(&b) { o.push(b as char) }
        else { o.push_str(&format!("%{b:02X}")) }
    }
    o
}

/// urllib.parse.urlencode (quote_plus for keys and values).
fn urlencode(q: &[(String, String)]) -> String {
    let qp = |s: &str| quote(s, " ").replace(' ', "+");
    q.iter().map(|(k, v)| format!("{}={}", qp(k), qp(v))).collect::<Vec<_>>().join("&")
}

fn set(q: &mut Vec<(String, String)>, k: &str, v: impl Into<String>) {
    let v = v.into();
    match q.iter_mut().find(|(x, _)| x == k) { Some(e) => e.1 = v, None => q.push((k.into(), v)) }
}

/// (netloc, path) of a URL, as urlsplit gives them.
fn urlsplit(url: &str) -> (String, String) {
    let rest = match url.find("://") { Some(i) if url[..i].chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c)) => &url[i + 3..], _ => return (String::new(), url.split(['?', '#']).next().unwrap_or("").into()) };
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let path = rest[end..].split(['?', '#']).next().unwrap_or("");
    (rest[..end].to_string(), path.to_string())
}

fn unquote(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() + 0 && i + 2 <= b.len() - 1 {
            if let Ok(x) = u8::from_str_radix(&s[i + 1..i + 3], 16) { out.push(x); i += 3; continue; }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

// ---------------------------------------------------------------- network

type Headers = Vec<(String, String)>;

/// GET url in process (ureq; follows redirects), one retry like curl
/// --retry 1. `limit`: the most bytes to take.
fn http_get(url: &str, headers: &Headers, timeout: u32, retries: u32, limit: u64) -> R<Vec<u8>> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(timeout as u64)))
        .user_agent(UA)
        .build().into();
    let mut last = String::new();
    for attempt in 0..=retries {
        if attempt > 0 { std::thread::sleep(std::time::Duration::from_secs(1)); }
        let mut req = agent.get(url);
        for (k, v) in headers { req = req.header(k.as_str(), v.as_str()); }
        match req.call() {
            Ok(mut resp) => match resp.body_mut().with_config().limit(limit).read_to_vec() {
                Ok(b) => return Ok(b),
                Err(e) => last = e.to_string(),
            },
            // 4xx won't change on a retry.
            Err(ureq::Error::StatusCode(code)) if (400..500).contains(&code) => { last = format!("HTTP {code}"); break; }
            Err(e) => last = e.to_string(),
        }
    }
    fail(format!("{}: {last}", urlsplit(url).0))
}

/// GET url (follows redirects).
fn curl(url: &str, headers: &Headers, timeout: u32) -> R<Vec<u8>> {
    http_get(url, headers, timeout, 1, 64 << 20)
}

fn curl_text(url: &str) -> R<String> { Ok(String::from_utf8_lossy(&curl(url, &vec![], 30)?).into_owned()) }

fn get_json(url: &str, headers: &Headers) -> R<Value> {
    let b = curl(url, headers, 30)?;
    serde_json::from_slice(String::from_utf8_lossy(&b).as_bytes()).or_else(|_| fail(format!("{}: not JSON", urlsplit(url).0)))
}

fn image_size(path: &str) -> (i64, i64) {
    crate::vips::size(path).unwrap_or((0, 0))
}

/// Download to dest atomically; checks that it really is a picture.
fn download(url: &str, dest: &str, headers: &Headers) -> R<(i64, i64)> {
    makedirs(dirname(dest))?;
    let part = format!("{dest}.part");
    let body = match http_get(url, headers, 300, 2, 1 << 30) {
        Ok(b) => b,
        Err(Fail(e)) => return fail(format!("download failed: {e}")),
    };
    if let Err(e) = std::fs::write(&part, &body) {
        let _ = std::fs::remove_file(&part);
        return Err(e.into());
    }
    let (w, h) = image_size(&part);
    if w == 0 {
        let _ = std::fs::remove_file(&part);
        return fail(format!("download is not a picture: {url}"));
    }
    std::fs::rename(&part, dest)?;
    Ok((w, h))
}

fn strip_html(s: &str) -> String {
    re!(TAG, r"<[^>]+>");
    re!(WS, r"\s+");
    let t = TAG.replace_all(s, "");
    let t = html_escape::decode_html_entities(&t);
    WS.replace_all(&t, " ").trim().to_string()
}

fn ext_of(url: &str) -> &'static str {
    let path = urlsplit(url).1.to_lowercase();
    for e in [".jpg", ".jpeg", ".png", ".webp"] { if path.ends_with(e) { return e; } }
    ".jpg"
}

fn safe_id(s: &str) -> String {
    re!(UNSAFE, r"[^A-Za-z0-9._-]+");
    let r: String = UNSAFE.replace_all(s, "_").chars().take(120).collect();
    if r.is_empty() { sha1_hex(s)[..16].to_string() } else { r }
}

// ---------------------------------------------------------------- providers
//
// Each returns a candidate: {id, url, title, copyright, link, date, desc,
// fallback?, after?, fit?}. `desc` is the picture's story, shown on the
// lock screen (no browser opens there). `seen` is the set of ids already in the history,
// so providers with many pictures (random, top lists) can pick a new one.

#[derive(Default)]
struct Cand {
    id: String, url: String, title: String, copyright: String, link: String, date: String, desc: String,
    fallback: Option<String>, after: Option<(String, Headers)>, fit: Option<String>,
}

struct Ctx<'a> { o: &'a Value, offset: i64, seen: &'a HashSet<String>, min: (i64, i64) }

fn pick<T: Clone>(v: &[T]) -> T { v[fastrand::usize(..v.len())].clone() }

fn arr(v: Option<&Value>) -> Vec<Value> { v.and_then(Value::as_array).cloned().unwrap_or_default() }

fn p_bing(c: &Ctx) -> R<Cand> {
    let mkt = { let m = s(c.o, "market"); if m.is_empty() { "en-US".into() } else { m } };
    let j = get_json(&format!("https://www.bing.com/HPImageArchive.aspx?format=js&idx={}&n=1&mkt={mkt}", c.offset.min(7)), &vec![])?;
    let img = arr(j.get("images")).into_iter().next().unwrap_or(Value::Null);
    let base = s(&img, "urlbase");
    if base.is_empty() { return fail("Bing: no picture"); }
    let date = s(&img, "startdate");
    // The archive has no story; the home page's model has the last week's.
    let desc = get_json(&format!("https://www.bing.com/hp/api/model?mkt={mkt}"), &vec![]).ok()
        .and_then(|m| arr(m.get("MediaContents")).into_iter().find(|mc| s(mc, "Ssd") == date || base.contains(&format!("OHR.{}_", s(mc, "Name")))))
        .and_then(|mc| mc.get("ImageContent").map(|ic| s(ic, "Description")))
        .unwrap_or_default();
    Ok(Cand {
        id: base.rsplit("id=").next().unwrap_or("").to_string(),
        url: format!("https://www.bing.com{base}_UHD.jpg"),
        fallback: Some(format!("https://www.bing.com{}", img.get("url").map(py::str).unwrap_or_default())),
        title: s(&img, "title"), copyright: s(&img, "copyright"), link: s(&img, "copyrightlink"), date, desc,
        ..Default::default()
    })
}

fn p_apod(c: &Ctx) -> R<Cand> {
    let items = get_json("https://science.nasa.gov/wp-json/wp/v2/apod-basic", &vec![])?;
    let imgs: Vec<Value> = arr(Some(&items)).into_iter()
        .filter(|i| i.get("media_type").and_then(Value::as_str) == Some("image") && (!s(i, "hdurl").is_empty() || !s(i, "url").is_empty()))
        .collect();
    if imgs.is_empty() { return fail("APOD: no picture (today's may be a video)"); }
    let i = &imgs[(c.offset as usize).min(imgs.len() - 1)];
    let or = |a: &str, b: &str| { let x = s(i, a); if x.is_empty() { s(i, b) } else { x } };
    let link = s(i, "permalink");
    Ok(Cand {
        id: format!("apod-{}", or("date", "post_id")), url: or("hdurl", "url"),
        title: strip_html(&s(i, "title")), copyright: strip_html(&or("credit", "copyright")),
        link: if link.is_empty() { "https://apod.nasa.gov/apod/".into() } else { link },
        date: s(i, "date").replace('-', ""),
        desc: strip_html(&s(i, "explanation")).trim_start_matches("Explanation:").trim().to_string(),
        ..Default::default()
    })
}

fn p_wikimedia(c: &Ctx) -> R<Cand> {
    let day = Utc::now().date_naive() - CDuration::days(c.offset);
    let iso = day.format("%Y-%m-%d").to_string();
    let api = "https://commons.wikimedia.org/w/api.php";
    let expand = |text: &str| -> R<String> {
        let q = urlencode(&[("action".into(), "expandtemplates".into()), ("text".into(), text.into()),
            ("prop".into(), "wikitext".into()), ("format".into(), "json".into())]);
        let j = get_json(&format!("{api}?{q}"), &vec![])?;
        Ok(j.get("expandtemplates").and_then(|e| e.get("wikitext")).map(py::str).unwrap_or_default().trim().to_string())
    };
    let name = expand(&format!("{{{{Potd/{iso}}}}}"))?;
    if name.is_empty() || name.contains("Template:") || name.contains('\n') {
        return fail(format!("Wikimedia Commons: no picture for {iso}"));
    }
    re!(LINK, r"\[\[(?:[^|\]]*\|)?([^\]]*)\]\]");
    let mut caption = match expand(&format!("{{{{Potd/{iso} (en)}}}}")) {
        Ok(t) => strip_html(&LINK.replace_all(&t, "$1")),
        Err(_) => String::new(),
    };
    if caption.contains("Template:") { caption.clear(); }
    let mut credit = String::new();
    let q = urlencode(&[("action".into(), "query".into()), ("titles".into(), format!("File:{name}")),
        ("prop".into(), "imageinfo".into()), ("iiprop".into(), "extmetadata".into()), ("format".into(), "json".into())]);
    if let Ok(j) = get_json(&format!("{api}?{q}"), &vec![]) {
        if let Some(Value::Object(pages)) = j.get("query").and_then(|q| q.get("pages")) {
            for pg in pages.values() {
                let md = arr(pg.get("imageinfo")).into_iter().next().and_then(|i| i.get("extmetadata").cloned()).unwrap_or(Value::Null);
                let val = |k: &str| md.get(k).and_then(|x| x.get("value")).map(py::str).unwrap_or_default();
                let parts: Vec<String> = [strip_html(&val("Artist")), strip_html(&val("LicenseShortName"))]
                    .into_iter().filter(|x| !x.is_empty()).collect();
                credit = parts.join(", ");
            }
        }
    }
    let width = c.min.0.max(3840);
    Ok(Cand {
        id: format!("wc-{iso}"),
        // Originals can be 100 MB TIFFs: ask for a screen-sized rendering.
        url: format!("https://commons.wikimedia.org/wiki/Special:FilePath/{}?width={width}", quote(&name, "/")),
        title: if caption.is_empty() { splitext(&name).0.replace('_', " ") } else { caption },
        copyright: credit,
        link: format!("https://commons.wikimedia.org/wiki/File:{}", quote(&name.replace(' ', "_"), "/")),
        date: day.format("%Y%m%d").to_string(), ..Default::default()
    })
}

fn p_earthobs(c: &Ctx) -> R<Cand> {
    // NASA Earth Observatory moved into science.nasa.gov; its old feed URL
    // redirects to a NASA Science feed that also carries other posts.
    let s_ = curl_text("https://earthobservatory.nasa.gov/feeds/image-of-the-day.rss")?;
    re!(ITEM, r"(?s)<item>(.*?)</item>");
    re!(TITLE, r"(?s)<title>(.*?)</title>");
    re!(LINKT, r"(?s)<link>(.*?)</link>");
    re!(DATE, r"(?s)<pubDate>(.*?)</pubDate>");
    re!(DESC, r"(?s)<description>(.*?)</description>");
    re!(CDATA, r"<!\[CDATA\[|\]\]>");
    re!(IMG, r#"(https://assets\.science\.nasa\.gov/content/dam/[^"' ]+?/iotd/[^"' ]+?\.(?:jpe?g|png))"#);
    re!(THUMB, r"_th\.\w+$");
    let mut items = Vec::new();
    for m in ITEM.captures_iter(&s_) {
        let it = &m[1];
        if !it.contains("CDATA[Earth Observatory]") { continue; }
        let grab = |r: &Regex| r.captures(it).map(|c| c[1].to_string()).unwrap_or_default();
        let title = strip_html(&CDATA.replace_all(&grab(&TITLE), ""));
        let link = grab(&LINKT).trim().to_string();
        let date = grab(&DATE).trim().to_string();
        // The description is escaped HTML (pictures and all): its text,
        // without the feed's "The post … appeared first on NASA Science."
        re!(POSTED, r"\s*The post .* appeared first on [^.]*\.\s*$");
        let desc = strip_html(&html_escape::decode_html_entities(&CDATA.replace_all(&grab(&DESC), "")));
        let desc = POSTED.replace(&desc, "").into_owned();
        let mut imgs: Vec<String> = Vec::new();
        for u in IMG.captures_iter(it) {
            let u = html_escape::decode_html_entities(&u[1]).into_owned();
            if !imgs.contains(&u) { imgs.push(u); }
        }
        imgs.retain(|u| !THUMB.is_match(u));
        if imgs.is_empty() { continue; }
        let url = imgs.iter().find(|u| u.contains("_lrg.")).unwrap_or(&imgs[0]).clone();
        items.push((title, link, date, url, desc));
    }
    if items.is_empty() { return fail("Earth Observatory: no picture in the feed"); }
    let (title, link, date, url, desc) = items[(c.offset as usize).min(items.len() - 1)].clone();
    let d16: String = date.chars().take(16).collect();
    let d = chrono::NaiveDate::parse_from_str(&d16, "%a, %d %b %Y").map(|d| d.format("%Y%m%d").to_string()).unwrap_or_default();
    Ok(Cand { id: format!("eo-{}", safe_id(basename(&urlsplit(&url).1))), url, title,
        copyright: "NASA Earth Observatory".into(), link, date: d, desc, ..Default::default() })
}

fn p_noaa(c: &Ctx) -> R<Cand> {
    let sat = { let x = s(c.o, "satellite"); if x.is_empty() { "GOES19".into() } else { x } };
    let name = match sat.as_str() { "GOES19" => "GOES-East", "GOES18" => "GOES-West", x => x };
    let stamp = Utc::now().format("%Y%m%d%H%M").to_string();
    Ok(Cand {
        id: format!("noaa-{sat}-{}", &stamp[..11]),
        url: format!("https://cdn.star.nesdis.noaa.gov/{sat}/ABI/FD/GEOCOLOR/5424x5424.jpg"),
        title: format!("Earth right now from {name}"), copyright: "NOAA / NESDIS STAR (GeoColor)".into(),
        link: format!("https://www.star.nesdis.noaa.gov/GOES/fulldisk.php?sat=G{}", sat.get(4..).unwrap_or("")),
        date: stamp[..8].to_string(), fit: Some("fit".into()), ..Default::default()
    })
}

fn p_stalenhag(c: &Ctx) -> R<Cand> {
    let entry = get_json("https://raw.githubusercontent.com/a-andreyev/simonstalenhag-se-metadata/main/entrypoint.json", &vec![])?;
    let mut pool = Vec::new();
    for url in arr(entry.get("simonstalenhag-se-entrypoint")) {
        let url = py::str(&url);
        if !url.starts_with("https://") { continue; }
        if let Ok(j) = get_json(&url, &vec![]) { pool.extend(arr(j.get("simonstalenhag.se"))); }
    }
    pool.retain(|p| !s(p, "imagebig").is_empty());
    if pool.is_empty() { return fail("Simon Stålenhag: no pictures"); }
    let id = |p: &Value| format!("ss-{}", safe_id(&p.get("name").map(py::str).unwrap_or_default()));
    let fresh: Vec<Value> = pool.iter().filter(|p| !c.seen.contains(&id(p))).cloned().collect();
    let p = pick(if fresh.is_empty() { &pool } else { &fresh });
    let url = py::str(&p["imagebig"]).replacen("http://", "https://", 1);
    let mut title = p.get("name").map(py::str).unwrap_or_default();
    let section = s(&p, "section");
    if !section.is_empty() { title = format!("{} – {title}", py_title(&section)); }
    Ok(Cand { id: id(&p), url, title, copyright: "Simon Stålenhag".into(), link: "https://www.simonstalenhag.se/".into(), ..Default::default() })
}

fn p_davidrevoy(c: &Ctx) -> R<Cand> {
    let j = get_json("https://autoconfig.kde.org/potd/davidrevoy-data.json", &vec![])?;
    let pool: Vec<Value> = arr(j.get("imageList")).into_iter().filter(|p| !s(p, "image").is_empty()).collect();
    if pool.is_empty() { return fail("David Revoy: no pictures"); }
    let id = |p: &Value| { let k = s(p, "checksum"); format!("dr-{}", safe_id(&if k.is_empty() { py::str(&p["image"]) } else { k })) };
    let fresh: Vec<Value> = pool.iter().filter(|p| !c.seen.contains(&id(p))).cloned().collect();
    let p = pick(if fresh.is_empty() { &pool } else { &fresh });
    let link = { let l = s(&p, "url"); if l.is_empty() { j.get("defaultUrl").map(py::str).unwrap_or_default() } else { l } };
    Ok(Cand { id: id(&p), url: py::str(&p["image"]), title: p.get("name").map(py::str).unwrap_or_default(),
        copyright: "David Revoy (CC BY 4.0)".into(), link, ..Default::default() })
}

fn p_spotlight(c: &Ctx) -> R<Cand> {
    let loc = { let m = s(c.o, "market"); if m.is_empty() { "en-US".into() } else { m } };
    let country = loc.rsplit('-').next().unwrap_or("").to_string();
    let j = get_json(&format!("https://fd.api.iris.microsoft.com/v4/api/selection?placement=88000820&bcnt=4&country={country}&locale={loc}&fmt=json"), &vec![])?;
    re!(ENC_URL, r"(?i)https?%3a%2f%2f[^&]+");
    let mut cands = Vec::new();
    for it in arr(j.get("batchrsp").and_then(|b| b.get("items"))) {
        let Some(ad) = it.get("item").and_then(Value::as_str)
            .and_then(|t| serde_json::from_str::<Value>(t).ok()).and_then(|v| v.get("ad").cloned()) else { continue };
        let url = ad.get("landscapeImage").and_then(|l| l.get("asset")).filter(|u| py::truthy(u)).map(py::str);
        let Some(url) = url else { continue };
        let hover_s = s(&ad, "iconHoverText");
        let hover: Vec<&str> = hover_s.split("\r\n").collect();
        let mut link = s(&ad, "ctaUri");
        if !link.starts_with("http") {
            link = ENC_URL.find(&link).map(|m| unquote(m.as_str())).unwrap_or_default();
        }
        let stem = basename(&urlsplit(&url).1).rsplitn(2, '.').last().unwrap_or("").to_string();
        let tail: String = { let ch: Vec<char> = stem.chars().collect(); ch[ch.len().saturating_sub(60)..].iter().collect() };
        let title = { let t = s(&ad, "title"); if t.is_empty() { hover[0].to_string() } else { t } };
        cands.push(Cand { id: format!("sp-{}", safe_id(&tail)), url, title,
            copyright: hover.iter().take(2).filter(|x| !x.is_empty()).cloned().collect::<Vec<_>>().join(" – "),
            link, date: Local::now().format("%Y%m%d").to_string(), ..Default::default() });
    }
    if cands.is_empty() { return fail("Windows Spotlight: no pictures"); }
    let i = cands.iter().position(|x| !c.seen.contains(&x.id)).unwrap_or(0);
    Ok(cands.swap_remove(i))
}

fn p_earthview(c: &Ctx) -> R<Cand> {
    for _ in 0..25 {
        let n = fastrand::i64(1003..=14800);
        if c.seen.contains(&format!("ev-{n}")) { continue; }
        let Ok(meta) = get_json(&format!("https://www.gstatic.com/prettyearth/assets/data/v3/{n}.json"), &vec![]) else { continue };
        let geo = meta.get("geocode").filter(|g| py::truthy(g)).cloned().unwrap_or(json!({}));
        let first = { let l = s(&geo, "locality"); if l.is_empty() { s(&geo, "administrative_area_level_1") } else { l } };
        let place: Vec<String> = [first, s(&geo, "country")].into_iter().filter(|x| !x.is_empty()).collect();
        let place = place.join(", ");
        return Ok(Cand { id: format!("ev-{n}"), url: format!("https://www.gstatic.com/prettyearth/assets/full/{n}.jpg"),
            title: if place.is_empty() { "Google Earth View".into() } else { place },
            copyright: meta.get("attribution").map(py::str).unwrap_or_default(),
            link: format!("https://earthview.withgoogle.com/{n}"), ..Default::default() });
    }
    fail("Google Earth View: no picture found (try again)")
}

fn opt_true(o: &Value, k: &str) -> bool { o.get(k).map(py::truthy).unwrap_or(true) }
fn or_def(o: &Value, k: &str, d: &str) -> String { let x = s(o, k); if x.is_empty() { d.into() } else { x } }

fn p_wallhaven(c: &Ctx) -> R<Cand> {
    let mut q: Vec<(String, String)> = vec![
        ("q".into(), c.o.get("query").map(py::str).unwrap_or_default()),
        ("categories".into(), or_def(c.o, "categories", "100")), // general/anime/people
        ("purity".into(), or_def(c.o, "purity", "100")),         // SFW only by default
        ("sorting".into(), or_def(c.o, "sorting", "toplist")),
        ("order".into(), "desc".into()),
    ];
    let sorting = q[3].1.clone();
    if sorting == "toplist" { set(&mut q, "topRange", or_def(c.o, "topRange", "1w")); }
    if sorting == "random" {
        set(&mut q, "seed", (0..6).map(|_| (b'a' + fastrand::u8(..26)) as char).collect::<String>());
    }
    if c.min.0 != 0 && opt_true(c.o, "atLeastScreen") { set(&mut q, "atleast", format!("{}x{}", c.min.0, c.min.1)); }
    let ratios = s(c.o, "ratios");
    if !ratios.is_empty() { set(&mut q, "ratios", ratios); }
    let mut headers = Headers::new();
    let key = secret_get("wallhaven");
    if !key.is_empty() {
        headers.push(("X-API-Key".into(), key));
    } else {
        let p: Vec<char> = q[2].1.chars().collect();
        if p.last() == Some(&'1') || p.get(1) == Some(&'1') { q[2].1 = "100".into(); } // sketchy/NSFW need an API key; stay SFW
    }
    for page in 1..=3 {
        set(&mut q, "page", page.to_string());
        let j = get_json(&format!("https://wallhaven.cc/api/v1/search?{}", urlencode(&q)), &headers)?;
        for w in arr(j.get("data")) {
            let wid = py::str(&w["id"]);
            if c.seen.contains(&format!("wh-{wid}")) { continue; }
            let mut title = format!("Wallhaven {wid}");
            let mut credit = String::new();
            if let Ok(d) = get_json(&format!("https://wallhaven.cc/api/v1/w/{wid}"), &headers) {
                let d = d.get("data").cloned().unwrap_or(json!({}));
                let tags: Vec<String> = arr(d.get("tags")).iter().take(4).map(|t| py::str(&t["name"])).collect();
                if !tags.is_empty() { title = py_capitalize(&tags.join(", ")); }
                let up = d.get("uploader").and_then(|u| u.get("username")).filter(|u| py::truthy(u)).map(py::str);
                let parts: Vec<String> = [up.map(|u| format!("uploaded by {u}")).unwrap_or_default(), s(&d, "source")]
                    .into_iter().filter(|x| !x.is_empty()).collect();
                credit = parts.join(" – ");
            }
            let created: String = s(&w, "created_at").chars().take(10).collect();
            return Ok(Cand { id: format!("wh-{wid}"), url: py::str(&w["path"]), title, copyright: credit,
                link: w.get("url").map(py::str).unwrap_or_default(), date: created.replace('-', ""), ..Default::default() });
        }
        if !j.get("data").is_some_and(py::truthy) { break; }
    }
    fail("Wallhaven: nothing new matches (loosen the search or resolution)")
}

fn num(v: &Value) -> Option<f64> {
    match v { Value::Number(n) => n.as_f64(), Value::String(s) => s.trim().parse().ok(), Value::Bool(b) => Some(*b as i64 as f64), _ => None }
}

fn p_reddit(c: &Ctx) -> R<Cand> {
    re!(BAD, r"[^A-Za-z0-9_+]");
    let subs = BAD.replace_all(&or_def(c.o, "subreddits", "EarthPorn").replace(',', "+").replace(' ', ""), "").into_owned();
    let t = or_def(c.o, "top", "day");
    let minw = match c.o.get("minWidth").filter(|v| py::truthy(v)) {
        Some(v) => num(v).map(|f| f as i64).ok_or_else(|| Fail(format!("ValueError: invalid literal for int(): {}", py::str(v))))?,
        None => if opt_true(c.o, "atLeastScreen") { c.min.0 } else { 0 },
    };
    let minaspect = c.o.get("minAspect").filter(|v| py::truthy(v)).and_then(num).unwrap_or(0.0);
    let j = get_json(&format!("https://www.reddit.com/r/{subs}/top.json?t={t}&limit=100&raw_json=1"), &vec![])
        .map_err(|e| Fail(format!("Reddit refused the request ({}); Reddit blocks some networks without sign-in", e.0)))?;
    re!(PIC, r"(?i)\.(jpe?g|png|webp)$");
    re!(DIMS, r"(\d{3,5})\s*[x×X]\s*(\d{3,5})");
    for ch in arr(j.get("data").and_then(|d| d.get("children"))) {
        let d = ch.get("data").cloned().unwrap_or(json!({}));
        if d.get("over_18").is_some_and(py::truthy) || d.get("is_video").is_some_and(py::truthy) { continue; }
        let url = { let u = s(&d, "url_overridden_by_dest"); if u.is_empty() { s(&d, "url") } else { u } };
        if !PIC.is_match(&urlsplit(&url).1) { continue; }
        let src = d.pointer("/preview/images/0/source");
        let (w, h) = match src.and_then(|s| Some((num(s.get("width")?)? as i64, num(s.get("height")?)? as i64))) {
            Some(x) => x,
            None => DIMS.captures(&d.get("title").map(py::str).unwrap_or_default())
                .map(|m| (m[1].parse().unwrap_or(0), m[2].parse().unwrap_or(0))).unwrap_or((0, 0)),
        };
        if minw != 0 && w != 0 && w < minw { continue; }
        if w != 0 && h != 0 && (w as f64 / h as f64) < minaspect.max(1.0) { continue; } // wallpapers: landscape only
        let pid = format!("rd-{}", d.get("id").map(py::str).unwrap_or_else(|| safe_id(&url)));
        if c.seen.contains(&pid) { continue; }
        let created = d.get("created_utc").and_then(num).unwrap_or(0.0);
        let date = DateTime::from_timestamp(created as i64, 0).map(|t| t.with_timezone(&Local).format("%Y%m%d").to_string()).unwrap_or_default();
        return Ok(Cand { id: pid, url, title: d.get("title").map(py::str).unwrap_or_default(),
            copyright: format!("u/{} in r/{}", d.get("author").map(py::str).unwrap_or_default(),
                d.get("subreddit").map(py::str).unwrap_or_else(|| subs.clone())),
            link: format!("https://www.reddit.com{}", d.get("permalink").map(py::str).unwrap_or_default()), date, ..Default::default() });
    }
    fail(format!("Reddit: nothing new in r/{subs} matches the size filter"))
}

fn p_unsplash(c: &Ctx) -> R<Cand> {
    let key = secret_get("unsplash");
    if key.is_empty() { return fail("Unsplash needs an access key (Settings > Wallpaper)"); }
    let mut q = vec![("orientation".to_string(), "landscape".to_string()), ("content_filter".into(), "high".into())];
    let query = s(c.o, "query");
    if !query.is_empty() { q.push(("query".into(), query)); }
    let h: Headers = vec![("Authorization".into(), format!("Client-ID {key}")), ("Accept-Version".into(), "v1".into())];
    let p = get_json(&format!("https://api.unsplash.com/photos/random?{}", urlencode(&q)), &h)?;
    let w = c.min.0.max(3840);
    let user = p.get("user").cloned().unwrap_or(json!({}));
    let desc = { let d = s(&p, "description"); if d.is_empty() { or_def(&p, "alt_description", "Unsplash photo") } else { d } };
    let html = p.get("links").map(|l| s(l, "html")).filter(|x| !x.is_empty()).unwrap_or_else(|| "https://unsplash.com".into());
    let dl = p.get("links").map(|l| s(l, "download_location")).unwrap_or_default();
    let created: String = s(&p, "created_at").chars().take(10).collect();
    Ok(Cand {
        id: format!("us-{}", py::str(&p["id"])),
        url: format!("{}&w={w}&fm=jpg&q=85", py::str(&p["urls"]["raw"])),
        title: py_capitalize(&strip_html(&desc)),
        copyright: format!("Photo by {} on Unsplash", user.get("name").map(py::str).unwrap_or_default()),
        link: format!("{html}?utm_source=hearth&utm_medium=referral"),
        date: created.replace('-', ""),
        // Unsplash API guidelines: report the download.
        after: (!dl.is_empty()).then(|| (format!("https://{}", dl.split_once("://").map(|x| x.1).unwrap_or("")), h.clone())),
        ..Default::default()
    })
}

fn p_pexels(c: &Ctx) -> R<Cand> {
    let key = secret_get("pexels");
    if key.is_empty() { return fail("Pexels needs an API key (Settings > Wallpaper)"); }
    let h: Headers = vec![("Authorization".into(), key)];
    let query = s(c.o, "query");
    let url = if !query.is_empty() {
        format!("https://api.pexels.com/v1/search?{}", urlencode(&[("query".into(), query), ("orientation".into(), "landscape".into()),
            ("size".into(), "large".into()), ("per_page".into(), "60".into())]))
    } else { "https://api.pexels.com/v1/curated?per_page=60".into() };
    let photos = arr(get_json(&url, &h)?.get("photos"));
    let g = |p: &Value, k: &str, d: f64| p.get(k).and_then(num).unwrap_or(d);
    let wide: Vec<Value> = photos.iter().filter(|p| g(p, "width", 0.0) > g(p, "height", 1.0)
        && (c.min.0 == 0 || g(p, "width", 0.0) >= c.min.0 as f64 * 0.8)).cloned().collect();
    let photos = if wide.is_empty() { photos } else { wide };
    let id = |p: &Value| format!("px-{}", py::str(&p["id"]));
    let fresh: Vec<Value> = photos.iter().filter(|p| !c.seen.contains(&id(p))).cloned().collect();
    let fresh = if fresh.is_empty() { photos } else { fresh };
    if fresh.is_empty() { return fail("Pexels: no photos"); }
    let p = pick(&fresh);
    Ok(Cand { id: id(&p), url: py::str(&p["src"]["original"]), title: or_def(&p, "alt", "Pexels photo"),
        copyright: format!("Photo by {} on Pexels", p.get("photographer").map(py::str).unwrap_or_default()),
        link: p.get("url").map(py::str).unwrap_or_default(), ..Default::default() })
}

fn p_flickr(c: &Ctx) -> R<Cand> {
    let key = secret_get("flickr");
    if key.is_empty() { return fail("Flickr needs an API key (Settings > Wallpaper)"); }
    let day = Local::now().date_naive() - CDuration::days(2 + c.offset);
    let iso = day.format("%Y-%m-%d").to_string();
    let q = urlencode(&[("method".into(), "flickr.interestingness.getList".into()), ("api_key".into(), key),
        ("date".into(), iso.clone()), ("extras".into(), "url_k,url_h,url_o,owner_name,o_dims".into()),
        ("per_page".into(), "100".into()), ("format".into(), "json".into()), ("nojsoncallback".into(), "1".into())]);
    let photos = arr(get_json(&format!("https://api.flickr.com/services/rest/?{q}"), &vec![])?.get("photos").and_then(|p| p.get("photo")));
    let mut best = Vec::new();
    for p in &photos {
        for k in ["url_k", "url_h", "url_o"] {
            let w = p.get(&format!("width_{}", &k[4..])).filter(|v| py::truthy(v)).and_then(num).unwrap_or(0.0);
            let h = p.get(&format!("height_{}", &k[4..])).filter(|v| py::truthy(v)).and_then(num).unwrap_or(1.0);
            if !s(p, k).is_empty() && w as i64 > h as i64 { best.push((p.clone(), s(p, k))); break; }
        }
    }
    let id = |p: &Value| format!("fl-{}", py::str(&p["id"]));
    let fresh: Vec<(Value, String)> = best.iter().filter(|b| !c.seen.contains(&id(&b.0))).cloned().collect();
    let fresh = if fresh.is_empty() { best } else { fresh };
    if fresh.is_empty() { return fail(format!("Flickr: no landscape photos for {iso}")); }
    let (p, url) = pick(&fresh);
    Ok(Cand { id: id(&p), url, title: or_def(&p, "title", "Flickr photo"),
        copyright: format!("Photo by {} on Flickr", p.get("ownername").map(py::str).unwrap_or_default()),
        link: format!("https://www.flickr.com/photos/{}/{}", p.get("owner").map(py::str).unwrap_or_else(|| "None".into()), py::str(&p["id"])),
        date: day.format("%Y%m%d").to_string(), ..Default::default() })
}

fn provider(name: &str) -> Option<fn(&Ctx) -> R<Cand>> {
    Some(match name {
        "bing" => p_bing, "apod" => p_apod, "wikimedia" => p_wikimedia, "earthobs" => p_earthobs, "noaa" => p_noaa,
        "stalenhag" => p_stalenhag, "davidrevoy" => p_davidrevoy, "spotlight" => p_spotlight, "earthview" => p_earthview,
        "wallhaven" => p_wallhaven, "reddit" => p_reddit, "unsplash" => p_unsplash, "pexels" => p_pexels, "flickr" => p_flickr,
        _ => return None,
    })
}

/// str.title(): each run of letters starts upper case, the rest lower.
fn py_title(s: &str) -> String {
    let mut out = String::new();
    let mut prev_cased = false;
    for c in s.chars() {
        let cased = c.is_lowercase() || c.is_uppercase();
        if cased { if prev_cased { out.extend(c.to_lowercase()) } else { out.extend(c.to_uppercase()) } } else { out.push(c) }
        prev_cased = cased;
    }
    out
}

/// str.capitalize(): the first character upper case, the rest lower.
fn py_capitalize(s: &str) -> String {
    let mut ch = s.chars();
    match ch.next() { Some(f) => f.to_uppercase().chain(ch.flat_map(|c| c.to_lowercase())).collect(), None => String::new() }
}

/// Pops the next argument (Python's args.pop(0)).
fn pop(args: &mut Vec<String>) -> R<String> {
    if args.is_empty() { return Err(Fail("IndexError: pop from empty list".into())); }
    Ok(args.remove(0))
}

fn int_arg(s: &str) -> R<i64> {
    s.trim().parse().map_err(|_| Fail(format!("ValueError: invalid literal for int() with base 10: '{s}'")))
}
fn float_arg(s: &str) -> R<f64> {
    s.trim().parse().map_err(|_| Fail(format!("ValueError: could not convert string to float: '{s}'")))
}

fn cmd_fetch(mut args: Vec<String>) -> R<()> {
    let source = pop(&mut args)?;
    let (mut opts, mut offset, mut cache, mut min) = (json!({}), 0i64, None::<String>, (0i64, 0i64));
    while !args.is_empty() {
        let a = pop(&mut args)?;
        match a.as_str() {
            "--opts" => {
                let t = pop(&mut args)?;
                opts = serde_json::from_str(if t.is_empty() { "{}" } else { &t }).map_err(|e| Fail(format!("JSONDecodeError: {e}")))?;
            }
            "--offset" => offset = int_arg(&pop(&mut args)?)?.max(0),
            "--dir" => cache = Some(pop(&mut args)?),
            "--min" => {
                re!(MIN, r"^(\d+)x(\d+)");
                let m = pop(&mut args)?;
                if let Some(c) = MIN.captures(&m) { min = (c[1].parse().unwrap_or(0), c[2].parse().unwrap_or(0)); }
            }
            _ => {}
        }
    }
    let (Some(p), Some(cache)) = (provider(&source), cache.filter(|c| !c.is_empty())) else {
        return fail(format!("unknown source {source}"));
    };
    let d = join(&cache, &source);
    makedirs(&d)?;
    let hist_path = join(&d, "history.json");
    let hist: Vec<Value> = read_json(&hist_path).ok().and_then(|v| v.as_array().cloned()).unwrap_or_default();
    let file_ok = |h: &Value| exists(&h.get("file").map(py::str).unwrap_or_default());
    let seen: HashSet<String> = hist.iter().filter(|h| file_ok(h)).map(|h| h.get("id").map(py::str).unwrap_or_default()).collect();
    let c = p(&Ctx { o: &opts, offset, seen: &seen, min })?;
    // (is_item, entry): the new or re-checked item is never deleted below.
    let mut hist: Vec<(bool, Value)> = hist.into_iter().map(|h| (false, h)).collect();
    let existing = hist.iter().position(|(_, h)| h.get("id").map(py::str).as_deref() == Some(c.id.as_str()) && file_ok(h));
    if let Some(i) = existing {
        if let Value::Object(m) = &mut hist[i].1 {
            m.insert("checked".into(), now_iso().into());
            // Pictures fetched before stories were kept get theirs now.
            if !c.desc.is_empty() { m.insert("description".into(), c.desc.clone().into()); }
        }
        hist[i].0 = true;
    } else {
        let dest = join(&d, &format!("{}{}", safe_id(&c.id), ext_of(&c.url)));
        let (w, h) = match download(&c.url, &dest, &vec![]) {
            Ok(x) => x,
            Err(e) => match &c.fallback { Some(f) if !f.is_empty() => download(f, &dest, &vec![])?, _ => return Err(e) },
        };
        if let Some((u, hd)) = &c.after { let _ = curl(u, hd, 30); }
        let mut item = Map::new();
        for (k, v) in [("id", &c.id), ("title", &c.title), ("copyright", &c.copyright), ("link", &c.link), ("date", &c.date), ("description", &c.desc)] {
            item.insert(k.into(), v.clone().into());
        }
        item.insert("source".into(), source.clone().into());
        item.insert("file".into(), dest.into());
        item.insert("width".into(), w.into());
        item.insert("height".into(), h.into());
        item.insert("fetched".into(), now_iso().into());
        if let Some(f) = &c.fit { item.insert("fit".into(), f.clone().into()); }
        hist.insert(0, (true, Value::Object(item)));
        // Daily sources browse back in time: keep the history sorted by date.
        if ["bing", "apod", "wikimedia", "earthobs", "flickr"].contains(&source.as_str()) {
            let date = |h: &Value| h.get("date").map(py::str).unwrap_or_default();
            hist.sort_by(|a, b| date(&b.1).cmp(&date(&a.1)));
        }
    }
    // A NOAA picture every half hour would fill the disk: keep only a few.
    let limit = if source == "noaa" { 6 } else { HISTORY_MAX };
    let drop = if hist.len() > limit { hist.split_off(limit) } else { Vec::new() };
    for (is_item, h) in &drop {
        let f = h.get("file").map(py::str).unwrap_or_default();
        if py::truthy(&Value::String(f.clone())) && !is_item { let _ = std::fs::remove_file(&f); }
    }
    let item = hist.iter().chain(drop.iter()).find(|(i, _)| *i).map(|(_, h)| h.clone()).unwrap_or(Value::Null);
    let keep = Value::Array(hist.into_iter().map(|(_, h)| h).collect());
    write_atomic(&hist_path, &py::dumps_indent(&keep, 1))?;
    out(&json!({"item": item, "history": keep}));
    Ok(())
}

// ---------------------------------------------------------------- crops

fn run_cmd(cmd: &[&str]) -> R<(i32, String, String)> {
    let o = Command::new(cmd[0]).args(&cmd[1..]).stdin(Stdio::null()).output()?;
    Ok((o.status.code().unwrap_or(-1), String::from_utf8_lossy(&o.stdout).into_owned(), String::from_utf8_lossy(&o.stderr).into_owned()))
}

/// Resize and crop SRC to exactly W x H around its most interesting part
/// (libvips' attention: edges, skin tones and saturated colour).
fn cmd_crop(args: Vec<String>) -> R<()> {
    let a = |i: usize| args.get(i).cloned().ok_or_else(index_error);
    let (src, w, h, dest) = (a(0)?, int_arg(&a(1)?)?, int_arg(&a(2)?)?, a(3)?);
    makedirs(dirname(&dest))?;
    let part = format!("{dest}.part.jpg");
    if let Err(e) = crate::vips::thumbnail(&src, &format!("{part}[Q=92,optimize_coding]"), w as i32, Some(h as i32), true) {
        return fail(format!("crop failed: {e}"));
    }
    std::fs::rename(&part, &dest)?;
    // Slideshows crop every picture once: keep the newest 200 crops.
    let dir = dirname(&dest);
    let mut crops: Vec<(f64, String)> = std::fs::read_dir(if dir.is_empty() { "." } else { dir }).into_iter().flatten().flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".jpg") && !n.starts_with('.'))
        .map(|n| join(dir, &n))
        .filter_map(|p| Some((mtime(&p).ok()?, p))).collect();
    crops.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    for (_, old) in crops.iter().skip(200) { let _ = std::fs::remove_file(old); }
    out(&json!({"file": dest, "width": w, "height": h}));
    Ok(())
}

/// JPEG XL / HEIC / AVIF pictures Qt may not read: convert once with vips.
fn convert_for_qt(src: &str, cache: &str) -> R<String> {
    if !lower_ends(src, &[".jxl", ".heic", ".avif", ".tif", ".tiff"]) { return Ok(src.into()); }
    let key = &sha1_hex(&format!("{src}{}", py::float(mtime(src)?)))[..16];
    let dest = join(&join(cache, "converted"), &format!("{key}.jpg"));
    if !exists(&dest) {
        makedirs(dirname(&dest))?;
        if let Err(e) = crate::vips::convert(src, &format!("{dest}.part.jpg[Q=94]")) {
            return fail(format!("can't read {}: {e}", basename(src)));
        }
        std::fs::rename(format!("{dest}.part.jpg"), &dest)?;
    }
    Ok(dest)
}

// ---------------------------------------------------------------- dynamic wallpapers
//
// Normalized schedule: {name, kind: "time"|"appearance", frames: [{file,
// start (seconds after midnight when the fade to it begins), fade
// (seconds)}], light, dark, preview}. A frame shows fully from start+fade
// until the next frame's start.

fn hhmm(v: &Value) -> R<i64> {
    re!(HM, r"^(\d{1,2}):(\d{2})");
    let t = py::str(v);
    let c = HM.captures(&t).ok_or_else(|| Fail(format!("bad time {t}")))?;
    Ok(c[1].parse::<i64>().unwrap() * 3600 + c[2].parse::<i64>().unwrap() * 60)
}

fn frame(file: &str, start: i64, fade: i64) -> Value { json!({"file": file, "start": start, "fade": fade}) }

/// ElementTree's .text: the text before the first child element (None when
/// there is none).
fn text_of(n: roxmltree::Node) -> Option<String> {
    let mut t = String::new();
    let mut any = false;
    for c in n.children() {
        if c.is_element() { break; }
        if let Some(x) = c.text().filter(|_| c.is_text()) { t.push_str(x); any = true; }
    }
    any.then_some(t)
}
fn child<'a, 'i>(n: roxmltree::Node<'a, 'i>, tag: &str) -> Option<roxmltree::Node<'a, 'i>> {
    n.children().find(|c| c.is_element() && c.tag_name().name() == tag)
}
/// Element.findtext(tag): None without the child, "" for an empty one.
fn findtext(n: roxmltree::Node, tag: &str) -> Option<String> {
    child(n, tag).map(|c| text_of(c).unwrap_or_default())
}

fn parse_xml(text: &str) -> R<roxmltree::Document<'_>> {
    roxmltree::Document::parse_with_options(text, roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() })
        .map_err(|e| Fail(format!("ParseError: {e}")))
}

fn ffloat(s: Option<String>, d: &str) -> R<f64> { float_arg(&s.unwrap_or_else(|| d.into())) }

fn gnome_timed(path: &str, root: roxmltree::Node) -> R<Map<String, Value>> {
    let mut start = 0i64;
    if let Some(st) = child(root, "starttime") {
        start = int_arg(&findtext(st, "hour").unwrap_or("0".into()))? * 3600
            + int_arg(&findtext(st, "minute").unwrap_or("0".into()))? * 60
            + ffloat(findtext(st, "second"), "0")? as i64;
    }
    let mut t = start as f64;
    // (Python: t is an int until the first duration, a float after)
    let mut float_t = false;
    let mut frames: Vec<Value> = Vec::new();
    let base = dirname(path);
    let fix = |f: Option<String>| { let f = f.unwrap_or_default().trim().to_string(); if exists(&f) { f } else { join(base, basename(&f)) } };
    let pmod = |x: f64| { let m = x % 86400.0; if m < 0.0 { m + 86400.0 } else { m } };
    let num_json = |x: f64, float_t: bool| if float_t { json!(x) } else { json!(x as i64) };
    for el in root.children().filter(|c| c.is_element()) {
        match el.tag_name().name() {
            "static" => {
                let dur = ffloat(findtext(el, "duration"), "0")?;
                let f = child(el, "file");
                let fname = fix(match f { Some(f) if child(f, "size").is_some() => findtext(f, "size"), _ => findtext(el, "file") });
                if frames.last().map(|l| l["file"] != fname.as_str()).unwrap_or(true) {
                    frames.push(json!({"file": fname, "start": num_json(pmod(t), float_t), "fade": 0}));
                }
                t += dur;
                float_t = true;
            }
            "transition" => {
                let dur = ffloat(findtext(el, "duration"), "0")?;
                frames.push(json!({"file": fix(findtext(el, "to")), "start": num_json(pmod(t), float_t), "fade": dur as i64}));
                t += dur;
                float_t = true;
            }
            _ => {}
        }
    }
    if frames.is_empty() { return fail(format!("no frames in {path}")); }
    let mut m = Map::new();
    m.insert("kind".into(), "time".into());
    m.insert("frames".into(), Value::Array(frames));
    Ok(m)
}

/// Solar elevation in degrees (NOAA's approximation).
fn sun_altitude(when: DateTime<FixedOffset>, lat: f64, lon: f64) -> f64 {
    use std::f64::consts::PI;
    let utc = when.with_timezone(&Utc);
    let doy = utc.ordinal() as f64;
    let hour = utc.hour() as f64 + utc.minute() as f64 / 60.0;
    let g = 2.0 * PI / 365.0 * (doy - 1.0 + (hour - 12.0) / 24.0);
    let decl = 0.006918 - 0.399912 * g.cos() + 0.070257 * g.sin() - 0.006758 * (2.0 * g).cos()
        + 0.000907 * (2.0 * g).sin() - 0.002697 * (3.0 * g).cos() + 0.00148 * (3.0 * g).sin();
    let eqt = 229.18 * (0.000075 + 0.001868 * g.cos() - 0.032077 * g.sin() - 0.014615 * (2.0 * g).cos() - 0.040849 * (2.0 * g).sin());
    let tst = hour * 60.0 + eqt + 4.0 * lon;
    let ha = (tst / 4.0 - 180.0).to_radians();
    let la = lat.to_radians();
    let cz = la.sin() * decl.sin() + la.cos() * decl.cos() * ha.cos();
    cz.clamp(-1.0, 1.0).asin().to_degrees()
}

fn pnum(v: Option<&plist::Value>) -> Option<f64> {
    match v? {
        plist::Value::Integer(i) => i.as_signed().map(|x| x as f64),
        plist::Value::Real(r) => Some(*r),
        plist::Value::String(s) => s.trim().parse().ok(),
        plist::Value::Boolean(b) => Some(*b as i64 as f64),
        _ => None,
    }
}

fn frames_in(d: &str) -> Vec<String> {
    re!(NUM, r"(\d+)\.jpg$");
    let mut files: Vec<String> = std::fs::read_dir(d).into_iter().flatten().flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with("frame-") && n.ends_with(".jpg")).map(|n| join(d, &n)).collect();
    files.sort_by_key(|f| NUM.captures(f).and_then(|c| c[1].parse::<u64>().ok()).unwrap_or(0));
    files
}

fn heic_dynamic(path: &str, cache: &str, lat: f64, lon: f64) -> R<Map<String, Value>> {
    let data = std::fs::read(path).map_err(|e| ioerr(e, path))?;
    let key = &sha1_hex(&format!("{path}{}", py::float(mtime(path)?)))[..16];
    let d = join(&join(cache, "heic"), key);
    let mut files = frames_in(&d);
    if files.is_empty() {
        makedirs(&d)?;
        // Every top-level image, numbered frame-1.jpg, frame-2.jpg ...
        // (libvips in process reads HEIC through libheif, as heif-dec did).
        let n = crate::vips::pages(path).map_err(|e| Fail(format!("{}: {e}", basename(path))))?;
        for page in 0..n {
            crate::vips::convert(&format!("{path}[page={page}]"), &format!("{}[Q=92]", join(&d, &format!("frame-{}.jpg", page + 1))))
                .map_err(|e| Fail(format!("{}: {e}", basename(path))))?;
        }
        files = frames_in(&d);
    }
    if files.is_empty() { return fail(format!("no pictures in {}", basename(path))); }
    let last = files.len() - 1;
    let at = |i: f64| files[(i.max(0.0) as usize).min(last)].clone();

    let plist_of = |attr: &str| -> Option<plist::Dictionary> {
        let a = regex::escape(attr);
        let r1 = regex::bytes::Regex::new(&format!(r#"apple_desktop:{a}="([A-Za-z0-9+/=]+)""#)).unwrap();
        let r2 = regex::bytes::Regex::new(&format!(r"<apple_desktop:{a}>([A-Za-z0-9+/=]+)</apple_desktop:{a}>")).unwrap();
        let m = r1.captures(&data).or_else(|| r2.captures(&data))?;
        use base64::Engine;
        let raw = base64::engine::general_purpose::STANDARD.decode(&m[1]).ok()?;
        plist::Value::from_reader(std::io::Cursor::new(raw)).ok()?.into_dictionary()
    };
    let mut res = Map::new();
    res.insert("preview".into(), files[0].clone().into());
    let apr = plist_of("apr").filter(|a| !a.is_empty());
    if let Some(a) = &apr {
        if let (Some(l), Some(dk)) = (pnum(a.get("l")), pnum(a.get("d"))) {
            res.insert("kind".into(), "appearance".into());
            res.insert("light".into(), at(l).into());
            res.insert("dark".into(), at(dk).into());
        }
    }
    let h24 = plist_of("h24");
    let ti = h24.as_ref().and_then(|h| h.get("ti")).and_then(|t| t.as_array()).filter(|t| !t.is_empty());
    if let Some(ti) = ti {
        let mut frames: Vec<(i64, Value)> = Vec::new();
        for e in ti {
            let e = e.as_dictionary().ok_or_else(|| Fail("TypeError: bad h24 entry".into()))?;
            let i = pnum(e.get("i")).ok_or_else(|| Fail("KeyError: 'i'".into()))?;
            let t = pnum(e.get("t")).ok_or_else(|| Fail("KeyError: 't'".into()))?;
            let start = ((t * 86400.0) as i64).rem_euclid(86400);
            frames.push((start, frame(&at(i), start, 1800)));
        }
        frames.sort_by_key(|f| f.0);
        res.insert("kind".into(), "time".into());
        res.insert("frames".into(), Value::Array(frames.into_iter().map(|f| f.1).collect()));
        if apr.is_some() {
            let l = res.get("light").cloned().unwrap_or(Value::Null);
            let d = res.get("dark").cloned().unwrap_or(Value::Null);
            res.insert("light".into(), l);
            res.insert("dark".into(), d);
        }
        return Ok(res);
    }
    let solar = plist_of("solar");
    let si = solar.as_ref().and_then(|s| s.get("si")).and_then(|t| t.as_array()).filter(|t| !t.is_empty()).cloned();
    if let Some(entries) = si {
        // Pick, for each 10 minutes of today, the picture whose sun altitude
        // is closest (rising pictures in the morning, setting ones after noon).
        let now = Local::now();
        let off = *now.offset();
        let today = now.with_timezone(&off).date_naive().and_hms_opt(0, 0, 0).unwrap().and_local_timezone(off).unwrap();
        let noon_alt = (0..1440).step_by(10).map(|m| sun_altitude(today + CDuration::minutes(m), lat, lon)).fold(f64::MIN, f64::max);
        let mut frames: Vec<Value> = Vec::new();
        for m in (0..1440i64).step_by(10) {
            let alt = sun_altitude(today + CDuration::minutes(m), lat, lon);
            let morning = m < 720;
            let score = |e: &plist::Value| {
                let d = e.as_dictionary();
                let g = |k: &str, def: f64| d.and_then(|d| pnum(d.get(k))).unwrap_or(def);
                (g("a", 0.0) - alt).abs() + if (g("z", 180.0) < 180.0) == morning { 0.0 } else { 15.0 }
            };
            let mut best = &entries[0];
            for e in &entries[1..] { if score(e) < score(best) { best = e; } }
            let i = best.as_dictionary().and_then(|d| pnum(d.get("i"))).unwrap_or(0.0).trunc();
            let f = at(i);
            if frames.last().map(|l| l["file"] != f.as_str()).unwrap_or(true) { frames.push(frame(&f, m * 60, 1200)); }
        }
        res.insert("kind".into(), "time".into());
        res.insert("frames".into(), Value::Array(frames));
        res.insert("solarDay".into(), today.format("%Y%m%d").to_string().into());
        let rounded: f64 = format!("{noon_alt:.1}").parse().unwrap();
        res.insert("noonAltitude".into(), json!(rounded));
        return Ok(res);
    }
    if res.contains_key("kind") { return Ok(res); }
    if files.len() >= 2 {
        // No metadata: spread the pictures over the day.
        let n = files.len();
        res.insert("kind".into(), "time".into());
        res.insert("frames".into(), Value::Array(files.iter().enumerate()
            .map(|(i, f)| frame(f, (i as f64 * 86400.0 / n as f64) as i64, 1800)).collect()));
        return Ok(res);
    }
    let mut m = Map::new();
    m.insert("kind".into(), "appearance".into());
    m.insert("light".into(), files[0].clone().into());
    m.insert("dark".into(), files[0].clone().into());
    m.insert("preview".into(), files[0].clone().into());
    Ok(m)
}

fn hearth_json(path: &str) -> R<Map<String, Value>> {
    let j = read_json(path)?;
    let base = dirname(path);
    let absf = |f: &str| join(base, f);
    let mut res = Map::new();
    res.insert("name".into(), { let n = s(&j, "name"); if n.is_empty() { basename(base).to_string() } else { n } }.into());
    let (light, dark) = (s(&j, "light"), s(&j, "dark"));
    if !light.is_empty() || !dark.is_empty() {
        res.insert("kind".into(), "appearance".into());
        res.insert("light".into(), absf(if light.is_empty() { &dark } else { &light }).into());
        res.insert("dark".into(), absf(if dark.is_empty() { &light } else { &dark }).into());
    }
    let fr = arr(j.get("frames"));
    if !fr.is_empty() {
        let mut frames: Vec<(i64, Value)> = Vec::new();
        for f in &fr {
            let start = hhmm(f.get("time").ok_or_else(|| Fail("KeyError: 'time'".into()))?)?;
            let fade = f.get("fade").map(|v| num(v).ok_or_else(|| Fail(format!("ValueError: could not convert string to float: '{}'", py::str(v))))).transpose()?.unwrap_or(30.0);
            let file = f.get("file").map(py::str).ok_or_else(|| Fail("KeyError: 'file'".into()))?;
            frames.push((start, frame(&absf(&file), start, (fade * 60.0) as i64)));
        }
        frames.sort_by_key(|f| f.0);
        res.insert("kind".into(), "time".into());
        res.insert("frames".into(), Value::Array(frames.into_iter().map(|f| f.1).collect()));
    }
    if !res.contains_key("kind") { return fail("dynamic.json needs \"frames\" or \"light\"/\"dark\""); }
    Ok(res)
}

/// Directory entries matching a suffix, in directory order (glob's order).
fn glob_ext(dir: &str, ext: &str) -> Vec<String> {
    std::fs::read_dir(dir).into_iter().flatten().flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(ext) && !n.starts_with('.')).map(|n| join(dir, &n)).collect()
}

fn load_dynamic(path: &str, cache: &str, index: i64, lat: f64, lon: f64) -> R<Map<String, Value>> {
    if Path::new(path).is_dir() {
        for n in ["dynamic.json", "hearth-dynamic.json"] {
            if exists(&join(path, n)) { return hearth_json(&join(path, n)); }
        }
        if let Some(x) = glob_ext(path, ".xml").first() { return load_dynamic(x, cache, index, lat, lon); }
        if let Some(h) = glob_ext(path, ".heic").first() { return load_dynamic(h, cache, index, lat, lon); }
        return fail(format!("no dynamic.json, XML or .heic in {path}"));
    }
    let low = path.to_lowercase();
    if low.ends_with(".json") { return hearth_json(path); }
    if low.ends_with(".heic") || low.ends_with(".heif") {
        let mut r = heic_dynamic(path, cache, lat, lon)?;
        if !r.contains_key("name") { r.insert("name".into(), splitext(basename(path)).0.into()); }
        return Ok(r);
    }
    if low.ends_with(".xml") {
        let text = std::fs::read_to_string(path).map_err(|e| ioerr(e, path))?;
        let doc = parse_xml(&text)?;
        let root = doc.root_element();
        if root.tag_name().name() == "background" {
            let mut r = gnome_timed(path, root)?;
            r.insert("name".into(), py_title(&splitext(basename(path)).0.replace(['-', '_'], " ")).into());
            return Ok(r);
        }
        if root.tag_name().name() == "wallpapers" {
            let wps: Vec<_> = root.children().filter(|c| c.is_element() && c.tag_name().name() == "wallpaper"
                && c.attribute("deleted") != Some("true")).collect();
            if wps.is_empty() { return Err(index_error()); }
            let w = wps[(index.max(0) as usize).min(wps.len() - 1)];
            let base = dirname(path);
            let fix = |f: Option<String>| -> String {
                let f = f.unwrap_or_default().trim().to_string();
                if exists(&f) { return f; }
                // nixpkgs points these at /run/current-system/sw; look next
                // to the XML's share dir instead.
                for cand in [join(&join(base, "../backgrounds/gnome"), basename(&f)), join(base, basename(&f))] {
                    if exists(&cand) { return crate::launch::normpath_str(&cand); }
                }
                f
            };
            let light = fix(findtext(w, "filename"));
            let dark = fix(findtext(w, "filename-dark").filter(|x| !x.is_empty()).or_else(|| findtext(w, "filename")));
            if light.to_lowercase().ends_with(".xml") { return load_dynamic(&light, cache, 0, lat, lon); }
            let mut m = Map::new();
            m.insert("name".into(), findtext(w, "name").filter(|x| !x.is_empty()).unwrap_or("Wallpaper".into()).into());
            m.insert("kind".into(), "appearance".into());
            m.insert("light".into(), light.into());
            m.insert("dark".into(), dark.into());
            return Ok(m);
        }
    }
    fail(format!("not a dynamic wallpaper: {path}"))
}

fn cmd_dynamic(mut args: Vec<String>) -> R<()> {
    let path = pop(&mut args)?;
    let (mut cache, mut index, mut lat, mut lon) = (String::new(), 0i64, None, None);
    while !args.is_empty() {
        let a = pop(&mut args)?;
        match a.as_str() {
            "--dir" => cache = pop(&mut args)?,
            "--index" => index = int_arg(&pop(&mut args)?)?,
            "--lat" => lat = Some(float_arg(&pop(&mut args)?)?),
            "--lon" => lon = Some(float_arg(&pop(&mut args)?)?),
            _ => {}
        }
    }
    let lon = lon.unwrap_or_else(|| Local::now().offset().local_minus_utc() as f64 / 3600.0 * 15.0);
    let lat = lat.unwrap_or(40.0);
    let mut r = load_dynamic(&path, &cache, index, lat, lon)?;
    // Qt reads JPEG/PNG/WebP/SVG; convert the rest once.
    if let Some(Value::Array(frames)) = r.get_mut("frames") {
        for f in frames.iter_mut() {
            let file = f["file"].as_str().unwrap_or("").to_string();
            f["file"] = convert_for_qt(&file, &cache)?.into();
        }
    }
    for k in ["light", "dark", "preview"] {
        if let Some(v) = r.get(k).filter(|v| py::truthy(v)).map(py::str) {
            r.insert(k.into(), convert_for_qt(&v, &cache)?.into());
        }
    }
    if !r.contains_key("preview") {
        let p = match r.get("light").filter(|v| py::truthy(v)) {
            Some(l) => l.clone(),
            None => match r.get("frames").and_then(Value::as_array).filter(|f| !f.is_empty()) {
                Some(f) => f[f.len() / 2]["file"].clone(),
                None => "".into(),
            },
        };
        r.insert("preview".into(), p);
    }
    r.insert("path".into(), path.into());
    r.insert("index".into(), index.into());
    out(&Value::Object(r));
    Ok(())
}

/// Small JPEG for the Settings grid (Qt can't read JXL/HEIC itself).
fn thumb_for(src: &str, cache: Option<&str>) -> String {
    if src.is_empty() || !exists(src) { return String::new(); }
    let Some(cache) = cache.filter(|_| !lower_ends(src, &[".jpg", ".jpeg", ".png", ".webp"])) else { return src.into() };
    let Ok(m) = mtime(src) else { return String::new() };
    let key = &sha1_hex(&format!("{src}{}", py::float(m)))[..16];
    let dest = join(&join(cache, "thumbs"), &format!("{key}.jpg"));
    if !exists(&dest) {
        let _ = makedirs(dirname(&dest));
        if crate::vips::thumbnail(src, &format!("{dest}.part.jpg[Q=85]"), 480, None, false).is_err() {
            return String::new();
        }
        if std::fs::rename(format!("{dest}.part.jpg"), &dest).is_err() { return String::new(); }
    }
    dest
}

fn depth(root: &Path, top: &str) -> usize { root.to_string_lossy().get(top.len()..).unwrap_or("").matches('/').count() }

fn cmd_scan_dynamic(mut args: Vec<String>) -> R<()> {
    let mut found: Vec<Map<String, Value>> = Vec::new();
    let mut cache = None;
    if let Some(i) = args.iter().position(|a| a == "--dir") {
        cache = Some(args.get(i + 1).cloned().ok_or_else(index_error)?);
        args.drain(i..i + 2);
    }
    let entry = |path: &str, index: i64, name: &str, kind: &str, preview: &str| {
        let mut m = Map::new();
        m.insert("path".into(), path.into()); m.insert("index".into(), index.into());
        m.insert("name".into(), name.into()); m.insert("kind".into(), kind.into()); m.insert("preview".into(), preview.into());
        m
    };
    for d in args {
        let d = expanduser(&d);
        if !Path::new(&d).is_dir() { continue; }
        let mut err: Option<Fail> = None;
        crate::launch::walk::<()>(Path::new(&d), &mut |root, dirs, files| {
            if depth(root, &d) > 2 { dirs.clear(); }
            let root_s = root.to_string_lossy().into_owned();
            if files.iter().any(|f| f == "dynamic.json") {
                if let Ok(j) = read_json(&join(&root_s, "dynamic.json")) {
                    let first = arr(j.get("frames")).into_iter().next().map(|f| s(&f, "file")).filter(|x| !x.is_empty())
                        .unwrap_or_else(|| s(&j, "light"));
                    let name = { let n = s(&j, "name"); if n.is_empty() { basename(&root_s).to_string() } else { n } };
                    let kind = if j.get("frames").is_some_and(py::truthy) { "time" } else { "appearance" };
                    found.push(entry(&root_s, 0, &name, kind, &join(&root_s, &first)));
                }
                dirs.clear();
                return None;
            }
            let mut fs = files.to_vec();
            fs.sort();
            for f in fs {
                let p = join(&root_s, &f);
                let low = f.to_lowercase();
                if low.ends_with(".heic") || low.ends_with(".heif") {
                    found.push(entry(&p, 0, splitext(&f).0, "heic", ""));
                } else if low.ends_with(".xml") {
                    let text = match std::fs::read_to_string(&p) { Ok(t) => t, Err(e) => { err = Some(e.into()); return Some(()); } };
                    let Ok(doc) = parse_xml(&text) else { continue };
                    let r = doc.root_element();
                    if r.tag_name().name() == "background" {
                        let first = r.descendants().filter(|n| n.is_element() && n.tag_name().name() == "static")
                            .find_map(|st| child(st, "file"));
                        let prev = match first {
                            Some(fl) if child(fl, "size").is_some() => findtext(fl, "size"),
                            Some(fl) => text_of(fl),
                            None => Some(String::new()),
                        }.unwrap_or_default();
                        let mut prev = prev.trim().to_string();
                        if !prev.is_empty() && !exists(&prev) { prev = join(&root_s, basename(&prev)); }
                        // (this one's keys in the Python's order: kind before name)
                        let mut m = Map::new();
                        m.insert("path".into(), p.clone().into()); m.insert("index".into(), 0.into());
                        m.insert("kind".into(), "time".into());
                        m.insert("name".into(), py_title(&splitext(&f).0.replace(['-', '_'], " ")).into());
                        m.insert("preview".into(), prev.into());
                        found.push(m);
                    } else if r.tag_name().name() == "wallpapers" {
                        let wps = r.children().filter(|c| c.is_element() && c.tag_name().name() == "wallpaper" && c.attribute("deleted") != Some("true"));
                        for (i, w) in wps.enumerate() {
                            let fname = findtext(w, "filename").unwrap_or_default().trim().to_string();
                            if fname.to_lowercase().ends_with(".xml") { continue; } // the timed XML itself is found on its own
                            let dark = findtext(w, "filename-dark").filter(|x| !x.is_empty());
                            let prev = if exists(&fname) { fname.clone() }
                                else { crate::launch::normpath_str(&join(&join(&root_s, "../backgrounds/gnome"), basename(&fname))) };
                            let name = findtext(w, "name").filter(|x| !x.is_empty()).unwrap_or_else(|| f.clone());
                            found.push(entry(&p, i as i64, &name, if dark.is_some() { "appearance" } else { "still" }, &prev));
                        }
                    }
                }
            }
            None
        });
        if let Some(e) = err { return Err(e); }
    }
    // Dedupe by name+preview (several share dirs list the same sets).
    let mut seen = HashSet::new();
    let mut res = Vec::new();
    for mut f in found {
        let path = py::str(&f["path"]);
        let preview = py::str(&f["preview"]);
        let k = (py::str(&f["name"]), basename(if preview.is_empty() { &path } else { &preview }).to_string());
        if !seen.insert(k) { continue; }
        let src = if !preview.is_empty() { preview } else if f["kind"] == "heic" { path } else { String::new() };
        f.insert("preview".into(), thumb_for(&src, cache.as_deref()).into());
        res.push(Value::Object(f));
    }
    out(&Value::Array(res));
    Ok(())
}

// ---------------------------------------------------------------- Wallpaper Engine

/// Steam library roots: the default install plus libraryfolders.vdf.
fn steam_libraries() -> Vec<String> {
    let mut roots: Vec<String> = Vec::new();
    re!(VDF_PATH, r#""path"\s+"([^"]+)""#);
    for base in ["~/.local/share/Steam", "~/.steam/steam", "~/.var/app/com.valvesoftware.Steam/data/Steam"] {
        let base = crate::launch::realpath(Path::new(&expanduser(base))).to_string_lossy().into_owned();
        if Path::new(&base).is_dir() && !roots.contains(&base) {
            roots.push(base.clone());
            if let Ok(b) = std::fs::read(join(&base, "steamapps/libraryfolders.vdf")) {
                let vdf = String::from_utf8_lossy(&b);
                for m in VDF_PATH.captures_iter(&vdf) {
                    let m = crate::launch::realpath(Path::new(&m[1].replace("\\\\", "/"))).to_string_lossy().into_owned();
                    if Path::new(&m).is_dir() && !roots.contains(&m) { roots.push(m); }
                }
            }
        }
    }
    roots
}

fn cmd_scan_we(args: Vec<String>) -> R<()> {
    let mut res = Vec::new();
    let mut seen = HashSet::new();
    let mut assets = String::new();
    let mut dirs: Vec<String> = args.iter().filter(|a| *a != "--steam").cloned().collect();
    if args.iter().any(|a| a == "--steam") {
        for lib in steam_libraries() {
            let we = join(&lib, "steamapps/common/wallpaper_engine");
            if Path::new(&join(&we, "assets")).is_dir() && assets.is_empty() { assets = join(&we, "assets"); }
            dirs.extend([join(&we, "projects/myprojects"), join(&lib, "steamapps/workshop/content/431960"), join(&we, "projects/defaultprojects")]);
        }
    }
    for d in dirs {
        let d = expanduser(&d);
        if !Path::new(&d).is_dir() { continue; }
        let mut pjs: Vec<String> = std::fs::read_dir(&d).into_iter().flatten().flatten()
            .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
            .map(|e| join(&join(&d, &e.file_name().to_string_lossy()), "project.json"))
            .filter(|p| exists(p)).collect();
        pjs.sort();
        for pj in pjs {
            let proj = dirname(&pj).to_string();
            let real = crate::launch::realpath(Path::new(&proj));
            if !seen.insert(real) { continue; }
            let Ok(b) = std::fs::read(&pj) else { continue };
            let b = b.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&b);
            let Ok(j) = serde_json::from_slice::<Value>(b) else { continue };
            let mut typ = s(&j, "type").to_lowercase();
            if typ.is_empty() {
                let f = s(&j, "file").to_lowercase();
                typ = if f.ends_with(".html") { "web" } else if lower_ends(&f, VIDEO_EXT) { "video" } else { "scene" }.into();
            }
            let prev = s(&j, "preview");
            let id = basename(&proj).to_string();
            let mut m = Map::new();
            m.insert("id".into(), id.clone().into());
            m.insert("path".into(), proj.clone().into());
            m.insert("title".into(), { let t = s(&j, "title"); if t.is_empty() { id.clone() } else { t } }.into());
            m.insert("type".into(), typ.into());
            m.insert("preview".into(), if prev.is_empty() { String::new() } else { join(&proj, &prev) }.into());
            m.insert("file".into(), { let f = s(&j, "file"); if f.is_empty() { f } else { join(&proj, &f) } }.into());
            m.insert("workshop".into(), (!id.is_empty() && id.chars().all(|c| c.is_ascii_digit())).into());
            m.insert("rating".into(), j.get("contentrating").filter(|v| py::truthy(v)).cloned().unwrap_or("".into()));
            m.insert("tags".into(), j.get("tags").filter(|v| py::truthy(v)).cloned().unwrap_or(json!([])));
            res.push(Value::Object(m));
        }
    }
    out(&json!({"assets": assets, "projects": res}));
    Ok(())
}

// ---------------------------------------------------------------- media

fn cmd_scan_media(args: Vec<String>) -> R<()> {
    let mut res = Vec::new();
    for d in args {
        let d = expanduser(&d);
        if !Path::new(&d).is_dir() { continue; }
        crate::launch::walk::<()>(Path::new(&d), &mut |root, dirs, files| {
            if depth(root, &d) >= 1 { dirs.clear(); }
            let mut fs = files.to_vec();
            fs.sort();
            let root_s = root.to_string_lossy();
            for f in fs {
                let kind = if lower_ends(&f, VIDEO_EXT) { "video" } else if lower_ends(&f, &[".frag", ".glsl"]) { "shader" } else { continue };
                res.push(json!({"path": join(&root_s, &f), "kind": kind, "name": splitext(&f).0}));
            }
            None
        });
    }
    out(&Value::Array(res));
    Ok(())
}

fn cmd_scan_folder(args: Vec<String>) -> R<()> {
    let d = expanduser(args.first().ok_or_else(index_error)?);
    let recursive = args.iter().any(|a| a == "--recursive");
    let mut files = Vec::new();
    if Path::new(&d).is_dir() {
        crate::launch::walk::<()>(Path::new(&d), &mut |root, dirs, fs| {
            if recursive {
                dirs.retain(|x| !x.starts_with('.'));
                dirs.sort();
            } else { dirs.clear(); }
            let mut fs = fs.to_vec();
            fs.sort();
            let root_s = root.to_string_lossy();
            files.extend(fs.into_iter().filter(|f| lower_ends(f, IMAGE_EXT) && !f.starts_with('.')).map(|f| join(&root_s, &f)));
            None
        });
    }
    out(&json!({"folder": d, "files": files}));
    Ok(())
}

fn cmd_poster(args: Vec<String>) -> R<()> {
    let video = args.first().cloned().ok_or_else(index_error)?;
    let dest = args.get(1).cloned().ok_or_else(index_error)?;
    if exists(&dest) && mtime(&dest)? >= mtime(&video)? {
        out(&json!({"file": dest}));
        return Ok(());
    }
    makedirs(dirname(&dest))?;
    let part = format!("{dest}.part.jpg");
    let mut err = String::new();
    for ss in [1.0, 0.0] {
        match crate::video::frame(&video, ss, None, &format!("{part}[Q=90]")) {
            Ok(()) if std::fs::metadata(&part).map(|m| m.len() > 0).unwrap_or(false) => {
                std::fs::rename(&part, &dest)?;
                out(&json!({"file": dest}));
                return Ok(());
            }
            Ok(()) => {}
            Err(e) => err = e.to_string(),
        }
    }
    fail(format!("can't read the video: {}", err.trim()))
}

// ---------------------------------------------------------------- shaders

const SHADER_HEAD: &str = "#version 440
// Generated by hearth-wallpaper from a Shadertoy-style shader.
layout(location = 0) in vec2 qt_TexCoord0;
layout(location = 0) out vec4 hearth_fragColor;
layout(std140, binding = 0) uniform buf {
    mat4 qt_Matrix;
    float qt_Opacity;
    float iTime;
    vec2 res;
    float dark;
};
#define iResolution vec3(res, 1.0)
#define iMouse vec4(0.0)
#define iFrame int(iTime * 60.0)
#define iTimeDelta (1.0 / 60.0)
#define iDate vec4(0.0)
#define texture2D texture
";

const SHADER_TAIL: &str = "
void main() {
    vec4 c = vec4(0.0, 0.0, 0.0, 1.0);
    mainImage(c, vec2(qt_TexCoord0.x, 1.0 - qt_TexCoord0.y) * res);
    hearth_fragColor = vec4(c.rgb, 1.0) * qt_Opacity;
}
";

fn cmd_shader(args: Vec<String>) -> R<()> {
    let src = args.first().cloned().ok_or_else(index_error)?;
    let dest = args.get(1).cloned().ok_or_else(index_error)?;
    let code = std::fs::read_to_string(&src).map_err(|e| ioerr(e, &src))?;
    if code.contains("iChannel") { return fail("this shader reads textures (iChannel), which hearth doesn't provide"); }
    makedirs(dirname(&dest))?;
    re!(VERSION, r"(?m)^\s*#version");
    re!(VERSION_LINE, r"(?m)^\s*#version.*$");
    re!(PRECISION, r"(?m)^\s*precision\s+\w+\s+float\s*;");
    let frag = if VERSION.is_match(&code) && code.contains("qt_TexCoord0") {
        code // already a Qt Quick fragment shader
    } else {
        let c = VERSION_LINE.replace_all(&code, "");
        let c = PRECISION.replace_all(&c, "");
        format!("{SHADER_HEAD}{c}{SHADER_TAIL}")
    };
    let td = std::env::temp_dir().join(format!("hearth-wallpaper-{}-{}", std::process::id(), fastrand::u64(..)));
    std::fs::create_dir(&td)?;
    let f = td.join("shader.frag");
    let r = (|| -> R<()> {
        std::fs::write(&f, &frag)?;
        let qsb = hearth_common::which("qsb").map(|p| p.to_string_lossy().into_owned()).unwrap_or_else(|| "qsb".into());
        let (code, so, se) = run_cmd(&[&qsb, "--qt6", "-o", &format!("{dest}.part"), &f.to_string_lossy()])?;
        if code != 0 {
            let msg = if se.is_empty() { so } else { se };
            let msg = msg.trim();
            let tail: String = { let ch: Vec<char> = msg.chars().collect(); ch[ch.len().saturating_sub(600)..].iter().collect() };
            return fail(format!("shader didn't compile: {tail}"));
        }
        Ok(())
    })();
    let _ = std::fs::remove_dir_all(&td);
    r?;
    std::fs::rename(format!("{dest}.part"), &dest)?;
    out(&json!({"file": dest}));
    Ok(())
}

// ---------------------------------------------------------------- secrets
//
// API keys: the Secret Service (oo7, KWallet or GNOME Keyring) via
// secret-tool; without one, a 0600 file in ~/.config/hearth.

fn secret_file() -> String {
    hearth_common::config_home().join("hearth/wallpaper-keys.json").to_string_lossy().into_owned()
}

fn secret_get(name: &str) -> String {
    if let Some(v) = hearth_common::secrets::get(&[("application", "hearth"), ("key", name)]) {
        if !v.trim().is_empty() { return v.trim().to_string(); }
    }
    read_json(&secret_file()).ok().and_then(|j| j.get(name).filter(|v| py::truthy(v)).map(py::str)).unwrap_or_default()
}

fn cmd_secret(args: Vec<String>) -> R<()> {
    let op = args.first().cloned().ok_or_else(index_error)?;
    let name = args.get(1).cloned().ok_or_else(index_error)?;
    if op == "get" {
        out(&json!({"name": name, "set": !secret_get(&name).is_empty()}));
        return Ok(());
    }
    let path = secret_file();
    let mut data = match read_json(&path) { Ok(Value::Object(m)) => m, _ => Map::new() };
    let where_;
    if op == "delete" {
        let _ = hearth_common::secrets::remove(&[("application", "hearth"), ("key", &name)]);
        data.remove(&name);
        where_ = "removed";
    } else {
        let mut value = String::new();
        use std::io::Read;
        std::io::stdin().read_to_string(&mut value)?;
        let value = value.trim().to_string();
        let label = format!("hearth wallpaper: {name} API key");
        if hearth_common::secrets::set(&label, &[("application", "hearth"), ("key", &name)], &value).is_ok() {
            where_ = "keyring";
            data.remove(&name);
        } else {
            where_ = "file";
            data.insert(name.clone(), value.into());
        }
    }
    makedirs(dirname(&path))?;
    {
        use std::os::unix::fs::OpenOptionsExt;
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(format!("{path}.tmp"))?;
        f.write_all(py::dumps(&Value::Object(data)).as_bytes())?;
    }
    std::fs::rename(format!("{path}.tmp"), &path)?;
    out(&json!({"name": name, "stored": where_}));
    Ok(())
}

// ---------------------------------------------------------------- export

/// Copy the current wallpaper where the lock and login screens read it.
///
/// JSONFILE is ~/.cache/hearth/wallpaper.json (already written by the
/// shell). With --system DIR (default /var/lib/hearth/wallpaper) the still
/// (and a video under 1 GB) are copied there with wallpaper.json pointing at
/// the copies, readable by the greeter user. A missing or read-only DIR is
/// reported, not an error.
fn cmd_export(args: Vec<String>) -> R<()> {
    let src = args.first().cloned().ok_or_else(index_error)?;
    let after = |flag: &str| -> R<Option<String>> {
        match args.iter().position(|a| a == flag) {
            Some(i) => args.get(i + 1).cloned().map(Some).ok_or_else(index_error),
            None => Ok(None),
        }
    };
    let sysdir = after("--system")?.unwrap_or_else(|| "/var/lib/hearth/wallpaper".into());
    let j = if let Some(data) = after("--data")? {
        let j: Value = serde_json::from_str(&data).map_err(|e| Fail(format!("JSONDecodeError: {e}")))?;
        makedirs(dirname(&src))?;
        write_atomic(&src, &py::dumps_indent(&j, 2))?;
        j
    } else {
        read_json(&src)?
    };
    let mut status = Map::new();
    status.insert("system".into(), "off".into());
    if j.get("lockScreen") == Some(&Value::Bool(false)) { out(&Value::Object(status)); return Ok(()); }
    if !Path::new(&sysdir).is_dir() {
        status.insert("system".into(), "missing".into());
        out(&Value::Object(status));
        return Ok(());
    }
    if !hearth_common::access(Path::new(&sysdir), libc::W_OK) {
        status.insert("system".into(), "not-writable".into());
        out(&Value::Object(status));
        return Ok(());
    }
    unsafe { libc::umask(0o002); }
    let mut res = match &j { Value::Object(m) => m.clone(), _ => return Err(Fail("TypeError: wallpaper.json is not an object".into())) };
    let remove_others = |name: &str, keep: &str| {
        for old in glob_ext(&sysdir, "").into_iter().filter(|p| basename(p).starts_with(&format!("{name}."))) {
            if old != keep && !old.ends_with(".json") { let _ = std::fs::remove_file(&old); }
        }
    };
    let copy = |path: &str, name: &str| -> R<String> {
        if path.is_empty() || !Path::new(path).is_file() { return Ok(String::new()); }
        let ext = { let e = splitext(path).1.to_lowercase(); if e.is_empty() { ".jpg".into() } else { e } };
        let dest = join(&sysdir, &format!("{name}{ext}"));
        let same = (|| -> Option<bool> {
            let (a, b) = (std::fs::metadata(&dest).ok()?, std::fs::metadata(path).ok()?);
            Some(a.len() == b.len() && mtime(&dest).ok()? >= mtime(path).ok()?)
        })().unwrap_or(false);
        if !same {
            use std::os::unix::fs::PermissionsExt;
            let part = format!("{dest}.part");
            std::fs::copy(path, &part)?;
            std::fs::set_permissions(&part, std::fs::Permissions::from_mode(0o664))?;
            std::fs::rename(&part, &dest)?;
        }
        // Remove stale copies with other extensions.
        remove_others(name, &dest);
        Ok(dest)
    };
    res.insert("path".into(), copy(&s(&j, "path"), "wallpaper")?.into());
    let video = s(&j, "video");
    if !video.is_empty() && Path::new(&video).is_file() && std::fs::metadata(&video)?.len() < (1 << 30) {
        res.insert("video".into(), copy(&video, "video")?.into());
    } else {
        res.insert("video".into(), "".into());
        remove_others("video", "");
    }
    let shader = s(&j, "shader");
    if !shader.is_empty() && Path::new(&shader).is_file() {
        res.insert("shader".into(), copy(&shader, "shader")?.into());
    } else {
        res.insert("shader".into(), "".into());
        remove_others("shader", "");
    }
    let tmp = join(&sysdir, ".wallpaper.json.tmp");
    std::fs::write(&tmp, py::dumps_indent(&Value::Object(res), 2))?;
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o664))?;
    }
    std::fs::rename(&tmp, join(&sysdir, "wallpaper.json"))?;
    status.insert("system".into(), "ok".into());
    status.insert("dir".into(), sysdir.into());
    out(&Value::Object(status));
    Ok(())
}

pub fn main(args: Vec<String>) -> anyhow::Result<i32> {
    let cmd = args.get(1).cloned().unwrap_or_default();
    let rest = args.get(2..).map(|r| r.to_vec()).unwrap_or_default();
    let r = match cmd.as_str() {
        "fetch" => cmd_fetch(rest), "crop" => cmd_crop(rest), "dynamic" => cmd_dynamic(rest),
        "scan-dynamic" => cmd_scan_dynamic(rest), "scan-we" => cmd_scan_we(rest), "scan-media" => cmd_scan_media(rest),
        "scan-folder" => cmd_scan_folder(rest), "poster" => cmd_poster(rest), "shader" => cmd_shader(rest),
        "secret" => cmd_secret(rest), "export" => cmd_export(rest),
        _ => { eprint!("{USAGE}"); return Ok(2); }
    };
    match r {
        Ok(()) => Ok(0),
        Err(Fail(e)) => { out(&json!({"error": e})); Ok(1) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn urls() {
        assert_eq!(quote("A b/ü", "/"), "A%20b/%C3%BC");
        assert_eq!(urlencode(&[("q".into(), "a b&c".into())]), "q=a+b%26c");
        assert_eq!(urlsplit("https://x.org:8/a/b.JPG?q=1"), ("x.org:8".into(), "/a/b.JPG".into()));
        assert_eq!(ext_of("https://x.org/a/b.PNG?x"), ".png");
        assert_eq!(unquote("https%3a%2f%2fx.org%2Fa"), "https://x.org/a");
    }
    #[test]
    fn text() {
        assert_eq!(strip_html("<b>A &amp;  B</b>\n c"), "A & B c");
        assert_eq!(safe_id("a b/c"), "a_b_c");
        assert_eq!(safe_id(""), sha1_hex("")[..16]);
        assert_eq!(py_title("foo bar2baz"), "Foo Bar2Baz");
        assert_eq!(py_capitalize("hELLO World"), "Hello world");
        assert_eq!(splitext("/a/b.tar.gz"), ("/a/b.tar", ".gz"));
        assert_eq!(splitext("/a/.bashrc"), ("/a/.bashrc", ""));
    }
    #[test]
    fn sun() {
        let t = DateTime::parse_from_rfc3339("2026-06-21T12:00:00+00:00").unwrap();
        let a = sun_altitude(t, 51.5, 0.0);
        assert!((a - 62.0).abs() < 1.0, "{a}");
    }
    #[test]
    fn gnome_xml() {
        let x = r#"<background><starttime><hour>6</hour><minute>0</minute><second>0</second></starttime>
            <static><duration>3600.0</duration><file>/nope/a.jpg</file></static>
            <transition><duration>1800</duration><from>/nope/a.jpg</from><to>/nope/b.jpg</to></transition>
            <static><duration>81000</duration><file>/nope/b.jpg</file></static></background>"#;
        let doc = parse_xml(x).unwrap();
        let r = gnome_timed("/d/t.xml", doc.root_element()).unwrap();
        assert_eq!(py::dumps(&Value::Object(r)), r#"{"kind": "time", "frames": [{"file": "/d/a.jpg", "start": 21600, "fade": 0}, {"file": "/d/b.jpg", "start": 25200.0, "fade": 1800}]}"#);
    }
}
