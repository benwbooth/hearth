//! Menus no accessibility tree shows, read off the screen: a popup the
//! toolkit opens but never exposes (Qt Quick's Menu in its own popup window,
//! Qt 6.8 and later: Kirigami apps' ☰ in System Settings, Info Center,
//! Tokodon...). hearth-atspi-menu opens it with a real click, and this module:
//!
//! - captures the window (arbor screenshot-window: the window's own surfaces,
//!   its popups included, in its surface coordinates; never the clipboard),
//! - reads the lines that are there with the popup open and not before it
//!   (tesseract, on a 3x upscale: small UI text reads badly at 1x),
//! - gives each its label, a shortcut when the line ends in one, and its
//!   centre in the window's logical coordinates, where a click-window later
//!   chooses it (after checking the same line is there again).
//!
//! arbor and tesseract are the only tools; PNG decoding and the upscale
//! are done here.

use regex::Regex;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::LazyLock;
use std::time::Duration;

pub const SCALE: usize = 3; // upscale before OCR

static MOD_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:(?:Ctrl|Shift|Alt|Meta|Super)\+)+[^+\s]+$|^F(?:[1-9]|1[0-2])\+\S+$").unwrap()
});
static KEY_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:(?:Ctrl|Shift|Alt|Meta|Super)\+)+\S+$|^F(?:[1-9]|1[0-2])(?:\+\S+)?$|^(?:Del|Delete|Esc|Return|Enter|Backspace|Tab)$").unwrap()
});

/// A grey image: width, height, rows.
#[derive(Clone, PartialEq, Debug)]
pub struct Grey {
    pub w: usize,
    pub h: usize,
    pub rows: Vec<Vec<u8>>,
}

// ------------------------------------------------------------------ images

/// A PNG as grey rows (77 R + 150 G + 29 B) >> 8.
pub fn read_png(path: &Path) -> anyhow::Result<Grey> {
    let f = std::fs::File::open(path)?;
    let mut dec = png::Decoder::new(std::io::BufReader::new(f));
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut r = dec.read_info()?;
    let mut buf = vec![0; r.output_buffer_size().ok_or_else(|| anyhow::anyhow!("PNG too large"))?];
    let info = r.next_frame(&mut buf)?;
    let (w, h) = (info.width as usize, info.height as usize);
    let bpp = match info.color_type {
        png::ColorType::Grayscale => 1,
        png::ColorType::GrayscaleAlpha => 2,
        png::ColorType::Rgb => 3,
        png::ColorType::Rgba => 4,
        png::ColorType::Indexed => anyhow::bail!("unsupported PNG"),
    };
    let stride = info.line_size;
    let mut rows = Vec::with_capacity(h);
    for y in 0..h {
        let line = &buf[y * stride..y * stride + w * bpp];
        rows.push(match bpp {
            1 => line.to_vec(),
            2 => line.iter().step_by(2).copied().collect(),
            _ => line.chunks(bpp).map(|p| ((77 * p[0] as u32 + 150 * p[1] as u32 + 29 * p[2] as u32) >> 8) as u8).collect(),
        });
    }
    Ok(Grey { w, h, rows })
}

pub fn write_grey_png(path: &Path, g: &Grey) -> anyhow::Result<()> {
    let f = std::io::BufWriter::new(std::fs::File::create(path)?);
    let mut enc = png::Encoder::new(f, g.w as u32, g.h as u32);
    enc.set_color(png::ColorType::Grayscale);
    enc.set_depth(png::BitDepth::Eight);
    enc.set_compression(png::Compression::Fast);
    let mut wr = enc.write_header()?;
    let data: Vec<u8> = g.rows.concat();
    wr.write_image_data(&data)?;
    Ok(())
}

/// The rows (cropped to box=(x0, y0, x1, y1)) scaled SCALE times: by
/// linear interpolation for a small area (pixel fonts, DOSBox-X's, read far
/// better smoothed), by repeating pixels for a large one (faster).
/// A white margin around what tesseract reads: text touching the image's
/// edge, light on dark (a window's top row: ImThemes' "File Edit About",
/// egui and ImGui bars), came back as nothing or "&" without one.
const PAD: usize = 30;

fn padded(g: &Grey, m: usize) -> Grey {
    if m == 0 {
        return g.clone();
    }
    let w = g.w + 2 * m;
    let mut rows = vec![vec![255u8; w]; m];
    for r in &g.rows {
        let mut row = vec![255u8; m];
        row.extend_from_slice(r);
        row.extend(std::iter::repeat_n(255u8, m));
        rows.push(row);
    }
    rows.extend(std::iter::repeat_n(vec![255u8; w], m));
    Grey { w, h: g.h + 2 * m, rows }
}

pub fn upscaled(g: &Grey, bx: Option<(usize, usize, usize, usize)>) -> Grey {
    let (x0, y0, x1, y1) = bx.unwrap_or((0, 0, g.w, g.h));
    let (ww, hh) = (x1 - x0, y1 - y0);
    let k = SCALE;
    if ww * hh > 160_000 {
        let mut out = Vec::with_capacity(hh * k);
        for r in &g.rows[y0..y1] {
            let big: Vec<u8> = r[x0..x1].iter().flat_map(|&b| std::iter::repeat_n(b, k)).collect();
            for _ in 0..k {
                out.push(big.clone());
            }
        }
        return Grey { w: ww * k, h: hh * k, rows: out };
    }
    let xs: Vec<(usize, usize, f64)> = (0..ww * k).map(|xx| {
        (x0 + (xx / k).min(ww - 1), x0 + (xx / k + 1).min(ww - 1), (xx % k) as f64 / k as f64)
    }).collect();
    let mut out = Vec::with_capacity(hh * k);
    for yy in 0..hh * k {
        let (y, ty) = (yy / k, (yy % k) as f64 / k as f64);
        let a = &g.rows[y0 + y.min(hh - 1)];
        let b = &g.rows[y0 + (y + 1).min(hh - 1)];
        out.push(xs.iter().map(|&(xa, xb, tx)| {
            ((a[xa] as f64 * (1.0 - tx) + a[xb] as f64 * tx) * (1.0 - ty)
                + (b[xa] as f64 * (1.0 - tx) + b[xb] as f64 * tx) * ty) as u8
        }).collect());
    }
    Grey { w: ww * k, h: hh * k, rows: out }
}

// --------------------------------------------------------------------- OCR

