//! Values in C#, and the same values as the designer shows them.
use super::*;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Text,
    Flag,
    Number,
    Decimal,
    Color,
    Sides,
    Dock,
    /// Lines, set by a call of `AddRange`.
    Items,
}

const NAMED: &[(&str, u32)] = &[
    ("Black", 0x000000), ("White", 0xFFFFFF), ("Red", 0xFF0000), ("Green", 0x008000), ("Blue", 0x0000FF),
    ("Yellow", 0xFFFF00), ("Orange", 0xFFA500), ("Gray", 0x808080), ("Silver", 0xC0C0C0), ("Maroon", 0x800000),
    ("Navy", 0x000080), ("Purple", 0x800080), ("Teal", 0x008080), ("Olive", 0x808000), ("Lime", 0x00FF00),
    ("Aqua", 0x00FFFF), ("Cyan", 0x00FFFF), ("Fuchsia", 0xFF00FF), ("Magenta", 0xFF00FF), ("Pink", 0xFFC0CB),
    ("Brown", 0xA52A2A), ("Gold", 0xFFD700), ("LightGray", 0xD3D3D3), ("DarkGray", 0xA9A9A9), ("DimGray", 0x696969),
    ("LightBlue", 0xADD8E6), ("LightGreen", 0x90EE90), ("LightYellow", 0xFFFFE0), ("DarkBlue", 0x00008B),
    ("DarkGreen", 0x006400), ("DarkRed", 0x8B0000), ("SteelBlue", 0x4682B4), ("WhiteSmoke", 0xF5F5F5),
];

/// Nothing if it is no plain value but comes from code or a resource.
pub fn read(kind: Kind, words: &[&str]) -> Option<String> {
    match kind {
        Kind::Text => text(words),
        Kind::Flag => match words {
            ["true"] | ["false"] => Some(String::from(words[0])),
            _ => None,
        },
        Kind::Number => number(words).map(|n| format!("{n}")),
        Kind::Decimal => decimal(words),
        Kind::Color => color(words),
        Kind::Sides => {
            let sides: Vec<&str> = words.iter().copied().filter(|w| matches!(*w, "Top" | "Bottom" | "Left" | "Right")).collect();
            let known = words.contains(&"AnchorStyles") && (!sides.is_empty() || words.contains(&"None"));
            known.then(|| crate::logic::designer_arrange::sides_text(crate::logic::designer_arrange::parse_sides(&sides.join(", "))))
        }
        Kind::Dock => match words {
            [.., "DockStyle", ".", side] => Some(String::from(*side)),
            _ => None,
        },
        Kind::Items => None,
    }
}

/// `full` names the classes with their namespaces.
pub fn write(kind: Kind, value: &str, full: bool) -> String {
    let (forms, drawing) = if full { ("System.Windows.Forms.", "System.Drawing.") } else { ("", "") };
    match kind {
        Kind::Text => quoted(value),
        Kind::Flag => String::from(if parse_boolish(value) == Some(true) { "true" } else { "false" }),
        Kind::Number => format!("{}", parse_i32(value).unwrap_or(0)),
        Kind::Decimal => {
            // Whole numbers, with the sign in the highest bit of the last part.
            let number = parse_i32(value).unwrap_or(0);
            format!("new decimal(new int[] {{ {}, 0, 0, {} }})", number.unsigned_abs(), if number < 0 { i32::MIN } else { 0 })
        }
        Kind::Color => {
            let argb = u32::from_str_radix(value.trim_start_matches('#'), 16).unwrap_or(0);
            let [a, r, g, b] = argb.to_be_bytes();
            match NAMED.iter().find(|(_, rgb)| a == 255 && *rgb == argb & 0xFF_FFFF) {
                Some((name, _)) => format!("{drawing}Color.{name}"),
                None if a == 255 => format!("{drawing}Color.FromArgb({r}, {g}, {b})"),
                None => format!("{drawing}Color.FromArgb({a}, {r}, {g}, {b})"),
            }
        }
        Kind::Sides => {
            let sides: Vec<String> = value.split(',').map(str::trim).filter(|s| !s.is_empty()).map(|s| format!("{forms}AnchorStyles.{s}")).collect();
            if sides.is_empty() { format!("{forms}AnchorStyles.None") } else { sides.join(" | ") }
        }
        Kind::Dock => format!("{forms}DockStyle.{}", dock(value)),
        Kind::Items => {
            let items: Vec<String> = lines(value).map(quoted).collect();
            format!("new object[] {{ {} }}", items.join(", "))
        }
    }
}

/// Entries of a list as the designer keeps them: `One|Two`.
pub fn lines(value: &str) -> impl Iterator<Item = &str> {
    value.split('|').filter(|item| !item.is_empty())
}

