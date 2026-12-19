// SPDX-License-Identifier: MIT
//! One-shot IPv4 printer browsing. Replies are unauthenticated hints, never
//! authority to fetch URLs, connect to arbitrary hosts or submit jobs.
use crate::xml::Element;
use alloc::{
    format,
    string::{String, ToString},
    vec,
    vec::Vec,
};

const SERVICES: [&str; 4] = [
    "_ipp._tcp.local",
    "_ipps._tcp.local",
    "_pdl-datastream._tcp.local",
    "_printer._tcp.local",
];
const LIMIT: usize = 32;
#[derive(Default, Debug)]
pub struct Device {
    pub ip: [u8; 4],
    pub name: String,
    pub ipp: Option<String>,
    pub secure: bool,
    pub raw: Option<u16>,
    pub wsd: bool,
    pub lpd: bool,
    pub ambiguous: bool,
}
impl Device {
    pub fn address(&self) -> String {
        core::net::Ipv4Addr::from(self.ip).to_string()
    }
    pub fn label(&self) -> String {
        let mut s = format!(
            "{} · {}",
            if self.name.is_empty() {
                "Printer"
            } else {
                &self.name
            },
            self.address()
        );
        for (yes, name) in [
            (self.secure, "IPPS"),
            (self.ipp.is_some(), "IPP"),
            (self.raw.is_some(), "JetDirect"),
            (self.wsd, "WSD"),
            (self.lpd, "LPD"),
        ] {
            if yes {
                s.push_str(" · ");
                s.push_str(name)
            }
        }
        s
    }
}
#[derive(Default)]
struct Service {
    ip: [u8; 4],
    name: String,
    kind: usize,
    port: Option<u16>,
    path: Option<String>,
    seen: bool,
    asked: bool,
}
#[derive(Default)]
struct Browser {
    records: Vec<Service>,
    wsd: Vec<[u8; 4]>,
}

