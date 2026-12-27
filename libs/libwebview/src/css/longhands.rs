//! Which properties a shorthand sets, for writes by scripts (CSSOM, section
//! 6.6), and which values a property takes from them.
use alloc::string::String;
use alloc::vec::Vec;

/// Shorthands with one value for each side or corner.
const BOXES: [(&str, [&str; 4]); 7] = [
    ("margin", ["margin-top", "margin-right", "margin-bottom", "margin-left"]),
    ("padding", ["padding-top", "padding-right", "padding-bottom", "padding-left"]),
    ("inset", ["top", "right", "bottom", "left"]),
    ("border-width", ["border-top-width", "border-right-width", "border-bottom-width", "border-left-width"]),
    ("border-style", ["border-top-style", "border-right-style", "border-bottom-style", "border-left-style"]),
    ("border-color", ["border-top-color", "border-right-color", "border-bottom-color", "border-left-color"]),
    ("border-radius", [
        "border-top-left-radius", "border-top-right-radius", "border-bottom-right-radius", "border-bottom-left-radius",
    ]),
];

/// The shorthand for all four sides that `name` belongs to, and the sides.
pub(crate) fn box_around(name: &str) -> Option<&'static (&'static str, [&'static str; 4])> {
    BOXES.iter().find(|(_, sides)| sides.contains(&name))
}

pub(crate) fn is_shorthand(name: &str) -> bool {
    matches!(
        name,
        "margin" | "padding" | "inset" | "border" | "border-width" | "border-style" | "border-color" | "border-radius"
            | "border-top" | "border-right" | "border-bottom" | "border-left" | "border-image" | "background" | "font"
            | "outline" | "list-style" | "text-decoration" | "transition" | "animation" | "flex" | "flex-flow" | "gap"
            | "overflow" | "mask" | "grid" | "grid-area" | "grid-row" | "grid-column" | "grid-template" | "columns"
            | "column-rule" | "place-content" | "place-items" | "place-self" | "margin-inline" | "margin-block"
            | "padding-inline" | "padding-block" | "inset-inline" | "inset-block" | "container" | "overscroll-behavior"
    )
}

/// Whether the shorthand `name` sets `part`.
pub(crate) fn covers(name: &str, part: &str) -> bool {
    if !is_shorthand(name) {
        return false;
    }
    if let Some((_, sides)) = BOXES.iter().find(|(short, _)| *short == name) {
        return sides.contains(&part);
    }
    let word = part.strip_prefix(name).and_then(|rest| rest.strip_prefix('-'));
    match name {
        "border" => word.is_some_and(|word| !word.ends_with("radius") && !matches!(word, "collapse" | "spacing")),
        "border-top" | "border-bottom" => word.is_some_and(|word| !word.ends_with("radius")),
        "background" => word.is_some_and(|word| word != "blend-mode"),
        "font" => part == "line-height" || word.is_some_and(|word| word != "smoothing"),
        "outline" => word.is_some_and(|word| word != "offset"),
        "text-decoration" => word.is_some_and(|word| !word.starts_with("skip")),
        "overflow" => matches!(part, "overflow-x" | "overflow-y"),
        "flex" => matches!(part, "flex-grow" | "flex-shrink" | "flex-basis"),
        "flex-flow" => matches!(part, "flex-direction" | "flex-wrap"),
        "gap" => matches!(part, "row-gap" | "column-gap"),
        "columns" => matches!(part, "column-width" | "column-count"),
        "grid" => word.is_some_and(|word| word.starts_with("template") || word.starts_with("auto")),
        "grid-area" => matches!(
            part,
            "grid-row" | "grid-column" | "grid-row-start" | "grid-row-end" | "grid-column-start" | "grid-column-end"
        ),
        "place-content" | "place-items" | "place-self" => {
            let what = &name["place".len()..];
            part.strip_prefix("align").or(part.strip_prefix("justify")) == Some(what)
        }
        _ => word.is_some(),
    }
}

