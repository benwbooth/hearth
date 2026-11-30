//! Hugging Face downloads for Get More, straight over HTTP (the Python hub
//! ran `hf download`). Whole repos go into the standard cache layout
//! (~/.cache/huggingface/hub/models--org--name/{blobs,snapshots/<commit>,
//! refs/main}, as huggingface_hub writes it), so Python apps, ComfyUI,
//! faster-whisper and the inventory find them as if `hf download` had run;
//! LM Studio's picks go to plain files in its own folder (`--local-dir`).
//!
//! A file downloads to `<blob>.incomplete` and resumes from there with a
//! Range request; it's renamed into place when complete. Gated repos use the
//! user's token (HF_TOKEN, else the file `hf auth login` writes).

use crate::models::{hf_cache_dir, hf_token, http_json};
use crate::util::*;
use anyhow::{bail, Context, Result};
use serde_json::Value;
use std::io::{Read, Write};

pub type Progress<'a> = &'a dyn Fn(&str, i64, i64, &str);

pub struct RepoFile {
    pub name: String,
    pub size: i64,
    /// The blob's name in the cache: the LFS sha256, else the git blob id.
    pub etag: String,
}

/// The repo's commit and files at `revision` (?blobs=true lists sizes and ids).
pub fn repo_files(repo: &str, revision: &str) -> Result<(String, Vec<RepoFile>)> {
    let url = format!("https://huggingface.co/api/models/{}/revision/{}?blobs=true", quote(repo, "/"), quote(revision, ""));
    let d = http_json(&url, 30.0).map_err(|e| explain(repo, e))?;
    parse_repo(&d)
}

pub fn parse_repo(d: &Value) -> Result<(String, Vec<RepoFile>)> {
    let sha = d.s("sha").to_string();
    if sha.is_empty() { bail!("Hugging Face didn't say which commit to download"); }
    let files = d.arr("siblings").iter().filter(|s| !s.s("rfilename").is_empty()).map(|s| {
        let lfs = s.g("lfs");
        let etag = if lfs.t("sha256") { lfs.s("sha256").to_string() } else { s.s("blobId").to_string() };
        let size = if s.has("size") { s.i("size") } else { lfs.i("size") };
        RepoFile { name: s.s("rfilename").into(), size, etag }
    }).collect();
    Ok((sha, files))
}

fn explain(repo: &str, e: anyhow::Error) -> anyhow::Error {
    if let Some(HttpError::Status(code, _, _)) = e.downcast_ref::<HttpError>() {
        match code {
            401 | 403 => return anyhow::anyhow!("{repo} is gated: accept its terms on huggingface.co and sign in (hf auth login)"),
            404 => return anyhow::anyhow!("{repo} isn't on Hugging Face (or it's private)"),
            _ => {}
        }
    }
    e
}

/// The cache folder of a repo.
pub fn repo_dir(hub: &str, repo: &str) -> String {
    format!("{hub}/models--{}", repo.replace('/', "--"))
}

/// The relative link from a snapshot file to its blob
/// (`../../blobs/<etag>`, one more `../` per folder in the file's name).
pub fn blob_link(name: &str, etag: &str) -> String {
    let depth = name.matches('/').count();
    format!("{}blobs/{etag}", "../".repeat(depth + 2))
}

/// Download a whole repo into the Hugging Face cache.
pub fn download_repo(repo: &str, progress: Progress) -> Result<()> {
    download_repo_to(&hf_cache_dir(), repo, "https://huggingface.co", progress)
}

pub fn download_repo_to(hub: &str, repo: &str, site: &str, progress: Progress) -> Result<()> {
    progress("downloading", 0, 0, "");
    let (sha, files) = if site == "https://huggingface.co" { repo_files(repo, "main")? } else {
        let d = http_json(&format!("{site}/api/models/{repo}/revision/main?blobs=true"), 30.0)?;
        parse_repo(&d)?
    };
    let dir = repo_dir(hub, repo);
    let blobs = format!("{dir}/blobs");
    let snap = format!("{dir}/snapshots/{sha}");
    std::fs::create_dir_all(&blobs)?;
    std::fs::create_dir_all(&snap)?;
    let total: i64 = files.iter().map(|f| f.size).sum();
    let mut done: i64 = 0;
    for f in &files {
        if f.etag.is_empty() || f.name.contains("..") { continue; }
        let blob = format!("{blobs}/{}", f.etag);
        let link = format!("{snap}/{}", f.name);
        if !exists(&blob) {
            let url = format!("{site}/{repo}/resolve/{sha}/{}", quote(&f.name, "/"));
            fetch(&url, &blob, f.size, done, total, progress).map_err(|e| explain(repo, e))
                .with_context(|| format!("downloading {}", f.name))?;
        }
        done += f.size;
        progress("downloading", done, total, "");
        std::fs::create_dir_all(dirname(&link))?;
        let _ = std::fs::remove_file(&link);
        std::os::unix::fs::symlink(blob_link(&f.name, &f.etag), &link)?;
    }
    std::fs::create_dir_all(format!("{dir}/refs"))?;
    std::fs::write(format!("{dir}/refs/main"), &sha)?;
    Ok(())
}