fn question(id: u16, name: &str, typ: u16) -> Vec<u8> {
    let mut out = vec![0; 12];
    out[..2].copy_from_slice(&id.to_be_bytes());
    out[5] = 1;
    for label in name.split('.') {
        out.push(label.len() as u8);
        out.extend_from_slice(label.as_bytes())
    }
    out.push(0);
    out.extend_from_slice(&typ.to_be_bytes());
    out.extend_from_slice(&[0, 1]);
    out
}
fn number(b: &[u8], p: usize) -> Option<u16> {
    Some(u16::from_be_bytes(b.get(p..p + 2)?.try_into().ok()?))
}
fn dns_name(b: &[u8], pos: &mut usize) -> Option<String> {
    let mut p = *pos;
    let mut jumped = false;
    let mut name = String::new();
    for _ in 0..64 {
        let n = *b.get(p)? as usize;
        if n & 192 == 192 {
            let target = usize::from(number(b, p)? & 0x3fff);
            if target >= p || target < 12 {
                return None;
            }
            if !jumped {
                *pos = p + 2;
                jumped = true
            }
            p = target;
            continue;
        }
        if n > 63 {
            return None;
        }
        p += 1;
        if n == 0 {
            if !jumped {
                *pos = p
            }
            return Some(name);
        }
        if !name.is_empty() {
            name.push('.')
        }
        let label = core::str::from_utf8(b.get(p..p + n)?).ok()?;
        if label.contains(['.', '|'])
            || label.chars().any(|c| {
                c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
            })
        {
            return None;
        }
        name.push_str(label);
        p += n;
        if name.len() > 253 {
            return None;
        }
    }
    None
}
fn txt_path(mut b: &[u8]) -> Option<String> {
    while let Some((&n, rest)) = b.split_first() {
        let field = rest.get(..n as usize)?;
        b = &rest[n as usize..];
        if field
            .get(..3)
            .is_some_and(|s| s.eq_ignore_ascii_case(b"rp="))
        {
            let path = core::str::from_utf8(&field[3..])
                .ok()?
                .trim_start_matches('/');
            if path.is_empty()
                || path.len() > 180
                || path.split('/').any(|s| matches!(s, "." | ".."))
                || !path
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"/_-.".contains(&c))
            {
                return None;
            }
            return Some(path.into());
        }
    }
    None
}
impl Browser {
    fn record(&mut self, ip: [u8; 4], name: String) -> Option<&mut Service> {
        let (_, suffix) = name.split_once('.')?;
        let kind = SERVICES
            .iter()
            .position(|s| suffix.eq_ignore_ascii_case(s))?;
        if let Some(i) = self
            .records
            .iter()
            .position(|s| s.ip == ip && s.name.eq_ignore_ascii_case(&name))
        {
            return self.records.get_mut(i);
        }
        if self.records.len() >= LIMIT {
            return None;
        }
        self.records.push(Service {
            ip,
            name,
            kind,
            ..Default::default()
        });
        self.records.last_mut()
    }
    fn mdns(&mut self, ip: [u8; 4], id: u16, b: &[u8]) -> Option<()> {
        if b.len() < 12 || number(b, 0)? != id || number(b, 2)? & 0xfa0f != 0x8000 {
            return None;
        }
        let questions = usize::from(number(b, 4)?);
        let count =
            usize::from(number(b, 6)?) + usize::from(number(b, 8)?) + usize::from(number(b, 10)?);
        if questions > 8 || count > 64 {
            return None;
        }
        let mut p = 12;
        for _ in 0..questions {
            dns_name(b, &mut p)?;
            p += 4
        }
        let mut additions = Vec::new();
        for _ in 0..count {
            let owner = dns_name(b, &mut p)?;
            let typ = number(b, p)?;
            let class = number(b, p + 2)? & 0x7fff;
            let len = usize::from(number(b, p + 8)?);
            let live = b[p + 4..p + 8] != [0; 4];
            p += 10;
            let data = b.get(p..p + len)?;
            if class == 1 && live {
                match typ {
                    12 => {
                        let mut end = p;
                        let name = dns_name(b, &mut end)?;
                        if end == p + len
                            && SERVICES.iter().any(|s| owner.eq_ignore_ascii_case(s))
                            && name
                                .split_once('.')
                                .is_some_and(|(_, s)| s.eq_ignore_ascii_case(&owner))
                        {
                            additions.push((name, None, None, true))
                        }
                    }
                    33 if len >= 7 => {
                        let mut end = p + 6;
                        let target = dns_name(b, &mut end)?;
                        let port = number(data, 4)?;
                        if end == p + len
                            && port != 0
                            && target.to_ascii_lowercase().ends_with(".local")
                        {
                            additions.push((owner, Some(port), None, false))
                        }
                    }
                    16 => additions.push((owner, None, txt_path(data), false)),
                    _ => (),
                }
            }
            p += len;
        }
        if p != b.len() {
            return None;
        }
        for (name, port, path, seen) in additions {
            if let Some(service) = self.record(ip, name) {
                service.seen |= seen;
                if port.is_some() {
                    service.port = port
                }
                if path.is_some() {
                    service.path = path
                }
            }
        }
        Some(())
    }
    fn finish(self) -> Vec<Device> {
        let mut devices = Vec::<Device>::new();
        for s in self.records.into_iter().filter(|s| s.seen) {
            let i = devices
                .iter()
                .position(|d| d.ip == s.ip)
                .unwrap_or_else(|| {
                    devices.push(Device {
                        ip: s.ip,
                        name: s.name.split('.').next().unwrap_or("").into(),
                        ..Default::default()
                    });
                    devices.len() - 1
                });
            let d = &mut devices[i];
            match s.kind {
                0 => {
                    if let (Some(port), Some(path)) = (s.port, s.path) {
                        let address = format!("{}:{}/{}", d.address(), port, path);
                        d.ambiguous |= d.ipp.as_ref().is_some_and(|old| old != &address);
                        d.ipp = Some(address);
                    }
                }
                1 => d.secure = true,
                2 => {
                    if let Some(port) = s.port {
                        d.ambiguous |= d.raw.is_some_and(|old| old != port);
                        d.raw = Some(port);
                    }
                }
                _ => d.lpd = true,
            }
        }
        for ip in self.wsd {
            if let Some(d) = devices.iter_mut().find(|d| d.ip == ip) {
                d.wsd = true
            } else if devices.len() < LIMIT {
                devices.push(Device {
                    ip,
                    wsd: true,
                    ..Default::default()
                })
            }
        }
        // Never expose a plaintext candidate for a secure or ambiguous
        // host, regardless of record ordering.
        for d in &mut devices {
            if d.secure || d.ambiguous {
                d.ipp = None;
                d.raw = None;
            }
        }
        devices
    }
}

