//! GVDB files (dconf's user database, GResource bundles) read in process:
//! glib's gvdb-format.h. Every value item of the root table by full name,
//! as raw serialized GVariant bytes, plus whether the file is byteswapped.

fn u32_at(b: &[u8], off: usize, swap: bool) -> Option<u32> {
    let w: [u8; 4] = b.get(off..off + 4)?.try_into().ok()?;
    Some(if swap { u32::from_be_bytes(w) } else { u32::from_le_bytes(w) })
}

fn u16_at(b: &[u8], off: usize, swap: bool) -> Option<u16> {
    let w: [u8; 2] = b.get(off..off + 2)?.try_into().ok()?;
    Some(if swap { u16::from_be_bytes(w) } else { u16::from_le_bytes(w) })
}

/// (byteswapped, [(full name, value bytes)]) for the root table's 'v'
/// items; None if `b` isn't a GVDB file.
pub fn values(b: &[u8]) -> Option<(bool, Vec<(String, &[u8])>)> {
    let swap = match b.get(0..8)? {
        b"GVariant" => false,
        b"raVGtnai" => true,
        _ => return None,
    };
    let (start, end) = (u32_at(b, 16, swap)? as usize, u32_at(b, 20, swap)? as usize);
    if end > b.len() || start + 8 > end { return Some((swap, Vec::new())); }
    let n_bloom = (u32_at(b, start, swap)? & ((1 << 27) - 1)) as usize;
    let n_buckets = u32_at(b, start + 4, swap)? as usize;
    let items = start + 8 + 4 * n_bloom + 4 * n_buckets;
    if items > end { return Some((swap, Vec::new())); }
    struct Item { parent: u32, name: String, kind: u8, vs: usize, ve: usize }
    let list: Vec<Item> = (0..(end - items) / 24).map(|i| {
        let o = items + i * 24;
        let ks = u32_at(b, o + 8, swap).unwrap_or(0) as usize;
        let kl = u16_at(b, o + 12, swap).unwrap_or(0) as usize;
        Item {
            parent: u32_at(b, o + 4, swap).unwrap_or(u32::MAX),
            name: b.get(ks..ks + kl).map(|s| String::from_utf8_lossy(s).into_owned()).unwrap_or_default(),
            kind: b.get(o + 14).copied().unwrap_or(0),
            vs: u32_at(b, o + 16, swap).unwrap_or(0) as usize,
            ve: u32_at(b, o + 20, swap).unwrap_or(0) as usize,
        }
    }).collect();
    let full = |mut i: usize| -> String {
        let mut parts = Vec::new();
        for _ in 0..64 {
            parts.push(list[i].name.as_str());
            let p = list[i].parent as usize;
            if list[i].parent == u32::MAX || p >= list.len() { break; }
            i = p;
        }
        parts.reverse();
        parts.concat()
    };
    let out = list.iter().enumerate()
        .filter(|(_, it)| it.kind == b'v' && it.vs <= it.ve && it.ve <= b.len())
        .map(|(i, it)| (full(i), &b[it.vs..it.ve])).collect();
    Some((swap, out))
}
