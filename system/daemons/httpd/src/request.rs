//! Reading a request: its first line, the address and where it leads.
use anyos_std::{format, String, Vec};
use crate::sites::RewriteRule;

pub struct HttpRequest<'a> {
    pub method: &'a str,
    pub path: String,
    pub host: &'a str,
}

pub fn parse_request(buf: &[u8], len: usize) -> Option<HttpRequest<'_>> {
    let text = core::str::from_utf8(&buf[..len]).ok()?;

    // Parse request line: "GET /path HTTP/1.1\r\n"
    let first_line_end = text.find('\r').or_else(|| text.find('\n'))?;
    let first_line = &text[..first_line_end];
    let mut parts = first_line.split(' ');
    let method = parts.next()?;
    let raw_path = parts.next()?;

    // URL-decode path and strip query string
    let path_no_query = raw_path.split('?').next().unwrap_or(raw_path);
    let path = url_decode(path_no_query);

    // Parse Host header
    let mut host = "";
    for line in text.split('\n') {
        let line = line.trim_end_matches('\r');
        if let Some(val) = line
            .strip_prefix("Host:")
            .or_else(|| line.strip_prefix("host:"))
        {
            host = val.trim();
            // Strip port from host
            if let Some(colon) = host.rfind(':') {
                host = &host[..colon];
            }
            break;
        }
    }

    Some(HttpRequest { method, path, host })
}

fn url_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut result = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                result.push(hi * 16 + lo);
                i += 3;
                continue;
            }
        }
        result.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(result).unwrap_or_else(|_| String::from(s))
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

pub fn apply_rewrites(path: &str, rules: &[RewriteRule]) -> String {
    for rule in rules {
        if rule.is_prefix {
            // Prefix match: /old/* → /new/*
            if path == rule.pattern || path.starts_with(&format!("{}/", rule.pattern)) {
                let suffix = &path[rule.pattern.len()..];
                return format!("{}{}", rule.target, suffix);
            }
        } else {
            // Exact match
            if path == rule.pattern {
                return rule.target.clone();
            }
        }
    }
    String::from(path)
}

pub fn is_safe_path(path: &str) -> bool {
    // Block path traversal
    if path.contains("..") {
        return false;
    }
    // Must start with /
    if !path.starts_with('/') {
        return false;
    }
    // Block null bytes
    if path.contains('\0') {
        return false;
    }
    true
}
