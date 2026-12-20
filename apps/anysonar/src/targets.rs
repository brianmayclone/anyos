//! Bounded IPv4 target expansion, independent of networking and privileges.
use alloc::{format, string::String, vec::Vec};

pub const MAX_HOSTS: usize = 1024;

fn parse_ip(s: &str) -> Option<[u8; 4]> {
    let mut ip = [0; 4];
    let mut parts = s.split('.');
    for octet in &mut ip {
        let part = parts.next()?;
        if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        *octet = part.parse().ok()?;
    }
    if parts.next().is_some() {
        None
    } else {
        Some(ip)
    }
}
fn ip_u32(ip: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*ip)
}
fn u32_ip(ip: u32) -> [u8; 4] {
    ip.to_be_bytes()
}
fn valid_hostname(s: &str) -> bool {
    let s = s.strip_suffix('.').unwrap_or(s);
    !s.is_empty()
        && s.len() <= 253
        && s.bytes().any(|b| b.is_ascii_alphabetic())
        && s.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        })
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
            let pre: u32 = pre
                .trim()
                .parse()
                .map_err(|_| format!("Ungültiges Präfix: {}", tok))?;
            if pre > 32 {
                return Err(format!("Ungültiges Präfix: {}", tok));
            }
            if pre < 22 {
                return Err(format!(
                    "{} ist zu groß – kleinstes Präfix ist /22 (1024 Hosts)",
                    tok
                ));
            }
            let mask = if pre == 0 { 0 } else { u32::MAX << (32 - pre) };
            let net = ip_u32(&ip) & mask;
            let size = (!mask).wrapping_add(1);
            let (first, count) = if pre >= 31 {
                (net, size)
            } else {
                (net + 1, size - 2)
            };
            for offset in 0..count {
                ips.push(first + offset);
            }
        } else if let Some((a, b)) = tok.split_once('-').filter(|(a, _)| parse_ip(a).is_some()) {
            let start = parse_ip(a).ok_or_else(|| format!("Ungültiger Bereich: {}", tok))?;
            let end = match parse_ip(b) {
                Some(e) => e,
                None => {
                    let last: u8 = b
                        .trim()
                        .parse()
                        .map_err(|_| format!("Ungültiger Bereich: {}", tok))?;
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

/// Mixed-family explicit targets. IPv6 prefixes are never enumerated.
pub fn parse_dual(spec: &str) -> Result<(Vec<core::net::IpAddr>, Vec<String>), String> {
    let mut ips = Vec::new();
    let mut names = Vec::new();
    for token in spec
        .split(|c: char| c == ',' || c == ';' || c.is_whitespace())
        .filter(|s| !s.is_empty())
    {
        if token.contains(':') {
            if token.contains('/') {
                return Err(String::from(
                    "IPv6-Präfixe werden nicht gescannt; einzelne bekannte Adressen angeben",
                ));
            }
            let target = crate::address::Target::parse(token)?;
            target.check_transport()?;
            ips.push(target.ip);
        } else {
            let (v4, hosts) = parse(token)?;
            ips.extend(v4.into_iter().map(core::net::IpAddr::from));
            for host in hosts {
                if !names.iter().any(|n: &String| n.eq_ignore_ascii_case(&host)) {
                    names.push(host);
                }
            }
        }
        ips.sort_unstable();
        ips.dedup();
        if ips.len() + names.len() > MAX_HOSTS {
            return Err(format!("Zu viele Hosts – höchstens {} pro Scan", MAX_HOSTS));
        }
    }
    if ips.is_empty() && names.is_empty() {
        return Err(String::from("Bitte mindestens ein Ziel eingeben"));
    }
    Ok((ips, names))
}

/// IPv6 CIDRs filter finite observed candidates; they never generate addresses.
pub fn parse_with_known(spec:&str,known:&[crate::address::Target])->Result<(Vec<crate::address::Target>,Vec<String>),String>{
    use crate::address::{Target,in_prefix};
    let mut addresses:Vec<Target>=Vec::new();let mut names:Vec<String>=Vec::new();
    let mut filtered=false;
    for token in spec.split(|c:char|c==','||c==';'||c.is_whitespace()).filter(|s|!s.is_empty()){
        if token.contains(':')&&token.contains('/'){
            filtered=true;
            let(base,prefix)=token.split_once('/').ok_or("Ungültiges IPv6-Präfix")?;
            let base=Target::parse(base)?;let prefix=prefix.parse::<u8>().map_err(|_|String::from("Ungültiges IPv6-Präfix"))?;
            if !base.ip.is_ipv6()||prefix>128{return Err(String::from("Ungültiges IPv6-Präfix"));}
            if matches!(base.ip,core::net::IpAddr::V6(ip)if ip.is_unicast_link_local())&&base.zone.is_none(){return Err(String::from("Link-Local-Präfix benötigt eine Schnittstelle"));}
            for target in known.iter().filter(|t|in_prefix(t.ip,base.ip,prefix)&&base.zone.as_ref().map(|zone|t.zone.as_ref()==Some(zone)).unwrap_or(true)){
                if target.check_transport().is_ok()&&!addresses.contains(target){addresses.push(target.clone());}
            }
        }else if let Ok(target)=Target::parse(token){
            target.check_transport()?;if !addresses.contains(&target){addresses.push(target);}
        }else{
            let(ips,hosts)=parse(token)?;
            for ip in ips{let target=Target{ip:ip.into(),zone:None};if !addresses.contains(&target){addresses.push(target);}}
            for host in hosts{if !names.iter().any(|n|n.eq_ignore_ascii_case(&host)){names.push(host);}}
        }
        if addresses.len()+names.len()>MAX_HOSTS{return Err(format!("Zu viele Ziele (höchstens {})",MAX_HOSTS));}
    }
    if addresses.is_empty()&&names.is_empty(){return Err(String::from(if filtered{"Keine bekannten Ziele in diesem IPv6-Präfix; das Netz wird nicht gesweept"}else{"Bitte mindestens ein Ziel eingeben"}));}
    Ok((addresses,names))
}
