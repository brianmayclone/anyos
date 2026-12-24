//! C# source text in tokens, as far as the designer needs it.
use super::*;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Word,
    Text,
    Number,
    Sign,
}

#[derive(Clone, Copy, Debug)]
pub struct Token {
    pub kind: Kind,
    pub start: usize,
    pub end: usize,
}

/// Comments, spaces and lines for the compiler (`#region`) are left out.
/// Nothing if a text or comment does not end.
pub fn tokens(source: &str) -> Option<Vec<Token>> {
    let bytes = source.as_bytes();
    let mut out = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        let start = at;
        let rest = &bytes[at..];
        let kind = match bytes[at] {
            b if b.is_ascii_whitespace() => {
                at += 1;
                continue;
            }
            // Byte order mark.
            0xEF if rest.starts_with(&[0xEF, 0xBB, 0xBF]) => {
                at += 3;
                continue;
            }
            b'#' => {
                at = line_end(bytes, at);
                continue;
            }
            b'/' if rest.starts_with(b"//") => {
                at = line_end(bytes, at);
                continue;
            }
            b'/' if rest.starts_with(b"/*") => {
                at += source[at + 2..].find("*/")? + 4;
                continue;
            }
            b'"' | b'$' | b'@' if text_begin(rest).is_some() => {
                at = text_end(bytes, at)?;
                Kind::Text
            }
            b'\'' => {
                at += 1;
                while *bytes.get(at)? != b'\'' {
                    at += if bytes[at] == b'\\' { 2 } else { 1 };
                }
                at += 1;
                Kind::Text
            }
            b'0'..=b'9' => {
                while at < bytes.len() && (word_byte(bytes[at]) || (bytes[at] == b'.' && bytes.get(at + 1).is_some_and(u8::is_ascii_digit))) {
                    at += 1;
                }
                Kind::Number
            }
            b if word_byte(b) || b == b'@' => {
                at += 1;
                while at < bytes.len() && word_byte(bytes[at]) {
                    at += 1;
                }
                Kind::Word
            }
            _ => {
                at += 1;
                Kind::Sign
            }
        };
        out.push(Token { kind, start, end: at });
    }
    Some(out)
}

fn word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b >= 0x80
}

pub fn line_end(bytes: &[u8], from: usize) -> usize {
    bytes[from..].iter().position(|b| *b == b'\n').map_or(bytes.len(), |n| from + n)
}

/// Length of what stands before the first quotation mark: `$`, `@`, both.
fn text_begin(rest: &[u8]) -> Option<usize> {
    let marks = rest.iter().take_while(|b| matches!(b, b'$' | b'@')).count();
    (rest.get(marks) == Some(&b'"')).then_some(marks)
}

fn text_end(bytes: &[u8], from: usize) -> Option<usize> {
    let marks = text_begin(&bytes[from..])?;
    let verbatim = bytes[from..from + marks].contains(&b'@');
    let mut at = from + marks;
    let quotes = bytes[at..].iter().take_while(|b| **b == b'"').count();
    if !verbatim && quotes >= 3 {
        at += quotes;
        loop {
            let run = bytes.get(at..)?.iter().take_while(|b| **b == b'"').count();
            if run >= quotes {
                return Some(at + run);
            }
            at += run.max(1);
        }
    }
    at += 1;
    loop {
        match *bytes.get(at)? {
            b'"' if verbatim && bytes.get(at + 1) == Some(&b'"') => at += 2,
            b'"' => return Some(at + 1),
            b'\\' if !verbatim => at += 2,
            b'\n' if !verbatim => return None,
            _ => at += 1,
        }
    }
}
