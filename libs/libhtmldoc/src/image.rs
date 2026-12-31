// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Pictures that are part of the HTML, as `data:` addresses.

use alloc::string::String;
use alloc::vec::Vec;

const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn encode(data: &[u8], out: &mut String) {
    for part in data.chunks(3) {
        let number = (0..3).fold(0u32, |n, i| n << 8 | u32::from(*part.get(i).unwrap_or(&0)));
        for place in 0..4 {
            let letter = LETTERS[(number >> (18 - 6 * place) & 63) as usize] as char;
            out.push(if place > part.len() { '=' } else { letter });
        }
    }
}

fn decode(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let (mut number, mut bits) = (0u32, 0);
    for byte in text.bytes().filter(|b| !b.is_ascii_whitespace()).take_while(|b| *b != b'=') {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        number = number << 6 | u32::from(value);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((number >> bits) as u8);
        }
    }
    Some(out)
}

pub struct Image {
    pub kind: &'static str,
    pub data: Vec<u8>,
    /// Width and height in dots.
    pub size: [i64; 2],
}

/// The kind comes from the data, not from what the address says.
pub fn from_address(address: &str) -> Option<Image> {
    let (about, data) = address.trim().get(5..).filter(|_| address.trim().as_bytes()[..5].eq_ignore_ascii_case(b"data:"))?.split_once(',')?;
    if !about.to_ascii_lowercase().ends_with("base64") {
        return None;
    }
    let data = decode(data)?;
    let (kind, size) = if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        let number = |at: usize| Some(i64::from(u32::from_be_bytes(data.get(at..at + 4)?.try_into().ok()?)));
        ("png", [number(16)?, number(20)?])
    } else {
        ("jpeg", jpeg(&data)?)
    };
    size.iter().all(|n| (1..=65_535).contains(n)).then_some(Image { kind, data, size })
}

fn jpeg(data: &[u8]) -> Option<[i64; 2]> {
    let number = |at: usize| Some(i64::from(u16::from_be_bytes(data.get(at..at + 2)?.try_into().ok()?)));
    let mut at = data.starts_with(b"\xFF\xD8").then_some(2)?;
    while data.get(at) == Some(&0xFF) {
        if matches!(data.get(at + 1)?, 0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF) {
            return Some([number(at + 7)?, number(at + 5)?]);
        }
        at += 2 + number(at + 2)?.max(2) as usize;
    }
    None
}
