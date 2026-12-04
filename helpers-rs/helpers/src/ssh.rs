//! SSH keys in process (CLAUDE.md: no ssh-add/ssh-keygen): the agent
//! protocol over $SSH_AUTH_SOCK (list, remove) and public key files read
//! for what `ssh-keygen -lf` prints (bits, SHA256 fingerprint, comment, type).

use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::time::Duration;

use base64::Engine;
use sha2::Digest;

const REQUEST_IDENTITIES: u8 = 11;
const IDENTITIES_ANSWER: u8 = 12;
const REMOVE_IDENTITY: u8 = 18;
const SUCCESS: u8 = 6;

fn put_string(buf: &mut Vec<u8>, s: &[u8]) {
    buf.extend((s.len() as u32).to_be_bytes());
    buf.extend(s);
}

fn take_string<'a>(b: &mut &'a [u8]) -> Option<&'a [u8]> {
    let n = u32::from_be_bytes(b.get(..4)?.try_into().ok()?) as usize;
    let s = b.get(4..4 + n)?;
    *b = &b[4 + n..];
    Some(s)
}

fn agent(msg: &[u8]) -> Result<Vec<u8>, String> {
    let path = hearth_common::env("SSH_AUTH_SOCK").ok_or("No SSH agent (SSH_AUTH_SOCK isn't set).")?;
    let mut s = UnixStream::connect(&path).map_err(|e| format!("The SSH agent isn't answering: {e}"))?;
    let _ = s.set_read_timeout(Some(Duration::from_secs(10)));
    let mut out = (msg.len() as u32).to_be_bytes().to_vec();
    out.extend(msg);
    s.write_all(&out).map_err(|e| e.to_string())?;
    let mut len = [0u8; 4];
    s.read_exact(&mut len).map_err(|e| e.to_string())?;
    let mut reply = vec![0u8; u32::from_be_bytes(len) as usize];
    s.read_exact(&mut reply).map_err(|e| e.to_string())?;
    Ok(reply)
}

/// "SHA256:..." for a public key blob, as ssh-keygen and ssh-add print it.
pub fn fingerprint(blob: &[u8]) -> String {
    format!("SHA256:{}", base64::engine::general_purpose::STANDARD_NO_PAD.encode(sha2::Sha256::digest(blob)))
}

/// The fingerprints of the keys the agent holds (`ssh-add -l`).
pub fn agent_fingerprints() -> Vec<String> {
    let Ok(reply) = agent(&[REQUEST_IDENTITIES]) else { return Vec::new() };
    let mut b = &reply[..];
    if b.first() != Some(&IDENTITIES_ANSWER) { return Vec::new(); }
    b = &b[1..];
    let Some(n) = b.get(..4).and_then(|x| x.try_into().ok()).map(u32::from_be_bytes) else { return Vec::new() };
    b = &b[4..];
    let mut out = Vec::new();
    for _ in 0..n {
        let (Some(blob), Some(_comment)) = (take_string(&mut b), take_string(&mut b)) else { break };
        out.push(fingerprint(blob));
    }
    out
}

/// Removes the key in public key file `pub_path` from the agent (`ssh-add -d`).
pub fn agent_remove(pub_path: &str) -> Result<(), String> {
    let (blob, _) = read_public(pub_path).ok_or_else(|| format!("{pub_path}: not a public key"))?;
    let mut msg = vec![REMOVE_IDENTITY];
    put_string(&mut msg, &blob);
    match agent(&msg)?.first() {
        Some(&SUCCESS) => Ok(()),
        _ => Err("The agent doesn't hold that key.".into()),
    }
}

/// (blob, comment) of an OpenSSH public key file ("type base64 comment").
fn read_public(path: &str) -> Option<(Vec<u8>, String)> {
    let text = std::fs::read_to_string(path).ok()?;
    let line = text.lines().find(|l| !l.trim().is_empty() && !l.starts_with('#'))?;
    let mut parts = line.split_whitespace();
    let _ty = parts.next()?;
    let blob = base64::engine::general_purpose::STANDARD.decode(parts.next()?).ok()?;
    Some((blob, parts.collect::<Vec<_>>().join(" ")))
}

/// What `ssh-keygen -lf FILE` shows: (bits, fingerprint, comment, type),
/// type as "ED25519", "RSA", "ECDSA", ... Empty strings if unreadable.
pub fn describe(pub_path: &str) -> (String, String, String, String) {
    let Some((blob, comment)) = read_public(pub_path) else { return Default::default() };
    let mut b = &blob[..];
    let algo = take_string(&mut b).map(|s| String::from_utf8_lossy(s).into_owned()).unwrap_or_default();
    let (bits, ktype) = match algo.as_str() {
        "ssh-ed25519" => (256, "ED25519"),
        "sk-ssh-ed25519@openssh.com" => (256, "ED25519-SK"),
        "ssh-rsa" => {
            let _e = take_string(&mut b);
            let n = take_string(&mut b).unwrap_or(&[]);
            let n = &n[n.iter().position(|&x| x != 0).unwrap_or(n.len())..];
            let bits = if n.is_empty() { 0 } else { (n.len() - 1) * 8 + (8 - n[0].leading_zeros() as usize) };
            (bits, "RSA")
        }
        a if a.starts_with("ecdsa-sha2-nistp") => (a["ecdsa-sha2-nistp".len()..].parse().unwrap_or(0), "ECDSA"),
        a if a.starts_with("sk-ecdsa-sha2-nistp256") => (256, "ECDSA-SK"),
        "ssh-dss" => (1024, "DSA"),
        _ => (0, "UNKNOWN"),
    };
    let comment = if comment.is_empty() { "no comment".to_string() } else { comment };
    (bits.to_string(), fingerprint(&blob), comment, ktype.to_string())
}
