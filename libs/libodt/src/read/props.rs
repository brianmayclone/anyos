// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Properties of letters and paragraphs.

use super::State;
use crate::value::{self, border, colour, is_true, length, percent};
use alloc::{collections::BTreeMap, format, rc::Rc, string::String, vec::Vec};
use libdocument::length::{part, HALF_POINT, LARGEST};
use libdocument::{Align, Borders, Colour, Letters, LineHeight, Loss, Para, Shift, Tab, TabKind, Underline};
use libopc::xml::{Reader, Tag};

/// Attributes that have no counterpart here, unless they have one of these values.
const LOST_LETTERS: &[(&str, &str)] = &[
    ("text-outline", "Effects of letters"), ("text-shadow", "Effects of letters"), ("font-relief", "Effects of letters"),
    ("text-emphasize", "Effects of letters"), ("text-blinking", "Effects of letters"), ("text-scale", "Shape and position of letters"),
    ("text-rotation-angle", "Shape and position of letters"), ("text-combine", "Shape and position of letters"),
];
const LOST_PARA: &[(&str, &str)] = &[
    ("shadow", "Shadows"), ("border-line-width", "Double lines"), ("border-line-width-top", "Double lines"),
    ("border-line-width-bottom", "Double lines"), ("border-line-width-left", "Double lines"), ("border-line-width-right", "Double lines"),
    ("line-spacing", "Distance between lines"),
];
const NOTHING: &[&str] = &["none", "false", "0", "0cm", "0in", "0pt", "100%", "", "normal"];

fn name_losses(tag: &Tag, lost: &[(&str, &str)], state: &mut State) {
    for attr in &tag.attrs {
        if let Some((_, what)) = lost.iter().find(|(name, _)| *name == attr.key.1) {
            if !NOTHING.contains(&&*attr.value) {
                state.lose_named(what);
            }
        }
    }
}

/// Fonts by the names that the styles use
pub type Fonts = BTreeMap<String, Rc<str>>;

/// The first of several fonts, without its quotation marks.
pub fn family(text: &str) -> &str {
    text.split(',').next().unwrap_or("").trim().trim_matches(['\'', '"'])
}

/// `below` is the size, in half points, that a relative one refers to.
pub fn letters(tag: &Tag, state: &mut State, below: u16) -> Letters {
    let mut own = Letters::default();
    let fo = |name: &str| tag.attr("fo", name);
    let style = |name: &str| tag.attr("style", name);
    let named = style("font-name").and_then(|name| state.fonts.get(name).cloned());
    own.font = named.or_else(|| fo("font-family").map(|name| Rc::from(family(name)))).filter(|name| !name.is_empty());
    own.size = fo("font-size").and_then(|text| {
        let size = match percent(text) {
            Some(share) => part(i64::from(below), share.clamp(0, 100_000), 1000),
            None => part(length(text)?, 1, HALF_POINT),
        };
        Some(size.clamp(2, 3276) as u16)
    });
    own.bold = fo("font-weight").map(|text| text == "bold" || value::number(text).is_some_and(|n| n >= 600));
    own.italic = fo("font-style").map(|text| text != "normal");
    own.strike = match (style("text-line-through-style"), style("text-line-through-type")) {
        (None, None) => None,
        (line, kind) => Some(line != Some("none") && kind != Some("none")),
    };
    own.underline = underline(tag);
    own.shift = style("text-position").map(|text| match text.split_ascii_whitespace().next().unwrap_or("") {
        "super" => Shift::Super,
        "sub" => Shift::Sub,
        text => match percent(text).unwrap_or(0) {
            0 => Shift::None,
            up if up > 0 => Shift::Super,
            _ => Shift::Sub,
        },
    });
    own.caps = fo("text-transform").map(|text| text == "uppercase");
    if matches!(fo("text-transform"), Some("lowercase" | "capitalize")) {
        state.lose_named("Changed capital letters");
    }
    own.small_caps = fo("font-variant").map(|text| text == "small-caps");
    own.hidden = tag.attr("text", "display").map(|text| text == "none");
    own.colour = if is_true(style("use-window-font-color")) { Some(Colour::Auto) } else { fo("color").and_then(colour) };
    own.ground = fo("background-color").and_then(colour);
    own.spacing = fo("letter-spacing").and_then(|text| if text == "normal" { Some(0) } else { length(text) });
    own.language = fo("language").map(|language| {
        let country = fo("country").filter(|c| *c != "none");
        match language {
            "none" | "zxx" => Rc::from(""),
            _ => country.map_or_else(|| Rc::from(language), |country| Rc::from(&*format!("{language}-{country}"))),
        }
    });
    if is_true(fo("hyphenate")) {
        state.lose_named("Hyphenation");
    }
    name_losses(tag, LOST_LETTERS, state);
    own
}

