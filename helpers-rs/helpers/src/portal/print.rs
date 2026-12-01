//! The Print portal's CUPS side: the printers (hearth-printers list), each
//! one's paper (lpoptions), GTK's print settings / page setup for what the
//! sheet chose, and the job itself (lp, with the app's document on stdin).

use hearth_common::{Value, json};
use std::os::fd::{AsRawFd, OwnedFd};
use std::time::Duration;

use super::log;

/// One print job as the sheet chose it.
#[derive(Debug, Clone, PartialEq)]
pub struct Job {
    pub printer: String,
    pub copies: i64,
    pub pages: String,
    pub duplex: String,
    pub orientation: String,
    /// the answer's "color" as it came (only `false` matters)
    pub color: Value,
    pub media: String,
}

/// {"default": name, "printers": [{"value", "label", "state", "media"}]}
pub fn list_printers() -> Value {
    let ran = hearth_common::proc::run(&["hearth-printers", "list"], Duration::from_secs(10), None);
    let data: Option<Value> = match ran {
        hearth_common::proc::Ran::Done { stdout, .. } => stdout.trim().lines().last()
            .and_then(|l| serde_json::from_str(l).ok()),
        _ => None,
    };
    let Some(data) = data.filter(Value::is_object) else {
        log("printers: no list");
        return json!({"default": "", "printers": []});
    };
    let s = |p: &Value, k: &str| p.get(k).and_then(Value::as_str).unwrap_or("").to_owned();
    let mut printers = Vec::new();
    for p in data.get("printers").and_then(Value::as_array).cloned().unwrap_or_default() {
        let name = s(&p, "name");
        let info = s(&p, "info");
        printers.push(json!({"value": name, "label": if info.is_empty() { name.clone() } else { info },
                             "state": s(&p, "state"), "media": printer_media(&name)}));
    }
    let mut default = s(&data, "default");
    if default.is_empty() {
        default = printers.first().and_then(|p| p["value"].as_str()).unwrap_or("").to_owned();
    }
    json!({"default": default, "printers": printers})
}

/// The printer's default paper (`media=` in lpoptions).
fn printer_media(name: &str) -> String {
    if let hearth_common::proc::Ran::Done { stdout, .. } =
        hearth_common::proc::run(&["lpoptions", "-p", name], Duration::from_secs(5), None) {
        for tok in shlex::split(&stdout).unwrap_or_default() {
            if let Some(m) = tok.strip_prefix("media=") { return m.to_owned(); }
        }
    }
    String::new()
}

/// PWG self-describing name -> (GTK/PPD name, label, width mm, height mm)
const PAPER: &[(&str, (&str, &str, f64, f64))] = &[
    ("na_letter_8.5x11in", ("Letter", "US Letter", 215.9, 279.4)),
    ("na_legal_8.5x14in", ("Legal", "US Legal", 215.9, 355.6)),
    ("iso_a4_210x297mm", ("A4", "A4", 210.0, 297.0)),
    ("iso_a5_148x210mm", ("A5", "A5", 148.0, 210.0)),
    ("iso_a3_297x420mm", ("A3", "A3", 297.0, 420.0)),
];

pub fn paper_for(media: &str) -> (String, String, f64, f64) {
    let own = |p: &(&str, &str, f64, f64)| (p.0.to_owned(), p.1.to_owned(), p.2, p.3);
    if let Some((_, p)) = PAPER.iter().find(|(k, _)| *k == media) { return own(p); }
    // Any other PWG name: its last part is the size ("4x6in", "100x150mm").
    let size = if media.is_empty() { "" } else { media.rsplit('_').next().unwrap_or("") };
    for (unit, mm) in [("in", 25.4), ("mm", 1.0)] {
        if let Some(dims) = size.strip_suffix(unit) {
            let parts: Vec<Option<f64>> = dims.split('x').map(py_float).collect();
            if let [Some(w), Some(h)] = parts[..] {
                return (media.to_owned(), media.to_owned(), w * mm, h * mm);
            }
        }
    }
    own(&PAPER[0].1)
}

/// Python's float() of a string.
fn py_float(s: &str) -> Option<f64> {
    let t = s.trim().replace('_', "");
    if t.is_empty() { return None; }
    t.parse().ok()
}

/// Python's int() of a string: whitespace, a sign, underscores between digits.
pub fn py_int_str(s: &str) -> Option<i64> {
    let t = s.trim();
    if t.starts_with('_') || t.ends_with('_') || t.contains("__") { return None; }
    t.replace('_', "").parse().ok()
}

/// "1-3,5" (pages as people count them) -> ["0-2", "4"].
pub fn gtk_ranges(pages: &str) -> Vec<String> {
    let mut out = Vec::new();
    for part in pages.split(',') {
        let (a, b, dash) = match part.split_once('-') { Some((a, b)) => (a, b, true), None => (part, "", false) };
        let Some(lo) = py_int_str(a) else { continue };
        let hi = if dash && !b.is_empty() { match py_int_str(b) { Some(h) => h, None => continue } } else { lo };
        out.push(if hi != lo { format!("{}-{}", lo - 1, hi - 1) } else { format!("{}", lo - 1) });
    }
    out
}