pub fn capture(window: i64, path: &Path) -> bool {
    let ok = hearth_common::arbor::action("ScreenshotWindow", serde_json::json!({
        "id": window, "write_to_disk": true, "show_pointer": false, "path": path.to_string_lossy(),
        "clipboard": false, "shadow": false})).is_ok();
    if !ok { return false; }
    for _ in 0..30 {
        // written by the compositor after it answers
        if std::fs::metadata(path).map(|m| m.len() > 0).unwrap_or(false) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    ok && path.exists()
}

#[derive(Clone, Debug, PartialEq)]
pub struct Word {
    pub t: String,
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub words: Vec<Word>,
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
    pub text: String,
}

/// Text rows in the image: in the image's own pixels (box: a crop,
/// coordinates stay the full image's).
pub fn ocr_rows(png: &Path, bx: Option<(usize, usize, usize, usize)>) -> anyhow::Result<Vec<Row>> {
    let g = read_png(png)?;
    ocr_rows_of(png, &g, bx)
}

fn ocr_rows_of(png: &Path, g: &Grey, bx: Option<(usize, usize, usize, usize)>) -> anyhow::Result<Vec<Row>> {
    ocr_rows_pad(png, g, bx, 0)
}

/// A window's drawn menu bar from its top rows: as read, else read again
/// with a white margin (PAD), which finds bars the plain read misses and
/// misses some it finds (2026-12-03, 1,288 strips: 18 gained, 16 lost when
/// always padded), so only as the second try.
pub fn drawn_bar(png: &Path, g: &Grey, bx: (usize, usize, usize, usize), k: f64, max_y: f64) -> anyhow::Result<Vec<Title>> {
    let bar = menu_bar(&ocr_rows_pad(png, g, Some(bx), 0)?, k, max_y);
    if !bar.is_empty() {
        return Ok(bar);
    }
    Ok(menu_bar(&ocr_rows_pad(png, g, Some(bx), PAD)?, k, max_y))
}

fn ocr_rows_pad(png: &Path, g: &Grey, bx: Option<(usize, usize, usize, usize)>, pad: usize) -> anyhow::Result<Vec<Row>> {
    let big = padded(&upscaled(g, bx), pad);
    // The margin's pixels come off again (rows_from_tsv divides by SCALE).
    let m = pad as f64 / SCALE as f64;
    let (ox, oy) = bx.map(|b| (b.0 as f64 - m, b.1 as f64 - m)).unwrap_or((-m, -m));
    let tmp = PathBuf::from(format!("{}.up.png", png.display()));
    write_grey_png(&tmp, &big)?;
    let tsv = tesseract_tsv(&tmp);
    let _ = std::fs::remove_file(&tmp);
    let Some(tsv) = tsv else { return Ok(vec![]) };
    Ok(rows_from_tsv(&tsv, ox, oy))
}

/// libtesseract in process: sparse text (psm 11), its TSV as the CLI
/// (`tesseract IMG - --psm 11 tsv`) printed it.
pub fn tesseract_tsv(img: &Path) -> Option<String> {
    let t = tesseract::Tesseract::new(None, Some("eng")).ok()?
        .set_variable("tessedit_pageseg_mode", "11").ok()?
        .set_image(&img.to_string_lossy()).ok()?;
    let mut t = t.recognize().ok()?;
    t.get_tsv_text(0).ok()
}

/// tesseract's TSV words (confidence 30 and up) grouped into rows.
pub fn rows_from_tsv(tsv: &str, ox: f64, oy: f64) -> Vec<Row> {
    let mut words = Vec::new();
    for line in tsv.lines().skip(1) {
        let f: Vec<&str> = line.split('\t').collect();
        if f.len() < 12 || f[11].trim().is_empty() {
            continue;
        }
        let Ok(conf) = f[10].trim().parse::<f64>() else { continue };
        let nums: Option<Vec<f64>> = f[6..10].iter().map(|v| v.trim().parse::<i64>().ok().map(|n| n as f64 / SCALE as f64)).collect();
        let Some(n) = nums else { continue };
        if conf < 30.0 {
            continue;
        }
        let (x, y, ww, hh) = (n[0], n[1], n[2], n[3]);
        words.push(Word { t: f[11].trim().to_owned(), x0: ox + x, y0: oy + y, x1: ox + x + ww, y1: oy + y + hh });
    }
    // Rows: words whose vertical centres line up.
    words.sort_by(|a, b| {
        ((a.y0 + a.y1) / 2.0, a.x0).partial_cmp(&((b.y0 + b.y1) / 2.0, b.x0)).unwrap_or(std::cmp::Ordering::Equal)
    });
    let mut out: Vec<Row> = Vec::new();
    for d in words {
        let cy = (d.y0 + d.y1) / 2.0;
        if let Some(row) = out.iter_mut().find(|row| (cy - (row.y0 + row.y1) / 2.0).abs() < 4f64.max((row.y1 - row.y0) * 0.5)) {
            row.x0 = row.x0.min(d.x0);
            row.x1 = row.x1.max(d.x1);
            row.y0 = row.y0.min(d.y0);
            row.y1 = row.y1.max(d.y1);
            row.words.push(d);
        } else {
            out.push(Row { x0: d.x0, y0: d.y0, x1: d.x1, y1: d.y1, words: vec![d], text: String::new() });
        }
    }
    for row in &mut out {
        row.words.sort_by(|a, b| a.x0.partial_cmp(&b.x0).unwrap_or(std::cmp::Ordering::Equal));
        row.text = row.words.iter().map(|d| d.t.as_str()).collect::<Vec<_>>().join(" ");
    }
    out
}

pub fn norm(s: &str) -> String {
    s.to_lowercase().chars().filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit()).collect()
}

/// difflib.SequenceMatcher(None, a, b).ratio(), autojunk included.
pub fn seq_ratio(a: &[char], b: &[char]) -> f64 {
    let t = a.len() + b.len();
    if t == 0 {
        return 1.0;
    }
    2.0 * matching_size(a, b) as f64 / t as f64
}

fn matching_size(a: &[char], b: &[char]) -> usize {
    use std::collections::HashMap;
    let n = b.len();
    let mut b2j: HashMap<char, Vec<usize>> = HashMap::new();
    for (j, &c) in b.iter().enumerate() {
        b2j.entry(c).or_default().push(j);
    }
    if n >= 200 {
        let ntest = n / 100 + 1;
        b2j.retain(|_, v| v.len() <= ntest);
    }
    let longest = |alo: usize, ahi: usize, blo: usize, bhi: usize| -> (usize, usize, usize) {
        let (mut besti, mut bestj, mut bestsize) = (alo, blo, 0usize);
        let mut j2len: HashMap<usize, usize> = HashMap::new();
        for i in alo..ahi {
            let mut newj2len = HashMap::new();
            if let Some(js) = b2j.get(&a[i]) {
                for &j in js {
                    if j < blo {
                        continue;
                    }
                    if j >= bhi {
                        break;
                    }
                    let k = j.checked_sub(1).and_then(|p| j2len.get(&p)).copied().unwrap_or(0) + 1;
                    newj2len.insert(j, k);
                    if k > bestsize {
                        besti = i + 1 - k;
                        bestj = j + 1 - k;
                        bestsize = k;
                    }
                }
            }
            j2len = newj2len;
        }
        // (No junk: popular elements still extend a match.)
        while besti > alo && bestj > blo && a[besti - 1] == b[bestj - 1] {
            besti -= 1;
            bestj -= 1;
            bestsize += 1;
        }
        while besti + bestsize < ahi && bestj + bestsize < bhi && a[besti + bestsize] == b[bestj + bestsize] {
            bestsize += 1;
        }
        (besti, bestj, bestsize)
    };
    let mut total = 0;
    let mut queue = vec![(0, a.len(), 0, n)];
    while let Some((alo, ahi, blo, bhi)) = queue.pop() {
        let (i, j, k) = longest(alo, ahi, blo, bhi);
        if k > 0 {
            total += k;
            if alo < i && blo < j {
                queue.push((alo, i, blo, j));
            }
            if i + k < ahi && j + k < bhi {
                queue.push((i + k, ahi, j + k, bhi));
            }
        }
    }
    total
}

/// Whether a re-read line is the item read before: OCR of the same
/// line differs by a letter or two between reads ('Conf iguration' and
/// 'Configuration'), so a close enough match counts.
pub fn same_text(label: &str, row_text: &str) -> bool {
    let (a, b) = (norm(label), norm(row_text));
    if a.is_empty() || b.is_empty() {
        return false;
    }
    if b.contains(&a) {
        return true;
    }
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let best = (0..1.max((b.len() + 1).saturating_sub(a.len())))
        .map(|i| seq_ratio(&a, &b[i.min(b.len())..(i + a.len()).min(b.len())]))
        .fold(0.0, f64::max);
    best >= 0.75
}