fn underline(tag: &Tag) -> Option<Underline> {
    let style = |name: &str| tag.attr("style", name);
    let line = style("text-underline-style");
    if line.is_none() && style("text-underline-type").is_none() {
        return None;
    }
    let bold = matches!(style("text-underline-width"), Some("bold" | "thick"));
    Some(match (line.unwrap_or("solid"), style("text-underline-type")) {
        ("none", _) | (_, Some("none")) => Underline::None,
        ("wave", _) => Underline::Wave,
        ("dotted", _) => Underline::Dotted,
        ("solid", Some("double")) => Underline::Double,
        ("solid", _) if bold => Underline::Thick,
        ("solid", _) if style("text-underline-mode") == Some("skip-white-space") => Underline::Words,
        ("solid", _) => Underline::Single,
        _ => Underline::Dashed,
    })
}

/// `fo:margin` and the like: the value for one side, or the one for all.
pub fn side<'a>(tag: &'a Tag, name: &str, side: &str) -> Option<&'a str> {
    tag.attr("fo", &format!("{name}-{side}")).or_else(|| tag.attr("fo", name))
}

/// Lines on the four sides and the room inside of them. None if nothing is said.
pub fn borders(tag: &Tag, state: &mut State) -> Option<[Option<libdocument::Border>; 4]> {
    let mut found = ["top", "left", "bottom", "right"].map(|name| {
        side(tag, "border", name).map(|text| {
            let (line, plain) = border(text);
            if !plain {
                state.lose_named("Patterns of lines");
            }
            line
        })
    });
    let gaps = padding(tag);
    for (line, gap) in found.iter_mut().zip(gaps) {
        if let Some(line) = line.as_mut().filter(|line| line.width > 0) {
            line.gap = gap.unwrap_or(0);
        }
    }
    found.iter().any(Option::is_some).then_some(found)
}

pub fn around(lines: [Option<libdocument::Border>; 4]) -> Borders {
    let [top, left, bottom, right] = lines.map(Option::unwrap_or_default);
    Borders { top, left, bottom, right }
}

/// Top, left, bottom, right
pub fn padding(tag: &Tag) -> [Option<i64>; 4] {
    ["top", "left", "bottom", "right"].map(|name| side(tag, "padding", name).and_then(length).map(|gap| gap.max(0)))
}

/// What a paragraph style says beside the values of the paragraph itself
#[derive(Clone, Debug, Default)]
pub struct Breaks {
    pub column_before: bool,
    pub page_after: bool,
    pub number: Option<i32>,
}

