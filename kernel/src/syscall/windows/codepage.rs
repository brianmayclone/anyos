//! Text conversion primitives. WXE's default Windows ANSI page is 1252.
//! Lengths include embedded zeroes when the caller supplied an explicit count.
use alloc::{string::String, vec::Vec};

const UTF8: u32 = 65001;
const EXTENDED: [char; 32] = [
    '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}',
    '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ',
];

pub(super) fn decode(cp: u32, bytes: &[u8], strict: bool) -> Option<String> {
    match cp {
        UTF8 if strict => Some(String::from(core::str::from_utf8(bytes).ok()?)),
        UTF8 => Some(String::from_utf8_lossy(bytes).into_owned()),
        0 | 1 | 3 | 1252 => Some(
            bytes
                .iter()
                .map(|&b| match b {
                    0x80..=0x9f => EXTENDED[(b - 0x80) as usize],
                    _ => b as char,
                })
                .collect(),
        ),
        _ => None,
    }
}

/// Text of an ANSI call. PE32 always uses page 1252 (`only`). PE32+ programs
/// may have asked for UTF-8 in their manifest, so their text can be either.
pub(super) fn ansi_decode(bytes: Vec<u8>, only: bool) -> Option<String> {
    if only {
        return decode(0, &bytes, false);
    }
    String::from_utf8(bytes).or_else(|e| decode(0, e.as_bytes(), false).ok_or(())).ok()
}

/// Result of an ANSI call.
pub(super) fn ansi_encode(text: &str, only: bool) -> Vec<u8> {
    if only && !text.is_ascii() {
        let units: Vec<u16> = text.encode_utf16().collect();
        if let Some((bytes, _)) = encode(0, &units, false, b'?') {
            return bytes;
        }
    }
    text.as_bytes().to_vec()
}

pub(super) fn encode(
    cp: u32,
    units: &[u16],
    strict: bool,
    fallback: u8,
) -> Option<(Vec<u8>, bool)> {
    if cp == UTF8 {
        return match String::from_utf16(units) {
            Ok(text) => Some((text.into_bytes(), false)),
            Err(_) if strict => None,
            Err(_) => Some((String::from_utf16_lossy(units).into_bytes(), true)),
        };
    }
    let text = if strict {
        String::from_utf16(units).ok()?
    } else {
        String::from_utf16_lossy(units)
    };
    if !matches!(cp, 0 | 1 | 3 | 1252) {
        return None;
    }
    let mut replaced = false;
    let bytes = text
        .chars()
        .map(|c| match c as u32 {
            0..=127 | 160..=255 => c as u8,
            _ => match EXTENDED.iter().position(|&e| c == e) {
                Some(i) => 0x80 + i as u8,
                None => {
                    replaced = true;
                    fallback
                }
            },
        })
        .collect();
    Some((bytes, replaced))
}

pub(super) fn signature(bytes: &[u8], tests: u32) -> u32 {
    let bom = match bytes {
        [0xff, 0xfe, ..] => 8,
        [0xfe, 0xff, ..] => 0x80,
        _ => 0,
    };
    (bom | ((bytes.len() as u32 & 1) << 9)) & tests
}
