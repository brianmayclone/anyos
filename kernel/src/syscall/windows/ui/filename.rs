//! Single-selection OPENFILENAMEW results. Offsets count UTF-16 code units.
extern crate alloc;
use alloc::{string::String, vec::Vec};

pub fn selected_path(path: &str, extension: &str) -> Option<String> {
    // Native dialogs use a 256-byte path buffer. Never accept clipped names.
    if !path.starts_with('/')
        || path.len() >= 256
        || path.contains(['\0', '\\', ':', '*', '?'])
        || path[1..]
            .split('/')
            .any(|part| matches!(part, "" | "." | ".."))
    {
        return None;
    }
    let mut result = String::from(path);
    if !extension.is_empty() && !path.rsplit('/').next()?.contains('.') {
        if extension.contains(['/', '\\', ':', '*', '?', '\0', '.']) {
            return None;
        }
        result.push('.');
        result.push_str(extension);
    }
    (result.len() < 256).then_some(result)
}

pub fn offsets(path: &str) -> (u16, u16) {
    let name = path.rsplit(['/', '\\']).next().unwrap_or("");
    let start = path[..path.len() - name.len()].encode_utf16().count() as u16;
    let ext = name.rsplit_once('.').map_or(0, |(stem, _)| {
        start + stem.encode_utf16().count() as u16 + 1
    });
    (start, ext)
}

pub fn select_filter(path: &str, filters: &[String], current: u32) -> Option<u32> {
    // Several encodings can be offered for the same file type. Keep a
    // matching selection, otherwise choose the first explicit extension.
    let ext = path.rsplit('/').next()?.rsplit_once('.')?.1;
    let mut first = None;
    for (i, pattern) in filters.iter().enumerate() {
        if pattern.split(';').any(|p| {
            p.trim()
                .strip_prefix("*.")
                .is_some_and(|p| p.eq_ignore_ascii_case(ext))
        }) {
            let index = i as u32 + 1;
            if index == current {
                return Some(index);
            }
            first.get_or_insert(index);
        }
    }
    first
}

pub fn wide_bytes(s: &str) -> Vec<u8> {
    s.encode_utf16()
        .chain(core::iter::once(0))
        .flat_map(u16::to_le_bytes)
        .collect()
}