/// GTK's print settings for the job (all strings).
pub fn gtk_print_settings(job: &Job) -> Vec<(&'static str, String)> {
    let mut s = vec![("printer", job.printer.clone()), ("n-copies", job.copies.to_string()),
                     ("orientation", job.orientation.clone()), ("output-file-format", "pdf".into())];
    if !job.pages.is_empty() {
        s.push(("print-pages", "ranges".into()));
        // GTK's page ranges count from 0.
        s.push(("page-ranges", gtk_ranges(&job.pages).join(",")));
    } else {
        s.push(("print-pages", "all".into()));
    }
    if !job.duplex.is_empty() {
        s.push(("duplex", match job.duplex.as_str() { "long" => "vertical", "short" => "horizontal", _ => "simplex" }.into()));
    }
    s
}

pub enum Setup { S(String), D(f64) }

pub fn gtk_page_setup(job: &Job) -> Vec<(&'static str, Setup)> {
    let (name, label, w, h) = paper_for(&job.media);
    let m = 6.35;
    vec![("PPDName", Setup::S(name.clone())), ("Name", Setup::S(name)), ("DisplayName", Setup::S(label)),
         ("Width", Setup::D(w)), ("Height", Setup::D(h)),
         ("MarginTop", Setup::D(m)), ("MarginBottom", Setup::D(m)),
         ("MarginLeft", Setup::D(m)), ("MarginRight", Setup::D(m)),
         ("Orientation", Setup::S(job.orientation.clone()))]
}

pub fn lp_argv(title: &str, job: &Job) -> Vec<String> {
    let mut argv: Vec<String> = vec!["lp".into(), "-d".into(), job.printer.clone(), "-n".into(), job.copies.to_string(),
        "-t".into(), if title.is_empty() { "Document".into() } else { title.to_owned() }];
    if job.duplex == "long" || job.duplex == "short" {
        argv.extend(["-o".into(), format!("sides=two-sided-{}-edge", job.duplex)]);
    } else if job.duplex == "none" {
        argv.extend(["-o".into(), "sides=one-sided".into()]);
    }
    if job.color == Value::Bool(false) {
        argv.extend(["-o".into(), "print-color-mode=monochrome".into()]);
    }
    argv
}

/// Send the app's document (already laid out by it, only the chosen pages)
/// to CUPS with lp.
pub fn run_print(fd: &OwnedFd, title: &str, job: &Job) -> bool {
    let argv = lp_argv(title, job);
    unsafe { libc::lseek(fd.as_raw_fd(), 0, libc::SEEK_SET); }
    let stdin = match fd.try_clone() { Ok(f) => f, Err(e) => { log(&format!("lp: {e}")); return false } };
    let child = std::process::Command::new(&argv[0]).args(&argv[1..])
        .stdin(std::process::Stdio::from(stdin))
        .stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped())
        .spawn();
    let child = match child { Ok(c) => c, Err(e) => { log(&format!("lp: {e}")); return false } };
    // wait_with_output with a 60 s limit
    let (tx, rx) = std::sync::mpsc::channel();
    let pid = child.id();
    std::thread::spawn(move || { let _ = tx.send(child.wait_with_output()); });
    match rx.recv_timeout(Duration::from_secs(60)) {
        Ok(Ok(out)) => {
            let so = String::from_utf8_lossy(&out.stdout).into_owned();
            let se = String::from_utf8_lossy(&out.stderr).into_owned();
            log(&format!("print: {} -> {}", argv.join(" "), if so.is_empty() { se } else { so }.trim()));
            out.status.success()
        }
        Ok(Err(e)) => { log(&format!("lp: {e}")); false }
        Err(_) => {
            unsafe { libc::kill(pid as i32, libc::SIGKILL); }
            log(&format!("lp: Command '{argv:?}' timed out after 60 seconds"));
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job() -> Job {
        Job { printer: "P".into(), copies: 2, pages: "1-3,5".into(), duplex: "long".into(),
              orientation: "portrait".into(), color: Value::Bool(false), media: "na_index-4x6_4x6in".into() }
    }

    #[test]
    fn ranges() {
        assert_eq!(gtk_ranges("1-3,5,x,7-"), vec!["0-2", "4", "6"]);
        assert_eq!(gtk_ranges("2-2"), vec!["1"]);
    }

    #[test]
    fn paper() {
        assert_eq!(paper_for("iso_a4_210x297mm").0, "A4");
        let (n, _, w, h) = paper_for("na_index-4x6_4x6in");
        assert_eq!((n.as_str(), w, h), ("na_index-4x6_4x6in", 4.0 * 25.4, 6.0 * 25.4));
        assert_eq!(paper_for("").0, "Letter");
        assert_eq!(paper_for("weird_1x2x3mm").0, "Letter");
    }

    #[test]
    fn settings_and_argv() {
        let s = gtk_print_settings(&job());
        assert!(s.contains(&("page-ranges", "0-2,4".into())));
        assert!(s.contains(&("duplex", "vertical".into())));
        assert_eq!(lp_argv("", &job()), ["lp", "-d", "P", "-n", "2", "-t", "Document",
            "-o", "sides=two-sided-long-edge", "-o", "print-color-mode=monochrome"]);
    }
}
