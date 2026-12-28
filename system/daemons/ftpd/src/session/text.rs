// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Numbers and times as FTP writes them.
use alloc::string::String;

pub(super) fn fmt_u32(v: u32, buf: &mut [u8]) -> &[u8] {
    fmt_u64(v as u64, buf)
}

pub(super) fn fmt_u64(mut v: u64, buf: &mut [u8]) -> &[u8] {
    if v == 0 {
        buf[0] = b'0';
        return &buf[..1];
    }
    let mut i = buf.len();
    while v > 0 && i > 0 {
        i -= 1;
        buf[i] = b'0' + (v % 10) as u8;
        v /= 10;
    }
    &buf[i..]
}

/// Convert a Unix timestamp to MDTM format: "YYYYMMDDHHmmSS".
pub(super) fn format_mdtm_timestamp(ts: u32) -> String {
    if ts == 0 {
        return String::from("19700101000000");
    }
    // Simple UTC breakdown (no leap seconds, assumes Unix epoch)
    let mut secs = ts;
    let sec = secs % 60;
    secs /= 60;
    let min = secs % 60;
    secs /= 60;
    let hour = secs % 24;
    secs /= 24;
    // Days since epoch → year/month/day
    let mut days = secs;
    let mut year = 1970u32;
    loop {
        let days_in_year = if is_leap(year) { 366 } else { 365 };
        if days < days_in_year {
            break;
        }
        days -= days_in_year;
        year += 1;
    }
    let leap = is_leap(year);
    let months: [u32; 12] = [
        31,
        if leap { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    let mut month = 0u32;
    for m in 0..12 {
        if days < months[m] {
            month = m as u32;
            break;
        }
        days -= months[m];
        if m == 11 {
            month = 11;
        }
    }
    let day = days + 1;
    month += 1;

    let mut s = String::with_capacity(14);
    push_pad4(&mut s, year);
    push_pad2(&mut s, month);
    push_pad2(&mut s, day);
    push_pad2(&mut s, hour);
    push_pad2(&mut s, min);
    push_pad2(&mut s, sec);
    s
}

pub(super) fn is_leap(y: u32) -> bool {
    (y % 4 == 0 && y % 100 != 0) || (y % 400 == 0)
}

pub(super) fn push_pad2(s: &mut String, v: u32) {
    if v < 10 {
        s.push('0');
    }
    let mut buf = [0u8; 4];
    let slice = fmt_u32(v, &mut buf);
    s.push_str(core::str::from_utf8(slice).unwrap_or("0"));
}

pub(super) fn push_pad4(s: &mut String, v: u32) {
    if v < 1000 {
        s.push('0');
    }
    if v < 100 {
        s.push('0');
    }
    if v < 10 {
        s.push('0');
    }
    let mut buf = [0u8; 6];
    let slice = fmt_u32(v, &mut buf);
    s.push_str(core::str::from_utf8(slice).unwrap_or("0"));
}

/// Parse a decimal u32 from a string (for REST offset).
pub(super) fn parse_u32_decimal(s: &str) -> Option<u32> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    let mut val: u64 = 0;
    for b in s.bytes() {
        if b < b'0' || b > b'9' {
            return None;
        }
        val = val * 10 + (b - b'0') as u64;
        if val > u32::MAX as u64 {
            return None;
        }
    }
    Some(val as u32)
}