/// The popup's rows: in `after` and not in `before`, in one column.
pub fn menu_rows(before: &[Row], after: Vec<Row>) -> Vec<Row> {
    let old: HashSet<String> = before.iter().map(|r| norm(&r.text)).collect();
    let mut new: Vec<Row> = after.into_iter().filter(|r| { let n = norm(&r.text); !n.is_empty() && !old.contains(&n) }).collect();
    if new.is_empty() {
        return vec![];
    }
    // One column: rows whose left edges sit together (the popup), not
    // stray text the popup uncovered or changed elsewhere.
    new.sort_by(|a, b| a.x0.partial_cmp(&b.x0).unwrap_or(std::cmp::Ordering::Equal));
    let mut groups: Vec<Vec<Row>> = Vec::new();
    for r in new {
        if let Some(g) = groups.iter_mut().find(|g| (r.x0 - g[0].x0).abs() < 40.0) {
            g.push(r);
        } else {
            groups.push(vec![r]);
        }
    }
    // max(groups, key=len): the first of the longest.
    let mut best = 0;
    for (i, g) in groups.iter().enumerate() {
        if g.len() > groups[best].len() {
            best = i;
        }
    }
    let mut col = groups.swap_remove(best);
    col.sort_by(|a, b| a.y0.partial_cmp(&b.y0).unwrap_or(std::cmp::Ordering::Equal));
    col
}

/// Where the text column starts: the most common left edge of the first
/// real word (3+ letters) of each row.
pub fn text_column(rows: &[Row]) -> Option<f64> {
    let mut starts: Vec<i64> = Vec::new();
    for r in rows {
        for d in &r.words {
            if d.t.chars().filter(|c| c.is_ascii_alphabetic()).count() >= 3 {
                starts.push(py_round(d.x0 / 4.0));
                break;
            }
        }
    }
    if starts.is_empty() {
        return None;
    }
    // (Of equally common edges, the leftmost.)
    let mut best = (0usize, i64::MAX);
    for &s in &starts {
        let c = starts.iter().filter(|&&x| x == s).count();
        if c > best.0 || (c == best.0 && s < best.1) {
            best = (c, s);
        }
    }
    Some((best.1 * 4) as f64)
}

/// Python's round(): halves to even.
pub fn py_round(x: f64) -> i64 {
    let r = x.round();
    if (x - x.trunc()).abs() == 0.5 { (2.0 * (x / 2.0).round()) as i64 } else { r as i64 }
}

/// OCR's usual misreads in an F-key shortcut: 'F1Z2+R', 'F1Z+M',
/// 'Fi0' -> F12+R, F12+M, F10 (Z for 2, l/I/i/| for 1, a doubled digit);
/// 'Ctri+Z', 'Ctr1+0' -> Ctrl+Z, Ctrl+O (a key after a modifier: 0 for O).
pub fn fix_key_token(t: &str) -> String {
    static CTRL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\bCtr[il1I|]\b").unwrap());
    static MODS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"Ctrl|Alt|Shift").unwrap());
    static FKEY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^F([0-9IlZzi|]{1,4})((?:\+\S+)?)$").unwrap());
    let mut t = t.to_owned();
    if t.contains('+') {
        let (head, key) = t.rsplit_once('+').unwrap();
        let head = CTRL.replace_all(head, "Ctrl").into_owned();
        let mut key = key.to_owned();
        if key == "0" && MODS.is_match(&head) {
            key = "O".into(); // Ctrl+0 is rare in a menu; Ctrl+O (Open) is everywhere
        }
        t = format!("{head}+{key}");
    }
    let Some(m) = FKEY.captures(&t) else { return t };
    let digits: String = m[1].chars().map(|c| match c { 'I' | 'l' | 'i' | '|' => '1', 'Z' | 'z' => '2', c => c }).collect();
    let dc: Vec<char> = digits.chars().collect();
    for n in [dc.iter().take(2).collect::<String>(), dc.iter().take(1).collect::<String>()] {
        if !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()) {
            let v: u32 = n.parse().unwrap_or(0);
            if (1..=12).contains(&v) {
                return format!("F{n}{}", &m[2]);
            }
        }
    }
    t
}

fn is_key(t: &str) -> bool {
    let t = fix_key_token(t);
    KEY_RE.is_match(&t) || MOD_RE.is_match(&t)
}

fn join_words(ws: &[Word]) -> String {
    ws.iter().map(|d| d.t.as_str()).collect::<Vec<_>>().join(" ")
}

/// Shortcuts the first read missed (tesseract skips short "Ctrl+C"s
/// beside long labels: Pixelorama's Edit menu): the shortcut column read
/// again on its own, each key put on the line it lines up with.
pub fn fill_shortcuts(png: &Path, g: &Grey, mut rows: Vec<Row>, right: f64) -> Vec<Row> {
    // Keys after a label (an item named "Delete" is a label, not a key).
    let xs: Vec<f64> = rows.iter().flat_map(|r| r.words.iter().skip(1).filter(|d| is_key(&d.t)).map(|d| d.x0)).collect();
    if xs.len() < 2 || xs.len() == rows.len() {
        return rows;
    }
    let minx = xs.iter().cloned().fold(f64::INFINITY, f64::min);
    let miny = rows.iter().map(|r| r.y0).fold(f64::INFINITY, f64::min);
    let maxy = rows.iter().map(|r| r.y1).fold(f64::NEG_INFINITY, f64::max);
    let bx = (0i64.max(minx as i64 - 4) as usize, 0i64.max(miny as i64 - 4) as usize,
              right as i64 as usize, (maxy as i64 + 4) as usize);
    if (bx.2 as i64) - (bx.0 as i64) < 12 {
        return rows;
    }
    let bx = (bx.0, bx.1, bx.2.min(g.w), bx.3.min(g.h));
    if bx.2 <= bx.0 || bx.3 <= bx.1 {
        return rows;
    }
    for c in ocr_rows_of(png, g, Some(bx)).unwrap_or_default() {
        let keys: Vec<Word> = c.words.iter().filter(|d| is_key(&d.t)).cloned().collect();
        if keys.is_empty() {
            continue;
        }
        let cy = (c.y0 + c.y1) / 2.0;
        for r in rows.iter_mut() {
            if r.y0 - 3.0 <= cy && cy <= r.y1 + 3.0 && !r.words.iter().any(|d| is_key(&d.t)) {
                r.words.extend(keys.iter().cloned());
                r.words.sort_by(|a, b| a.x0.partial_cmp(&b.x0).unwrap_or(std::cmp::Ordering::Equal));
                r.text = join_words(&r.words);
                r.x1 = r.x1.max(keys.iter().map(|d| d.x1).fold(f64::NEG_INFINITY, f64::max));
                break;
            }
        }
    }
    rows
}

/// A menu entry read off the screen: label, shortcut, centre.
pub type Found = (String, String, (f64, f64));

/// [(label, shortcut, (cx, cy))] from the popup's rows: a leading icon
/// read as a stray character dropped, a trailing key combination split
/// off, a submenu arrow dropped.
pub fn items_of(rows: &[Row]) -> Vec<Found> {
    static FL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^F[lI|]").unwrap());
    if rows.is_empty() {
        return vec![];
    }
    let col = text_column(rows);
    let mut res = Vec::new();
    for r in rows {
        let mut ws: Vec<Word> = r.words.iter().map(|d| Word { t: fix_key_token(&d.t), ..d.clone() }).collect();
        if let Some(col) = col {
            ws.retain(|d| d.x1 > col - 2.0);
        }
        // A shortcut: the last word(s) after a wide gap, shaped like a key.
        let mut sc = String::new();
        if ws.len() >= 2 {
            let gaps: Vec<f64> = (0..ws.len() - 1).map(|k| ws[k + 1].x0 - ws[k].x1).collect();
            let mut k = 0;
            for (i, g) in gaps.iter().enumerate() {
                if *g > gaps[k] {
                    k = i;
                }
            }
            let space = if gaps.len() > 1 {
                let mut s = gaps.clone();
                s.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
                s[s.len() / 2]
            } else {
                4.0
            };
            let tail: String = ws[k + 1..].iter().map(|d| d.t.as_str()).collect();
            let tail = FL.replace(&tail, "F1").into_owned();
            if gaps[k] > 12f64.max(3.0 * space) && KEY_RE.is_match(&tail) {
                sc = tail;
                ws.truncate(k + 1);
            } else if MOD_RE.is_match(&ws[ws.len() - 1].t) && ws.len() >= 2 {
                // A key with modifiers is never part of a label: split it
                // off however narrow the gap (a narrow menu).
                sc = ws.pop().unwrap().t;
            }
        }
        while ws.last().is_some_and(|d| matches!(d.t.as_str(), ">" | "›" | "»" | "▸" | "▶" | ")" | "»>")) {
            ws.pop();
        }
        let mut label = join_words(&ws).trim_matches(|c| c == ' ' || c == '.').to_owned();
        if r.text.trim_end_matches(crate::electron::py_space).ends_with("...") {
            label.push('…');
        }
        if label.is_empty() || norm(&label).chars().count() < 2 {
            continue;
        }
        let x0 = ws.first().map(|d| d.x0).unwrap_or(r.x0);
        res.push((label, sc, ((x0 + r.x1) / 2.0, (r.y0 + r.y1) / 2.0)));
    }
    res
}

