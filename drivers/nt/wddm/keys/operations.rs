// SPDX-License-Identifier: MIT
//! Queries and lifetime of the driver's private, volatile registry keys.
use super::*;

const INVALID_HANDLE: u32 = 0xc000_0008;
const DELETED: u32 = 0xc000_017c;
const CANNOT_DELETE: u32 = 0xc000_0121;
/// RTL_REGISTRY_HANDLE
const HANDLE: u32 = 0x4000_0000;

pub(super) fn live(list: &[Key], key: u64) -> Result<usize, u32> {
    let i = index(key).ok_or(INVALID_HANDLE)?;
    let entry = list.get(i).ok_or(INVALID_HANDLE)?;
    if entry.deleted { Err(DELETED) } else { Ok(i) }
}

pub(super) unsafe fn target(relative: u32, text: *const u16) -> Result<u64, u32> {
    if relative == HANDLE {
        // Never interpret a foreign handle as a path.
        let key = text as u64;
        if key == PARAMETERS { return Err(DENIED); }
        live(&LIST.lock(), key)?;
        Ok(key)
    } else {
        existing(relative, text)
    }
}

pub(super) unsafe extern "win64" fn write(
    relative: u32, path: *const u16, value: *const u16, kind: u32, data: *const u8, bytes: u32,
) -> u32 {
    // A missing key is made, but only for a value that is right.
    let (known, path) = if relative == HANDLE {
        match target(relative, path) {
            Ok(key) => (Some(key), String::new()),
            Err(status) => return status,
        }
    } else {
        match registry_path(relative, path) {
            Ok(path) => (None, path),
            Err(status) => return status,
        }
    };
    let place = || match known {
        Some(key) => Ok(key),
        None => ensure_named((0, path)).map(|(key, _)| key),
    };
    let name = match terminated(value) {
        Ok(name) => name,
        Err(status) => return status,
    };
    if bytes > LARGEST || (bytes != 0 && data.is_null()) {
        return INVALID;
    }
    // Accept only values that round-trip through the package setting codec.
    match kind {
        4 if bytes != 4 => return INVALID,
        1 => {
            if bytes < 2 || bytes % 2 != 0 { return INVALID; }
            let units: Vec<_> = core::slice::from_raw_parts(data, bytes as usize)
                .chunks_exact(2).map(|p| u16::from_le_bytes([p[0], p[1]])).collect();
            let Some(body) = units.strip_suffix(&[0]) else { return INVALID };
            let Ok(text) = String::from_utf16(body) else { return INVALID };
            if text.ends_with('\0') || text.starts_with("hex:") || text.trim().parse::<u32>().is_ok() {
                return UNSUPPORTED;
            }
            if let Err(status) = reserve(&name, kind, bytes) { return status; }
            return place().map_or_else(|status| status, |key| put_value(key, name, text));
        }
        3 | 4 => {}
        _ => return UNSUPPORTED,
    }
    place().map_or_else(|status| status, |key| change_value(key, name, kind, data, bytes))
}

pub(super) fn descendant<'a>(parent: &str, entry: &'a Key) -> Option<&'a str> {
    if entry.deleted { return None; }
    let rest = entry.path.strip_prefix(parent.trim_end_matches('\\'))?.strip_prefix('\\')?;
    (!rest.is_empty()).then_some(rest)
}

pub(super) extern "win64" fn delete_key(key: u64) -> u32 {
    if key == wdm::KEY || key == PARAMETERS { return DENIED; }
    let mut list = LIST.lock();
    let i = match live(&list, key) {
        Ok(i) => i,
        Err(status) => return status,
    };
    if list.iter().any(|k| descendant(&list[i].path, k).is_some()) {
        return CANNOT_DELETE;
    }
    // Keep the slot even after recreation. No old handle may alias a new key.
    list[i].deleted = true;
    let values = core::mem::take(&mut list[i].values);
    drop(list);
    drop(values);
    OK
}

fn bytes(name: &str) -> u32 {
    name.encode_utf16().count() as u32 * 2
}

// Encoded size returned by wdf::setting, without decoding large binary
// values under the lock. Private hex strings are produced by change_value.
fn data_len(text: &str) -> u32 {
    if text.trim().parse::<u32>().is_ok() {
        4
    } else if let Some(hex) = text.strip_prefix("hex:") {
        hex.bytes().filter(u8::is_ascii_hexdigit).count() as u32 / 2
    } else {
        bytes(text) + 2
    }
}

fn information(key: u64, class: u32, head: &mut [u32; 11]) -> Result<(usize, String), u32> {
    let list = LIST.lock();
    let entry = &list[live(&list, key)?];
    let leaf = entry.path.rsplit('\\').next().unwrap_or("");
    // No timestamp or class string is stored for these volatile keys.
    match class {
        0 => head[3] = bytes(leaf),
        1 => {
            head[3] = u32::MAX;
            head[5] = bytes(leaf);
            return Ok((6, leaf.into()));
        }
        2 => {
            head[3] = u32::MAX;
            for child in list.iter().filter_map(|k| descendant(&entry.path, k)) {
                if !child.contains('\\') {
                    head[5] += 1;
                    head[6] = head[6].max(bytes(child));
                }
            }
            head[8] = entry.values.len() as u32;
            for (name, value) in &entry.values {
                head[9] = head[9].max(bytes(name));
                head[10] = head[10].max(data_len(value));
            }
            return Ok((11, String::new()));
        }
        3 => {
            head[0] = bytes(&entry.path);
            return Ok((1, entry.path.clone()));
        }
        _ => return Err(INVALID),
    }
    Ok((4, leaf.into()))
}

pub(super) unsafe extern "win64" fn query_key(
    key: u64, class: u32, out: *mut u8, room: u32, used: *mut u32,
) -> u32 {
    if used.is_null() || (room != 0 && out.is_null()) { return INVALID; }
    if key == wdm::KEY || key == PARAMETERS { return UNSUPPORTED; }
    let mut head = [0; 11];
    let (words, name) = match information(key, class, &mut head) {
        Ok(info) => info,
        Err(status) => return status,
    };
    let size = words * 4;
    let total = size as u32 + bytes(&name);
    used.write_unaligned(total);
    if room < size as u32 { return 0xc000_0023; }
    out.copy_from_nonoverlapping(head.as_ptr().cast(), size);
    for (i, b) in name.encode_utf16().flat_map(u16::to_le_bytes).take(room as usize - size).enumerate() {
        out.add(size + i).write(b);
    }
    if room < total { 0x8000_0005 } else { OK }
}
