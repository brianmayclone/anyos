// SPDX-License-Identifier: MIT
//! RFC 8010 §3 and Appendix A.1. IPP Print-Job and Get-Printer-Attributes.
//! Never redirect a document or infer a destination.
use alloc::{
    format,
    string::{String, ToString},
    vec,
    vec::Vec,
};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Pdf,
    PostScript,
    Pcl5,
}
impl Format {
    fn mime(self) -> &'static str {
        match self {
            Self::Pdf => "application/pdf",
            Self::PostScript => "application/postscript",
            Self::Pcl5 => "application/vnd.hp-PCL",
        }
    }
}
#[derive(Clone)]
pub struct Printer {
    host: String,
    pub port: u16,
    path: String,
}
impl Printer {
    pub fn parse(uri: &str) -> Option<Self> {
        let (host, path) = uri.strip_prefix("ipp://")?.split_once('/')?;
        if path.len() > 180
            || path.is_empty()
            || !path
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"/_-.".contains(&b))
        {
            return None;
        }
        let (host, port) = host.split_once(':').unwrap_or((host, "631"));
        if !port.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let port = port.parse::<u16>().ok().filter(|n| *n != 0)?;
        if let Ok(ip) = host.parse::<core::net::Ipv4Addr>() {
            if !unicast(ip) {
                return None;
            }
        } else if host.len() > 253
            || !host.bytes().any(|b| b.is_ascii_alphabetic())
            || !host.split('.').all(|label| {
                (1..=63).contains(&label.len())
                    && !label.starts_with('-')
                    && !label.ends_with('-')
                    && label
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-')
            })
        {
            return None;
        }
        Some(Self {
            host: host.to_string(),
            port,
            path: path.to_string(),
        })
    }
    #[cfg(test)]
    pub fn prefix(&self, id: u32, size: usize) -> Vec<u8> {
        self.header(id, size, Format::Pdf)
    }
    pub fn header(&self, id: u32, size: usize, format: Format) -> Vec<u8> {
        self.request(id, size, Some(format))
    }
    pub fn query(&self, id: u32) -> Vec<u8> {
        self.request(id, 0, None)
    }
    pub fn ipv4(&self) -> Option<[u8; 4]> {
        self.host
            .parse::<core::net::Ipv4Addr>()
            .ok()
            .map(|ip| ip.octets())
    }
    pub fn resolve(&self, dns: impl FnOnce(&str, &mut [u8; 4]) -> u32) -> Option<[u8; 4]> {
        if let Some(ip) = self.ipv4() {
            return Some(ip);
        }
        let mut ip = [0; 4];
        (dns(&self.host, &mut ip) == 0 && unicast(ip.into())).then_some(ip)
    }
    fn request(&self, id: u32, size: usize, document: Option<Format>) -> Vec<u8> {
        let host = format!("{}:{}", self.host, self.port);
        let mut op = vec![1, 1, 0, if document.is_some() { 2 } else { 11 }];
        op.extend_from_slice(&id.to_be_bytes());
        op.push(1);
        attr(&mut op, 0x47, "attributes-charset", "utf-8");
        attr(&mut op, 0x48, "attributes-natural-language", "en");
        attr(
            &mut op,
            0x45,
            "printer-uri",
            &format!("ipp://{}/{}", host, self.path),
        );
        if let Some(format) = document {
            attr(&mut op, 0x49, "document-format", format.mime());
        } else {
            attr(
                &mut op,
                0x44,
                "requested-attributes",
                "document-format-supported",
            );
        }
        op.push(3);
        let mut bytes=format!("POST /{} HTTP/1.1\r\nHost: {}\r\nContent-Type: application/ipp\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",self.path,host,op.len()+size).into_bytes();
        bytes.extend_from_slice(&op);
        bytes
    }
}
fn attr(out: &mut Vec<u8>, tag: u8, name: &str, value: &str) {
    out.push(tag);
    for s in [name, value] {
        out.extend_from_slice(&(s.len() as u16).to_be_bytes());
        out.extend_from_slice(s.as_bytes());
    }
}

fn field<'a>(data: &mut &'a [u8]) -> Option<&'a [u8]> {
    let n = u16::from_be_bytes(data.get(..2)?.try_into().ok()?) as usize;
    let field = data.get(2..2 + n)?;
    *data = &data[2 + n..];
    Some(field)
}

fn unicast(ip: core::net::Ipv4Addr) -> bool {
    !ip.is_multicast() && !ip.is_broadcast() && !ip.is_unspecified()
}

#[derive(Default, Debug, PartialEq, Eq)]
pub struct Attributes {
    pub pdf: bool,
    pub postscript: bool,
    pub pcl: bool,
    pub job: bool,
}

/// None denotes an incomplete HTTP response. Require an IPP success status,
/// matching request ID and actual job ID before reporting acceptance.
pub fn response(bytes: &[u8], id: u32) -> Option<bool> {
    Some(attributes(bytes, id)?.is_ok_and(|a| a.job))
}

pub fn attributes(bytes: &[u8], id: u32) -> Option<Result<Attributes, ()>> {
    let p = bytes.windows(4).position(|w| w == b"\r\n\r\n")?;
    let Ok(header) = core::str::from_utf8(&bytes[..p]) else {
        return Some(Err(()));
    };
    let mut lines = header.split("\r\n");
    let status = lines.next().unwrap_or("");
    if !status.starts_with("HTTP/1.") || status.split_ascii_whitespace().nth(1) != Some("200") {
        return Some(Err(()));
    }
    let mut ipp = false;
    let mut length = None;
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            return Some(Err(()));
        };
        if name.eq_ignore_ascii_case("Content-Type") {
            ipp = value.trim().eq_ignore_ascii_case("application/ipp");
        }
        if name.eq_ignore_ascii_case("Content-Length") {
            if length.is_some() {
                return Some(Err(()));
            }
            length = value.trim().parse::<usize>().ok();
        }
        if name.eq_ignore_ascii_case("Transfer-Encoding") {
            return Some(Err(()));
        }
    }
    let Some(n) = length else {
        return Some(Err(()));
    };
    if !ipp || !(9..=16384).contains(&n) {
        return Some(Err(()));
    }
    let body = bytes[p + 4..].get(..n)?;
    Some(parse(body, id).ok_or(()))
}

fn parse(body: &[u8], id: u32) -> Option<Attributes> {
    if body[..2] != [1, 1] || body[2] != 0 || body[4..8] != id.to_be_bytes() {
        return None;
    }
    let mut attrs = &body[8..];
    let mut group = 0;
    let mut result = Attributes::default();
    let mut formats = false;
    while let Some((&tag, tail)) = attrs.split_first() {
        attrs = tail;
        if tag == 3 {
            return attrs.is_empty().then_some(result);
        }
        if tag <= 0x0f {
            formats = false;
            group = tag;
            continue;
        }
        let name = field(&mut attrs)?;
        let value = field(&mut attrs)?;
        formats = group == 4
            && tag == 0x49
            && (name == b"document-format-supported" || (name.is_empty() && formats));
        if formats {
            result.pdf |= value.eq_ignore_ascii_case(Format::Pdf.mime().as_bytes());
            result.postscript |= value.eq_ignore_ascii_case(Format::PostScript.mime().as_bytes());
            result.pcl |= value.eq_ignore_ascii_case(Format::Pcl5.mime().as_bytes());
        }
        if group == 2 && tag == 0x21 && name == b"job-id" {
            result.job = i32::from_be_bytes(value.try_into().ok()?) > 0;
        }
    }
    None
}
