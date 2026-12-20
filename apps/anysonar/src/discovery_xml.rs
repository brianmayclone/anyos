//! Minimal namespace-agnostic XML scanning for WebDAV/CalDAV multistatus replies.
use alloc::{string::String, vec::Vec};

/// Locate the first element with the given local name; returns (inner_start, inner_end, after_end).
pub fn find<'a>(s: &'a str, local: &str) -> Option<(usize, usize, usize)> {
    let b = s.as_bytes();
    let mut i = 0;
    while let Some(off) = s[i..].find('<') {
        let lt = i + off;
        i = lt + 1;
        let rest = &s[lt + 1..];
        if rest.starts_with('/') || rest.starts_with('?') || rest.starts_with('!') {
            continue;
        }
        let name_end = rest
            .find(|c: char| c.is_whitespace() || c == '>' || c == '/')
            .unwrap_or(rest.len());
        let qname = &rest[..name_end];
        let ln = qname.rsplit(':').next().unwrap_or(qname);
        if !ln.eq_ignore_ascii_case(local) {
            continue;
        }
        let gt = lt + 1 + rest.find('>')?;
        if b[gt - 1] == b'/' {
            return Some((gt, gt, gt + 1)); // <x/>
        }
        let close = alloc::format!("</{}>", qname);
        let end = gt + 1 + s[gt + 1..].find(&close)?;
        return Some((gt + 1, end, end + close.len()));
    }
    None
}

pub fn has(s: &str, local: &str) -> bool {
    find(s, local).is_some()
}

pub fn text(s: &str, local: &str) -> Option<String> {
    let (a, b, _) = find(s, local)?;
    Some(decode(s[a..b].trim()))
}

/// All elements with the given local name (non-overlapping), returned as inner slices.
pub fn all<'a>(s: &'a str, local: &str) -> Vec<&'a str> {
    let mut out = Vec::new();
    let mut pos = 0;
    while pos < s.len() {
        match find(&s[pos..], local) {
            Some((a, b, after)) => {
                out.push(&s[pos + a..pos + b]);
                pos += after;
            }
            None => break,
        }
    }
    out
}

pub fn decode(s: &str) -> String {
    let s = s.trim();
    if let Some(inner) = s
        .strip_prefix("<![CDATA[")
        .and_then(|r| r.strip_suffix("]]>"))
    {
        return inner.into();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let Some(semi) = rest.find(';') else { break };
        let ent = &rest[1..semi];
        match ent {
            "amp" => out.push('&'),
            "lt" => out.push('<'),
            "gt" => out.push('>'),
            "quot" => out.push('"'),
            "apos" => out.push('\''),
            _ => {
                let cp = ent
                    .strip_prefix("#x")
                    .and_then(|h| u32::from_str_radix(h, 16).ok())
                    .or_else(|| ent.strip_prefix('#').and_then(|d| d.parse().ok()));
                match cp.and_then(char::from_u32) {
                    Some(c) => out.push(c),
                    None => out.push_str(&rest[..=semi]),
                }
            }
        }
        rest = &rest[semi + 1..];
    }
    out.push_str(rest);
    out
}

pub fn escape(s: &str) -> String {
    let mut o = String::new();
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            _ => o.push(c),
        }
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;
    const MS: &str = r#"<?xml version="1.0"?>
<d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav" xmlns:cs="http://calendarserver.org/ns/">
<d:response><d:href>/cal/work/</d:href><d:propstat><d:prop>
<d:displayname>Work &amp; Life</d:displayname>
<d:resourcetype><d:collection/><c:calendar/></d:resourcetype>
<x:calendar-color xmlns:x="http://apple.com/ns/ical/">#FF8800FF</x:calendar-color>
</d:prop></d:propstat></d:response>
<d:response><d:href>/cal/work/e1.ics</d:href><d:propstat><d:prop>
<d:getetag>"abc"</d:getetag>
<c:calendar-data><![CDATA[BEGIN:VCALENDAR
END:VCALENDAR]]></c:calendar-data></d:prop></d:propstat></d:response>
</d:multistatus>"#;
    #[test]
    fn scans() {
        let rs = all(MS, "response");
        assert_eq!(rs.len(), 2);
        assert_eq!(text(rs[0], "href").unwrap(), "/cal/work/");
        assert_eq!(text(rs[0], "displayname").unwrap(), "Work & Life");
        assert!(has(rs[0], "calendar"));
        assert!(!has(rs[1], "calendar"));
        assert_eq!(text(rs[0], "calendar-color").unwrap(), "#FF8800FF");
        assert_eq!(text(rs[1], "getetag").unwrap(), "\"abc\"");
        assert!(text(rs[1], "calendar-data")
            .unwrap()
            .starts_with("BEGIN:VCALENDAR"));
    }
    #[test]
    fn entities() {
        assert_eq!(decode("a&lt;b&#65;&#x42;"), "a<bAB");
    }
}
