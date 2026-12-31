//! Languages in number formats: `[$€-407]` in a code, `de` and `DE` in ODF.
use alloc::{format, string::String};

/// Stands for the sign of a currency while a code is taken apart, from the area for private use
pub const MARK: char = '\u{E0C5}';

const COUNTRIES: &[(u16, &str, &str)] = &[
    (0x405, "cs", "CZ"), (0x406, "da", "DK"), (0x407, "de", "DE"), (0x408, "el", "GR"), (0x409, "en", "US"), (0x40B, "fi", "FI"),
    (0x40C, "fr", "FR"), (0x40E, "hu", "HU"), (0x410, "it", "IT"), (0x411, "ja", "JP"), (0x412, "ko", "KR"), (0x413, "nl", "NL"),
    (0x414, "nb", "NO"), (0x415, "pl", "PL"), (0x416, "pt", "BR"), (0x419, "ru", "RU"), (0x41D, "sv", "SE"), (0x41F, "tr", "TR"),
    (0x422, "uk", "UA"), (0x804, "zh", "CN"), (0x807, "de", "CH"), (0x809, "en", "GB"), (0x80C, "fr", "BE"), (0x810, "it", "CH"),
    (0x813, "nl", "BE"), (0x816, "pt", "PT"), (0xC07, "de", "AT"), (0xC09, "en", "AU"), (0xC0A, "es", "ES"), (0x1009, "en", "CA"),
    (0x100C, "fr", "CH"), (0x4009, "en", "IN"),
];

pub fn number(language: &str, country: &str) -> Option<u16> {
    COUNTRIES.iter().find(|one| one.1 == language && one.2 == country).map(|one| one.0)
}

fn country(number: &str) -> Option<(&'static str, &'static str)> {
    let number = u16::from_str_radix(number, 16).ok()?;
    COUNTRIES.iter().find(|one| one.0 == number).map(|one| (one.1, one.2))
}

/// The signs of currencies and the language for dates in a code.
#[derive(Default)]
pub struct Signs {
    /// In the order of their marks
    pub signs: alloc::vec::Vec<(String, Option<(&'static str, &'static str)>)>,
    pub language: Option<(&'static str, &'static str)>,
}

/// The code with a mark for each `[$€-407]`, and what they said.
pub fn take(code: &str) -> (String, Signs) {
    let (mut plain, mut found) = (String::new(), Signs::default());
    let mut quoted = false;
    let mut rest = code;
    while let Some(letter) = rest.chars().next() {
        let bracket = rest.strip_prefix("[$").filter(|_| !quoted).and_then(|inside| inside.split_once(']'));
        if let Some((inside, after)) = bracket {
            let (sign, number) = inside.split_once('-').unwrap_or((inside, ""));
            if sign.is_empty() {
                found.language = found.language.or(country(number));
            } else {
                found.signs.push((sign.into(), country(number)));
                plain.push_str(&format!("\"{MARK}\""));
            }
            rest = after;
            continue;
        }
        let mut length = letter.len_utf8();
        if letter == '\\' && !quoted {
            length += rest[1..].chars().next().map_or(0, char::len_utf8);
        }
        quoted ^= letter == '"';
        plain.push_str(&rest[..length]);
        rest = &rest[length..];
    }
    (plain, found)
}
