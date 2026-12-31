//! Number formats for the inspector. The code is always the English one of files.
use alloc::{format, string::String, vec::Vec};
use libnumfmt::Locale;

/// The names in the list of the inspector, in the same order as [`code`].
pub const KINDS: [&str; 9] = ["General", "Number", "Currency", "Percent", "Date", "Time", "Date and time", "Scientific", "Text"];

pub fn code(kind: usize, locale: &Locale) -> String {
    match kind {
        1 => "#,##0.00".into(),
        2 => locale.currency_format().into(),
        3 => "0%".into(),
        4 => locale.date_format().into(),
        5 => "hh:mm".into(),
        6 => format!("{} hh:mm", locale.date_format()),
        7 => "0.00E+00".into(),
        8 => "@".into(),
        _ => "General".into(),
    }
}

/// Without quoted text, colours and other brackets.
fn bare(code: &str) -> String {
    let (mut out, mut quoted, mut bracket, mut escaped) = (String::new(), false, false, false);
    for c in code.chars() {
        match c {
            _ if escaped => escaped = false,
            '"' => quoted = !quoted,
            _ if quoted => {}
            '\\' | '_' | '*' => escaped = true,
            '[' => bracket = true,
            ']' => bracket = false,
            _ if bracket => {}
            _ => out.push(c.to_ascii_lowercase()),
        }
    }
    out
}

/// Which name of the list fits a code. `None` for one of its own.
pub fn kind(code: &str) -> Option<usize> {
    if code.is_empty() || code.eq_ignore_ascii_case("General") {
        return Some(0);
    }
    if code == "@" {
        return Some(8);
    }
    let bare = bare(code);
    let (date, time) = (bare.contains(['y', 'd']), bare.contains(['h', 's']));
    match (date, time) {
        (true, true) => return Some(6),
        (true, false) => return Some(4),
        (false, true) => return Some(5),
        _ => {}
    }
    if bare.contains("e+") || bare.contains("e-") {
        return Some(7);
    }
    if bare.contains('%') {
        return Some(3);
    }
    if ["€", "$", "£", "CHF", "zł"].iter().any(|sign| code.contains(sign)) {
        return Some(2);
    }
    bare.contains(['0', '#']).then_some(1)
}

/// One decimal more or less, in every section of the code.
pub fn decimals(code: &str, more: bool) -> String {
    if code.is_empty() || code.eq_ignore_ascii_case("General") {
        return if more { "0.0".into() } else { "0".into() };
    }
    if !matches!(kind(code), Some(1 | 2 | 3 | 7)) {
        return code.into();
    }
    let mut sections: Vec<String> = Vec::new();
    let (mut start, mut quoted) = (0, false);
    for (at, c) in code.char_indices() {
        match c {
            '"' => quoted = !quoted,
            ';' if !quoted => {
                sections.push(one(&code[start..at], more));
                start = at + 1;
            }
            _ => {}
        }
    }
    sections.push(one(&code[start..], more));
    sections.join(";")
}
fn one(section: &str, more: bool) -> String {
    let (mut quoted, mut bracket, mut point, mut last) = (false, false, None, None);
    for (at, c) in section.char_indices() {
        match c {
            '"' => quoted = !quoted,
            _ if quoted => {}
            '[' => bracket = true,
            ']' => bracket = false,
            _ if bracket => {}
            '.' if point.is_none() => point = Some(at),
            '0' | '#' | '?' => last = Some(at),
            // Behind it are the digits of the exponent
            'E' | 'e' => break,
            _ => {}
        }
    }
    let Some(last) = last else { return section.into() };
    let mut out = String::from(section);
    match (point, more) {
        (Some(_), true) => out.insert(last + 1, '0'),
        (None, true) => out.insert_str(last + 1, ".0"),
        // The point goes with the last digit
        (Some(point), false) if last > point => out.replace_range(if last == point + 1 { point..last + 1 } else { last..last + 1 }, ""),
        _ => {}
    }
    out
}