fn longest_run(flags: &[bool]) -> (i64, i64) {
    let mut best = (0usize, -1i64, -1i64);
    let mut start: Option<usize> = None;
    for i in 0..=flags.len() {
        let f = i < flags.len() && flags[i];
        if f && start.is_none() {
            start = Some(i);
        } else if !f {
            if let Some(s) = start {
                if i - s > best.0 {
                    best = (i - s, s as i64, i as i64);
                }
                start = None;
            }
        }
    }
    (best.1, best.2)
}

/// Where a menu opened between two grey captures of the same size: the
/// block in which nearly every pixel changed (by more than `step`). A
/// redraw's scattered differences (DOSBox-X repaints its whole screen, a
/// cursor blinks) don't make such a block. None if there's no clear one.
pub fn changed_box(a: Option<&Grey>, b: &Grey) -> Option<(usize, usize, usize, usize)> {
    let (pad, step) = (2usize, 24i32);
    let a = a?;
    if a.w != b.w || a.h != b.h {
        return None;
    }
    let (w, h, ra, rb) = (a.w, a.h, &a.rows, &b.rows);
    let mut cols = vec![0usize; w];
    let mut rows = vec![0usize; h];
    for y in 0..h {
        let (p, q) = (&ra[y], &rb[y]);
        if p == q {
            continue;
        }
        let mut n = 0;
        for x in 0..w {
            if (p[x] as i32 - q[x] as i32).abs() > step {
                cols[x] += 1;
                n += 1;
            }
        }
        rows[y] = n;
    }
    if !cols.iter().any(|&c| c > 0) {
        return None;
    }
    let cmax = *cols.iter().max().unwrap() as f64;
    let (x0, x1) = longest_run(&cols.iter().map(|&c| c as f64 > cmax * 0.4).collect::<Vec<_>>());
    if x0 < 0 || x1 - x0 < 20 {
        return None;
    }
    let (mut x0, mut x1) = (x0 as usize, x1 as usize);
    let width = (x1 - x0) as f64;
    // Rows of that block: most of its columns changed there.
    let band: Vec<bool> = (0..h).map(|y| {
        let n = if rows[y] > 0 { (x0..x1).filter(|&x| (ra[y][x] as i32 - rb[y][x] as i32).abs() > step).count() } else { 0 };
        n as f64 > width * 0.15
    }).collect();
    let (y0, y1) = longest_run(&band);
    if y0 < 0 || y1 - y0 < 10 {
        return None;
    }
    let (mut y0, mut y1) = (y0 as usize, y1 as usize);
    // Grow to the popup's edges over what changed only a little: a dark
    // menu opened half over a dark toolbar, half over a bright canvas
    // (Pixelorama) changes strongly only where it covers the canvas.
    let fine = 6.max(step / 3);
    let col_changed = |x: usize, ya: usize, yb: usize| {
        let n = (ya..yb).filter(|&y| (ra[y][x] as i32 - rb[y][x] as i32).abs() > fine).count();
        n as f64 > (yb - ya) as f64 * 0.3
    };
    let row_changed = |y: usize, xa: usize, xb: usize| {
        let n = (xa..xb).filter(|&x| (ra[y][x] as i32 - rb[y][x] as i32).abs() > fine).count();
        n as f64 > (xb - xa) as f64 * 0.3
    };
    for _ in 0..2 {
        // columns, then rows with the wider columns, again
        while x0 > 0 && col_changed(x0 - 1, y0, y1) {
            x0 -= 1;
        }
        while x1 < w && col_changed(x1, y0, y1) {
            x1 += 1;
        }
        while y0 > 0 && row_changed(y0 - 1, x0, x1) {
            y0 -= 1;
        }
        while y1 < h && row_changed(y1, x0, x1) {
            y1 += 1;
        }
    }
    Some((x0.saturating_sub(pad), y0.saturating_sub(pad), (x1 + pad).min(w), (y1 + pad).min(h)))
}

/// A drawn title's text contrast: around its centre, ±14 by ±5 logical px.
fn title_contrast(g: &Grey, cx: f64, cy: f64, k: f64) -> i32 {
    let (x0, x1) = (((cx - 14.0 * k).max(0.0)) as usize, ((cx + 14.0 * k) as usize).min(g.w));
    let (y0, y1) = (((cy - 5.0 * k).max(0.0)) as usize, ((cy + 5.0 * k) as usize).min(g.h));
    let mut px: Vec<u8> = Vec::new();
    for y in y0..y1 {
        px.extend_from_slice(&g.rows[y][x0..x1.max(x0)]);
    }
    contrast_of(px)
}

fn contrast_of(mut px: Vec<u8>) -> i32 {
    if px.is_empty() {
        return 0;
    }
    px.sort_unstable();
    let bg = px[px.len() / 2] as i32;
    let (lo, hi) = (px[0] as i32, px[px.len() - 1] as i32);
    (bg - lo).max(hi - bg)
}

/// Greyed out: contrast well under the strongest one's (and that one
/// strong: a row all faint is no sign of anything).
trait PipeGreyed {
    fn pipe_greyed(self) -> Vec<bool>;
}
impl PipeGreyed for Vec<i32> {
    fn pipe_greyed(self) -> Vec<bool> {
        let max = self.iter().copied().max().unwrap_or(0);
        self.iter().map(|&c| max >= 80 && (c as f64) < max as f64 * 0.65).collect()
    }
}

/// Which items look greyed out (disabled): their text's contrast with the
/// background well under the strongest item's. Each item's row is its
/// centre's line ±5 px across [xa, xb).
pub fn greyed_out(g: &Grey, items: &[Found], xa: usize, xb: usize) -> Vec<bool> {
    items.iter().map(|(_, _, (_, cy))| {
        let (y0, y1) = ((*cy as i64 - 5).max(0) as usize, ((*cy as i64 + 6).max(0) as usize).min(g.h));
        let mut px: Vec<u8> = Vec::new();
        for y in y0..y1 {
            px.extend_from_slice(&g.rows[y][xa.min(g.w)..xb.min(g.w).max(xa.min(g.w))]);
        }
        contrast_of(px)
    }).collect::<Vec<_>>().pipe_greyed()
}

/// A popup's box from its border lines: the outermost columns that changed
/// over (nearly) the most rows, as far down as those changed. None without
/// such a frame.
pub fn border_box(a: Option<&Grey>, b: &Grey) -> Option<(usize, usize, usize, usize)> {
    let step = 24i32;
    let a = a?;
    if a.w != b.w || a.h != b.h {
        return None;
    }
    let diff = |y: usize, x: usize| (a.rows[y][x] as i32 - b.rows[y][x] as i32).abs() > step;
    let mut cols = vec![0usize; a.w];
    for y in 0..a.h {
        if a.rows[y] == b.rows[y] {
            continue;
        }
        for (x, c) in cols.iter_mut().enumerate() {
            if diff(y, x) {
                *c += 1;
            }
        }
    }
    let cmax = *cols.iter().max()?;
    if cmax < 20 {
        return None;
    }
    let strong: Vec<usize> = (0..a.w).filter(|&x| cols[x] as f64 >= cmax as f64 * 0.8).collect();
    let (x0, x1) = (*strong.first()?, *strong.last()? + 1);
    if x1 - x0 < 40 {
        return None;
    }
    // Rows: as far as its border columns changed.
    let rows: Vec<usize> = (0..a.h).filter(|&y| diff(y, x0) || diff(y, x1 - 1)).collect();
    let (y0, y1) = (*rows.first()?, *rows.last()? + 1);
    (y1 - y0 >= 20).then_some((x0, y0, x1, y1))
}