/// What a shorthand for four sides gives each of them.
pub(crate) fn sides(name: &str, value: &str) -> Option<[(&'static str, String); 4]> {
    let (_, names) = BOXES.iter().find(|(short, _)| *short == name)?;
    let (value, important) = super::strip_important(value.trim());
    if value.contains('/') && !value.contains('(') || super::is_deferred(&value.to_ascii_lowercase()) {
        return None;
    }
    let words = super::split_words(value);
    let pick: [usize; 4] = match words.len() {
        1 => [0; 4],
        2 => [0, 1, 0, 1],
        3 => [0, 1, 2, 1],
        4 => [0, 1, 2, 3],
        _ => return None,
    };
    let mut index = 0;
    Some(names.map(|side| {
        let mut text = String::from(words[pick[index]]);
        index += 1;
        if important {
            text.push_str(" !important");
        }
        (side, text)
    }))
}

/// The shortest text for four sides.
pub(crate) fn joined(sides: [&str; 4]) -> String {
    let [top, right, bottom, left] = sides;
    let count = if left != right { 4 } else if bottom != top { 3 } else if right != top { 2 } else { 1 };
    sides[..count].join(" ")
}

/// Numbers as the object model gives them back: with a digit in front of the
/// point (CSSOM, section 6.7.2). Scripts compare such texts.
pub(crate) fn with_leading_zeros(name: &str, value: &str) -> Option<String> {
    let bytes = value.as_bytes();
    let short = |at: usize| {
        bytes[at] == b'.' && bytes.get(at + 1).is_some_and(u8::is_ascii_digit)
            && (at == 0 || matches!(bytes[at - 1], b' ' | b',' | b'(' | b'+' | b'-' | b'*' | b'/'))
    };
    if name.starts_with("--") || value.contains(['"', '\'', '\\']) || value.contains("url(") {
        return None;
    }
    let first = (0..bytes.len()).find(|&at| short(at))?;
    let mut text = String::from(&value[..first]);
    for (at, ch) in value.char_indices().skip_while(|&(at, _)| at < first) {
        if short(at) {
            text.push('0');
        }
        text.push(ch);
    }
    Some(text)
}

/// Whether a script may set `name` to `value`. Only what is surely wrong is
/// refused: words the property does not know and lengths without a unit.
pub(crate) fn accepts(name: &str, value: &str) -> bool {
    if name.starts_with("--") {
        return true;
    }
    if value.ends_with(';') || super::strip_important(value).1 {
        return false;
    }
    if value.contains('(') {
        return true;
    }
    let mut lower = [0; 24];
    let lower = match lower.get_mut(..value.len()) {
        Some(part) => {
            part.copy_from_slice(value.as_bytes());
            part.make_ascii_lowercase();
            core::str::from_utf8(part).unwrap_or(value)
        }
        None => value,
    };
    if matches!(lower, "initial" | "inherit" | "unset" | "revert" | "revert-layer") {
        return true;
    }
    if matches!(lower, "null" | "undefined" | "nan" | "true" | "false" | "[object object]") {
        return super::parse_property(name).is_none();
    }
    let number = |text: &str| text.parse::<f64>().is_ok_and(f64::is_finite);
    if let Some((most, negative)) = lengths(name) {
        let words: Vec<&str> = super::split_words(lower);
        return words.len() <= most && words.iter().all(|word| is_length(word, negative));
    }
    match name {
        "opacity" => number(lower.strip_suffix('%').unwrap_or(lower)),
        "z-index" => lower == "auto" || lower.parse::<i64>().is_ok(),
        "position" => matches!(lower, "static" | "relative" | "absolute" | "fixed" | "sticky" | "-webkit-sticky"),
        "visibility" => matches!(lower, "visible" | "hidden" | "collapse"),
        "color" | "background-color" | "border-top-color" | "border-right-color" | "border-bottom-color" | "border-left-color" => {
            matches!(lower, "currentcolor" | "transparent" | "canvas" | "canvastext" | "linktext" | "buttonface" | "buttontext")
                || !lower.bytes().all(|c| c.is_ascii_alphanumeric())
                || super::named_color_pub(lower).is_some()
                || lower.len() > 6 && lower.bytes().all(|c| c.is_ascii_alphabetic())
        }
        _ => super::parse_property(name).is_none_or(|property| !super::is_unknown_keyword(&property, lower)),
    }
}

/// How many lengths a property takes at most, and whether they may be negative.
fn lengths(name: &str) -> Option<(usize, bool)> {
    Some(match name {
        "margin" | "inset" => (4, true),
        "padding" | "border-width" => (4, false),
        "margin-top" | "margin-right" | "margin-bottom" | "margin-left" | "top" | "right" | "bottom" | "left"
        | "letter-spacing" | "word-spacing" | "outline-offset" => (1, true),
        "width" | "height" | "min-width" | "min-height" | "max-width" | "max-height" | "padding-top" | "padding-right"
        | "padding-bottom" | "padding-left" | "border-top-width" | "border-right-width" | "border-bottom-width"
        | "border-left-width" | "font-size" | "row-gap" | "column-gap" | "flex-basis" | "outline-width" => (1, false),
        "gap" | "border-top-left-radius" | "border-top-right-radius" | "border-bottom-left-radius"
        | "border-bottom-right-radius" => (2, false),
        _ => return None,
    })
}

/// Words are left to the parser of the property.
fn is_length(word: &str, negative: bool) -> bool {
    if !word.starts_with(|c: char| c.is_ascii_digit() || matches!(c, '.' | '-' | '+'))
        || word.starts_with("-webkit-") || word.starts_with("-moz-")
    {
        return !word.starts_with("nan") && !word.starts_with("undefined") && !word.starts_with("null");
    }
    let bytes = word.as_bytes();
    let mut end = word.find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | '-' | '+'))).unwrap_or(word.len());
    // An exponent, not the unit `em`.
    if bytes.get(end) == Some(&b'e') && bytes.get(end + 1).is_some_and(|c| c.is_ascii_digit() || matches!(c, b'-' | b'+')) {
        end += 2;
        end += word[end..].find(|c: char| !c.is_ascii_digit()).unwrap_or(word.len() - end);
    }
    let (Ok(value), unit) = (word[..end].parse::<f64>(), &word[end..]) else { return false };
    if value < 0.0 && !negative {
        return false;
    }
    match unit {
        "" => value == 0.0,
        "%" | "px" | "em" | "rem" | "ex" | "rex" | "ch" | "rch" | "cap" | "rcap" | "ic" | "ric" | "lh" | "rlh" | "vw" | "vh"
        | "vi" | "vb" | "vmin" | "vmax" | "cm" | "mm" | "q" | "in" | "pt" | "pc" => true,
        _ => unit.strip_prefix(['s', 'l', 'd']).is_some_and(|unit| matches!(unit, "vw" | "vh" | "vi" | "vb" | "vmin" | "vmax"))
            || unit.strip_prefix("cq").is_some_and(|unit| matches!(unit, "w" | "h" | "i" | "b" | "min" | "max")),
    }
}

