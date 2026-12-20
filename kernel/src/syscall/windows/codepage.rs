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