const DISC: &str = "http://schemas.xmlsoap.org/ws/2005/04/discovery";
const PRINT: &str = "http://schemas.microsoft.com/windows/2006/08/wdp/print";
fn probe(id: &str) -> String {
    format!(
        r#"<s:Envelope xmlns:s="http://www.w3.org/2003/05/soap-envelope" xmlns:a="http://schemas.xmlsoap.org/ws/2004/08/addressing" xmlns:d="{DISC}" xmlns:p="{PRINT}"><s:Header><a:Action>{DISC}/Probe</a:Action><a:MessageID>{id}</a:MessageID><a:To>urn:schemas-xmlsoap-org:ws:2005:04:discovery</a:To></s:Header><s:Body><d:Probe><d:Types>p:PrintDevice</d:Types></d:Probe></s:Body></s:Envelope>"#
    )
}
fn child<'a>(e: &'a Element, name: &str) -> Option<&'a Element> {
    e.child_elements()
        .find(|c| c.name().rsplit(':').next() == Some(name))
}
fn wsd(id: &str, b: &[u8]) -> Option<()> {
    let xml = core::str::from_utf8(b)
        .ok()?
        .trim_start_matches('\u{feff}')
        .trim_start();
    if xml.len() > 8192 || xml.contains("<!") || xml.matches('<').count() > 80 {
        return None;
    }
    let doc = crate::xml::Document::parse(xml).ok()?;
    let root = &doc.root;
    let header = child(root, "Header")?;
    if child(header, "RelatesTo")?.text()?.trim() != id
        || child(header, "Action")?.text()?.trim() != format!("{DISC}/ProbeMatches")
    {
        return None;
    }
    let body = child(root, "Body")?;
    let list = child(body, "ProbeMatches")?;
    for m in list.children_named("ProbeMatch").chain(
        list.child_elements()
            .filter(|c| c.name().ends_with(":ProbeMatch")),
    ) {
        let Some(types) = child(m, "Types") else {
            continue;
        };
        for ty in types.text()?.split_ascii_whitespace() {
            if let Some((prefix, "PrintDevice")) = ty.split_once(':') {
                let k = format!("xmlns:{prefix}");
                if [types, m, list, body, root].iter().find_map(|e| e.attr(&k)) == Some(PRINT) {
                    return Some(());
                }
            }
        }
    }
    None
}

fn local(ip: [u8; 4], me: [u8; 4], mask: [u8; 4]) -> bool {
    let src = u32::from_be_bytes(ip);
    let m = u32::from_be_bytes(mask);
    m != 0
        && me != [0; 4]
        && ip != me
        && !matches!(ip[0], 0 | 127 | 224..=255)
        && src & m == u32::from_be_bytes(me) & m
        && src & !m != 0
        && src & !m != !m
}

