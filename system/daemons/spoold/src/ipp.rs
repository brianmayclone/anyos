// SPDX-License-Identifier: MIT
//! RFC 8010 §3 and Appendix A.1. Only a fixed administrator-configured IPv4
//! endpoint is supported. Never redirect a document or infer a destination.
use alloc::{
    format,
    string::{String, ToString},
    vec,
    vec::Vec,
};
#[derive(Clone)]
pub struct Printer {
    pub ip: [u8; 4],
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
        let port = port.parse::<u16>().ok().filter(|n| *n != 0)?;
        let ip = host.parse::<core::net::Ipv4Addr>().ok()?;
        if ip.is_multicast() || ip.is_broadcast() || ip.is_unspecified() {
            return None;
        }
        Some(Self {
            ip: ip.octets(),
            port,
            path: path.to_string(),
        })
    }
    #[cfg(test)]
    pub fn prefix(&self, id: u32, size: usize) -> Vec<u8> {
        self.header(id, size, false)
    }
    pub fn header(&self, id: u32, size: usize, ps: bool) -> Vec<u8> {
        let host = format!("{}:{}", core::net::Ipv4Addr::from(self.ip), self.port);
        let mut op = vec![1, 1, 0, 2];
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
        attr(
            &mut op,
            0x49,
            "document-format",
            if ps {
                "application/postscript"
            } else {
                "application/pdf"
            },
        );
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

/// None denotes an incomplete HTTP response. Require an IPP success status,
/// matching request ID and actual job ID before reporting acceptance.
pub fn response(bytes: &[u8], id: u32) -> Option<bool> {
    let p = bytes.windows(4).position(|w| w == b"\r\n\r\n")?;
    let Ok(header) = core::str::from_utf8(&bytes[..p]) else {
        return Some(false);
    };
    let mut lines = header.split("\r\n");
    let status = lines.next().unwrap_or("");
    if !status.starts_with("HTTP/1.") || status.split_ascii_whitespace().nth(1) != Some("200") {
        return Some(false);
    }
    let mut ipp = false;
    let mut length = None;
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            return Some(false);
        };
        if name.eq_ignore_ascii_case("Content-Type") {
            ipp = value.trim().eq_ignore_ascii_case("application/ipp");
        }
        if name.eq_ignore_ascii_case("Content-Length") {
            if length.is_some() {
                return Some(false);
            }
            length = value.trim().parse::<usize>().ok();
        }
        if name.eq_ignore_ascii_case("Transfer-Encoding") {
            return Some(false);
        }
    }
    let Some(n) = length else { return Some(false) };
    if !ipp || !(9..=16384).contains(&n) {
        return Some(false);
    }
    let body = bytes[p + 4..].get(..n)?;
    Some(accepted(body, id).unwrap_or(false))
}

fn accepted(body: &[u8], id: u32) -> Option<bool> {
    if body[..2] != [1, 1] || body[2] != 0 || body[4..8] != id.to_be_bytes() {
        return Some(false);
    }
    let mut attrs = &body[8..];
    let mut group = 0;
    let mut job = false;
    while let Some((&tag, tail)) = attrs.split_first() {
        attrs = tail;
        if tag == 3 {
            return Some(job && attrs.is_empty());
        }
        if tag <= 0x0f {
            group = tag;
            continue;
        }
        let name = field(&mut attrs)?;
        let value = field(&mut attrs)?;
        if group == 2 && tag == 0x21 && name == b"job-id" {
            job = i32::from_be_bytes(value.try_into().ok()?) > 0;
        }
    }
    Some(false)
}
