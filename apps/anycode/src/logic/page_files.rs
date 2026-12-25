// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Addresses inside the pages of extensions and the files behind them.
//!
//! A page lives at `https://page<n>.invalid/`. Its files keep their Linux
//! path there. Only folders that the extension named can be read.

use alloc::string::String;
use alloc::vec::Vec;

/// The page and the path of an address, without what follows the path.
pub fn split(address: &str) -> Option<(&str, &str)> {
    let rest = address.strip_prefix("https://")?;
    let (host, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    let page = host.strip_suffix(".invalid")?;
    let number = page.strip_prefix("page")?;
    if number.is_empty() || !number.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let end = path.find(['?', '#']).unwrap_or(path.len());
    Some((page, &path[..end]))
}

fn scheme(address: &str) -> Option<&str> {
    let (name, _) = address.split_once(':')?;
    let good = |c: char| c.is_ascii_alphanumeric() || "+-.".contains(c);
    (name.starts_with(|c: char| c.is_ascii_alphabetic()) && name.chars().all(good)).then_some(name)
}

/// The full address of a link that stands in the file at `base`.
pub fn resolve(base: &str, link: &str) -> String {
    let link = link.trim();
    if scheme(link).is_some() {
        return String::from(link);
    }
    if let Some(rest) = link.strip_prefix("//") {
        return alloc::format!("https://{rest}");
    }
    let start = base.find("://").map_or(0, |i| i + 3);
    let host = start + base[start..].find('/').unwrap_or(base.len() - start);
    let end = host + base[host..].find(['?', '#']).unwrap_or(base.len() - host);
    if link.is_empty() || link.starts_with('#') || link.starts_with('?') {
        return alloc::format!("{}{link}", &base[..end]);
    }
    let cut = link.find(['?', '#']).unwrap_or(link.len());
    let (path, more) = link.split_at(cut);
    let folder = if path.starts_with('/') {
        ""
    } else {
        base[host..end].rsplit_once('/').map_or("", |x| x.0)
    };
    let mut parts: Vec<&str> = Vec::new();
    let whole = alloc::format!("{folder}/{path}");
    for part in whole.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            part => parts.push(part),
        }
    }
    let slash = if path.ends_with('/') && !parts.is_empty() { "/" } else { "" };
    alloc::format!("{}/{}{slash}{more}", &base[..host], parts.join("/"))
}

pub fn decode(text: &str) -> Vec<u8> {
    let hex = |b: Option<&u8>| b.and_then(|b| (*b as char).to_digit(16)).map(|d| d as u8);
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match (bytes[i], hex(bytes.get(i + 1)), hex(bytes.get(i + 2))) {
            (b'%', Some(high), Some(low)) => {
                out.push(high << 4 | low);
                i += 3;
            }
            (b, ..) => {
                out.push(b);
                i += 1;
            }
        }
    }
    out
}

/// The Linux path for the path of an address, if one of `roots` holds it.
pub fn allowed(path: &str, roots: &[String]) -> Option<String> {
    let path = String::from_utf8(decode(path)).ok()?;
    if !path.starts_with('/') || path.contains('\0') || path.split('/').any(|p| p == "..") {
        return None;
    }
    let inside = |root: &String| {
        let root = root.trim_end_matches('/');
        path.strip_prefix(root).is_some_and(|rest| rest.starts_with('/'))
    };
    roots.iter().any(inside).then_some(path)
}

pub fn kind(path: &str) -> &'static str {
    let name = path.rsplit('/').next().unwrap_or("");
    match name.rsplit('.').next().unwrap_or("").to_ascii_lowercase().as_str() {
        "js" | "mjs" | "cjs" => "text/javascript",
        "css" => "text/css",
        "html" | "htm" => "text/html",
        "json" | "map" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "ico" => "image/x-icon",
        "wasm" => "application/wasm",
        "ttf" => "font/ttf",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "txt" | "md" => "text/plain",
        _ => "application/octet-stream",
    }
}

/// What a `data:` address holds, and its type.
pub fn data(address: &str) -> Option<(&str, Vec<u8>)> {
    let (head, body) = address.strip_prefix("data:")?.split_once(',')?;
    let base64 = head.split(';').any(|p| p.trim().eq_ignore_ascii_case("base64"));
    let bytes = decode(body);
    Some((head.split(';').next()?, if base64 { base64_decode(&bytes) } else { bytes }))
}

pub fn base64_decode(text: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let (mut bits, mut count) = (0u32, 0);
    for b in text {
        let value = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => continue,
        };
        bits = bits << 6 | value as u32;
        count += 6;
        if count >= 8 {
            count -= 8;
            out.push((bits >> count) as u8);
        }
    }
    out
}