/// The bounds of every pixel that changed (by more than changed_box's
/// step) between two grey captures of the same size; None if none did.
pub fn changed_bounds(a: Option<&Grey>, b: &Grey) -> Option<(usize, usize, usize, usize)> {
    let (pad, step) = (2usize, 24i32);
    let a = a?;
    if a.w != b.w || a.h != b.h {
        return None;
    }
    let (mut x0, mut y0, mut x1, mut y1) = (usize::MAX, usize::MAX, 0usize, 0usize);
    for y in 0..a.h {
        let (p, q) = (&a.rows[y], &b.rows[y]);
        if p == q {
            continue;
        }
        for x in 0..a.w {
            if (p[x] as i32 - q[x] as i32).abs() > step {
                x0 = x0.min(x);
                x1 = x1.max(x + 1);
                y0 = y0.min(y);
                y1 = y1.max(y + 1);
            }
        }
    }
    (x1 > x0 && y1 > y0).then(|| (x0.saturating_sub(pad), y0.saturating_sub(pad), (x1 + pad).min(a.w), (y1 + pad).min(a.h)))
}

const STD_TITLES: &[&str] = &["file", "edit", "view", "help", "tools", "go", "window", "windows", "options",
    "settings", "insert", "format", "bookmarks", "history", "search", "project", "preferences"];

/// A drawn menu title: text and centre.
pub type Title = (String, (f64, f64));

/// A menu bar drawn in the window (SDL, FLTK, Godot, Tk: no accessible
/// menu bar): near the top, a row that starts with three or more titles,
/// one of them a standard one (File, Edit, View, Help...). Titles are the
/// row's words grouped by spacing (one space joins "Search options", a
/// menu bar's wider gap separates titles); the bar ends at the first group
/// that isn't a title (Pixelorama's "733 %" after Help, openboardview's
/// checkboxes) or a wide gap. A title starts with a capital, ends in no
/// sentence punctuation; an "(F)" mnemonic is dropped (AzPainter's
/// "File(F)"). Not a line of text that happens to hold "File" ("Drag Drop
/// File onto desktop icon"), nor a header bar's "View s X".
/// [(title, (x, y))] in the capture's pixels.
/// A title as OCR misreads it, set right: a speck read as a quote before it
/// (Xephem's "’Eile"), and a first letter a mnemonic underline turned into
/// another (Motif's "Eile", "Yiew"): a standard title but for that letter is
/// it.
fn fix_title(t: &str) -> String {
    let t = t.trim_start_matches(|c: char| "'’‘`\"“”.,".contains(c));
    if t.chars().count() >= 4 && !STD_TITLES.contains(&t.to_lowercase().as_str()) {
        let rest: String = t.chars().skip(1).collect::<String>().to_lowercase();
        if let Some(s) = STD_TITLES.iter().find(|s| s.chars().count() == t.chars().count() && s.chars().skip(1).collect::<String>() == rest) {
            let mut c = s.chars();
            return c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default();
        }
    }
    t.to_owned()
}

pub fn menu_bar(rows: &[Row], k: f64, top: f64) -> Vec<Title> {
    static MNEMONIC: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s*\(\w\)$").unwrap());
    let mut sorted: Vec<&Row> = rows.iter().collect();
    sorted.sort_by(|a, b| a.y0.partial_cmp(&b.y0).unwrap_or(std::cmp::Ordering::Equal));
    for r in sorted {
        if r.y0 > top * k {
            break;
        }
        let mut words: Vec<&Word> = r.words.iter().filter(|d| {
            d.t.trim_matches(|c| c == '&' || c == '_').chars().count() >= 2
                || (!d.t.is_empty() && d.t.chars().all(char::is_alphanumeric))
        }).collect();
        words.sort_by(|a, b| a.x0.partial_cmp(&b.x0).unwrap_or(std::cmp::Ordering::Equal));
        if words.is_empty() {
            continue;
        }
        let mut hs: Vec<f64> = words.iter().map(|d| d.y1 - d.y0).collect();
        hs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let em = hs[hs.len() / 2].max(1.0);
        let mut groups: Vec<Option<Vec<&Word>>> = vec![Some(vec![words[0]])];
        for pair in words.windows(2) {
            let gap = pair[1].x0 - pair[0].x1;
            if gap > em * 4.0 {
                groups.push(None); // the bar's end
                break;
            }
            if gap < em * 0.6 {
                groups.last_mut().unwrap().as_mut().unwrap().push(pair[1]);
            } else {
                groups.push(Some(vec![pair[1]]));
            }
        }
        // Standard titles read as one group (OmegaT's tight "View Tools"):
        // each its own.
        let groups: Vec<Option<Vec<&Word>>> = groups.into_iter().flat_map(|g| match g {
            // (Or a group that starts with one and is all capitalised words:
            // Xephem's close-set "File View Tools Data Preferences Help".)
            Some(g) if g.len() > 1 && {
                let f: Vec<String> = g.iter().map(|d| fix_title(d.t.trim_matches(|c| c == '&' || c == '_'))).collect();
                let std = |t: &String| STD_TITLES.contains(&t.to_lowercase().as_str());
                f.iter().all(std) || (g.len() >= 3 && std(&f[0])
                    && f.iter().all(|t| t.chars().count() >= 2 && t.chars().next().is_some_and(|c| c.is_uppercase())))
            } =>
                g.into_iter().map(|d| Some(vec![d])).collect::<Vec<_>>(),
            other => vec![other],
        }).collect();
        let mut titles: Vec<Title> = Vec::new();
        for g in &groups {
            let Some(g) = g else { break };
            let joined = g.iter().map(|d| d.t.as_str()).collect::<Vec<_>>().join(" ").replace(['&', '_'], "");
            let t = MNEMONIC.replace(&joined, "").trim_matches(crate::electron::py_space).to_owned();
            let t = fix_title(&t);
            let cs: Vec<char> = t.chars().collect();
            // An all-lowercase bar (Furnace's ImGui "file edit settings
            // window help"): one that starts with a standard title takes
            // lowercase titles after it too.
            let std = STD_TITLES.contains(&t.to_lowercase().as_str());
            let lower_bar = titles.first().is_some_and(|(f, _)| f.chars().next().is_some_and(|c| c.is_lowercase()));
            let cased = cs.first().is_some_and(|c| c.is_uppercase() || c.is_numeric())
                || (cs.first().is_some_and(|c| c.is_lowercase()) && ((titles.is_empty() && std) || lower_bar));
            if cs.len() < 2 || g.len() > 3 || !cased
                || ".:?!,%".contains(cs[cs.len() - 1]) || cs[1..].iter().any(|c| c.is_numeric())
            {
                // An icon read as a stray letter or two before the first
                // title (Oboete's sidebar toggle as "m" before File Edit
                // View) isn't the bar's end.
                if titles.is_empty() && cs.len() <= 2 {
                    continue;
                }
                break;
            }
            let y0 = g.iter().map(|d| d.y0).fold(f64::INFINITY, f64::min);
            let y1 = g.iter().map(|d| d.y1).fold(f64::NEG_INFINITY, f64::max);
            titles.push((t, ((g[0].x0 + g[g.len() - 1].x1) / 2.0, (y0 + y1) / 2.0)));
        }
        // "Settings", "Search", "Preferences", "History" and "Project" are
        // tab and page names too (easylpac's "Profile Notification Chip Info
        // Settings About" tabs): they don't make a row a menu bar alone.
        let std_n = titles.iter().filter(|(t, _)| {
            let t = t.to_lowercase();
            STD_TITLES.contains(&t.as_str()) && !["settings", "search", "preferences", "history", "project"].contains(&t.as_str())
        }).count();
        // Three titles, one of them standard; or two standard ones alone
        // (MSBuild Log Viewer's "File Help"); or one standard title alone in
        // its row, in the window's left half (COSMIC header bars' lone
        // "View": Calculator, Tweaks, Examine). A guess that opens nothing
        // is hidden by the menu bar (AppMenu.dead).
        // (Only File, Edit or View: a header's lone "Settings" or "Search"
        // is a page title or a field, and would be a menu that opens nothing.)
        let alone = titles.len() == 1 && ["file", "edit", "view"].contains(&titles[0].0.to_lowercase().as_str())
            && groups.iter().filter(|g| g.is_some()).count() == 1
            && titles[0].1 .0 < 300.0 * k && r.y0 < 40.0 * k;
        // Two titles ending in Help (ABCalc's "Calculator Help"), or starting
        // with File at the window's top left (Needly's "File Area").
        let lc = |i: usize| titles.get(i).map(|t| t.0.to_lowercase()).unwrap_or_default();
        let pair = titles.len() == 2 && (lc(1) == "help" || lc(0) == "file")
            && titles[0].1 .0 < 300.0 * k && r.y0 < 40.0 * k;
        if !((titles.len() >= 3 && std_n > 0) || (titles.len() == 2 && std_n == 2) || alone || pair) {
            continue;
        }
        return titles;
    }
    vec![]
}

