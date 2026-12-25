//! Lists of font families, https://www.w3.org/TR/css-fonts-4/#font-family-prop
//!
//! An invalid list is no declaration, so an earlier one stays in force.

/// The width in percent that a keyword of `font-stretch` stands for.
pub(crate) fn width(word: &str) -> Option<u8> {
    Some(match word.to_ascii_lowercase().as_str() {
        "ultra-condensed" => 50,
        "extra-condensed" => 62,
        "condensed" => 75,
        "semi-condensed" => 87,
        "normal" => 100,
        "semi-expanded" => 112,
        "expanded" => 125,
        "extra-expanded" => 150,
        "ultra-expanded" => 200,
        _ => return None,
    })
}

/// Each entry is a string or a sequence of identifiers.
pub(crate) fn valid(list: &str) -> bool {
    list.contains("var(") || list.contains("env(") || {
        let mut rest = list.trim();
        loop {
            let Some(after) = entry(rest) else { return false };
            let after = after.trim_start();
            match after.strip_prefix(',') {
                Some(next) => rest = next.trim_start(),
                None => return after.is_empty(),
            }
        }
    }
}

/// What follows the first entry.
fn entry(text: &str) -> Option<&str> {
    if let Some(quote) = text.chars().next().filter(|c| matches!(c, '"' | '\'')) {
        let mut escaped = false;
        for (at, c) in text.char_indices().skip(1) {
            match c {
                _ if escaped => escaped = false,
                '\\' => escaped = true,
                _ if c == quote => return Some(&text[at + 1..]),
                _ => {}
            }
        }
        return None;
    }
    let mut rest = text;
    while let Some(after) = identifier(rest) {
        rest = after.trim_start();
    }
    (rest.len() < text.len() && (rest.is_empty() || rest.starts_with(','))).then_some(rest)
}

fn identifier(text: &str) -> Option<&str> {
    let start = text.strip_prefix('-').unwrap_or(text);
    if !start.starts_with(|c: char| c.is_ascii_alphabetic() || matches!(c, '_' | '-' | '\\') || !c.is_ascii()) {
        return None;
    }
    let mut escaped = false;
    let end = text.find(|c: char| {
        let part = escaped || c == '\\' || c.is_ascii_alphanumeric() || matches!(c, '-' | '_') || !c.is_ascii();
        escaped = c == '\\' && !escaped;
        !part
    });
    Some(&text[end.unwrap_or(text.len())..])
}

#[test]
fn names_are_strings_or_identifiers() {
    for list in ["Arial", "Foo Bar, sans-serif", "\"A, B\" , 'c'", "-apple-system,BlinkMacSystemFont", "var(--x), 1", "Font\\ 5", "Grün", "inherit"] {
        assert!(valid(list), "{list}");
    }
    for list in ["", "&#039", "12px Arial", "\"A\" B", "a+b", "A,", "A,,B", "'open", "Font 5 Free", "&#039;A&#039;"] {
        assert!(!valid(list), "{list}");
    }
}
