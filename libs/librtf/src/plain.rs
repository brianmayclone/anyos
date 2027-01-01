// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Text files. An edited file keeps its encoding and its kind of line ends.

use alloc::string::String;
use alloc::vec::Vec;

use crate::codepage;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Encoding {
    #[default]
    Utf8,
    /// With the mark at the beginning that some Windows programs write.
    Utf8Mark,
    Utf16Little,
    Utf16Big,
    /// Windows-1252, for files that are no valid UTF-8.
    Western,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plain {
    /// With `\n` at the ends of the lines.
    pub text: String,
    pub encoding: Encoding,
    pub windows_lines: bool,
}

/// Nothing if the file is no text, or is damaged so that saving would change it.
pub fn read(data: &[u8]) -> Option<Plain> {
    let (text, encoding) = if let Some(rest) = data.strip_prefix(b"\xef\xbb\xbf") {
        (String::from(core::str::from_utf8(rest).ok()?), Encoding::Utf8Mark)
    } else if let Some(rest) = data.strip_prefix(b"\xff\xfe") {
        (wide(rest, u16::from_le_bytes)?, Encoding::Utf16Little)
    } else if let Some(rest) = data.strip_prefix(b"\xfe\xff") {
        (wide(rest, u16::from_be_bytes)?, Encoding::Utf16Big)
    } else if data.contains(&0) {
        return None;
    } else {
        match core::str::from_utf8(data) {
            Ok(text) => (String::from(text), Encoding::Utf8),
            Err(_) => (data.iter().map(|b| codepage::decode(1252, *b)).collect(), Encoding::Western),
        }
    };
    let windows_lines = text.contains("\r\n");
    let text = if text.contains('\r') { text.replace("\r\n", "\n").replace('\r', "\n") } else { text };
    Some(Plain { text, encoding, windows_lines })
}

fn wide(data: &[u8], join: fn([u8; 2]) -> u16) -> Option<String> {
    let pairs = data.chunks_exact(2);
    if !pairs.remainder().is_empty() {
        return None;
    }
    char::decode_utf16(pairs.map(|pair| join([pair[0], pair[1]]))).collect::<Result<_, _>>().ok()
}

/// A text that Windows-1252 has no letters for is written as UTF-8 instead.
pub fn write(plain: &Plain) -> Vec<u8> {
    let changed;
    let text = if plain.windows_lines {
        changed = plain.text.replace('\n', "\r\n");
        &changed
    } else {
        &plain.text
    };
    let marked = |mark: &[u8]| mark.to_vec();
    match plain.encoding {
        Encoding::Utf8 => text.as_bytes().to_vec(),
        Encoding::Utf8Mark => {
            let mut out = marked(b"\xef\xbb\xbf");
            out.extend_from_slice(text.as_bytes());
            out
        }
        Encoding::Utf16Little => {
            let mut out = marked(b"\xff\xfe");
            out.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
            out
        }
        Encoding::Utf16Big => {
            let mut out = marked(b"\xfe\xff");
            out.extend(text.encode_utf16().flat_map(u16::to_be_bytes));
            out
        }
        Encoding::Western => {
            let bytes: Option<Vec<u8>> = text.chars().map(|c| codepage::encode(1252, c)).collect();
            bytes.unwrap_or_else(|| text.as_bytes().to_vec())
        }
    }
}