/// Pixels that differ clearly from their row's commonest value.
fn ink(g: &Grey, top: usize) -> Vec<Vec<bool>> {
    let mut m = Vec::new();
    for y in 0..g.h.min(top) {
        let r = &g.rows[y];
        let mut hist = [0usize; 256];
        for &v in r {
            hist[v as usize] += 1;
        }
        let mut bg = 0;
        for (v, &c) in hist.iter().enumerate() {
            if c > hist[bg] {
                bg = v;
            }
        }
        m.push(r.iter().map(|&v| (v as i32 - bg as i32).abs() > 60).collect());
    }
    m
}

/// A ☰ the app draws (Lapce, Lorien, Oculante: no accessibility tree):
/// three equal horizontal strokes, evenly spaced, near the window's top,
/// with nothing else drawn around them (not text, a ruler, a grid).
/// Its centre (x, y) in the capture's pixels, or None.
pub fn find_burger(g: &Grey, k: f64, top: f64) -> Option<(f64, f64)> {
    let w = g.w;
    let lim = (top * k) as usize;
    let ink = ink(g, lim + (12.0 * k) as usize);
    let mut segs = Vec::new();
    for y in 0..g.h.min(lim) {
        let r = &ink[y];
        let mut x = 0;
        while x < w {
            if r[x] {
                let x0 = x;
                while x < w && r[x] {
                    x += 1;
                }
                segs.push((y as i64, x0 as i64, x as i64));
            } else {
                x += 1;
            }
        }
    }
    // [y0, y1, x0, x1]: runs on consecutive rows are one stroke.
    let mut ss: Vec<[i64; 4]> = Vec::new();
    for (y, x0, x1) in segs {
        if let Some(st) = ss.iter_mut().find(|st| st[1] == y - 1 && (st[2] - x0).abs() <= 1 && (st[3] - x1).abs() <= 1) {
            st[1] = y;
        } else {
            ss.push([y, y, x0, x1]);
        }
    }
    let ss: Vec<[i64; 4]> = ss.into_iter().filter(|st| {
        let len = (st[3] - st[2]) as f64;
        10.0 * k <= len && len <= 30.0 * k && (st[1] - st[0]) as f64 <= 3.0 * k
    }).collect();
    for a in &ss {
        for b in &ss {
            if b[0] <= a[0] || (b[2] - a[2]).abs() > 1 || (b[3] - a[3]).abs() > 1 {
                continue;
            }
            let d = b[0] - a[0];
            if !(3.0 * k <= d as f64 && d as f64 <= 10.0 * k) {
                continue;
            }
            for c in &ss {
                if (c[0] - b[0] - d).abs() > 1 || (c[2] - a[2]).abs() > 1 || (c[3] - a[3]).abs() > 1 {
                    continue;
                }
                let m = (6.0 * k) as i64;
                let (xx0, xx1) = (0.max(a[2] - m), (w as i64).min(a[3] + m));
                let (yy0, yy1) = (0.max(a[0] - m), (ink.len() as i64).min(c[1] + 1 + m));
                let own: HashSet<(i64, i64)> = [a, b, c].iter()
                    .flat_map(|st| (st[0]..=st[1]).flat_map(move |y| (st[2]..st[3]).map(move |x| (y, x))))
                    .collect();
                let mut stray = 0usize;
                for y in yy0..yy1 {
                    for x in xx0..xx1 {
                        if ink[y as usize][x as usize] && !own.contains(&(y, x)) {
                            stray += 1;
                        }
                    }
                }
                if stray as f64 <= ((xx1 - xx0) * (yy1 - yy0)) as f64 * 0.03 {
                    return Some(((a[2] + a[3]) as f64 / 2.0, (a[0] + c[1]) as f64 / 2.0));
                }
            }
        }
    }
    None
}

/// The window's logical size from arbor (no accessibility to ask).
pub fn window_size(window: i64) -> Option<(f64, f64)> {
    let v = hearth_common::arbor::request(&serde_json::json!("Windows"), Duration::from_secs(5)).ok()?;
    for w in v.as_array()? {
        if w.get("id").and_then(|i| i.as_i64()) == Some(window) {
            let ws = w.get("layout")?.get("window_size")?.as_array()?;
            return Some((ws.first()?.as_f64()?, ws.get(1)?.as_f64()?));
        }
    }
    None
}

/// Captures of one window in a private temp folder (removed when dropped).
pub struct Session {
    window: i64,
    dir: PathBuf,
    n: usize,
    before_px: Option<Grey>,
    /// After read_popup: whether each item read looked enabled (its text
    /// as strong as the strongest item's, not greyed out).
    pub last_enabled: Vec<bool>,
}

impl Session {
    pub fn new(window: i64) -> anyhow::Result<Self> {
        let base = hearth_common::env("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
        let dir = (0..100).find_map(|i| {
            let d = base.join(format!("hearth-ocr-{}-{}-{i}", std::process::id(),
                std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.subsec_nanos()).unwrap_or(0)));
            use std::os::unix::fs::DirBuilderExt;
            std::fs::DirBuilder::new().mode(0o700).create(&d).ok().map(|_| d)
        }).ok_or_else(|| anyhow::anyhow!("no temp folder for captures"))?;
        Ok(Session { window, dir, n: 0, before_px: None, last_enabled: vec![] })
    }

    pub fn shot(&mut self) -> Option<PathBuf> {
        self.n += 1;
        let p = self.dir.join(format!("{}.png", self.n));
        capture(self.window, &p).then_some(p)
    }

    /// The window's rows now (and the capture's size); None when it
    /// couldn't be captured or read.
    pub fn rows(&mut self, bx: Option<(usize, usize, usize, usize)>) -> Option<(Vec<Row>, (usize, usize))> {
        let p = self.shot()?;
        let r = (|| {
            let g = read_png(&p).ok()?;
            let rows = ocr_rows_of(&p, &g, bx).ok()?;
            let size = (g.w, g.h);
            self.before_px = Some(g); // for read_popup's changed area
            Some((rows, size))
        })();
        let _ = std::fs::remove_file(&p);
        r
    }

    /// The popup open now, against `before` (rows with it closed):
    /// [(label, shortcut, (x, y))] in the capture's pixels, and the
    /// capture's size. Read twice: the second time cropped to the text
    /// column, so its icons can't swallow a word ("About").
    pub fn read_popup(&mut self, before: &[Row]) -> (Vec<Found>, Option<(usize, usize)>) {
        self.read_popup_below(before, None, None)
    }

