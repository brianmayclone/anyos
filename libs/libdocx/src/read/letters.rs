// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Formatting of letters (`w:rPr`) and paragraphs (`w:pPr`).

use super::State;
use crate::value::{self, attr_number, attr_twips, on};
use crate::Error;
use alloc::{rc::Rc, vec::Vec};
use libdocument::length::{bounded, POINT};
use libdocument::{Align, Border, Borders, Colour, Item, Letters, LineHeight, Loss, Para, Shift, StyleId, StyleKind, Tab, TabKind};
use libopc::xml::{Reader, Tag};

/// Settings that change nothing that is seen, or only text of other scripts.
const QUIET: &[&str] = &[
    "noProof", "kern", "szCs", "bCs", "iCs", "webHidden", "snapToGrid", "specVanish", "suppressAutoHyphens", "adjustRightInd", "autoSpaceDE",
    "autoSpaceDN", "kinsoku", "wordWrap", "overflowPunct", "topLinePunct", "mirrorIndents", "suppressLineNumbers", "textAlignment",
    "textboxTightWrap", "divId", "cnfStyle", "suppressOverlap", "rStyle", "sectPr",
];

fn unknown(state: &mut State, tag: &Tag) {
    let (space, name) = tag.key();
    match name {
        "rPrChange" | "pPrChange" | "ins" | "del" | "moveFrom" | "moveTo" => state.lose(Loss::TrackedChanges),
        _ if space != "w" || QUIET.contains(&name) => {}
        "rtl" | "cs" | "bidi" if !on(tag) => {}
        "rtl" | "cs" | "bidi" => state.lose_named("Direction of text"),
        "framePr" => state.lose_named("Text frames"),
        "effect" | "emboss" | "imprint" | "outline" | "shadow" | "bdr" | "em" if on(tag) => state.lose_named("Text effects"),
        "w" if attr_number(tag, "val") == Some(100) => {}
        "position" if attr_number(tag, "val") == Some(0) => {}
        "w" | "position" | "fitText" | "eastAsianLayout" | "textDirection" => state.lose_named("Shape and position of letters"),
        _ => {}
    }
}

/// Reads `w:rPr`, which was just started.
pub fn letters(reader: &mut Reader, state: &mut State) -> Result<(Letters, Option<StyleId>), Error> {
    let mut own = Letters::default();
    let mut style = None;
    let mut shade = None;
    reader.children(|_, tag| {
        if tag.key().0 != "w" {
            return Ok(());
        }
        let val = tag.attr("w", "val");
        match tag.key().1 {
            "rStyle" => style = val.and_then(|key| state.style(StyleKind::Letters, key)),
            "rFonts" => {
                let themed = tag.attr("w", "asciiTheme").or(tag.attr("w", "hAnsiTheme")).and_then(|name| state.theme.font(name));
                let named = tag.attr("w", "ascii").or(tag.attr("w", "hAnsi")).map(Rc::from);
                own.font = themed.or(named).or(own.font.take());
            }
            "sz" => own.size = attr_number(&tag, "val").map(|n| n.clamp(2, 3276) as u16),
            "b" => own.bold = Some(on(&tag)),
            "i" => own.italic = Some(on(&tag)),
            "strike" | "dstrike" => own.strike = Some(on(&tag) || own.strike == Some(true)),
            "u" => own.underline = Some(value::underline(val.unwrap_or("single"))),
            "vertAlign" => {
                own.shift = Some(match val {
                    Some("superscript") => Shift::Super,
                    Some("subscript") => Shift::Sub,
                    _ => Shift::None,
                })
            }
            "caps" => own.caps = Some(on(&tag)),
            "smallCaps" => own.small_caps = Some(on(&tag)),
            "vanish" => own.hidden = Some(on(&tag)),
            "color" => own.colour = val.and_then(value::colour),
            "highlight" => own.ground = Some(val.and_then(value::highlight).unwrap_or(Colour::Auto)),
            "shd" => shade = ground(&tag),
            "spacing" => own.spacing = attr_twips(&tag, "val"),
            "lang" => own.language = val.map(Rc::from),
            _ => unknown(state, &tag),
        }
        Ok::<(), Error>(())
    })?;
    own.ground = own.ground.or(shade);
    Ok((own, style))
}