#[test]
fn shorthands_know_their_parts() {
    for (name, part) in [("margin", "margin-left"), ("border", "border-top-color"), ("inset", "left"), ("font", "line-height"),
        ("gap", "row-gap"), ("place-items", "align-items"), ("grid-area", "grid-row-start"), ("background", "background-color")]
    {
        assert!(covers(name, part), "{name} {part}");
    }
    for (name, part) in [("border", "border-radius"), ("border-top", "border-top-left-radius"), ("flex", "flex-wrap"),
        ("overflow", "overflow-wrap"), ("top", "top"), ("margin", "margin"), ("place-items", "align-self")]
    {
        assert!(!covers(name, part), "{name} {part}");
    }
    assert_eq!(joined(["1px", "2px", "1px", "2px"]), "1px 2px");
    assert_eq!(sides("margin", "1px 2px !important").unwrap()[3], ("margin-left", "2px !important".into()));
}

#[test]
fn only_wrong_values_are_refused() {
    for (name, value) in [("margin-left", "10"), ("width", "20 px"), ("width", "-5px"), ("height", "NaNpx"), ("z-index", "3px"),
        ("opacity", "x"), ("display", "null"), ("display", "blok"), ("color", "redd"), ("top", "1px 2px"), ("width", "5px;")]
    {
        assert!(!accepts(name, value), "{name}: {value}");
    }
    for (name, value) in [("margin", "0 auto"), ("width", "1e2px"), ("width", "1em"), ("left", "-3.5rem"), ("height", "50dvh"),
        ("width", "calc(1px + 2%)"), ("width", "fit-content"), ("z-index", "-1"), ("opacity", ".5"), ("color", "#fff"),
        ("color", "red"), ("line-height", "1.5"), ("--x", "null"), ("display", "none"), ("width", "0"), ("font-size", "larger")]
    {
        assert!(accepts(name, value), "{name}: {value}");
    }
}