fn dock(value: &str) -> &'static str {
    ["Top", "Bottom", "Left", "Right", "Fill"].into_iter().find(|side| side.eq_ignore_ascii_case(value)).unwrap_or("None")
}

/// The texts in the braces of `new object[] { "One", "Two" }`.
pub fn items(words: &[&str]) -> Option<String> {
    let open = words.iter().position(|w| *w == "{")?;
    let close = words.iter().rposition(|w| *w == "}")?;
    let mut out: Vec<String> = Vec::new();
    for item in words[open + 1..close].split(|w| *w == ",").filter(|item| !item.is_empty()) {
        // The mark between entries cannot be part of one.
        out.push(text(item).filter(|text| !text.contains('|') && !text.is_empty())?);
    }
    Some(out.join("|"))
}

/// Two whole numbers: `new Point(12, 34)`.
pub fn pair(words: &[&str]) -> Option<(i32, i32)> {
    let open = words.iter().position(|w| *w == "(")?;
    let inner = words.get(open + 1..words.len().checked_sub(1)?)?;
    let comma = inner.iter().position(|w| *w == ",")?;
    (words[0] == "new").then_some(())?;
    Some((number(&inner[..comma])?, number(&inner[comma + 1..])?))
}

/// Also with casts around it: `((int)(((byte)(255))))`.
fn number(words: &[&str]) -> Option<i32> {
    let mut words: Vec<&str> = words.iter().copied().filter(|w| !matches!(*w, "(" | ")" | "int" | "byte")).collect();
    let negative = words.first() == Some(&"-");
    if negative {
        words.remove(0);
    }
    let [number] = words[..] else { return None };
    let number: i32 = number.parse().ok()?;
    Some(if negative { -number } else { number })
}

fn decimal(words: &[&str]) -> Option<String> {
    if let Some(number) = number(words) {
        return Some(format!("{number}"));
    }
    let open = words.iter().position(|w| *w == "{")?;
    let close = words.iter().rposition(|w| *w == "}")?;
    let parts: Option<Vec<i32>> = words[open + 1..close].split(|w| *w == ",").map(|part| match part {
        // The lowest number has no positive counterpart.
        ["-", "2147483648"] => Some(i32::MIN),
        _ => number(part),
    }).collect();
    match parts?[..] {
        [number, 0, 0, 0] => Some(format!("{number}")),
        [number, 0, 0, i32::MIN] => Some(format!("-{number}")),
        _ => None,
    }
}

fn color(words: &[&str]) -> Option<String> {
    if let [.., "Color", ".", name] = words {
        return NAMED.iter().find(|(known, _)| known == name).map(|(_, rgb)| format!("#FF{rgb:06X}"));
    }
    let start = words.windows(3).position(|w| w == ["Color", ".", "FromArgb"])? + 3;
    // The brackets around all of it, then parts with brackets of their own.
    let inner = words.get(start + 1..words.len().checked_sub(1)?)?;
    let parts: Option<Vec<u8>> = inner.split(|w| *w == ",").map(|part| u8::try_from(number(part)?).ok()).collect();
    match parts?[..] {
        [r, g, b] => Some(format!("#FF{r:02X}{g:02X}{b:02X}")),
        [a, r, g, b] => Some(format!("#{a:02X}{r:02X}{g:02X}{b:02X}")),
        _ => None,
    }
}

/// Long texts are written in pieces: `"one" + "two"`.
fn text(words: &[&str]) -> Option<String> {
    let mut out = String::new();
    for piece in words.split(|w| *w == "+") {
        let [piece] = piece else { return None };
        out.push_str(&unquoted(piece)?);
    }
    Some(out)
}

pub fn unquoted(literal: &str) -> Option<String> {
    if let Some(inner) = literal.strip_prefix("@\"") {
        return Some(inner.strip_suffix('"')?.replace("\"\"", "\""));
    }
    if literal.starts_with("\"\"\"") {
        return None;
    }
    let inner = literal.strip_prefix('"')?.strip_suffix('"')?;
    let mut out = String::new();
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        out.push(match chars.next()? {
            'n' => '\n',
            'r' => '\r',
            't' => '\t',
            '0' => '\0',
            c @ ('"' | '\\' | '\'') => c,
            'u' => {
                let digits: String = chars.by_ref().take(4).collect();
                char::from_u32(u32::from_str_radix(&digits, 16).ok()?)?
            }
            _ => return None,
        });
    }
    Some(out)
}

pub fn quoted(value: &str) -> String {
    let mut out = String::from("\"");
    for c in value.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}
