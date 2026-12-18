// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Minimal DER / BER reader and DER writer.
//!
//! The reader also understands the indefinite-length BER that streaming
//! S/MIME producers emit.

use alloc::vec::Vec;

pub const INTEGER: u8 = 0x02;
pub const BIT_STRING: u8 = 0x03;
pub const OCTET_STRING: u8 = 0x04;
pub const NULL: u8 = 0x05;
pub const OID: u8 = 0x06;
pub const UTF8: u8 = 0x0c;
pub const SEQUENCE: u8 = 0x30;
pub const SET: u8 = 0x31;

/// One parsed element.
#[derive(Clone, Copy, Debug)]
pub struct Der<'a> {
    pub tag: u8,
    /// Content octets (for indefinite length without the end-of-contents).
    pub value: &'a [u8],
    /// Header and content: the exact bytes that are hashed or signed.
    pub full: &'a [u8],
}

impl<'a> Der<'a> {
    pub fn constructed(&self) -> bool {
        self.tag & 0x20 != 0
    }

    /// Child elements of a constructed element.
    pub fn children(&self) -> Vec<Der<'a>> {
        let mut out = Vec::new();
        let mut rest = self.value;
        while !rest.is_empty() {
            match read(rest) {
                Some((d, r)) => {
                    out.push(d);
                    rest = r;
                }
                None => break,
            }
        }
        out
    }

    /// Content of an OCTET STRING, joining BER chunks of a constructed one.
    pub fn octets(&self) -> Vec<u8> {
        if self.constructed() {
            let mut out = Vec::new();
            for c in self.children() {
                out.extend_from_slice(&c.octets());
            }
            out
        } else {
            self.value.to_vec()
        }
    }
}

/// Read the element at the start of `data`; returns it and the rest.
pub fn read(data: &[u8]) -> Option<(Der<'_>, &[u8])> {
    let tag = *data.first()?;
    if tag & 0x1f == 0x1f {
        return None; // high tag numbers are not used here
    }
    let l0 = *data.get(1)?;
    if l0 == 0x80 {
        // Indefinite length: children until 00 00.
        if tag & 0x20 == 0 {
            return None;
        }
        let mut pos = 2;
        loop {
            if data.get(pos..pos + 2)? == [0, 0] {
                let full = &data[..pos + 2];
                return Some((Der { tag, value: &data[2..pos], full }, &data[pos + 2..]));
            }
            let (_, rest) = read(&data[pos..])?;
            pos = data.len() - rest.len();
        }
    }
    let (len, hdr) = if l0 < 0x80 {
        (l0 as usize, 2)
    } else {
        let n = (l0 & 0x7f) as usize;
        if n == 0 || n > 4 {
            return None;
        }
        let mut v = 0usize;
        for i in 0..n {
            v = (v << 8) | *data.get(2 + i)? as usize;
        }
        (v, 2 + n)
    };
    let end = hdr.checked_add(len)?;
    if end > data.len() {
        return None;
    }
    Some((Der { tag, value: &data[hdr..end], full: &data[..end] }, &data[end..]))
}

pub fn parse(data: &[u8]) -> Option<Der<'_>> {
    read(data).map(|x| x.0)
}

/// Dotted form of an OID's content octets ("1.2.840.113549.1.1.1").
pub fn oid_string(v: &[u8]) -> alloc::string::String {
    use alloc::string::ToString;
    let mut out = alloc::string::String::new();
    let mut acc: u64 = 0;
    let mut first = true;
    for b in v {
        acc = (acc << 7) | (*b & 0x7f) as u64;
        if b & 0x80 == 0 {
            if first {
                let (a, b2) = if acc < 80 { (acc / 40, acc % 40) } else { (2, acc - 80) };
                out.push_str(&a.to_string());
                out.push('.');
                out.push_str(&b2.to_string());
                first = false;
            } else {
                out.push('.');
                out.push_str(&acc.to_string());
            }
            acc = 0;
        }
    }
    out
}

/// Content octets of an OID given in dotted form.
pub fn oid_bytes(s: &str) -> Vec<u8> {
    let parts: Vec<u64> = s.split('.').filter_map(|p| p.parse().ok()).collect();
    let mut out = Vec::new();
    if parts.len() < 2 {
        return out;
    }
    let mut push = |mut v: u64, out: &mut Vec<u8>| {
        let mut tmp = [0u8; 10];
        let mut n = 0;
        loop {
            tmp[n] = (v & 0x7f) as u8;
            v >>= 7;
            n += 1;
            if v == 0 {
                break;
            }
        }
        for i in (0..n).rev() {
            out.push(tmp[i] | if i != 0 { 0x80 } else { 0 });
        }
    };
    push(parts[0] * 40 + parts[1], &mut out);
    for p in &parts[2..] {
        push(*p, &mut out);
    }
    out
}

/// Strip leading zero octets of an INTEGER.
pub fn uint_bytes(v: &[u8]) -> &[u8] {
    let mut i = 0;
    while i + 1 < v.len() && v[i] == 0 {
        i += 1;
    }
    &v[i..]
}

// ── Writer ──────────────────────────────────────────────────────────────

pub fn len_bytes(n: usize) -> Vec<u8> {
    if n < 0x80 {
        alloc::vec![n as u8]
    } else {
        let b = (n as u32).to_be_bytes();
        let skip = b.iter().take_while(|x| **x == 0).count();
        let mut v = alloc::vec![0x80 | (4 - skip) as u8];
        v.extend_from_slice(&b[skip..]);
        v
    }
}

pub fn tlv(tag: u8, content: &[u8]) -> Vec<u8> {
    let mut v = alloc::vec![tag];
    v.extend_from_slice(&len_bytes(content.len()));
    v.extend_from_slice(content);
    v
}

pub fn seq(parts: &[&[u8]]) -> Vec<u8> {
    tlv(SEQUENCE, &parts.concat())
}

pub fn set(parts: &[&[u8]]) -> Vec<u8> {
    tlv(SET, &parts.concat())
}

pub fn integer_u(bytes: &[u8]) -> Vec<u8> {
    let b = uint_bytes(bytes);
    let mut c = Vec::new();
    if b.is_empty() || b[0] & 0x80 != 0 {
        c.push(0);
    }
    c.extend_from_slice(b);
    tlv(INTEGER, &c)
}

pub fn integer_small(v: u32) -> Vec<u8> {
    integer_u(&v.to_be_bytes())
}

pub fn oid(dotted: &str) -> Vec<u8> {
    tlv(OID, &oid_bytes(dotted))
}

pub fn octets(v: &[u8]) -> Vec<u8> {
    tlv(OCTET_STRING, v)
}

pub fn null() -> Vec<u8> {
    alloc::vec![NULL, 0]
}

/// `[n] EXPLICIT/IMPLICIT` with constructed bit.
pub fn context(n: u8, content: &[u8]) -> Vec<u8> {
    tlv(0xa0 | n, content)
}
