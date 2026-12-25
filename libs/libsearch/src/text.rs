//! Words out of the content of files.

use alloc::{borrow::Cow, string::String, vec::Vec};

pub const LONGEST_WORD: usize = 40;

/// Text of a file, None if it is no text.
pub fn decode(data: &[u8]) -> Option<Cow<'_, str>> {
    let wide = |big: bool| {
        let units = data[2..].chunks_exact(2).map(move |b| if big { u16::from_be_bytes([b[0], b[1]]) } else { u16::from_le_bytes([b[0], b[1]]) });
        Cow::Owned(char::decode_utf16(units).map(|c| c.unwrap_or(' ')).collect::<String>())
    };
    match data {
        [0xff, 0xfe, ..] => return Some(wide(false)),
        [0xfe, 0xff, ..] => return Some(wide(true)),
        _ => (),
    }
    if data[..data.len().min(4096)].contains(&0) {
        return None;
    }
    match core::str::from_utf8(data) {
        Ok(text) => Some(Cow::Borrowed(text)),
        // The end of a long file may be cut in the middle of a character.
        Err(e) if e.error_len().is_none() => core::str::from_utf8(&data[..e.valid_up_to()]).ok().map(Cow::Borrowed),
        // Old files with one byte per character
        Err(_) => Some(Cow::Owned(data.iter().map(|&b| b as char).collect())),
    }
}

/// Text of HTML or XML. In office files only the end of a paragraph, cell or
/// line parts words, because one word can be split over several tags.
pub fn without_tags(xml: &str, office: bool) -> String {
    let mut out = String::with_capacity(xml.len() / 2);
    let mut rest = xml;
    while let Some(open) = rest.find('<') {
        unescape(&rest[..open], &mut out);
        let Some(length) = rest[open..].find('>') else { return out };
        let tag = &rest[open + 1..open + length];
        let name = tag.trim_start_matches('/').split([' ', '/', '\t', '\n', '\r']).next().unwrap_or("");
        let short = name.rsplit(':').next().unwrap_or("");
        if !office || matches!(short, "p" | "h" | "si" | "br" | "cr" | "tab" | "s" | "line-break" | "table-cell" | "tc") {
            out.push(' ');
        }
        rest = &rest[open + length + 1..];
    }
    unescape(rest, &mut out);
    out
}

fn unescape(text: &str, out: &mut String) {
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let end = rest.bytes().take(12).position(|b| b == b';');
        let c = end.and_then(|end| match &rest[1..end] {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some(' '),
            "auml" => Some('ä'),
            "ouml" => Some('ö'),
            "uuml" => Some('ü'),
            "Auml" => Some('Ä'),
            "Ouml" => Some('Ö'),
            "Uuml" => Some('Ü'),
            "szlig" => Some('ß'),
            code => {
                let code = code.strip_prefix('#')?;
                let n = match code.strip_prefix(['x', 'X']) {
                    Some(hex) => u32::from_str_radix(hex, 16),
                    None => code.parse(),
                };
                n.ok().and_then(char::from_u32)
            }
        });
        match (c, end) {
            (Some(c), Some(end)) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            _ => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
}

/// Calls `each` with every word in small letters. Very long ones are no words
/// but data and are left out.
pub fn words(text: &str, mut each: impl FnMut(&str)) {
    let mut word = String::new();
    for c in text.chars().chain([' ']) {
        if c.is_ascii_alphanumeric() {
            word.push(c.to_ascii_lowercase());
        } else if !c.is_ascii() && c.is_alphanumeric() {
            word.extend(c.to_lowercase());
        } else if !word.is_empty() {
            if word.len() >= 2 && word.len() <= LONGEST_WORD {
                each(&word);
            }
            word.clear();
        }
    }
}

/// Every word of a text once.
pub fn distinct(text: &str, most: usize) -> Vec<String> {
    let mut found = alloc::collections::BTreeSet::new();
    words(text, |word| {
        if found.len() < most && !found.contains(word) {
            found.insert(String::from(word));
        }
    });
    found.into_iter().collect()
}
