// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Properties of letters and paragraphs.

use crate::value::{to_border, to_colour, to_length, to_points};
use alloc::{format, string::String, string::ToString, vec::Vec};
use libdocument::length::{part, HALF_POINT};
use libdocument::{Align, Border, Borders, Colour, Letters, Length, LineHeight, Para, Shift, TabKind, Underline};
use libopc::xml::Writer;

pub type Attrs = Vec<(&'static str, String)>;

pub fn element(xml: &mut Writer, name: &str, attrs: &Attrs) {
    if !attrs.is_empty() {
        let attrs: Vec<(&str, &str)> = attrs.iter().map(|(name, value)| (*name, value.as_str())).collect();
        xml.empty(name, &attrs);
    }
}

pub fn letters(own: &Letters) -> Attrs {
    let mut out = Attrs::new();
    let mut put = |name: &'static str, value: String| out.push((name, value));
    if let Some(font) = &own.font {
        put("style:font-name", font.to_string());
    }
    if let Some(size) = own.size {
        put("fo:font-size", to_points(i64::from(size) * HALF_POINT));
    }
    if let Some(bold) = own.bold {
        put("fo:font-weight", if bold { "bold" } else { "normal" }.into());
    }
    if let Some(italic) = own.italic {
        put("fo:font-style", if italic { "italic" } else { "normal" }.into());
    }
    if let Some(strike) = own.strike {
        put("style:text-line-through-style", if strike { "solid" } else { "none" }.into());
    }
    if let Some(line) = own.underline {
        let style = match line {
            Underline::None => "none",
            Underline::Dotted => "dotted",
            Underline::Dashed => "dash",
            Underline::Wave => "wave",
            _ => "solid",
        };
        put("style:text-underline-style", style.into());
        if line != Underline::None {
            put("style:text-underline-width", if line == Underline::Thick { "bold" } else { "auto" }.into());
            put("style:text-underline-color", "font-color".into());
        }
        match line {
            Underline::Double => put("style:text-underline-type", "double".into()),
            Underline::Words => put("style:text-underline-mode", "skip-white-space".into()),
            _ => {}
        }
    }
    if let Some(shift) = own.shift {
        let position = match shift {
            Shift::None => "0% 100%",
            Shift::Super => "super 66%",
            Shift::Sub => "sub 66%",
        };
        put("style:text-position", position.into());
    }
    if let Some(caps) = own.caps {
        put("fo:text-transform", if caps { "uppercase" } else { "none" }.into());
    }
    if let Some(small) = own.small_caps {
        put("fo:font-variant", if small { "small-caps" } else { "normal" }.into());
    }
    if let Some(hidden) = own.hidden {
        put("text:display", if hidden { "none" } else { "true" }.into());
    }
    match own.colour {
        Some(Colour::Auto) => put("style:use-window-font-color", "true".into()),
        Some(colour) => put("fo:color", to_colour(colour)),
        None => {}
    }
    if let Some(ground) = own.ground {
        put("fo:background-color", to_colour(ground));
    }
    if let Some(spacing) = own.spacing {
        put("fo:letter-spacing", if spacing == 0 { "normal".into() } else { to_length(spacing) });
    }
    if let Some(language) = &own.language {
        let (language, country) = language.split_once('-').unwrap_or((language, "none"));
        put("fo:language", if language.is_empty() { "none" } else { language }.into());
        put("fo:country", country.into());
    }
    out
}

pub fn borders(out: &mut Attrs, borders: &Borders) {
    let sides = [
        ("fo:border-top", "fo:padding-top", &borders.top), ("fo:border-left", "fo:padding-left", &borders.left),
        ("fo:border-bottom", "fo:padding-bottom", &borders.bottom), ("fo:border-right", "fo:padding-right", &borders.right),
    ];
    for (line, gap, border) in sides {
        out.push((line, to_border(border)));
        out.push((gap, to_length(if border.width > 0 { border.gap } else { 0 })));
    }
}

/// What begins before a paragraph
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Break {
    #[default]
    None,
    Page,
    Column,
}

fn line_height(factor: i32) -> String {
    let factor = i64::from(factor);
    let whole = part(factor, 100, 240);
    if part(whole * 10, 240, 1000) == factor {
        return format!("{whole}%");
    }
    // Fine enough that the same factor comes back.
    let tenths = part(factor, 1000, 240);
    format!("{}.{}%", tenths / 10, tenths % 10)
}

/// `style:paragraph-properties`, if there is anything to say. `left` is where the
/// text begins, tabs count from there. None as `left` counts them from the margin.
pub fn para(xml: &mut Writer, own: &Para, left: Option<Length>, before: Break, number: Option<i32>) {
    let mut out = Attrs::new();
    let mut put = |name: &'static str, value: String| out.push((name, value));
    let always = |on: bool| String::from(if on { "always" } else { "auto" });
    if let Some(align) = own.align {
        let word = match align {
            Align::Left => "start",
            Align::Centre => "center",
            Align::Right => "end",
            Align::Justify => "justify",
        };
        put("fo:text-align", word.into());
    }
    let lengths = [
        ("fo:margin-left", own.left), ("fo:margin-right", own.right), ("fo:text-indent", own.first), ("fo:margin-top", own.before),
        ("fo:margin-bottom", own.after),
    ];
    for (name, length) in lengths {
        if let Some(length) = length {
            put(name, to_length(length));
        }
    }
    if let Some(close) = own.close {
        put("style:contextual-spacing", if close { "true" } else { "false" }.into());
    }
    match own.line {
        Some(LineHeight::Factor(factor)) => put("fo:line-height", line_height(factor)),
        Some(LineHeight::Exactly(height)) => put("fo:line-height", to_length(height)),
        Some(LineHeight::AtLeast(height)) => put("style:line-height-at-least", to_length(height)),
        None => {}
    }
    if let Some(on) = own.keep_next {
        put("fo:keep-with-next", always(on));
    }
    if let Some(on) = own.keep_lines {
        put("fo:keep-together", always(on));
    }
    if let Some(on) = own.widows {
        for name in ["fo:orphans", "fo:widows"] {
            put(name, if on { "2" } else { "0" }.into());
        }
    }
    let page = own.page_before.map(|on| if on { "page" } else { "auto" });
    let word = match before {
        Break::Page => Some("page"),
        Break::Column => Some("column"),
        Break::None => page,
    };
    if let Some(word) = word {
        put("fo:break-before", word.into());
    }
    if let Some(number) = number {
        put("style:page-number", number.to_string());
    }
    if let Some(lines) = &own.borders {
        borders(&mut out, lines);
    }
    if let Some(ground) = own.ground {
        out.push(("fo:background-color", to_colour(ground)));
    }
    let tabs = own.tabs.as_ref();
    if out.is_empty() && tabs.is_none() {
        return;
    }
    xml.start("style:paragraph-properties");
    out.iter().for_each(|(name, value)| xml.attr(name, value));
    if let Some(tabs) = tabs {
        xml.start("style:tab-stops");
        for tab in tabs.iter().filter(|tab| tab.kind != TabKind::Clear) {
            xml.start("style:tab-stop");
            xml.attr("style:position", &to_length(tab.at - left.unwrap_or(0)));
            match tab.kind {
                TabKind::Centre => xml.attr("style:type", "center"),
                TabKind::Right => xml.attr("style:type", "right"),
                TabKind::Decimal => {
                    xml.attr("style:type", "char");
                    xml.attr("style:char", ",");
                }
                _ => {}
            }
            if let Some(leader) = tab.leader {
                xml.attr("style:leader-style", if leader == '.' { "dotted" } else { "solid" });
                xml.attr("style:leader-text", leader.encode_utf8(&mut [0; 4]));
            }
            xml.end();
        }
        xml.end();
    }
    xml.end();
}

macro_rules! each_field {
    ($each:ident) => {
        $each!(font size bold italic strike underline shift caps small_caps hidden colour ground spacing language)
    };
}

/// Keeps only what one of the two others sets.
pub fn keep_set(own: &mut Letters, one: &Letters, other: &Letters) {
    macro_rules! each {
        ($($name:ident)*) => { $(if one.$name.is_none() && other.$name.is_none() { own.$name = None; })* };
    }
    each_field!(each);
}

/// Takes away what `below` says already, unless `between` says something else.
pub fn drop_same(own: &mut Letters, below: &Letters, between: &Letters) {
    macro_rules! each {
        ($($name:ident)*) => { $(if own.$name == below.$name && between.$name.is_none() { own.$name = None; })* };
    }
    each_field!(each);
}

/// A line of a cell: its own one, or that of the table if it has one.
pub fn cell_line(own: Option<Border>, table: Border) -> Option<Border> {
    own.or_else(|| Some(table).filter(|line| line.width > 0))
}
