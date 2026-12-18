// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Plain-text helpers for message bodies.

use alloc::string::String;

/// Convert an HTML mail body to readable plain text. Scripts and styles are
/// dropped, block elements become line breaks, common entities are decoded.
pub fn html_to_text(html: &str) -> String {
    let lower: String = html.chars().map(|c| c.to_ascii_lowercase()).collect();
    let b = html.as_bytes();
    let lb = lower.as_bytes();
    let mut out = String::with_capacity(html.len() / 2);
    let mut i = 0;
    while i < b.len() {
        if b[i] != b'<' {
            let next = lower[i..].find('<').map_or(b.len(), |p| i + p);
            decode_entities(&html[i..next], &mut out);
            i = next;
            continue;
        }
        let name_end = lower[i + 1..]
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '/'))
            .map_or(b.len(), |p| i + 1 + p);
        let name = &lower[i + 1..name_end];
        let close_at = |from: usize| -> usize {
            let mut quote = 0u8;
            let mut j = from;
            while j < lb.len() {
                let c = lb[j];
                if quote != 0 {
                    if c == quote {
                        quote = 0;
                    }
                } else if c == b'"' || c == b'\'' {
                    quote = c;
                } else if c == b'>' {
                    return j + 1;
                }
                j += 1;
            }
            lb.len()
        };
        if name == "script" || name == "style" || name == "head" {
            let end_tag = alloc::format!("</{}", name);
            i = match lower[i..].find(end_tag.as_str()) {
                Some(p) => close_at(i + p),
                None => b.len(),
            };
            continue;
        }
        if matches!(
            name.trim_start_matches('/'),
            "br" | "p" | "div" | "tr" | "li" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "table" | "blockquote"
        ) {
            if !out.ends_with('\n') {
                out.push('\n');
            }
        } else if matches!(name, "td" | "th") {
            out.push(' ');
        }
        i = close_at(i);
    }
    collapse_blank_lines(&out)
}

fn decode_entities(s: &str, out: &mut String) {
    let mut rest = s;
    while let Some(p) = rest.find('&') {
        out.push_str(&rest[..p]);
        rest = &rest[p..];
        let end = rest.find(';').filter(|e| *e <= 10);
        let Some(end) = end else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let ent = &rest[1..end];
        let decoded = match ent {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" | "#39" => Some('\''),
            "nbsp" => Some(' '),
            _ => {
                if let Some(num) = ent.strip_prefix('#') {
                    let code = match num.strip_prefix(['x', 'X']) {
                        Some(hex) => u32::from_str_radix(hex, 16).ok(),
                        None => num.parse::<u32>().ok(),
                    };
                    code.and_then(char::from_u32)
                } else {
                    None
                }
            }
        };
        match decoded {
            Some(c) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
}

fn collapse_blank_lines(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut blank = 0;
    for line in s.lines() {
        let line = line.trim_end();
        if line.trim().is_empty() {
            blank += 1;
            if blank > 1 {
                continue;
            }
        } else {
            blank = 0;
        }
        out.push_str(line.trim_start());
        out.push('\n');
    }
    String::from(out.trim())
}

/// Cut `s` to at most `max` characters; the flag tells if it was cut.
pub fn truncate_chars(s: &str, max: usize) -> (String, bool) {
    if s.chars().count() <= max {
        return (String::from(s), false);
    }
    (s.chars().take(max).collect(), true)
}