/// The colour of `w:shd`. A pattern is mixed to one colour.
pub fn ground(tag: &Tag) -> Option<Colour> {
    let fill = tag.attr("w", "fill").and_then(value::colour);
    let front = tag.attr("w", "color").and_then(value::colour);
    let share = match tag.attr("w", "val") {
        Some("solid") => 100,
        Some(name) => name.strip_prefix("pct").and_then(|n| n.parse::<u32>().ok()).unwrap_or(0).min(100),
        None => 0,
    };
    if share == 0 {
        return fill;
    }
    let rgb = |colour, usual| if let Some(Colour::Rgb(value)) = colour { value } else { usual };
    let (front, fill) = (rgb(front, 0), rgb(fill, 0xFF_FFFF));
    let mix = |shift: u32| ((front >> shift & 255) * share + (fill >> shift & 255) * (100 - share)) / 100 << shift;
    Some(Colour::Rgb(mix(16) | mix(8) | mix(0)))
}

/// Indents of `w:ind`: left, right and first line.
pub fn indents(tag: &Tag) -> [Option<i64>; 3] {
    let either = |a, b| attr_twips(tag, a).or_else(|| attr_twips(tag, b));
    let hanging = attr_twips(tag, "hanging").map(|n| -n);
    [either("left", "start"), either("right", "end"), hanging.or_else(|| attr_twips(tag, "firstLine"))]
}

/// Reads borders of a paragraph, a table, a cell or a page. The last two are the
/// ones between rows and columns.
pub fn borders(reader: &mut Reader, state: &mut State) -> Result<[Option<Border>; 6], Error> {
    let mut found = [None; 6];
    reader.children(|_, tag| {
        let place = match tag.key() {
            ("w", "top") => 0,
            ("w", "left" | "start") => 1,
            ("w", "bottom") => 2,
            ("w", "right" | "end") => 3,
            ("w", "insideH" | "between") => 4,
            ("w", "insideV") => 5,
            ("w", "tl2br" | "tr2bl") => {
                state.lose_named("Diagonal lines");
                return Ok(());
            }
            _ => return Ok(()),
        };
        if !value::is_plain_border(&tag) {
            state.lose_named("Patterns of lines");
        }
        found[place] = Some(value::border(&tag));
        Ok::<(), Error>(())
    })?;
    Ok(found)
}

pub fn around(found: [Option<Border>; 6]) -> Borders {
    let [top, left, bottom, right, ..] = found.map(Option::unwrap_or_default);
    Borders { top, left, bottom, right }
}

pub fn align(value: &str) -> Align {
    match value {
        "center" => Align::Centre,
        "right" | "end" => Align::Right,
        "both" | "distribute" => Align::Justify,
        _ => Align::Left,
    }
}

#[derive(Default)]
pub struct ParaFound {
    pub own: Para,
    pub style: Option<StyleId>,
    pub mark: Letters,
}

