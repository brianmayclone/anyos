//! Bounded, transport-independent DNS-SD/SSDP decoding.
use alloc::{string::String, vec::Vec};

#[derive(Clone, Debug, Default)]
pub struct Service {
    pub instance: String,
    pub target: String,
    pub port: u16,
    pub model: String,
}
#[derive(Default)]
pub struct Mdns {
    pub services: Vec<Service>,
    pub addresses: Vec<(String, core::net::IpAddr)>,
    pub queries: Vec<(String, u16)>,
}
fn word(p: &[u8], i: usize) -> Option<u16> {
    Some(u16::from_be_bytes([*p.get(i)?, *p.get(i + 1)?]))
}
fn name(p: &[u8], mut pos: usize) -> Option<(String, usize)> {
    let mut next = None;
    let mut hops = 0;
    let mut out = String::new();
    loop {
        let n = *p.get(pos)? as usize;
        if n == 0 {
            return Some((out, next.unwrap_or(pos + 1)));
        }
        if n & 0xc0 == 0xc0 {
            let dest = ((n & 63) << 8) | *p.get(pos + 1)? as usize;
            if next.is_none() {
                next = Some(pos + 2);
            }
            hops += 1;
            if hops > 16 {
                return None;
            }
            pos = dest;
            continue;
        }
        if n > 63 || out.len() + n + 1 > 255 {
            return None;
        }
        let label = p.get(pos + 1..pos + 1 + n)?;
        if !out.is_empty() {
            out.push('.');
        }
        for &b in label {
            out.push(if b.is_ascii_graphic() { b as char } else { '?' });
        }
        pos += n + 1;
    }
}
fn text(p: &[u8], max: usize) -> String {
    String::from_utf8_lossy(p)
        .chars()
        .filter(|c| !c.is_control())
        .take(max)
        .collect()
}
fn service_mut<'a>(out: &'a mut Mdns, instance: &str) -> Option<&'a mut Service> {
    if let Some(i) = out
        .services
        .iter()
        .position(|s| s.instance.eq_ignore_ascii_case(instance))
    {
        return out.services.get_mut(i);
    }
    if out.services.len() >= 64 {
        return None;
    }
    out.services.push(Service {
        instance: String::from(instance),
        ..Service::default()
    });
    out.services.last_mut()
}
pub fn mdns(p: &[u8]) -> Option<Mdns> {
    if p.len() < 12 || p.len() > 9000 || p[2] & 0x80 == 0 {
        return None;
    }
    let qd = word(p, 4)? as usize;
    let n = word(p, 6)? as usize + word(p, 8)? as usize + word(p, 10)? as usize;
    if qd > 32 || n > 128 {
        return None;
    }
    let mut pos = 12;
    let mut out = Mdns::default();
    for _ in 0..qd {
        pos = name(p, pos)?.1.checked_add(4)?;
        if pos > p.len() {
            return None;
        }
    }
    for _ in 0..n {
        let (owner, h) = name(p, pos)?;
        let ty = word(p, h)?;
        let class = word(p, h + 2)? & 0x7fff;
        let len = word(p, h + 8)? as usize;
        let start = h + 10;
        let end = start.checked_add(len)?;
        let rd = p.get(start..end)?;
        pos = end;
        if class != 1 {
            continue;
        }
        match ty {
            1 if len == 4 => out.addresses.push((owner, core::net::IpAddr::from([rd[0], rd[1], rd[2], rd[3]]))),
            28 if len == 16 => out.addresses.push((owner, core::net::IpAddr::V6(<[u8;16]>::try_from(rd).ok()?.into()))),
            12 => {
                let (instance, next) = name(p, start)?;
                if next > end {
                    return None;
                }
                if owner.eq_ignore_ascii_case("_services._dns-sd._udp.local") {
                    out.queries.push((instance, 12));
                } else if instance.contains("._tcp.") || instance.contains("._udp.") {
                    service_mut(&mut out, &instance);
                    out.queries.push((instance.clone(), 33));
                    out.queries.push((instance, 16));
                }
            }
            33 if len >= 7 => {
                let (target, next) = name(p, start + 6)?;
                if next > end {
                    return None;
                }
                if let Some(s) = service_mut(&mut out, &owner) {
                    s.target = target.clone();
                    s.port = word(p, start + 4)?;
                }
                out.queries.push((target.clone(), 1));
                out.queries.push((target,28));
            }
            16 => {
                let mut offset = 0;
                while offset < rd.len() {
                    let len = rd[offset] as usize;
                    offset += 1;
                    let value = rd.get(offset..offset + len)?;
                    offset += len;
                    if let Some(eq) = value.iter().position(|b| *b == b'=') {
                        let key = &value[..eq];
                        if [b"model".as_slice(), b"md", b"ty", b"product"]
                            .iter()
                            .any(|k| key.eq_ignore_ascii_case(k))
                        {
                            if let Some(s) = service_mut(&mut out, &owner) {
                                s.model = text(&value[eq + 1..], 120);
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
    Some(out)
}

#[derive(Debug)]
pub struct Ssdp {
    pub location: String,
    pub service: String,
}
pub fn ssdp(p: &[u8]) -> Option<Ssdp> {
    if p.len() > 8192 {
        return None;
    }
    let s = core::str::from_utf8(p).ok()?;
    let mut lines = s.split("\r\n");
    if lines.next()?.split_whitespace().nth(1) != Some("200") {
        return None;
    }
    let mut location = String::new();
    let mut service = String::new();
    for line in lines.take(64) {
        if let Some((key, val)) = line.split_once(':') {
            if key.eq_ignore_ascii_case("location") && val.trim().len() <= 512 {
                location = String::from(val.trim());
            }
            if key.eq_ignore_ascii_case("st") {
                service = text(val.trim().as_bytes(), 160);
            }
        }
    }
    if location.is_empty() {
        None
    } else {
        Some(Ssdp { location, service })
    }
}
/// Only HTTP locations without credentials or header injection are accepted.
pub fn http_location(s: &str) -> Option<(String, u16, String)> {
    if s.len() > 512 || s.bytes().any(|b| b <= 32 || b >= 127) {
        return None;
    }
    let tail = s.strip_prefix("http://")?;
    let (authority, path) = tail.split_once('/').unwrap_or((tail, ""));
    if authority.is_empty()
        || authority.contains('@')
        || authority.contains('?')
        || authority.contains('#')
    {
        return None;
    }
    let (host, port) = if let Some(tail)=authority.strip_prefix('[') {
        let (ip,tail)=tail.split_once(']')?;
        let literal=ip.split_once('%').map(|(ip,_)|ip).unwrap_or(ip);
        literal.parse::<core::net::Ipv6Addr>().ok()?;
        let port=if tail.is_empty(){80}else{tail.strip_prefix(':')?.parse::<u16>().ok()?};
        (ip,port)
    } else if let Some((h,p))=authority.split_once(':'){(h,p.parse::<u16>().ok()?)}else{(authority,80)};
    if host.is_empty() || port == 0 {
        return None;
    }
    Some((String::from(host.replace("%25","%")), port, alloc::format!("/{}", path)))
}
pub fn xml_field(s: &str, tag: &str) -> String {
    let open = alloc::format!("<{}>", tag);
    let close = alloc::format!("</{}>", tag);
    let Some(start) = s.find(&open) else {
        return String::new();
    };
    let Some((value, _)) = s[start + open.len()..].split_once(&close) else {
        return String::new();
    };
    value
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .chars()
        .filter(|c| !c.is_control())
        .take(120)
        .collect()
}