/// Download some files of a repo as plain files into `dest`
/// (`hf download REPO FILES --local-dir DEST`).
pub fn download_files(repo: &str, names: &[String], dest: &str, progress: Progress) -> Result<()> {
    progress("downloading", 0, 0, "");
    let (sha, files) = repo_files(repo, "main")?;
    let want: Vec<&RepoFile> = files.iter().filter(|f| names.contains(&f.name)).collect();
    if want.len() != names.len() {
        let missing: Vec<&String> = names.iter().filter(|n| !files.iter().any(|f| &f.name == *n)).collect();
        bail!("{repo} has no {}", missing.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", "));
    }
    let total: i64 = want.iter().map(|f| f.size).sum();
    let mut done = 0;
    for f in want {
        if f.name.contains("..") { continue; }
        let out = format!("{dest}/{}", f.name);
        std::fs::create_dir_all(dirname(&out))?;
        if file_size(&out).map(|s| s as i64) != Some(f.size) {
            let url = format!("https://huggingface.co/{repo}/resolve/{sha}/{}", quote(&f.name, "/"));
            fetch(&url, &out, f.size, done, total, progress).map_err(|e| explain(repo, e))
                .with_context(|| format!("downloading {}", f.name))?;
        }
        done += f.size;
        progress("downloading", done, total, "");
    }
    Ok(())
}

/// One file to `out`, through `out.incomplete` (resumed when it's there).
fn fetch(url: &str, out: &str, size: i64, before: i64, total: i64, progress: Progress) -> Result<()> {
    let part = format!("{out}.incomplete");
    let have = file_size(&part).unwrap_or(0) as i64;
    let auth = if url.starts_with("https://huggingface.co/") { hf_token().map(|t| format!("Bearer {t}")) } else { None };
    let range = format!("bytes={have}-");
    let mut headers: Vec<(&str, &str)> = Vec::new();
    if let Some(a) = &auth { headers.push(("Authorization", a)); }
    if have > 0 && (size == 0 || have < size) { headers.push(("Range", &range)); }
    let mut resp = send("GET", url, None, &headers, None)?;
    let status = resp.status().as_u16();
    if status >= 400 {
        return Err(HttpError::Status(status, reason_phrase(status).into(), vec![]).into());
    }
    let resumed = status == 206;
    let mut f = std::fs::OpenOptions::new().create(true).write(true).append(resumed).truncate(!resumed).open(&part)?;
    let mut got = if resumed { have } else { 0 };
    let mut rd = resp.body_mut().with_config().limit(u64::MAX).reader();
    let mut buf = vec![0u8; 1 << 20];
    let mut last = now();
    loop {
        let n = rd.read(&mut buf)?;
        if n == 0 { break; }
        f.write_all(&buf[..n])?;
        got += n as i64;
        if now() - last > 0.5 {
            last = now();
            progress("downloading", before + got, total, "");
        }
    }
    f.flush()?;
    drop(f);
    if size > 0 && got != size { bail!("the download stopped at {got} of {size} bytes"); }
    std::fs::rename(&part, out)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn cache_layout() {
        assert_eq!(repo_dir("/h", "Org/Name"), "/h/models--Org--Name");
        assert_eq!(blob_link("config.json", "abc"), "../../blobs/abc");
        assert_eq!(blob_link("a/b/model.bin", "e"), "../../../../blobs/e");
        let (sha, files) = parse_repo(&json!({"sha": "c0ffee", "siblings": [
            {"rfilename": "config.json", "size": 10, "blobId": "gitsha"},
            {"rfilename": "model.safetensors", "size": 99, "blobId": "x", "lfs": {"sha256": "lfssha", "size": 99}}]})).unwrap();
        assert_eq!(sha, "c0ffee");
        assert_eq!((files[0].etag.as_str(), files[1].etag.as_str(), files[1].size), ("gitsha", "lfssha", 99));
    }

    /// A stand-in Hugging Face: the repo's file list and its files, one of
    /// them in a folder; the download lands in the cache layout.
    #[test]
    fn downloads_into_the_cache_layout() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for c in l.incoming() {
                let mut s = c.unwrap();
                let req = crate::api::read_request(&s).unwrap();
                let body: Vec<u8> = if req.path.starts_with("/api/models/org/m/revision/main") {
                    crate::util::dumps(&json!({"sha": "c0ffee", "siblings": [
                        {"rfilename": "config.json", "size": 2, "blobId": "b1"},
                        {"rfilename": "sub/w.bin", "size": 5, "blobId": "x", "lfs": {"sha256": "s256", "size": 5}}]}), &PY).into_bytes()
                } else if req.path == "/org/m/resolve/c0ffee/config.json" { b"{}".to_vec() }
                else if req.path == "/org/m/resolve/c0ffee/sub/w.bin" { b"hello".to_vec() }
                else { b"no".to_vec() };
                let _ = crate::api::head(&mut s, 200, &[("Content-Length", body.len().to_string())]);
                let _ = s.write_all(&body);
            }
        });
        let hub = std::env::temp_dir().join(format!("hearth-hfdl-{}", std::process::id()));
        let hub = hub.to_string_lossy().into_owned();
        let seen = std::sync::Mutex::new(Vec::new());
        download_repo_to(&hub, "org/m", &format!("http://127.0.0.1:{port}"), &|_, d, t, _| seen.lock().unwrap().push((d, t))).unwrap();
        let d = format!("{hub}/models--org--m");
        assert_eq!(std::fs::read_to_string(format!("{d}/refs/main")).unwrap(), "c0ffee");
        assert_eq!(std::fs::read_to_string(format!("{d}/snapshots/c0ffee/sub/w.bin")).unwrap(), "hello");
        assert_eq!(std::fs::read_link(format!("{d}/snapshots/c0ffee/sub/w.bin")).unwrap().to_string_lossy(), "../../../blobs/s256");
        assert_eq!(std::fs::read_to_string(format!("{d}/blobs/b1")).unwrap(), "{}");
        assert_eq!(seen.lock().unwrap().last(), Some(&(7, 7)));
        std::fs::remove_dir_all(&hub).unwrap();
    }
}
