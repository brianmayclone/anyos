// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! RFC 2822 email address and date parsing.

use alloc::string::String;
use alloc::vec::Vec;

/// A parsed email address with optional display name.
#[derive(Clone)]
pub struct EmailAddress {
    pub name: String,    // Display name (may be empty)
    pub address: String, // user@domain
}

impl EmailAddress {
    pub fn new(address: &str) -> Self {
        Self {
            name: String::new(),
            address: String::from(address.trim()),
        }
    }

    pub fn with_name(name: &str, address: &str) -> Self {
        Self {
            name: String::from(name.trim()),
            address: String::from(address.trim()),
        }
    }

    /// Format as `"Name" <address>` or just `address`.
    pub fn to_header_string(&self) -> String {
        if self.name.is_empty() {
            self.address.clone()
        } else {
            let mut s = String::from("\"");
            s.push_str(&self.name);
            s.push_str("\" <");
            s.push_str(&self.address);
            s.push('>');
            s
        }
    }

    /// Short display: name if available, otherwise address.
    pub fn display_short(&self) -> &str {
        if self.name.is_empty() {
            &self.address
        } else {
            &self.name
        }
    }
}

/// Parse a single address from a header value.
/// Handles: `"Name" <addr>`, `Name <addr>`, `<addr>`, `addr`
pub fn parse_address(input: &str) -> EmailAddress {
    let s = input.trim();

    // "Name" <addr> or Name <addr>
    if let Some(lt) = s.find('<') {
        if let Some(gt) = s.find('>') {
            let addr = &s[lt + 1..gt];
            let mut name = s[..lt].trim();
            // Strip quotes
            if name.starts_with('"') && name.ends_with('"') && name.len() >= 2 {
                name = &name[1..name.len() - 1];
            }
            return EmailAddress::with_name(name, addr);
        }
    }

    // Just an address
    EmailAddress::new(s)
}

/// Parse a comma-separated list of addresses.
pub fn parse_address_list(input: &str) -> Vec<EmailAddress> {
    let mut addrs = Vec::new();
    // Simple split on comma (doesn't handle quoted commas, but sufficient for most emails)
    for part in input.split(',') {
        let part = part.trim();
        if !part.is_empty() {
            addrs.push(parse_address(part));
        }
    }
    addrs
}

/// Parse an RFC 2822 date string into a sortable timestamp string.
/// Handles common formats:
///   `Thu, 27 Feb 2026 14:30:00 +0100`
///   `27 Feb 2026 14:30:00 GMT`
pub fn parse_date(input: &str) -> String {
    let s = input.trim();

    // Skip optional day-of-week
    let rest = if let Some(comma) = s.find(',') {
        s[comma + 1..].trim()
    } else {
        s
    };

    let parts: Vec<&str> = rest.split_whitespace().collect();
    if parts.len() < 4 {
        return String::from(s);
    }

    let day: u32 = parts[0].parse().unwrap_or(0);
    let month = month_to_num(parts[1]);
    let year: u32 = parts[2].parse().unwrap_or(0);
    let time = parts[3];

    if day == 0 || month == 0 || year == 0 {
        return String::from(s);
    }

    // Format: YYYY-MM-DD HH:MM:SS
    let mut result = String::new();
    push_padded(&mut result, year, 4);
    result.push('-');
    push_padded(&mut result, month, 2);
    result.push('-');
    push_padded(&mut result, day, 2);
    result.push(' ');
    result.push_str(time);
    // Keep the zone of the sender (`+0100`); the wall-clock part stays first
    // so prefix comparisons and sorting keep working.
    if let Some(zone) = parts.get(4).and_then(|z| normalize_zone(z)) {
        result.push(' ');
        result.push_str(&zone);
    }

    result
}

/// `+0100`, `-0530`, `GMT`, `UT`, `Z` and the US zone names as `[+-]hhmm`.
fn normalize_zone(z: &str) -> Option<String> {
    let b = z.as_bytes();
    if b.len() == 5 && (b[0] == b'+' || b[0] == b'-') && b[1..].iter().all(|c| c.is_ascii_digit()) {
        return Some(String::from(z));
    }
    let off = match z {
        "GMT" | "UT" | "UTC" | "Z" => "+0000",
        "EST" => "-0500",
        "EDT" => "-0400",
        "CST" => "-0600",
        "CDT" => "-0500",
        "MST" => "-0700",
        "MDT" => "-0600",
        "PST" => "-0800",
        "PDT" => "-0700",
        _ => return None,
    };
    Some(String::from(off))
}