    /// read_popup, only below `top` (logical pixels): the drawn bar's
    /// title that opened the menu, highlighted in the changed area, kept
    /// tesseract from reading the menu under it at all (NBTExplorer's
    /// boxed "Help" over "About F1").
    /// `left` (logical): a menu opened from a title starts at most there
    /// (a frame found right of it missed its left border: OmegaT's Tools).
    pub fn read_popup_below(&mut self, before: &[Row], top: Option<f64>, left: Option<f64>) -> (Vec<Found>, Option<(usize, usize)>) {
        let Some(p) = self.shot() else { return (vec![], None) };
        let r = (|| -> anyhow::Result<(Vec<Found>, Option<(usize, usize)>)> {
            let g = read_png(&p)?;
            let (w, h) = (g.w, g.h);
            // Only where the window changed (the menu drawn over the page:
            // DOSBox-X's console text beside it would join its lines).
            let k = match window_size(self.window) {
                Some((ww, _)) if ww != 0.0 => w as f64 / ww,
                _ => 1.0,
            };
            let top_px = top.map(|t| ((t * k) as usize).min(h));
            let below = |b: (usize, usize, usize, usize)| match top_px {
                Some(t) if b.3 > t + 4 => (b.0, b.1.max(t), b.2, b.3),
                _ => b,
            };
            let mut bx = changed_box(self.before_px.as_ref(), &g).map(below);
            let mut rows = menu_rows(before, ocr_rows_of(&p, &g, bx)?);
            // A popup's own frame, when it's well inside the changed block
            // (the window redrew around the menu too: OmegaT's panels on
            // focus), wins if it reads as a menu.
            let area = |b: (usize, usize, usize, usize)| (b.2 - b.0) * (b.3 - b.1);
            let left_px = left.map(|l| (l.max(0.0) * k) as usize);
            if let Some(fb) = border_box(self.before_px.as_ref(), &g).map(below)
                .map(|b| (left_px.map_or(b.0, |l| b.0.min(l)), b.1, b.2, b.3)) {
                // (No changed block at all: rows were read off the whole window.)
                if bx.is_none_or(|b| area(fb) * 10 < area(b) * 8) {
                    let r = menu_rows(before, ocr_rows_of(&p, &g, Some(fb))?);
                    if items_of(&r).len() >= 2 {
                        (bx, rows) = (Some(fb), r);
                    }
                }
            }
            // A menu the colour of the page under it: only its icon strip
            // changed as a block (NBTExplorer's white menu on its white
            // window), or only its border lines (OmegaT's grey menu over
            // grey panels). The box between its borders, then everything
            // that changed.
            for f in [border_box as fn(Option<&Grey>, &Grey) -> Option<(usize, usize, usize, usize)>, changed_bounds] {
                if !rows.is_empty() {
                    break;
                }
                if let Some(b) = f(self.before_px.as_ref(), &g).map(below) {
                    if Some(b) != bx {
                        bx = Some(b);
                        rows = menu_rows(before, ocr_rows_of(&p, &g, bx)?);
                    }
                }
            }
            let col = text_column(&rows);
            if let (false, Some(col)) = (rows.is_empty(), col) {
                let right = match bx {
                    Some(b) => b.2,
                    None => w.min((rows.iter().map(|r| r.x1).fold(f64::NEG_INFINITY, f64::max) as i64 + 60).max(0) as usize),
                };
                let miny = rows.iter().map(|r| r.y0).fold(f64::INFINITY, f64::min);
                let maxy = rows.iter().map(|r| r.y1).fold(f64::NEG_INFINITY, f64::max);
                let nb = (0.max(col as i64 - 3) as usize, 0.max(miny as i64 - 4) as usize,
                          right, h.min((maxy as i64 + 4).max(0) as usize));
                bx = Some(nb);
                if nb.2 > nb.0 && nb.3 > nb.1 {
                    let again = ocr_rows_of(&p, &g, Some(nb))?;
                    if again.len() >= rows.len() {
                        let mut again = again;
                        again.sort_by(|a, b| a.y0.partial_cmp(&b.y0).unwrap_or(std::cmp::Ordering::Equal));
                        rows = again;
                    }
                }
            }
            if !rows.is_empty() {
                let right = bx.map(|b| b.2).unwrap_or(w) as f64;
                rows = fill_shortcuts(&p, &g, rows, right);
            }
            let items = items_of(&rows);
            let (xa, xb) = bx.map(|b| (b.0, b.2)).unwrap_or((0, w));
            self.last_enabled = greyed_out(&g, &items, xa, xb).into_iter().map(|d| !d).collect();
            Ok((items, Some((w, h))))
        })();
        let _ = std::fs::remove_file(&p);
        r.unwrap_or((vec![], None))
    }

    /// A ☰ drawn near the window's top, in logical pixels from its
    /// geometry, or None.
    pub fn drawn_burger(&mut self) -> Option<(f64, f64)> {
        let p = self.shot()?;
        let r = (|| {
            let g = read_png(&p).ok()?;
            let k = match window_size(self.window) {
                Some((ww, _)) if ww != 0.0 => g.w as f64 / ww,
                _ => 1.0,
            };
            find_burger(&g, k, 80.0).map(|(x, y)| (x / k, y / k))
        })();
        let _ = std::fs::remove_file(&p);
        r
    }