/// Reads `style:paragraph-properties`, which was just started. Tabs count from the
/// edge of the file and are moved by the caller.
pub fn para(reader: &mut Reader, tag: &Tag, state: &mut State) -> Result<(Para, Breaks), crate::Error> {
    let mut own = Para::default();
    let fo = |name: &str| tag.attr("fo", name);
    let style = |name: &str| tag.attr("style", name);
    let margin = |name: &str| side(tag, "margin", name).and_then(length);
    own.align = fo("text-align").map(|text| match text {
        "center" => Align::Centre,
        "end" | "right" => Align::Right,
        "justify" => Align::Justify,
        _ => Align::Left,
    });
    (own.left, own.right, own.first) = (margin("left"), margin("right"), fo("text-indent").and_then(length));
    (own.before, own.after) = (margin("top").map(|v| v.max(0)), margin("bottom").map(|v| v.max(0)));
    own.close = style("contextual-spacing").map(|text| text == "true");
    let exact = fo("line-height").and_then(|text| match (text, percent(text)) {
        ("normal", _) => Some(LineHeight::Factor(240)),
        (_, Some(share)) => Some(LineHeight::Factor(part(share.clamp(0, 100_000), 240, 1000) as i32)),
        _ => length(text).map(|height| LineHeight::Exactly(height.max(0))),
    });
    own.line = style("line-height-at-least").and_then(length).filter(|h| *h > 0).map(LineHeight::AtLeast).or(exact);
    own.keep_next = fo("keep-with-next").map(|text| text == "always");
    own.keep_lines = fo("keep-together").map(|text| text == "always");
    let lines = |name: &str| fo(name).and_then(value::number);
    own.widows = match (lines("orphans"), lines("widows")) {
        (None, None) => None,
        (top, bottom) => Some(top.unwrap_or(0) >= 2 || bottom.unwrap_or(0) >= 2),
    };
    let before = fo("break-before");
    own.page_before = before.map(|text| matches!(text, "page" | "even-page" | "odd-page"));
    own.borders = borders(tag, state).map(around);
    own.ground = fo("background-color").and_then(colour);
    let breaks = Breaks {
        column_before: before == Some("column"),
        page_after: fo("break-after") == Some("page"),
        number: style("page-number").and_then(value::number).map(|n| n.clamp(0, 1_000_000) as i32),
    };
    if style("writing-mode").is_some_and(|mode| mode.starts_with("rl") || mode.starts_with("tb")) {
        state.lose_named("Direction of writing");
    }
    name_losses(tag, LOST_PARA, state);
    reader.children(|reader, tag| {
        match tag.key() {
            ("style", "tab-stops") => {
                let mut tabs = Vec::new();
                reader.children(|_, tag| {
                    if let (("style", "tab-stop"), true) = (tag.key(), tabs.len() < 256) {
                        tabs.extend(tab(&tag));
                    }
                    Ok::<(), crate::Error>(())
                })?;
                own.tabs = Some(tabs);
            }
            ("style", "drop-cap") if tag.attr("style", "lines").and_then(value::number).is_some_and(|n| n > 1) => {
                state.lose_named("Initials");
            }
            ("style", "background-image") if tag.attr("xlink", "href").is_some() => state.lose(Loss::Other("Pictures behind the text".into())),
            _ => {}
        }
        Ok::<(), crate::Error>(())
    })?;
    Ok((own, breaks))
}

fn tab(tag: &Tag) -> Option<Tab> {
    let style = |name: &str| tag.attr("style", name);
    let kind = match style("type") {
        Some("center") => TabKind::Centre,
        Some("right") => TabKind::Right,
        Some("char") => TabKind::Decimal,
        _ => TabKind::Left,
    };
    let filled = style("leader-style").is_some_and(|text| text != "none");
    let leader = match style("leader-text").and_then(|text| text.chars().next()) {
        Some(letter) if letter != ' ' && (filled || style("leader-style").is_none()) => Some(letter),
        None if filled => Some(if style("leader-style") == Some("dotted") { '.' } else { '_' }),
        _ => None,
    };
    Some(Tab { at: length(style("position")?)?, kind, leader })
}

pub fn move_tabs(own: &mut Para, by: i64) {
    own.tabs.iter_mut().flatten().for_each(|tab| tab.at = (tab.at + by).clamp(-LARGEST, LARGEST));
}