/// Zone of a stored date (`2026-01-03 11:00:00 +0100`) as `+01:00`.
pub fn date_zone(date_str: &str) -> Option<String> {
    let z = date_str.get(19..)?.trim();
    let b = z.as_bytes();
    if b.len() == 5 && (b[0] == b'+' || b[0] == b'-') {
        let mut s = String::new();
        s.push(b[0] as char);
        s.push_str(&z[1..3]);
        s.push(':');
        s.push_str(&z[3..5]);
        Some(s)
    } else {
        None
    }
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// Seconds since 1970 of a `YYYY-MM-DD HH:MM[:SS]` string (zone ignored).
pub fn epoch_secs(s: &str) -> Option<i64> {
    let b = s.trim().as_bytes();
    let num = |from: usize, len: usize| -> Option<i64> {
        let part = b.get(from..from + len)?;
        let mut v = 0i64;
        for c in part {
            if !c.is_ascii_digit() {
                return None;
            }
            v = v * 10 + (*c - b'0') as i64;
        }
        Some(v)
    };
    let (y, mo, d) = (num(0, 4)?, num(5, 2)?, num(8, 2)?);
    let (h, mi) = (num(11, 2)?, num(14, 2)?);
    let sec = if b.len() >= 19 { num(17, 2).unwrap_or(0) } else { 0 };
    if !(1..=12).contains(&mo) || !(1..=31).contains(&d) {
        return None;
    }
    Some(days_from_civil(y, mo, d) * 86400 + h * 3600 + mi * 60 + sec)
}

/// Inverse of [`epoch_secs`]: `YYYY-MM-DD HH:MM:SS`.
pub fn from_epoch(e: i64) -> String {
    let days = e.div_euclid(86400);
    let rem = e.rem_euclid(86400);
    let (y, m, d) = civil_from_days(days);
    alloc::format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        y,
        m,
        d,
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

/// Weekday of an epoch value: 0 = Monday ... 6 = Sunday.
pub fn weekday(e: i64) -> i64 {
    (e.div_euclid(86400) + 3).rem_euclid(7)
}

/// Sort key of a stored date: the moment in UTC as `YYYY-MM-DD HH:MM:SS`.
/// The stored string (sender's wall clock + zone) is what gets displayed;
/// ordering must use this key so mails from different zones sort correctly.
pub fn sort_key(date_str: &str) -> String {
    let b = date_str.as_bytes();
    if b.len() < 16 || b[4] != b'-' {
        return String::from(date_str);
    }
    let num = |a: usize, e: usize| date_str.get(a..e).and_then(|x| x.parse::<i64>().ok());
    let (Some(y), Some(mo), Some(d), Some(h), Some(mi)) = (num(0, 4), num(5, 7), num(8, 10), num(11, 13), num(14, 16)) else {
        return String::from(date_str);
    };
    let sec = if b.len() >= 19 { num(17, 19).unwrap_or(0) } else { 0 };
    let zone = if b.len() >= 25 { date_str.get(20..25).unwrap_or("") } else { "" };
    let zb = zone.as_bytes();
    let mut off = 0i64; // minutes east of UTC
    if zb.len() == 5 && (zb[0] == b'+' || zb[0] == b'-') {
        let zh = zone[1..3].parse::<i64>().unwrap_or(0);
        let zm = zone[3..5].parse::<i64>().unwrap_or(0);
        off = (zh * 60 + zm) * if zb[0] == b'-' { -1 } else { 1 };
    }
    let total = days_from_civil(y, mo, d) * 86400 + h * 3600 + mi * 60 + sec - off * 60;
    let days = total.div_euclid(86400);
    let rem = total.rem_euclid(86400);
    let (cy, cm, cd) = civil_from_days(days);
    alloc::format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}", cy, cm, cd, rem / 3600, rem % 3600 / 60, rem % 60)
}

/// Long form for the message header: `03.01.2026 11:00:00 +01:00`.
pub fn format_date_full(date_str: &str) -> String {
    if date_str.len() >= 19 && date_str.as_bytes()[4] == b'-' {
        let mut s = String::new();
        s.push_str(&date_str[8..10]);
        s.push('.');
        s.push_str(&date_str[5..7]);
        s.push('.');
        s.push_str(&date_str[0..4]);
        s.push(' ');
        s.push_str(&date_str[11..19]);
        if let Some(z) = date_zone(date_str) {
            s.push(' ');
            s.push_str(&z);
        }
        return s;
    }
    String::from(date_str)
}

/// Format a date string for display (shorter form).
pub fn format_date_short(date_str: &str) -> String {
    // If already in YYYY-MM-DD HH:MM:SS format, show DD.MM.YYYY HH:MM
    if date_str.len() >= 16 && date_str.as_bytes()[4] == b'-' {
        let mut s = String::new();
        s.push_str(&date_str[8..10]); // DD
        s.push('.');
        s.push_str(&date_str[5..7]); // MM
        s.push('.');
        s.push_str(&date_str[0..4]); // YYYY
        s.push(' ');
        s.push_str(&date_str[11..16]); // HH:MM
        if let Some(z) = date_zone(date_str) {
            s.push(' ');
            s.push_str(&z);
        }
        return s;
    }
    String::from(date_str)
}

fn month_to_num(m: &str) -> u32 {
    match m.as_bytes().get(..3) {
        Some(b"Jan") | Some(b"jan") => 1,
        Some(b"Feb") | Some(b"feb") => 2,
        Some(b"Mar") | Some(b"mar") => 3,
        Some(b"Apr") | Some(b"apr") => 4,
        Some(b"May") | Some(b"may") => 5,
        Some(b"Jun") | Some(b"jun") => 6,
        Some(b"Jul") | Some(b"jul") => 7,
        Some(b"Aug") | Some(b"aug") => 8,
        Some(b"Sep") | Some(b"sep") => 9,
        Some(b"Oct") | Some(b"oct") => 10,
        Some(b"Nov") | Some(b"nov") => 11,
        Some(b"Dec") | Some(b"dec") => 12,
        _ => 0,
    }
}

fn push_padded(s: &mut String, val: u32, width: usize) {
    let mut buf = [0u8; 10];
    let mut n = val;
    let mut len = 0;
    if n == 0 {
        buf[0] = b'0';
        len = 1;
    } else {
        while n > 0 {
            buf[len] = b'0' + (n % 10) as u8;
            n /= 10;
            len += 1;
        }
    }
    // Pad with zeros
    for _ in len..width {
        s.push('0');
    }
    // Push digits in reverse
    for i in (0..len).rev() {
        s.push(buf[i] as char);
    }
}

/// Format a size in bytes for display (KB, MB).
pub fn format_size(bytes: u64) -> String {
    if bytes < 1024 {
        let mut s = String::new();
        push_u64(&mut s, bytes);
        s.push_str(" B");
        s
    } else if bytes < 1024 * 1024 {
        let kb = bytes / 1024;
        let mut s = String::new();
        push_u64(&mut s, kb);
        s.push_str(" KB");
        s
    } else {
        let mb = bytes / (1024 * 1024);
        let frac = (bytes % (1024 * 1024)) * 10 / (1024 * 1024);
        let mut s = String::new();
        push_u64(&mut s, mb);
        s.push('.');
        push_u64(&mut s, frac);
        s.push_str(" MB");
        s
    }
}

fn push_u64(s: &mut String, val: u64) {
    if val == 0 {
        s.push('0');
        return;
    }
    let mut buf = [0u8; 20];
    let mut n = val;
    let mut len = 0;
    while n > 0 {
        buf[len] = b'0' + (n % 10) as u8;
        n /= 10;
        len += 1;
    }
    for i in (0..len).rev() {
        s.push(buf[i] as char);
    }
}

/// Extract the domain from an email address.
pub fn domain_of(email: &str) -> &str {
    if let Some(at) = email.find('@') {
        &email[at + 1..]
    } else {
        email
    }
}

/// Extract the local part from an email address.
pub fn local_part_of(email: &str) -> &str {
    if let Some(at) = email.find('@') {
        &email[..at]
    } else {
        email
    }
}