/// Whether a file is meant by a pattern such as `*.{md,txt}`. Patterns
/// without a slash look at the name only.
pub fn meant(pattern: &str, path: &str) -> bool {
    let pattern = pattern.to_lowercase();
    let path = path.to_lowercase();
    let subject = if pattern.contains('/') { path.as_str() } else { path.rsplit('/').next().unwrap_or("") };
    let mut budget = 20_000;
    fits(&pattern, subject, &mut budget)
}

/// `budget` ends patterns that would take forever.
fn fits(pattern: &str, text: &str, budget: &mut u32) -> bool {
    if *budget == 0 {
        return false;
    }
    *budget -= 1;
    if let Some(rest) = pattern.strip_prefix("**") {
        let rest = rest.strip_prefix('/').unwrap_or(rest);
        return text.char_indices().map(|x| x.0).chain([text.len()]).any(|at| fits(rest, &text[at..], budget));
    }
    let mut letters = pattern.chars();
    match letters.next() {
        None => text.is_empty(),
        Some('*') => {
            let end = text.find('/').unwrap_or(text.len());
            let rest = letters.as_str();
            text[..end].char_indices().map(|x| x.0).chain([end]).any(|at| fits(rest, &text[at..], budget))
        }
        Some('?') => text.chars().next().is_some_and(|c| c != '/' && fits(letters.as_str(), &text[c.len_utf8()..], budget)),
        Some('{') => match pattern.split_once('}') {
            Some((choices, rest)) => choices[1..].split(',').any(|c| fits(&alloc::format!("{c}{rest}"), text, budget)),
            None => false,
        },
        Some(c) => text.strip_prefix(c).is_some_and(|rest| fits(letters.as_str(), rest, budget)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    const BASE: &str = "https://page3.invalid/ext/a/media/page.css?v=1#x";

    #[test]
    fn addresses() {
        assert_eq!(split(BASE), Some(("page3", "/ext/a/media/page.css")));
        assert_eq!(split("https://page3.invalid"), Some(("page3", "")));
        for other in ["https://example.com/a", "http://page3.invalid/a", "https://page.invalid/", "https://page3.invalid.example/", "https://xpage3.invalid/"] {
            assert_eq!(split(other), None, "{other}");
        }
    }

    #[test]
    fn links() {
        for (link, full) in [
            ("a.png", "https://page3.invalid/ext/a/media/a.png"),
            ("./a.png?b=/../c", "https://page3.invalid/ext/a/media/a.png?b=/../c"),
            ("../font/x.ttf", "https://page3.invalid/ext/a/font/x.ttf"),
            ("../../../../../x", "https://page3.invalid/x"),
            ("/p/x/", "https://page3.invalid/p/x/"),
            ("//example.com/x", "https://example.com/x"),
            ("data:image/png;base64,AA", "data:image/png;base64,AA"),
            ("command:a.b", "command:a.b"),
            ("#top", "https://page3.invalid/ext/a/media/page.css#top"),
        ] {
            assert_eq!(resolve(BASE, link), full);
        }
        assert_eq!(resolve("https://page3.invalid/", "x.js"), "https://page3.invalid/x.js");
        assert_eq!(resolve("https://page3.invalid", "x.js"), "https://page3.invalid/x.js");
    }

    #[test]
    fn only_named_folders() {
        let roots = vec![String::from("/ext/a/"), String::from("/p")];
        assert_eq!(allowed("/ext/a/b%20c.js", &roots).as_deref(), Some("/ext/a/b c.js"));
        assert_eq!(allowed("/p/x", &roots).as_deref(), Some("/p/x"));
        for bad in ["/ext/ab", "/ext/a", "/ext/a/../b", "/ext/a/%2e%2e/b", "/ext/a/..%2fb", "/etc/passwd", "ext/a/b", "/p%00/x", "/p/\u{0}", ""] {
            assert_eq!(allowed(bad, &roots), None, "{bad}");
        }
        assert_eq!(allowed("/x", &[]), None);
    }

    #[test]
    fn data_addresses() {
        assert_eq!(data("data:image/png;base64,AQL6"), Some(("image/png", vec![1, 2, 250])));
        assert_eq!(data("data:image/svg+xml,%3Csvg/%3E"), Some(("image/svg+xml", b"<svg/>".to_vec())));
        assert_eq!(data("https://x"), None);
        assert_eq!(kind("/a/b.SVG"), "image/svg+xml");
    }

    #[test]
    fn patterns_choose_files() {
        assert!(meant("*", "/home/a/x"));
        assert!(meant("*.{md,markdown}", "/home/a/Read.MD"));
        assert!(!meant("*.{md,markdown}", "/home/a/read.mdx"));
        assert!(meant("**/src/*.r?", "/home/src/a.rs") && meant("**/a.rs", "a.rs"));
        assert!(!meant("**/src/*.rs", "/home/src/b/a.rs"));
        assert!(!meant("*.{md", "a.md"));
        assert!(!meant(&"*a".repeat(40), &"a".repeat(200).replace("aa", "ab")));
    }
}
