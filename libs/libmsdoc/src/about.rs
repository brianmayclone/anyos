// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Title, author and dates from the stream `SummaryInformation`.

use crate::bytes::{from_units, u16_at, u32_at, western};
use alloc::{format, string::String, vec::Vec};
use libdocument::About;

pub fn read(bytes: &[u8]) -> About {
    let mut about = About::default();
    let Some(start) = u32_at(bytes, 44).map(|at| at as usize) else { return about };
    let set = bytes.get(start..).unwrap_or(&[]);
    let count = u32_at(set, 4).unwrap_or(0).min(256) as usize;
    let place = |n: usize| Some((u32_at(set, 8 + 8 * n)?, u32_at(set, 12 + 8 * n)? as usize));
    let places: Vec<(u32, usize)> = (0..count).map_while(place).collect();
    let page = places.iter().find(|(id, _)| *id == 1).and_then(|(_, at)| u16_at(set, at.checked_add(4)?)).unwrap_or(1252);
    for (id, at) in places {
        let value = set.get(at..).unwrap_or(&[]);
        let text = || text(value, page).unwrap_or_default();
        match id {
            2 => about.title = text(),
            3 => about.subject = text(),
            4 => about.author = text(),
            5 => about.keywords = text(),
            6 => about.comment = text(),
            12 => about.created = time(value).unwrap_or_default(),
            13 => about.changed = time(value).unwrap_or_default(),
            _ => {}
        }
    }
    about
}

fn text(value: &[u8], page: u16) -> Option<String> {
    let (kind, size) = (u32_at(value, 0)?, u32_at(value, 4)? as usize);
    let wide = |bytes: &[u8]| from_units(&bytes.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect::<Vec<_>>());
    let bytes = value.get(8..8usize.checked_add(size.checked_mul(if kind == 31 { 2 } else { 1 })?)?)?;
    let text = match (kind, page) {
        (31, _) | (30, 1200) => wide(bytes),
        (30, 65001) => String::from_utf8_lossy(bytes).into_owned(),
        (30, _) => from_units(&bytes.iter().map(|b| western(*b)).collect::<Vec<_>>()),
        _ => return None,
    };
    Some(text.trim_end_matches('\0').into())
}

/// A time in steps of 100 nanoseconds since 1601
fn time(value: &[u8]) -> Option<String> {
    let steps = u64::from(u32_at(value, 4)?) | u64::from(u32_at(value, 8)?) << 32;
    if u32_at(value, 0)? != 64 || steps == 0 {
        return None;
    }
    let seconds = steps / 10_000_000;
    let (mut days, second) = (seconds / 86_400, seconds % 86_400);
    // Years of 400 repeat. 1601 is the first one of such a part.
    let mut year = 1601 + days / 146_097 * 400;
    days %= 146_097;
    let leap = |year: u64| year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    while days >= 365 + u64::from(leap(year)) {
        days -= 365 + u64::from(leap(year));
        year += 1;
    }
    let mut month = 0;
    let sizes = [31, 28 + u64::from(leap(year)), 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    while days >= sizes[month] {
        days -= sizes[month];
        month += 1;
    }
    let (hour, minute, second) = (second / 3600, second / 60 % 60, second % 60);
    (year < 10_000).then(|| format!("{year:04}-{:02}-{:02}T{hour:02}:{minute:02}:{second:02}Z", month + 1, days + 1))
}

#[cfg(test)]
mod tests {
    #[test]
    fn times_are_counted_from_1601() {
        let value = |steps: u64| [&64u32.to_le_bytes()[..], &steps.to_le_bytes()].concat();
        assert_eq!(super::time(&value(116_444_736_000_000_000)).as_deref(), Some("1970-01-01T00:00:00Z"));
        assert_eq!(super::time(&value((11_644_473_600 + 1_709_210_096) * 10_000_000)).as_deref(), Some("2024-02-29T12:34:56Z"));
        assert_eq!(super::time(&value(u64::MAX)), None);
    }
}