/// Run on a worker. No unicast connections, model queries or port scans.
#[cfg(not(test))]
pub fn browse() -> Result<Vec<Device>, &'static str> {
    use crate::{net, process, sys};
    let mut cfg = [0; 24];
    net::get_config(&mut cfg);
    let me = cfg[..4].try_into().unwrap();
    let mask = cfg[4..8].try_into().unwrap();
    if me == [0; 4] || mask == [0; 4] {
        return Err("No network connection");
    }
    let mut nonce = [0u8; 16];
    sys::random(&mut nonce);
    nonce[6] = nonce[6] & 15 | 64;
    nonce[8] = nonce[8] & 63 | 128;
    let id = u16::from_be_bytes([nonce[0], nonce[1]]).max(1);
    let uuid = format!(
        "urn:uuid:{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
        u32::from_be_bytes(nonce[..4].try_into().unwrap()),
        number(&nonce, 4).unwrap(),
        number(&nonce, 6).unwrap(),
        number(&nonce, 8).unwrap(),
        u64::from_be_bytes(nonce[8..].try_into().unwrap()) & 0xffffffffffff
    );
    let port = (0..16)
        .map(|i| 49152 + (id.wrapping_add(i) % 16384))
        .find(|p| net::udp_bind(*p) == 0)
        .ok_or("Discovery unavailable")?;
    let send =
        |data: &[u8]| net::udp_sendto(&[224, 0, 0, 251], 5353, port, data, 0) == data.len() as u32;
    let mut browser = Browser::default();
    let mut packet = vec![0; 8201];
    let mut sent = false;
    for _ in 0..2 {
        for name in SERVICES {
            sent |= send(&question(id, name, 12))
        }
        let xml = probe(&uuid);
        sent |= net::udp_sendto(&[239, 255, 255, 250], 3702, port, xml.as_bytes(), 0)
            == xml.len() as u32;
        let start = sys::uptime_ms();
        while sys::uptime_ms().wrapping_sub(start) < 1250 {
            for _ in 0..8 {
                let n = net::udp_recvfrom(port, &mut packet) as usize;
                if !(8..=8200).contains(&n) {
                    break;
                }
                let ip = packet[..4].try_into().unwrap();
                if !local(ip, me, mask) {
                    continue;
                }
                let b = &packet[8..n];
                if packet[4..6] != 5353u16.to_le_bytes() {
                    if browser.wsd.len() < LIMIT
                        && !browser.wsd.contains(&ip)
                        && wsd(&uuid, b).is_some()
                    {
                        browser.wsd.push(ip)
                    }
                } else {
                    browser.mdns(ip, id, b);
                }
            }
            for s in &mut browser.records {
                if s.seen && !s.asked && (s.port.is_none() || (s.kind == 0 && s.path.is_none())) {
                    s.asked = true;
                    send(&question(id, &s.name, 255));
                }
            }
            process::sleep(25);
        }
    }
    net::udp_unbind(port);
    if !sent {
        return Err("Discovery unavailable");
    }
    Ok(browser.finish())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn mdns(service: &str) -> Vec<u8> {
        let mut b = question(31, service, 12);
        b[2] = 0x84;
        b[7] = 1;
        b[11] = 2;
        let mut rr = |owner: &[u8], kind: u8, payload: &[u8]| {
            b.extend_from_slice(owner);
            b.extend_from_slice(&[0, kind, 0, 1, 0, 0, 0, 10, 0, payload.len() as u8]);
            b.extend_from_slice(payload);
        };
        let instance = b"\x06Office\xc0\x0c";
        rr(b"\xc0\x0c", 12, instance);
        rr(instance, 33, b"\0\0\0\0\x02\x77\x05laser\x05local\0");
        rr(instance, 16, b"\x0crp=ipp/print");
        b
    }
    #[test]
    fn browse_merges_services_and_preserves_secure_endpoint() {
        let mut browser = Browser::default();
        let ip = [192, 0, 2, 1];
        for service in SERVICES {
            browser.mdns(ip, 31, &mdns(service)).unwrap();
        }
        browser.wsd.push(ip);
        let result = browser.finish();
        assert_eq!(result.len(), 1);
        let d = &result[0];
        assert_eq!(d.ipp, None);
        assert!(d.secure && d.wsd && d.lpd);
        assert_eq!(d.raw, None);
        assert!(d.label().contains("IPPS"));
    }
    #[test]
    fn separate_queues_are_not_silently_substituted() {
        let mut b = Browser::default();
        let ip = [192, 0, 2, 1];
        b.mdns(ip, 31, &mdns(SERVICES[0])).unwrap();
        assert_eq!(b.records[0].path.as_deref(), Some("ipp/print"));
        let mut other = mdns(SERVICES[0]);
        for pos in 0..other.len() - 6 {
            if other[pos..pos + 6] == *b"Office" {
                other[pos..pos + 6].copy_from_slice(b"Studio")
            }
        }
        let len = other.len();
        other[len - 5..].copy_from_slice(b"photo");
        b.mdns(ip, 31, &other).unwrap();
        let result = b.finish();
        assert!(result[0].ambiguous && result[0].ipp.is_none());
    }
    #[test]
    fn reject_invalid_mdns() {
        let mut b = mdns(SERVICES[0]);
        let mut browser = Browser::default();
        let ip = [192, 0, 2, 1];
        for i in 0..b.len() {
            assert!(browser.mdns(ip, 31, &b[..i]).is_none());
        }
        assert!(browser.mdns(ip, 32, &b).is_none());
        b[12] = 192;
        b[13] = 12;
        assert!(browser.mdns(ip, 31, &b).is_none());
        assert!(browser.finish().is_empty());
        for txt in [
            b"\x08rp=../xx".as_slice(),
            b"\x07rp=x|yw",
            b"\x08rp=short".split_at(4).0,
        ] {
            assert!(txt_path(txt).is_none());
        }
        assert!(local(ip, [192, 0, 2, 2], [255, 255, 255, 0]));
        assert!(!local(ip, [192, 0, 3, 2], [255, 255, 255, 0]));
    }
    #[test]
    fn wsd_requires_correlated_print_matches() {
        let response = probe("urn:uuid:test")
            .replace("/Probe<", "/ProbeMatches<")
            .replace("MessageID", "RelatesTo")
            .replace("<d:Probe>", "<d:ProbeMatches><d:ProbeMatch>")
            .replace("</d:Probe>", "</d:ProbeMatch></d:ProbeMatches>");
        assert!(wsd("urn:uuid:test", response.as_bytes()).is_some());
        assert!(wsd("urn:uuid:wrong", response.as_bytes()).is_none());
        assert!(wsd(
            "urn:uuid:test",
            response.replace("PrintDevice", "Scanner").as_bytes()
        )
        .is_none());
        assert!(wsd(
            "urn:uuid:test",
            response.replace(PRINT, "urn:bogus").as_bytes()
        )
        .is_none());
    }
}
