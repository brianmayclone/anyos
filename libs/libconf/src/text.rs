//! Text in the line protocol between programs and the configuration service.
//! Both sides use this file.

use alloc::string::String;
use alloc::vec::Vec;

/// Replace the characters that separate fields and lines.
pub fn escape_value(value: &str) -> String {
    if value.is_empty() {
        return String::from("%empty");
    }
    let mut out = String::new();
    for ch in value.chars() {
        match ch {
            ' ' => out.push_str("%20"),
            '%' => out.push_str("%25"),
            '\n' => out.push_str("%0A"),
            '\r' => out.push_str("%0D"),
            ';' => out.push_str("%3B"),
            '|' => out.push_str("%7C"),
            _ => out.push(ch),
        }
    }
    out
}

/// The reverse of `escape_value`. Works on bytes, because one letter can
/// consist of several.
pub fn unescape_value(value: &str) -> String {
    if value == "%empty" {
        return String::new();
    }
    let digit = |b: Option<&u8>| b.and_then(|&b| (b as char).to_digit(16));
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if let (Some(hi), Some(lo)) = (digit(bytes.get(i + 1)), digit(bytes.get(i + 2))) {
                out.push((hi << 4 | lo) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}
