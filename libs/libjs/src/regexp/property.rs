//! `\p{…}` (ECMAScript 22.2.2.10): categories, scripts and binary properties.
use super::tables::{CATEGORIES, NAMES, PROPERTIES, RANGES};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum UnicodeSet {
    /// One bit per general category.
    Category(u32),
    /// Part of the range table.
    Ranges(u16, u16),
}

impl UnicodeSet {
    pub(super) fn find(text: &str) -> Option<Self> {
        let (name, value) = text.split_once('=').map_or((text, None), |(name, value)| (name, Some(value)));
        match (name, value) {
            ("General_Category" | "gc", Some(value)) => category(value),
            ("Script" | "sc", Some(value)) => ranges("Script=", value),
            ("Script_Extensions" | "scx", Some(value)) => ranges("Script_Extensions=", value),
            (_, Some(_)) => None,
            ("Any", None) => Some(Self::Category(u32::MAX)),
            ("Assigned", None) => Some(Self::Category(!(1 << 29))),
            (name, None) => category(name).or_else(|| ranges("", name)),
        }
    }

    pub(super) fn contains(self, ch: char) -> bool {
        let point = ch as u32;
        match self {
            Self::Category(mask) => {
                let run = CATEGORIES.partition_point(|entry| entry >> 5 <= point) - 1;
                mask >> (CATEGORIES[run] & 31) & 1 != 0
            }
            Self::Ranges(from, to) => {
                RANGES[from as usize..to as usize].partition_point(|bound| *bound <= point) % 2 == 1
            }
        }
    }
}

fn category(name: &str) -> Option<UnicodeSet> {
    let short = match name {
        "Letter" => "L",
        "Cased_Letter" => "LC",
        "Uppercase_Letter" => "Lu",
        "Lowercase_Letter" => "Ll",
        "Titlecase_Letter" => "Lt",
        "Modifier_Letter" => "Lm",
        "Other_Letter" => "Lo",
        "Mark" | "Combining_Mark" => "M",
        "Nonspacing_Mark" => "Mn",
        "Spacing_Mark" => "Mc",
        "Enclosing_Mark" => "Me",
        "Number" => "N",
        "Decimal_Number" | "digit" => "Nd",
        "Letter_Number" => "Nl",
        "Other_Number" => "No",
        "Punctuation" | "punct" => "P",
        "Connector_Punctuation" => "Pc",
        "Dash_Punctuation" => "Pd",
        "Open_Punctuation" => "Ps",
        "Close_Punctuation" => "Pe",
        "Initial_Punctuation" => "Pi",
        "Final_Punctuation" => "Pf",
        "Other_Punctuation" => "Po",
        "Symbol" => "S",
        "Math_Symbol" => "Sm",
        "Currency_Symbol" => "Sc",
        "Modifier_Symbol" => "Sk",
        "Other_Symbol" => "So",
        "Separator" => "Z",
        "Space_Separator" => "Zs",
        "Line_Separator" => "Zl",
        "Paragraph_Separator" => "Zp",
        "Other" => "C",
        "Control" | "cntrl" => "Cc",
        "Format" => "Cf",
        "Surrogate" => "Cs",
        "Private_Use" => "Co",
        "Unassigned" => "Cn",
        name => name,
    };
    if short == "LC" {
        return Some(UnicodeSet::Category(0b111));
    }
    if !(1..=2).contains(&short.len()) {
        return None;
    }
    let mask = NAMES.iter().enumerate().filter(|(_, name)| name.starts_with(short)).fold(0, |mask, (i, _)| mask | 1 << i);
    (mask != 0).then_some(UnicodeSet::Category(mask))
}

/// Look up a long or short name behind `prefix`.
fn ranges(prefix: &str, name: &str) -> Option<UnicodeSet> {
    let name = if name == "Qaai" { "Inherited" } else { name };
    let index = PROPERTIES.iter().position(|(long, short, _)| {
        long.strip_prefix(prefix).is_some_and(|long| {
            !long.contains('=') && (long == name || (!short.is_empty() && *short == name))
        })
    })?;
    let from = if index == 0 { 0 } else { PROPERTIES[index - 1].2 };
    Some(UnicodeSet::Ranges(from, PROPERTIES[index].2))
}
