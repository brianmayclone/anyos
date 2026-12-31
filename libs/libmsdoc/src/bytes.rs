// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Numbers and lists in the bytes of a file.

use crate::Error;
use alloc::{string::String, vec::Vec};

pub fn u8_at(bytes: &[u8], at: usize) -> Option<u8> {
    bytes.get(at).copied()
}

pub fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(bytes.get(at..at.checked_add(2)?)?.try_into().ok()?))
}

pub fn i16_at(bytes: &[u8], at: usize) -> Option<i16> {
    u16_at(bytes, at).map(|n| n as i16)
}

pub fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at.checked_add(4)?)?.try_into().ok()?))
}

/// A string with its length in letters before it. Gives also where it ends.
pub fn string(bytes: &[u8], at: usize) -> Option<(Vec<u16>, usize)> {
    let count = usize::from(u16_at(bytes, at)?);
    let end = at + 2 + 2 * count;
    let units = bytes.get(at + 2..end)?.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect();
    Some((units, end))
}

pub fn from_units(units: &[u16]) -> String {
    char::decode_utf16(units.iter().copied()).map(|c| c.unwrap_or('\u{FFFD}')).filter(|c| *c != '\0').collect()
}

/// Positions with something of a fixed size for each two neighbours (a PLC).
pub struct Places<'a> {
    pub at: Vec<u32>,
    pub data: Vec<&'a [u8]>,
}

pub fn places(bytes: &[u8], size: usize) -> Places<'_> {
    let count = bytes.len().saturating_sub(4) / (4 + size);
    let at = (0..if bytes.len() < 4 { 0 } else { count + 1 }).filter_map(|n| u32_at(bytes, 4 * n)).collect();
    let first = 4 * (count + 1);
    let data = (0..count).filter_map(|n| bytes.get(first + n * size..first + (n + 1) * size)).collect();
    Places { at, data }
}

/// One change of a property
pub struct Change<'a> {
    pub code: u16,
    pub value: &'a [u8],
}

impl Change<'_> {
    pub fn byte(&self) -> u8 {
        self.value.first().copied().unwrap_or(0)
    }

    pub fn on(&self) -> bool {
        self.byte() != 0
    }

    pub fn word(&self) -> u16 {
        u16_at(self.value, 0).unwrap_or_else(|| self.byte().into())
    }

    pub fn short(&self) -> i16 {
        self.word() as i16
    }

    pub fn long(&self) -> u32 {
        u32_at(self.value, 0).unwrap_or(0)
    }
}

/// The changes in a list of them (a grpprl). A broken end is left out.
pub fn changes(mut list: &[u8]) -> impl Iterator<Item = Change<'_>> {
    core::iter::from_fn(move || {
        let code = u16_at(list, 0)?;
        let rest = &list[2..];
        let (skip, size) = match (code, code >> 13) {
            // Its size is a larger number, and counts one more.
            (0xD608, _) => (2, usize::from(u16_at(rest, 0)?).checked_sub(1)?),
            (0xC615, _) if rest.first() == Some(&255) => {
                let cleared = usize::from(*rest.get(1)?);
                let added = usize::from(*rest.get(2 + 4 * cleared)?);
                (1, 2 + 4 * cleared + 3 * added)
            }
            (_, 0 | 1) => (0, 1),
            (_, 2 | 4 | 5) => (0, 2),
            (_, 3) => (0, 4),
            (_, 7) => (0, 3),
            _ => (1, usize::from(*rest.first()?)),
        };
        let value = rest.get(skip..skip + size)?;
        list = &rest[skip + size..];
        Some(Change { code, value })
    })
}

/// Letters of the code page of western Windows
pub fn western(byte: u8) -> u16 {
    const HIGH: [u16; 32] = [
        0x20AC, 0x81, 0x201A, 0x0192, 0x201E, 0x2026, 0x2020, 0x2021, 0x02C6, 0x2030, 0x0160, 0x2039, 0x0152, 0x8D, 0x017D, 0x8F, 0x90,
        0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2013, 0x2014, 0x02DC, 0x2122, 0x0161, 0x203A, 0x0153, 0x9D, 0x017E, 0x0178,
    ];
    if (0x80..0xA0).contains(&byte) { HIGH[usize::from(byte) - 0x80] } else { byte.into() }
}

pub fn need<T>(value: Option<T>) -> Result<T, Error> {
    value.ok_or(Error::Damaged)
}