/// Reads `w:pPr`, which was just started. A section is left to `section`.
pub fn para(
    reader: &mut Reader,
    state: &mut State,
    mut section: impl FnMut(&mut Reader, &mut State) -> Result<(), Error>,
) -> Result<ParaFound, Error> {
    let mut found = ParaFound::default();
    let mut item: Option<(Option<i64>, Option<i64>)> = None;
    reader.children(|reader, tag| {
        if tag.key().0 != "w" {
            return Ok(());
        }
        let own = &mut found.own;
        match tag.key().1 {
            "pStyle" => found.style = tag.attr("w", "val").and_then(|key| state.style(StyleKind::Paragraph, key)),
            "rPr" => found.mark = letters(reader, state)?.0,
            "sectPr" => section(reader, state)?,
            "jc" => own.align = tag.attr("w", "val").map(align),
            "ind" => {
                let [left, right, first] = indents(&tag);
                (own.left, own.right, own.first) = (left.or(own.left), right.or(own.right), first.or(own.first));
            }
            "spacing" => spacing(&tag, own),
            "contextualSpacing" => own.close = Some(on(&tag)),
            "keepNext" => own.keep_next = Some(on(&tag)),
            "keepLines" => own.keep_lines = Some(on(&tag)),
            "widowControl" => own.widows = Some(on(&tag)),
            "pageBreakBefore" => own.page_before = Some(on(&tag)),
            "outlineLvl" => own.outline = attr_number(&tag, "val").map(|n| n.clamp(0, 9) as u8),
            "shd" => own.ground = ground(&tag),
            "pBdr" => own.borders = Some(around(borders(reader, state)?)),
            "tabs" => own.tabs = Some(tabs(reader)?),
            "numPr" => {
                let place = item.insert((None, None));
                reader.children(|_, tag| {
                    match tag.key() {
                        ("w", "ilvl") => place.0 = attr_number(&tag, "val"),
                        ("w", "numId") => place.1 = attr_number(&tag, "val"),
                        ("w", "ins") => state.lose(Loss::TrackedChanges),
                        _ => {}
                    }
                    Ok::<(), Error>(())
                })?;
            }
            _ => unknown(state, &tag),
        }
        Ok::<(), Error>(())
    })?;
    if let Some((level, list)) = item {
        let level = level.unwrap_or(0).clamp(0, 8) as u8;
        found.own.item = match list {
            Some(0) => Some(None),
            Some(id) => state.numbers.get(&id).map(|&list| Some(Item { list, level })),
            // Only the level: the list is the one of the style.
            None => found.style.and_then(|id| state.doc.styles.shape(Some(id)).item).map(|item| Some(Item { level, ..item })),
        };
    }
    Ok(found)
}

fn spacing(tag: &Tag, own: &mut Para) {
    let auto = |name| tag.attr("w", name).is_some_and(|v| value::is_on(Some(v)));
    let gap = |name, automatic| if auto(automatic) { Some(14 * POINT) } else { attr_twips(tag, name) };
    own.before = gap("before", "beforeAutospacing").or(own.before);
    own.after = gap("after", "afterAutospacing").or(own.after);
    if let Some(line) = attr_twips(tag, "line") {
        own.line = Some(match tag.attr("w", "lineRule") {
            Some("exact") => LineHeight::Exactly(line.abs()),
            Some("atLeast") => LineHeight::AtLeast(line.abs()),
            _ => LineHeight::Factor(attr_number(tag, "line").unwrap_or(240).clamp(1, 240 * 132) as i32),
        });
    }
}

fn tabs(reader: &mut Reader) -> Result<Vec<Tab>, Error> {
    let mut tabs = Vec::new();
    reader.children(|_, tag| {
        let (Some(at), true) = (attr_twips(&tag, "pos"), tag.key() == ("w", "tab")) else { return Ok(()) };
        let kind = match tag.attr("w", "val") {
            Some("clear") => TabKind::Clear,
            Some("center") => TabKind::Centre,
            Some("right" | "end") => TabKind::Right,
            Some("decimal") => TabKind::Decimal,
            _ => TabKind::Left,
        };
        let leader = match tag.attr("w", "leader") {
            Some("dot") => Some('.'),
            Some("hyphen") => Some('-'),
            Some("underscore" | "heavy") => Some('_'),
            Some("middleDot") => Some('·'),
            _ => None,
        };
        // Word takes no more either.
        if tabs.len() < 64 {
            tabs.push(Tab { at, kind, leader });
        }
        Ok::<(), Error>(())
    })?;
    tabs.sort_by_key(|tab| tab.at);
    Ok(tabs)
}

/// The width of a border as the file counts it, for the writer.
pub fn eighths(width: i64) -> i64 {
    libdocument::length::part(width, 8, POINT).clamp(2, 96)
}

/// A gap in whole points.
pub fn gap_points(gap: i64) -> i64 {
    libdocument::length::part(gap, 1, bounded(1, POINT)).clamp(0, 31)
}
