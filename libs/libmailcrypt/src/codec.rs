// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Base64, PEM / ASCII armor and hex helpers.

use alloc::string::String;
use alloc::vec::Vec;

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn b64_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len() / 3 * 4 + 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        out.push(B64[(n >> 18) as usize & 63] as char);
        out.push(B64[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 { B64[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if c.len() > 2 { B64[n as usize & 63] as char } else { '=' });
    }
    out
}

/// Decode, ignoring white space and stopping at the first `=`.
pub fn b64_decode(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let (mut acc, mut bits) = (0u32, 0);
    for c in text.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' => break,
            b' ' | b'\t' | b'\r' | b'\n' => continue,
            _ => return None,
        };
        acc = (acc << 6) | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

pub fn hex(data: &[u8]) -> String {
    const H: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(data.len() * 2);
    for b in data {
        s.push(H[(b >> 4) as usize] as char);
        s.push(H[(b & 15) as usize] as char);
    }
    s
}

pub fn unhex(s: &str) -> Option<Vec<u8>> {
    let b: Vec<u8> = s.bytes().filter(|c| !c.is_ascii_whitespace()).collect();
    if b.len() % 2 != 0 {
        return None;
    }
    let nyb = |c: u8| (c as char).to_digit(16).map(|d| d as u8);
    b.chunks(2).map(|p| Some(nyb(p[0])? << 4 | nyb(p[1])?)).collect()
}

/// All blocks `-----BEGIN <label>-----` ... `-----END <label>-----` of a text:
/// (label, decoded bytes). Armor headers (`Version:` ...) are skipped.
pub fn pem_blocks(text: &str) -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    let mut label: Option<String> = None;
    let mut body = String::new();
    let mut in_headers = false;
    for line in text.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("-----BEGIN ") {
            if let Some(l) = rest.strip_suffix("-----") {
                label = Some(String::from(l));
                body.clear();
                in_headers = true;
                continue;
            }
        }
        if let Some(l) = &label {
            if line.starts_with("-----END ") {
                // Armor checksum line "=XXXX" was skipped below.
                if let Some(d) = b64_decode(&body) {
                    out.push((l.clone(), d));
                }
                label = None;
                continue;
            }
            if in_headers {
                if line.is_empty() {
                    in_headers = false;
                    continue;
                }
                if line.contains(':') {
                    continue;
                }
                in_headers = false;
            }
            if line.starts_with('=') && line.len() <= 6 {
                continue; // CRC24
            }
            body.push_str(line);
        }
    }
    out
}

pub fn pem_encode(label: &str, data: &[u8]) -> String {
    let mut s = alloc::format!("-----BEGIN {}-----\n", label);
    let enc = b64_encode(data);
    for c in enc.as_bytes().chunks(64) {
        s.push_str(core::str::from_utf8(c).unwrap_or(""));
        s.push('\n');
    }
    s.push_str(&alloc::format!("-----END {}-----\n", label));
    s
}

pub fn crc24(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xB704CE;
    for b in data {
        crc ^= (*b as u32) << 16;
        for _ in 0..8 {
            crc <<= 1;
            if crc & 0x1000000 != 0 {
                crc ^= 0x1864CFB;
            }
        }
    }
    crc & 0xFFFFFF
}

/// ASCII armor (RFC 4880 6.2).
pub fn armor(label: &str, data: &[u8]) -> String {
    let mut s = alloc::format!("-----BEGIN PGP {}-----\nVersion: anyMail\n\n", label);
    let enc = b64_encode(data);
    for c in enc.as_bytes().chunks(64) {
        s.push_str(core::str::from_utf8(c).unwrap_or(""));
        s.push('\n');
    }
    let crc = crc24(data);
    s.push('=');
    s.push_str(&b64_encode(&[(crc >> 16) as u8, (crc >> 8) as u8, crc as u8]));
    s.push_str(&alloc::format!("\n-----END PGP {}-----\n", label));
    s
}
