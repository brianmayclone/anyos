//! Order of texts: upper and lower case are the same, `ä` stands next to `a`, digits
//! before letters, everything else before digits.
use core::cmp::Ordering;

/// Two texts that only differ in case are equal here, as in formulas.
pub fn compare(one: &str, other: &str) -> Ordering {
    let keys = |text: &'_ str| -> alloc::vec::Vec<(u8, u32, u32)> { text.chars().flat_map(char::to_lowercase).flat_map(key).collect() };
    if one.is_ascii() && other.is_ascii() {
        let letters = |t: &'_ str| t.bytes().map(|b| b.to_ascii_lowercase()).map(|b| (class(b as char), b)).collect::<alloc::vec::Vec<_>>();
        return letters(one).cmp(&letters(other));
    }
    let (a, b) = (keys(one), keys(other));
    // Accents only count when everything else is equal
    a.iter().map(|k| (k.0, k.1)).cmp(b.iter().map(|k| (k.0, k.1))).then_with(|| a.cmp(&b))
}

/// Equal for formulas.
pub fn same(one: &str, other: &str) -> bool {
    one == other || if one.is_ascii() && other.is_ascii() { one.eq_ignore_ascii_case(other) } else { one.chars().flat_map(char::to_lowercase).eq(other.chars().flat_map(char::to_lowercase)) }
}

fn class(c: char) -> u8 {
    if c.is_alphabetic() {
        2
    } else if c.is_numeric() {
        1
    } else {
        0
    }
}

/// The letter without its accent, and the accent.
fn key(c: char) -> impl Iterator<Item = (u8, u32, u32)> {
    let base = |b: char| (2u8, b as u32, c as u32);
    let (first, second) = match c {
        'à'..='å' | 'ā' | 'ă' | 'ą' => (base('a'), None),
        'æ' => (base('a'), Some(base('e'))),
        'ç' | 'ć' | 'č' => (base('c'), None),
        'ď' | 'đ' => (base('d'), None),
        'è'..='ë' | 'ē' | 'ė' | 'ę' | 'ě' => (base('e'), None),
        'ğ' => (base('g'), None),
        'ì'..='ï' | 'ī' | 'į' | 'ı' => (base('i'), None),
        'ł' => (base('l'), None),
        'ñ' | 'ń' | 'ň' => (base('n'), None),
        'ò'..='ö' | 'ø' | 'ō' | 'ő' => (base('o'), None),
        'œ' => (base('o'), Some(base('e'))),
        'ř' => (base('r'), None),
        'ß' => (base('s'), Some(base('s'))),
        'ś' | 'ş' | 'š' | 'ș' => (base('s'), None),
        'ť' | 'ț' => (base('t'), None),
        'ù'..='ü' | 'ū' | 'ů' | 'ű' => (base('u'), None),
        'ý' | 'ÿ' => (base('y'), None),
        'ź' | 'ż' | 'ž' => (base('z'), None),
        _ => ((class(c), c as u32, 0), None),
    };
    core::iter::once(first).chain(second)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn order() {
        let mut list = ["Zebra", "apfel", "Äpfel", "Apfelsine", "10", "_x", "Straße", "Strasse", "Straub", "éa", "eb"];
        list.sort_by(|a, b| compare(a, b));
        assert_eq!(list, ["_x", "10", "apfel", "Äpfel", "Apfelsine", "éa", "eb", "Strasse", "Straße", "Straub", "Zebra"]);
        assert_eq!(compare("ABC", "abc"), Ordering::Equal);
        assert!(same("ÄB", "äb"));
    }
}
