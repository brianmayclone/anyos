//! Writes what is sent to a server.
use alloc::{format, string::String, vec::Vec};

use crate::url::Url;

/// What the headers of a request are made from.
pub struct Request<'a> {
    pub method: &'a str,
    pub url: &'a Url,
    /// `-H`: "Name: value", "Name:" removes one of ours, "Name;" is empty.
    pub headers: &'a [String],
    /// Ours, unless one with the same name was given.
    pub defaults: Vec<(&'a str, String)>,
    /// Another server than the one that was asked for.
    pub foreign: bool,
}

/// Name and value of `-H`. No value removes the header.
pub fn header(line: &str) -> Option<(&str, Option<&str>)> {
    let (name, value) = match (line.split_once(':'), line.strip_suffix(';')) {
        (Some((name, value)), _) => (name, Some(value.trim()).filter(|v| !v.is_empty())),
        (None, Some(name)) => (name, Some("")),
        (None, None) => return None,
    };
    let token = |c: u8| c.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&c);
    // A line break would add further headers.
    let valid = !name.is_empty() && name.bytes().all(token) && value.is_none_or(|v| !v.contains(['\r', '\n', '\0']));
    valid.then_some((name, value))
}

/// Only for the server that the user named.
fn secret(name: &str) -> bool {
    ["authorization", "cookie", "proxy-authorization"].iter().any(|n| name.eq_ignore_ascii_case(n))
}

impl Request<'_> {
    pub fn head(&self) -> String {
        let given: Vec<_> = self.headers.iter().filter_map(|line| header(line)).collect();
        let mut out = format!("{} {} HTTP/1.1\r\n", self.method, self.url.target);
        let host = ("Host", self.url.authority());
        for (name, value) in core::iter::once(&host).chain(&self.defaults) {
            // The name of another host was meant for the first one.
            let replaced = given.iter().any(|(n, _)| n.eq_ignore_ascii_case(name)) && !(self.foreign && *name == "Host");
            if !replaced && !(self.foreign && secret(name)) {
                out.push_str(&format!("{name}: {value}\r\n"));
            }
        }
        for (name, value) in given {
            let elsewhere = self.foreign && (secret(name) || name.eq_ignore_ascii_case("host"));
            if let Some(value) = value.filter(|_| !elsewhere) {
                out.push_str(&if value.is_empty() { format!("{name}:\r\n") } else { format!("{name}: {value}\r\n") });
            }
        }
        out.push_str("\r\n");
        out
    }
}

/// The method after a redirect. Forms are not sent again, except where the
/// server says so.
pub fn method_after(status: u16, method: &str) -> &str {
    match (status, method) {
        (301 | 302, "POST") => "GET",
        (303, m) if m != "HEAD" => "GET",
        _ => method,
    }
}

pub fn base64(data: &[u8]) -> String {
    const SIGNS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for part in data.chunks(3) {
        let bits = part.iter().fold(0u32, |all, b| all << 8 | *b as u32) << (8 * (3 - part.len()));
        for i in 0..4 {
            out.push(if i <= part.len() { SIGNS[(bits >> (18 - 6 * i)) as usize & 63] as char } else { '=' });
        }
    }
    out
}

/// One field of `-F`.
pub struct Field {
    pub name: String,
    pub data: Vec<u8>,
    pub file: Option<String>,
    pub kind: Option<String>,
}

pub fn multipart(fields: &[Field], boundary: &str) -> Vec<u8> {
    let quoted = |text: &str| text.replace('"', "%22").replace('\r', "%0D").replace('\n', "%0A");
    let mut out = Vec::new();
    for field in fields {
        out.extend(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{}\"", quoted(&field.name)).bytes());
        if let Some(file) = &field.file {
            out.extend(format!("; filename=\"{}\"", quoted(file)).bytes());
        }
        if let Some(kind) = &field.kind {
            out.extend(format!("\r\nContent-Type: {}", quoted(kind)).bytes());
        }
        out.extend(b"\r\n\r\n");
        out.extend(&field.data);
        out.extend(b"\r\n");
    }
    out.extend(format!("--{boundary}--\r\n").bytes());
    out
}

pub fn kind_of(file: &str) -> &'static str {
    match file.rsplit('.').next().unwrap_or("").to_ascii_lowercase().as_str() {
        "txt" => "text/plain",
        "html" | "htm" => "text/html",
        "xml" => "application/xml",
        "json" => "application/json",
        "pdf" => "application/pdf",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "svg" => "image/svg+xml",
        _ => "application/octet-stream",
    }
}
