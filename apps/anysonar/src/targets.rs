//! Bounded IPv4 target expansion, independent of networking and privileges.
use alloc::{format, string::String, vec::Vec};

pub const MAX_HOSTS: usize = 1024;

fn parse_ip(s: &str) -> Option<[u8; 4]> {
    let mut ip = [0; 4];
    let mut parts = s.split('.');
    for octet in &mut ip {
        let part = parts.next()?;
        if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) { return None; }
        *octet = part.parse().ok()?;
    }
    if parts.next().is_some() { None } else { Some(ip) }
}
fn ip_u32(ip: &[u8; 4]) -> u32 { u32::from_be_bytes(*ip) }
fn u32_ip(ip: u32) -> [u8; 4] { ip.to_be_bytes() }
fn valid_hostname(s: &str) -> bool {
    let s = s.strip_suffix('.').unwrap_or(s);
    !s.is_empty() && s.len() <= 253 && s.bytes().any(|b| b.is_ascii_alphabetic()) &&
        s.split('.').all(|label| !label.is_empty() && label.len() <= 63 &&
            !label.starts_with('-') && !label.ends_with('-') &&
            label.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'))
}

pub fn parse(spec: &str) -> Result<(Vec<[u8; 4]>, Vec<String>), String> {
    let mut ips: Vec<u32> = Vec::new();
    let mut names: Vec<String> = Vec::new();
    let too_many = || format!("Zu viele Hosts – höchstens {} pro Scan", MAX_HOSTS);
    for tok in spec.split(|c: char| c == ',' || c == ';' || c.is_whitespace()) {
        let tok = tok.trim();
        if tok.is_empty() {
            continue;
        }
        if let Some((base, pre)) = tok.split_once('/') {
            let ip = parse_ip(base).ok_or_else(|| format!("Ungültiges Netz: {}", tok))?;
            let pre: u32 = pre.trim().parse().map_err(|_| format!("Ungültiges Präfix: {}", tok))?;
            if pre > 32 {
                return Err(format!("Ungültiges Präfix: {}", tok));
            }
            if pre < 22 {
                return Err(format!("{} ist zu groß – kleinstes Präfix ist /22 (1024 Hosts)", tok));
            }
            let mask = if pre == 0 { 0 } else { u32::MAX << (32 - pre) };
            let net = ip_u32(&ip) & mask;
            let size = (!mask).wrapping_add(1);
            let (first, count) = if pre >= 31 { (net, size) } else { (net + 1, size - 2) };
            for offset in 0..count {
                ips.push(first + offset);
            }
        } else if let Some((a, b)) = tok.split_once('-').filter(|(a, _)| parse_ip(a).is_some()) {
            let start = parse_ip(a).ok_or_else(|| format!("Ungültiger Bereich: {}", tok))?;
            let end = match parse_ip(b) {
                Some(e) => e,
                None => {
                    let last: u8 = b.trim().parse().map_err(|_| format!("Ungültiger Bereich: {}", tok))?;
                    [start[0], start[1], start[2], last]
                }
            };
            let (s, e) = (ip_u32(&start), ip_u32(&end));
            if e < s {
                return Err(format!("Ungültiger Bereich: {}", tok));
            }
            if (e - s) as usize >= MAX_HOSTS {
                return Err(too_many());
            }
            for v in s..=e {
                ips.push(v);
            }
        } else if let Some(ip) = parse_ip(tok) {
            ips.push(ip_u32(&ip));
        } else if valid_hostname(tok) {
            if !names.iter().any(|n| n.eq_ignore_ascii_case(tok)) {
                names.push(String::from(tok));
            }
        } else {
            return Err(format!("Unbekanntes Ziel: {}", tok));
        }
        if names.len() > MAX_HOSTS || ips.len() > MAX_HOSTS * 4 {
            return Err(too_many());
        }
    }
    ips.sort_unstable();
    ips.dedup();
    if ips.len() + names.len() > MAX_HOSTS {
        return Err(too_many());
    }
    if ips.is_empty() && names.is_empty() {
        return Err(String::from("Bitte mindestens ein Ziel eingeben"));
    }
    let ips: Vec<[u8; 4]> = ips.into_iter().map(u32_ip).collect();
    Ok((ips, names))
}
