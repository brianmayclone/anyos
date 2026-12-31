// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Formatting of paragraphs, in both directions. The place in a list is the
//! business of `lists.rs`.

use alloc::vec::Vec;

use libdocument::length::{points, twips};
use libdocument::{Align, Borders, LineHeight, Shape, Tab, TabKind};
use librtf::{Control, ParaFormat};

use crate::controls::{borders, colour, flag, has, put, put_border, to_twips, value};

#[derive(Clone, Copy, Default)]
pub struct Missed {
    pub frames: bool,
    pub lines: bool,
}

pub fn shape(source: &librtf::Document, format: &ParaFormat, missed: &mut Missed) -> Shape {
    let extra = source.extra(format.extra);
    let frame = |c: &Control| matches!(c.word.as_str(), "absw" | "absh" | "posx" | "posy" | "posxc" | "posxr" | "posyt" | "dropcapt");
    missed.frames |= extra.iter().any(frame);
    let gap = |own: i32, auto: &str| if has(extra, auto) { points(14) } else { twips(own) };
    let widows = has(extra, "widctlpar") || has(&source.settings, "widowctrl") && !has(extra, "nowidctlpar");
    let mut out = Shape {
        align: match format.align {
            librtf::Align::Left => Align::Left,
            librtf::Align::Center => Align::Centre,
            librtf::Align::Right => Align::Right,
            librtf::Align::Justify => Align::Justify,
        },
        left: twips(format.left),
        right: twips(format.right),
        first: twips(format.first),
        before: gap(format.before, "sbauto"),
        after: gap(format.after, "saauto"),
        close: has(extra, "contextualspace"),
        line: match format.line {
            0 => LineHeight::Factor(240),
            line if format.line_factor => LineHeight::Factor(line.abs().clamp(24, 24000)),
            line if line < 0 => LineHeight::Exactly(twips(-line)),
            line => LineHeight::AtLeast(twips(line)),
        },
        keep_next: has(extra, "keepn"),
        keep_lines: has(extra, "keep"),
        widows,
        page_before: has(extra, "pagebb"),
        outline: value(extra, "outlinelevel").map_or(9, |n| n.clamp(0, 9) as u8),
        tabs: tabs(extra),
        ..Default::default()
    };
    if let Some(number) = value(extra, "cbpat") {
        out.ground = colour(&source.colors, number);
    }
    let mut plain = true;
    for (side, line) in borders(extra, &source.colors, &mut plain) {
        match side {
            "brdrt" => out.borders.top = line,
            "brdrl" => out.borders.left = line,
            "brdrb" => out.borders.bottom = line,
            "brdrr" => out.borders.right = line,
            "box" => out.borders = Borders { top: line, left: line, bottom: line, right: line },
            _ => {}
        }
    }
    missed.lines |= !plain;
    out
}

fn tabs(extra: &[Control]) -> Vec<Tab> {
    let mut out: Vec<Tab> = Vec::new();
    let (mut kind, mut leader) = (TabKind::Left, None);
    for control in extra {
        match control.word.as_str() {
            "tqr" => kind = TabKind::Right,
            "tqc" => kind = TabKind::Centre,
            "tqdec" => kind = TabKind::Decimal,
            "tldot" => leader = Some('.'),
            "tlmdot" => leader = Some('·'),
            "tlhyph" => leader = Some('-'),
            "tlul" | "tlth" => leader = Some('_'),
            "tleq" => leader = Some('='),
            "tx" => {
                let at = twips(control.value.unwrap_or(0));
                out.push(Tab { at, kind: core::mem::take(&mut kind), leader: leader.take() });
            }
            "tb" => (kind, leader) = (TabKind::Left, None),
            _ => {}
        }
    }
    out.sort_by_key(|t| t.at);
    out.dedup_by_key(|t| t.at);
    out
}

/// `number` gives the place of a colour in the file.
pub fn format(shape: &Shape, mut number: impl FnMut(libdocument::Colour) -> i32) -> (ParaFormat, Vec<Control>) {
    let mut extra = Vec::new();
    for (on, word) in [
        (shape.close, "contextualspace"),
        (shape.keep_next, "keepn"),
        (shape.keep_lines, "keep"),
        (shape.widows, "widctlpar"),
        (!shape.widows, "nowidctlpar"),
        (shape.page_before, "pagebb"),
    ] {
        if on {
            flag(&mut extra, word);
        }
    }
    if shape.outline < 9 {
        put(&mut extra, "outlinelevel", shape.outline as i32);
    }
    for tab in shape.tabs.iter().filter(|t| t.kind != TabKind::Clear).take(24) {
        match tab.kind {
            TabKind::Right => flag(&mut extra, "tqr"),
            TabKind::Centre => flag(&mut extra, "tqc"),
            TabKind::Decimal => flag(&mut extra, "tqdec"),
            _ => {}
        }
        match tab.leader {
            None => {}
            Some('-') => flag(&mut extra, "tlhyph"),
            Some('_') => flag(&mut extra, "tlul"),
            Some('=') => flag(&mut extra, "tleq"),
            Some('·') => flag(&mut extra, "tlmdot"),
            Some(_) => flag(&mut extra, "tldot"),
        }
        put(&mut extra, "tx", to_twips(tab.at));
    }
    let Borders { top, left, bottom, right } = shape.borders;
    for (side, line) in [("brdrt", top), ("brdrl", left), ("brdrb", bottom), ("brdrr", right)] {
        if line.width > 0 {
            put_border(&mut extra, side, line, number(line.colour));
        }
    }
    if shape.ground != libdocument::Colour::Auto {
        put(&mut extra, "cbpat", number(shape.ground));
    }
    let (line, line_factor) = match shape.line {
        LineHeight::Factor(240) => (0, false),
        LineHeight::Factor(part) => (part.clamp(24, 24000), true),
        LineHeight::AtLeast(height) => (to_twips(height).max(0), false),
        LineHeight::Exactly(height) => (-to_twips(height).max(1), false),
    };
    let format = ParaFormat {
        align: match shape.align {
            Align::Left => librtf::Align::Left,
            Align::Centre => librtf::Align::Center,
            Align::Right => librtf::Align::Right,
            Align::Justify => librtf::Align::Justify,
        },
        left: to_twips(shape.left),
        right: to_twips(shape.right),
        first: to_twips(shape.first),
        before: to_twips(shape.before).max(0),
        after: to_twips(shape.after).max(0),
        line,
        line_factor,
        item: None,
        extra: 0,
    };
    (format, extra)
}
