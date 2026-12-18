//! Tiny namespace-agnostic XML reader for WebDAV/CardDAV multistatus answers.
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

pub fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

pub fn xml_unescape(s: &str) -> String {
    let s = s.trim();
    if let Some(c) = s.strip_prefix("<![CDATA[") {
        return c.strip_suffix("]]>").unwrap_or(c).into();
    }
    let mut o = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        o.push_str(&rest[..i]);
        let tail = &rest[i..];
        let Some(end) = tail.find(';') else {
            o.push_str(tail);
            rest = "";
            break;
        };
        match &tail[1..end] {
            "amp" => o.push('&'),
            "lt" => o.push('<'),
            "gt" => o.push('>'),
            "quot" => o.push('"'),
            "apos" => o.push('\''),
            e if e.starts_with("#x") => o.extend(u32::from_str_radix(&e[2..], 16).ok().and_then(char::from_u32)),
            e if e.starts_with('#') => o.extend(e[1..].parse::<u32>().ok().and_then(char::from_u32)),
            _ => o.push_str(&tail[..=end]),
        }
        rest = &tail[end + 1..];
    }
    o.push_str(rest);
    o
}

/// Find `<prefix:local ...>` starting at `from`. Returns (tag_start, inner_start, inner_end, after).
pub fn find_tag(xml: &str, local: &str, from: usize) -> Option<(usize, usize, usize, usize)> {
    let b = xml.as_bytes();
    let mut i = from;
    while let Some(off) = xml[i..].find('<') {
        let start = i + off;
        let name_start = start + 1;
        if b.get(name_start).is_some_and(|c| *c == b'/' || *c == b'?' || *c == b'!') {
            i = start + 1;
            continue;
        }
        let name_end = xml[name_start..].find(|c: char| c.is_whitespace() || c == '>' || c == '/').map(|x| name_start + x)?;
        let full = &xml[name_start..name_end];
        let this_local = full.rsplit(':').next().unwrap_or(full);
        let tag_end = xml[name_end..].find('>').map(|x| name_end + x)?;
        if this_local == local {
            if b[tag_end - 1] == b'/' {
                return Some((start, tag_end + 1, tag_end + 1, tag_end + 1));
            }
            // Matching close tag (same prefix), tolerating same-name nesting.
            let close = format!("</{}>", full);
            let open_pat = format!("<{}", full);
            let (mut depth, mut pos) = (1, tag_end + 1);
            loop {
                let nc = xml[pos..].find(&close)? + pos;
                let no = xml[pos..].find(&open_pat).map(|x| x + pos);
                match no {
                    Some(o) if o < nc && xml[o + open_pat.len()..].starts_with(|c: char| c == '>' || c == ' ' || c == '/') => {
                        depth += 1;
                        pos = o + open_pat.len();
                    }
                    _ => {
                        depth -= 1;
                        if depth == 0 {
                            return Some((start, tag_end + 1, nc, nc + close.len()));
                        }
                        pos = nc + close.len();
                    }
                }
            }
        }
        i = tag_end + 1;
    }
    None
}

/// Inner XML of every element with this local name.
pub fn elements(xml: &str, local: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some((_, a, b, after)) = find_tag(xml, local, from) {
        out.push(xml[a..b].into());
        from = after;
    }
    out
}

pub fn inner(xml: &str, local: &str) -> String {
    find_tag(xml, local, 0).map(|(_, a, b, _)| xml[a..b].into()).unwrap_or_default()
}

pub fn has_element(xml: &str, local: &str) -> bool {
    find_tag(xml, local, 0).is_some()
}

pub fn text_opt(xml: &str, local: &str) -> Option<String> {
    find_tag(xml, local, 0).map(|(_, a, b, _)| xml_unescape(&xml[a..b]))
}

pub fn text_of(xml: &str, local: &str) -> String {
    text_opt(xml, local).unwrap_or_default()
}

pub fn href_in(xml: &str, container: &str) -> Option<String> {
    let c = inner(xml, container);
    text_opt(&c, "href").filter(|s| !s.is_empty())
}
