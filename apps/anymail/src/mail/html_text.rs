// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Plain text for reading, copying and the bounded message list preview.

use alloc::string::String;

pub(super) fn preview(html: &str, limit: usize) -> String {
    let mut out = String::new();
    let mut remaining = limit;
    let mut space = false;
    extract(html, |ch| {
        if ch.is_whitespace() {
            space = !out.is_empty();
        } else {
            if space && remaining > 1 {
                out.push(' ');
                remaining -= 1;
            } else if space || remaining == 0 {
                return false;
            }
            space = false;
            out.push(ch);
            remaining -= 1;
        }
        remaining > 0
    });
    out
}

/// Readable plain text of an HTML document (for the text view and copying).
pub(crate) fn html_to_text(html: &str) -> String {
    let mut out = String::with_capacity(html.len() / 2);
    extract(html, |ch| {
        out.push(ch);
        true
    });
    // Collapse runs of blank lines.
    let mut cleaned = String::with_capacity(out.len());
    let mut blank = 0;
    for line in out.lines() {
        let l = line.trim_end();
        if l.trim().is_empty() {
            blank += 1;
            if blank > 1 {
                continue;
            }
        } else {
            blank = 0;
        }
        cleaned.push_str(l.trim_start_matches(' '));
        cleaned.push('\n');
    }
    cleaned
}

/// A quoted attribute can itself contain a greater-than sign.
fn tag_end(bytes: &[u8], mut i: usize) -> usize {
    let mut quote = None;
    while let Some(&c) = bytes.get(i) {
        match quote {
            Some(q) if c == q => quote = None,
            None if c == b'"' || c == b'\'' => quote = Some(c),
            None if c == b'>' => break,
            _ => {}
        }
        i += 1;
    }
    i
}

/// Stop scanning once the caller has enough visible characters.
fn extract(html: &str, mut emit: impl FnMut(char) -> bool) {
    let b = html.as_bytes();
    let mut previous = None;
    let mut push = |ch: char, normalize: bool| {
        if !normalize && ch == '\n' && previous == Some('\n') {
            return true;
        }
        let ch = if normalize && matches!(ch, '\r' | '\t' | '\n') {
            if matches!(previous, Some(' ' | '\n')) {
                return true;
            }
            ' '
        } else {
            ch
        };
        previous = Some(ch);
        emit(ch)
    };
    let mut i = 0;
    let mut in_head = false;
    while i < b.len() {
        // The end tag of head is optional. Only inspect text outside comments
        // and raw elements, so a body tag inside a script cannot end the head.
        if in_head && b[i] != b'<' {
            let end = html[i..].find('<').map_or(b.len(), |offset| i + offset);
            if html[i..end].trim().is_empty()
                || b[end..]
                    .get(..7)
                    .is_some_and(|tag| tag.eq_ignore_ascii_case(b"</head>"))
            {
                i = end;
                continue;
            }
            in_head = false;
        }
        if b[i] == b'<'
            && b.get(i + 1)
                .is_some_and(|c| c.is_ascii_alphabetic() || matches!(*c, b'/' | b'!' | b'?'))
        {
            if html[i..].starts_with("<!--") {
                let Some(end) = html[i + 4..].find("-->") else {
                    break;
                };
                i += 4 + end + 3;
                continue;
            }
            let j = tag_end(b, i + 1);
            let tag = &html[i + 1..j];
            let name = tag
                .trim_start_matches('/')
                .split(|c: char| c.is_whitespace() || c == '/')
                .next()
                .unwrap_or("")
                .to_ascii_lowercase();
            if name == "head" {
                in_head = !tag.starts_with('/');
                i = j + 1;
                continue;
            }
            if !tag.starts_with('/') && matches!(name.as_str(), "style" | "script" | "title") {
                let close = alloc::format!("</{}", name);
                i = j + 1;
                while i < b.len() {
                    let end = i + close.len();
                    if end < b.len()
                        && b[i..end].eq_ignore_ascii_case(close.as_bytes())
                        && (b[end] == b'>' || b[end].is_ascii_whitespace())
                    {
                        i = tag_end(b, end) + 1;
                        break;
                    }
                    i += 1;
                }
                continue;
            }
            if in_head {
                if matches!(name.as_str(), "meta" | "base" | "link") {
                    i = j + 1;
                    continue;
                }
                in_head = false;
            }
            match name.as_str() {
                "br" | "p" | "div" | "tr" | "li" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6"
                | "blockquote" | "table" | "hr" => {
                    if !push('\n', false) {
                        break;
                    }
                    if name == "li"
                        && !tag.starts_with('/')
                        && (!push('-', false) || !push(' ', false))
                    {
                        break;
                    }
                }
                "td" | "th" if tag.starts_with('/') => {
                    if !push('\t', false) {
                        break;
                    }
                }
                _ => {}
            }
            i = j + 1;
        } else if b[i] == b'&' {
            let mut j = i + 1;
            while j < b.len() && j < i + 10 && b[j] != b';' && b[j] != b' ' && b[j] != b'<' {
                j += 1;
            }
            if j < b.len() && b[j] == b';' {
                let ent = &html[i + 1..j];
                let rep = match ent {
                    "nbsp" => Some(' '),
                    "amp" => Some('&'),
                    "lt" => Some('<'),
                    "gt" => Some('>'),
                    "quot" => Some('"'),
                    "apos" => Some('\''),
                    _ => ent
                        .strip_prefix('#')
                        .and_then(|n| {
                            if let Some(h) = n.strip_prefix('x').or_else(|| n.strip_prefix('X')) {
                                u32::from_str_radix(h, 16).ok()
                            } else {
                                n.parse::<u32>().ok()
                            }
                        })
                        .and_then(char::from_u32),
                };
                if let Some(c) = rep {
                    if !push(c, false) {
                        break;
                    }
                    i = j + 1;
                    continue;
                }
            }
            if !push('&', false) {
                break;
            }
            i += 1;
        } else {
            // Copy one UTF-8 char.
            let ch = html[i..].chars().next().unwrap();
            if !push(ch, true) {
                break;
            }
            i += ch.len_utf8();
        }
    }
}