    /// The window's drawn menu bar ([(title, (x, y))]; a drawn ☰ alone
    /// is [("Menu", (x, y))]) and the capture's scale (pixels per logical
    /// pixel), or ([], 1).
    pub fn bar(&mut self) -> (Vec<Title>, f64) {
        let Some(p) = self.shot() else { return (vec![], 1.0) };
        let r = (|| -> anyhow::Result<(Vec<Title>, f64)> {
            let g = read_png(&p)?;
            let k = match window_size(self.window) {
                Some((ww, _)) if ww != 0.0 => g.w as f64 / ww,
                _ => 1.0,
            };
            let mut bar = drawn_bar(&p, &g, (0, 0, g.w, g.h.min((80.0 * k) as usize)), k, 70.0)?;
            self.last_enabled = bar.iter().map(|(_, (cx, cy))| title_contrast(&g, *cx, *cy, k)).collect::<Vec<_>>()
                .pipe_greyed().into_iter().map(|d| !d).collect();
            if bar.is_empty() {
                // No drawn menu bar: a drawn ☰ is a one-menu bar.
                if let Some(at) = find_burger(&g, k, 80.0) {
                    bar = vec![("Menu".to_owned(), at)];
                }
            }
            Ok((bar, k))
        })();
        let _ = std::fs::remove_file(&p);
        r.unwrap_or((vec![], 1.0))
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(t: &str, x0: f64, y0: f64, x1: f64, y1: f64) -> Word {
        Word { t: t.into(), x0, y0, x1, y1 }
    }

    fn row(words: Vec<Word>) -> Row {
        let x0 = words.iter().map(|d| d.x0).fold(f64::INFINITY, f64::min);
        let x1 = words.iter().map(|d| d.x1).fold(f64::NEG_INFINITY, f64::max);
        let y0 = words.iter().map(|d| d.y0).fold(f64::INFINITY, f64::min);
        let y1 = words.iter().map(|d| d.y1).fold(f64::NEG_INFINITY, f64::max);
        let text = join_words(&words);
        Row { words, x0, y0, x1, y1, text }
    }

    #[test]
    fn ratio_like_difflib() {
        let r = |a: &str, b: &str| seq_ratio(&a.chars().collect::<Vec<_>>(), &b.chars().collect::<Vec<_>>());
        assert!((r("abcd", "bcde") - 0.75).abs() < 1e-9);
        assert!((r("configuration", "confiquration") - 24.0 / 26.0).abs() < 1e-9);
        assert_eq!(r("", ""), 1.0);
        assert!(same_text("Configuration", "Conf iguration"));
        assert!(same_text("Open", "Open File"));
        assert!(!same_text("Open", "Quit"));
    }

    #[test]
    fn key_tokens() {
        assert_eq!(fix_key_token("F1Z2+R"), "F12+R");
        assert_eq!(fix_key_token("Fi0"), "F10");
        assert_eq!(fix_key_token("Ctri+Z"), "Ctrl+Z");
        assert_eq!(fix_key_token("Ctr1+0"), "Ctrl+O");
        assert_eq!(fix_key_token("Hello"), "Hello");
    }

    #[test]
    fn tsv_rows() {
        let tsv = "level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext\n\
                   5\t1\t1\t1\t1\t1\t30\t30\t60\t30\t95.0\tOpen\n\
                   5\t1\t1\t1\t1\t2\t300\t33\t90\t27\t91.0\tCtrl+O\n\
                   5\t1\t1\t1\t1\t3\t30\t90\t60\t30\t20.0\tjunk\n\
                   5\t1\t1\t1\t1\t4\t30\t90\t60\t30\t80.0\tQuit\n";
        let rows = rows_from_tsv(tsv, 0.0, 0.0);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].text, "Open Ctrl+O");
        assert_eq!(rows[1].text, "Quit");
        let items = items_of(&rows);
        assert_eq!(items[0].0, "Open");
        assert_eq!(items[0].1, "Ctrl+O");
        assert_eq!(items[1], ("Quit".into(), "".into(), ((10.0 + 30.0) / 2.0, 35.0)));
    }

    /// The menu bar this reader finds on saved window strips (the menu
    /// survey's data/shots/top/*.png, the top 120 px of each window):
    ///   OCR_STRIPS=dir cargo test -p hearth-appmenu strips -- --ignored --nocapture
    #[test]
    #[ignore]
    fn strips() {
        let dir = std::env::var("OCR_STRIPS").expect("OCR_STRIPS");
        let only: Vec<String> = std::env::var("OCR_ONLY").map(|s| s.split(',').map(str::to_owned).collect()).unwrap_or_default();
        let mut paths: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.path()).collect();
        paths.sort();
        for p in paths {
            let name = p.file_stem().unwrap().to_string_lossy().into_owned();
            if !only.is_empty() && !only.contains(&name) {
                continue;
            }
            let Ok(g) = read_png(&p) else { continue };
            let rows = ocr_rows(&p, Some((0, 0, g.w, g.h.min(80)))).unwrap_or_default();
            let bar: Vec<String> = super::drawn_bar(&p, &g, (0, 0, g.w, g.h.min(80)), 1.0, 80.0).unwrap_or_default()
                .into_iter().map(|t| t.0).collect();
            let text: Vec<String> = rows.iter().map(|r| r.words.iter().map(|w| w.t.clone()).collect::<Vec<_>>().join(" ")).collect();
            println!("{name}\t{bar:?}\t{text:?}");
        }
    }

    #[test]
    fn drawn_bar() {
        let r = row(vec![w("File", 10.0, 5.0, 30.0, 15.0), w("Edit", 45.0, 5.0, 65.0, 15.0),
                         w("View", 80.0, 5.0, 100.0, 15.0), w("733", 200.0, 5.0, 220.0, 15.0)]);
        let bar = menu_bar(&[r], 1.0, 70.0);
        assert_eq!(bar.iter().map(|t| t.0.as_str()).collect::<Vec<_>>(), ["File", "Edit", "View"]);
        let prose = row(vec![w("Drag", 10.0, 5.0, 30.0, 15.0), w("Drop", 33.0, 5.0, 50.0, 15.0),
                             w("File", 53.0, 5.0, 70.0, 15.0), w("onto", 73.0, 5.0, 90.0, 15.0)]);
        assert!(menu_bar(&[prose], 1.0, 70.0).is_empty());
        // Furnace's all-lowercase ImGui bar.
        let lower = row(vec![w("file", 10.0, 5.0, 30.0, 15.0), w("edit", 45.0, 5.0, 65.0, 15.0),
                             w("settings", 80.0, 5.0, 120.0, 15.0), w("window", 135.0, 5.0, 165.0, 15.0),
                             w("help", 180.0, 5.0, 200.0, 15.0)]);
        assert_eq!(menu_bar(&[lower], 1.0, 70.0).iter().map(|t| t.0.as_str()).collect::<Vec<_>>(),
                   ["file", "edit", "settings", "window", "help"]);
        // Tabs aren't a bar.
        let tabs = row(vec![w("Profile", 10.0, 5.0, 40.0, 15.0), w("Notification", 55.0, 5.0, 105.0, 15.0),
                            w("Settings", 120.0, 5.0, 150.0, 15.0), w("About", 165.0, 5.0, 190.0, 15.0)]);
        assert!(menu_bar(&[tabs], 1.0, 70.0).is_empty());
        // Motif's underlined mnemonics: "’Eile Yiew Tools Data Preferences Help".
        let motif = row(vec![w("’Eile", 10.0, 5.0, 30.0, 15.0), w("Yiew", 45.0, 5.0, 65.0, 15.0),
                             w("Tools", 80.0, 5.0, 100.0, 15.0), w("Help", 115.0, 5.0, 135.0, 15.0)]);
        assert_eq!(menu_bar(&[motif], 1.0, 70.0).iter().map(|t| t.0.as_str()).collect::<Vec<_>>(),
                   ["File", "View", "Tools", "Help"]);
        let calc = row(vec![w("Calculator", 10.0, 5.0, 60.0, 15.0), w("Help", 75.0, 5.0, 95.0, 15.0)]);
        assert_eq!(menu_bar(&[calc], 1.0, 70.0).len(), 2);
        // Lowercase prose isn't a bar.
        let prose = row(vec![w("drag", 10.0, 5.0, 30.0, 15.0), w("your", 45.0, 5.0, 65.0, 15.0),
                             w("file", 80.0, 5.0, 100.0, 15.0), w("here", 115.0, 5.0, 135.0, 15.0)]);
        assert!(menu_bar(&[prose], 1.0, 70.0).is_empty());
    }

    #[test]
    fn burger_strokes() {
        let mut rows = vec![vec![255u8; 60]; 40];
        for y in [10usize, 16, 22] {
            for x in 20..40 {
                rows[y][x] = 0;
                rows[y + 1][x] = 0;
            }
        }
        let g = Grey { w: 60, h: 40, rows };
        assert_eq!(find_burger(&g, 1.0, 80.0), Some((30.0, 16.5)));
    }

    #[test]
    fn changed_block() {
        let a = Grey { w: 100, h: 100, rows: vec![vec![200u8; 100]; 100] };
        let mut b = a.clone();
        for y in 20..60 {
            for x in 30..80 {
                b.rows[y][x] = 20;
            }
        }
        assert_eq!(changed_box(Some(&a), &b), Some((28, 18, 82, 62)));
        assert_eq!(changed_box(Some(&a), &a), None);
    }

    #[test]
    fn png_roundtrip() {
        let g = Grey { w: 3, h: 2, rows: vec![vec![0, 128, 255], vec![10, 20, 30]] };
        let p = std::env::temp_dir().join(format!("hearth-ocr-test-{}.png", std::process::id()));
        write_grey_png(&p, &g).unwrap();
        let back = read_png(&p).unwrap();
        std::fs::remove_file(&p).unwrap();
        assert_eq!(back, g);
        let up = upscaled(&g, None);
        assert_eq!((up.w, up.h), (9, 6));
        assert_eq!(up.rows[0][..4], [0, 42, 85, 128]);
    }
}

#[cfg(test)]
mod tess_tests {
    /// HEARTH_TEST_OCR_IMAGE=png cargo test -p hearth-appmenu -- --ignored ocr_words
    #[test]
    #[ignore]
    fn ocr_words() {
        let p = std::env::var("HEARTH_TEST_OCR_IMAGE").expect("HEARTH_TEST_OCR_IMAGE");
        let tsv = super::tesseract_tsv(std::path::Path::new(&p)).expect("tesseract");
        println!("{tsv}");
        assert!(tsv.lines().count() > 3);
    }
}
