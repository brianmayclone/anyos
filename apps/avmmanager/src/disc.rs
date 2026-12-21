//! Small read-only ISO 9660 and Joliet data discs. Both directories point
//! to the same file extents. Only leaf names are visible to the guest.
use alloc::{format, string::String, vec, vec::Vec};

pub const BLOCK: usize = 2048;
pub const HEADER: usize = 25 * BLOCK;
// Two special entries and ten maximum length Joliet records fit in one block.
pub const MAX_FILES: usize = 10;

fn both16(dst: &mut [u8], n: u16) {
    dst[..2].copy_from_slice(&n.to_le_bytes());
    dst[2..4].copy_from_slice(&n.to_be_bytes());
}

fn both32(dst: &mut [u8], n: usize) {
    dst[..4].copy_from_slice(&(n as u32).to_le_bytes());
    dst[4..8].copy_from_slice(&(n as u32).to_be_bytes());
}

fn record(dst: &mut [u8], extent: usize, size: usize, name: &[u8], dir: bool) -> usize {
    let n = (33 + name.len()).next_multiple_of(2);
    dst[0] = n as u8;
    both32(&mut dst[2..], extent);
    both32(&mut dst[10..], size);
    dst[18..25].copy_from_slice(&[80, 1, 1, 0, 0, 0, 0]);
    dst[25] = if dir { 2 } else { 0 };
    both16(&mut dst[28..], 1);
    dst[32] = name.len() as u8;
    dst[33..33 + name.len()].copy_from_slice(name);
    n
}

fn ucs2(name: &str) -> Vec<u8> {
    name.encode_utf16().flat_map(u16::to_be_bytes).collect()
}

fn label(dst: &mut [u8], text: &str, wide: bool) {
    if wide {
        for pair in dst.chunks_exact_mut(2) {
            pair.copy_from_slice(&[0, 32]);
        }
        let bytes = ucs2(text);
        dst[..bytes.len()].copy_from_slice(&bytes);
    } else {
        dst.fill(32);
        dst[..text.len()].copy_from_slice(text.as_bytes());
    }
}

fn ascii_name(index: usize, name: &str) -> String {
    let (base, ext) = name.rsplit_once('.').unwrap_or((name, ""));
    let sanitize = |part: &str, n| {
        part.chars()
            .take(n)
            .map(|c| {
                if c.is_ascii_alphanumeric() {
                    c.to_ascii_uppercase()
                } else {
                    '_'
                }
            })
            .collect::<String>()
    };
    format!("{:02}_{}.{};1", index, sanitize(base, 18), sanitize(ext, 8))
}

/// Returns the complete metadata and the total size, including sector padding.
/// Append the files in their original order, padding each to a block boundary.
pub fn build(files: &[(String, usize)], limit: usize) -> Option<(Vec<u8>, usize)> {
    if files.is_empty() || files.len() > MAX_FILES {
        return None;
    }
    let mut total = HEADER;
    let mut starts = Vec::new();
    for (i, (name, size)) in files.iter().enumerate() {
        if name.is_empty()
            || name.chars().count() > 64
            || name.ends_with(['.', ' '])
            || name
                .chars()
                .any(|c| c.is_control() || c as u32 >= 0xfffe || "\\/:;*?\"<>|".contains(c))
            || files[..i]
                .iter()
                .any(|(s, _)| s.to_lowercase() == name.to_lowercase())
        {
            return None;
        }
        starts.push(total / BLOCK);
        total = total.checked_add(size.checked_next_multiple_of(BLOCK)?)?;
        if total > limit || total > u32::MAX as usize {
            return None;
        }
    }
    let mut header = vec![0; HEADER];
    for (sector, kind) in [(16, 1), (17, 2), (18, 255)] {
        let v = &mut header[sector * BLOCK..][..BLOCK];
        v[0] = kind;
        v[1..7].copy_from_slice(b"CD001\x01");
        if kind == 255 {
            continue;
        }
        let wide = kind == 2;
        let root = 23 + usize::from(wide);
        let path = 19 + 2 * usize::from(wide);
        label(&mut v[8..40], "ANYOS", wide);
        label(&mut v[40..72], "AVM FILES", wide);
        both32(&mut v[80..], total / BLOCK);
        if wide {
            v[88..91].copy_from_slice(b"%/E");
        }
        both16(&mut v[120..], 1);
        both16(&mut v[124..], 1);
        both16(&mut v[128..], BLOCK as u16);
        both32(&mut v[132..], 10);
        v[140..144].copy_from_slice(&(path as u32).to_le_bytes());
        v[148..152].copy_from_slice(&((path + 1) as u32).to_be_bytes());
        record(&mut v[156..], root, BLOCK, &[0], true);
        label(&mut v[190..813], "", wide);
        for date in v[813..881].chunks_exact_mut(17) {
            date[..16].fill(b'0');
        }
        v[881] = 1;
        for (i, big) in [(path, false), (path + 1, true)] {
            let p = &mut header[i * BLOCK..];
            p[0] = 1;
            p[if big { 5 } else { 2 }] = root as u8;
            p[if big { 7 } else { 6 }] = 1;
        }
        let dir = &mut header[root * BLOCK..][..BLOCK];
        let mut offset = record(dir, root, BLOCK, &[0], true);
        offset += record(&mut dir[offset..], root, BLOCK, &[1], true);
        let mut order: Vec<_> = (0..files.len()).collect();
        if wide {
            order.sort_unstable_by_key(|i| &files[*i].0);
        }
        for i in order {
            let (name, size) = &files[i];
            let encoded = if wide {
                ucs2(name)
            } else {
                ascii_name(i, name).into_bytes()
            };
            offset += record(&mut dir[offset..], starts[i], *size, &encoded, false);
        }
    }
    Some((header, total))
}
