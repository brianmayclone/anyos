// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Properties. The standard fixes their order, and Word refuses a file with another one.

use super::Out;
use crate::read::letters::{eighths, gap_points};
use crate::value::{self, to_twips};
use alloc::{string::String, string::ToString, vec::Vec};
use libdocument::{Align, Border, Borders, Colour, Letters, LineHeight, Para, Shift, StyleId, TabKind};
use libopc::xml::Writer;

/// Elements that are put into their order at the end
pub struct Sorted {
    order: &'static [&'static str],
    items: Vec<(usize, String)>,
}

impl Sorted {
    pub fn new(order: &'static [&'static str]) -> Self {
        Sorted { order, items: Vec::new() }
    }

    /// `xml` is one element.
    pub fn add(&mut self, xml: String) {
        let name = xml.trim_start_matches('<').split([' ', '>', '/']).next().unwrap_or("");
        let name = name.split_once(':').map_or(name, |(_, name)| name);
        let place = self.order.iter().position(|known| *known == name).unwrap_or(self.order.len());
        self.items.push((place, xml));
    }

    pub fn empty(&mut self, name: &str, attrs: &[(&str, &str)]) {
        self.add(element(name, attrs));
    }

    pub fn has(&self, name: &str) -> bool {
        self.items.iter().any(|(place, _)| self.order.get(*place) == Some(&name))
    }

    pub fn write(mut self, out: &mut Writer, name: &str) {
        if self.items.is_empty() {
            return;
        }
        self.items.sort_by_key(|(place, _)| *place);
        out.start(name);
        self.items.iter().for_each(|(_, xml)| out.raw(xml));
        out.end();
    }
}

/// An element without content.
pub fn element(name: &str, attrs: &[(&str, &str)]) -> String {
    let mut out = Writer::fragment();
    out.empty(name, attrs);
    String::from_utf8(out.finish()).unwrap_or_default()
}

fn switch(out: &mut Writer, name: &str, on: Option<bool>) {
    match on {
        Some(true) => out.empty(name, &[]),
        Some(false) => out.empty(name, &[("w:val", "0")]),
        None => {}
    }
}

fn val(out: &mut Writer, name: &str, value: &str) {
    out.empty(name, &[("w:val", value)]);
}

pub fn shade(out: &mut Writer, ground: Colour) {
    out.empty("w:shd", &[("w:val", "clear"), ("w:color", "auto"), ("w:fill", &value::hex(ground))]);
}

/// The content of `w:rPr`.
fn letters_inner(out: &mut Writer, own: &Letters, style: Option<&str>) {
    if let Some(style) = style {
        val(out, "w:rStyle", style);
    }
    if let Some(font) = own.font.as_deref().filter(|font| !font.is_empty()) {
        out.empty("w:rFonts", &[("w:ascii", font), ("w:hAnsi", font), ("w:cs", font)]);
    }
    switch(out, "w:b", own.bold);
    switch(out, "w:i", own.italic);
    switch(out, "w:caps", own.caps);
    switch(out, "w:smallCaps", own.small_caps);
    switch(out, "w:strike", own.strike);
    switch(out, "w:vanish", own.hidden);
    if let Some(colour) = own.colour {
        val(out, "w:color", &value::hex(colour));
    }
    if let Some(spacing) = own.spacing {
        val(out, "w:spacing", &to_twips(spacing).to_string());
    }
    if let Some(size) = own.size {
        val(out, "w:sz", &size.to_string());
        val(out, "w:szCs", &size.to_string());
    }
    let highlight = own.ground.and_then(|ground| if ground == Colour::Auto { Some("none") } else { value::highlight_name(ground) });
    if let Some(name) = highlight {
        val(out, "w:highlight", name);
    }
    if let Some(line) = own.underline {
        val(out, "w:u", value::underline_name(line));
    }
    if let Some(ground) = own.ground.filter(|_| highlight.is_none() || own.ground == Some(Colour::Auto)) {
        shade(out, ground);
    }
    if let Some(shift) = own.shift {
        val(out, "w:vertAlign", match shift {
            Shift::None => "baseline",
            Shift::Super => "superscript",
            Shift::Sub => "subscript",
        });
    }
    if let Some(language) = own.language.as_deref().filter(|language| !language.is_empty()) {
        val(out, "w:lang", language);
    }
}

pub fn letters(out: &mut Writer, own: &Letters, style: Option<&str>) {
    if style.is_some() || !own.is_empty() {
        out.start("w:rPr");
        letters_inner(out, own, style);
        out.end();
    }
}

pub fn border(out: &mut Writer, name: &str, line: &Border) {
    if line.width <= 0 {
        return val(out, name, "nil");
    }
    let (size, gap) = (eighths(line.width).to_string(), gap_points(line.gap).to_string());
    out.empty(name, &[("w:val", "single"), ("w:sz", &size), ("w:space", &gap), ("w:color", &value::hex(line.colour))]);
}

pub fn borders(out: &mut Writer, name: &str, lines: &Borders, inside: Option<(&Border, &Border)>) {
    out.start(name);
    border(out, "w:top", &lines.top);
    border(out, "w:left", &lines.left);
    border(out, "w:bottom", &lines.bottom);
    border(out, "w:right", &lines.right);
    if let Some((rows, columns)) = inside {
        border(out, "w:insideH", rows);
        border(out, "w:insideV", columns);
    }
    out.end();
}

pub fn align_name(align: Align) -> &'static str {
    match align {
        Align::Left => "left",
        Align::Centre => "center",
        Align::Right => "right",
        Align::Justify => "both",
    }
}

/// The content of `w:pPr`, up to the formatting of its mark.
pub fn para_inner(out: &mut Writer, own: &Para, style: Option<&str>, lists: &[i64]) {
    if let Some(style) = style {
        val(out, "w:pStyle", style);
    }
    switch(out, "w:keepNext", own.keep_next);
    switch(out, "w:keepLines", own.keep_lines);
    switch(out, "w:pageBreakBefore", own.page_before);
    switch(out, "w:widowControl", own.widows);
    if let Some(item) = own.item {
        let (level, id) = item.map_or((0, 0), |item| (item.level.min(8), lists.get(item.list).copied().unwrap_or(0)));
        out.start("w:numPr");
        val(out, "w:ilvl", &level.to_string());
        val(out, "w:numId", &id.to_string());
        out.end();
    }
    if let Some(lines) = &own.borders {
        borders(out, "w:pBdr", lines, None);
    }
    if let Some(ground) = own.ground {
        shade(out, ground);
    }
    if let Some(tabs) = own.tabs.as_ref().filter(|tabs| !tabs.is_empty()) {
        out.start("w:tabs");
        for tab in tabs {
            let kind = match tab.kind {
                TabKind::Left => "left",
                TabKind::Centre => "center",
                TabKind::Right => "right",
                TabKind::Decimal => "decimal",
                TabKind::Clear => "clear",
            };
            let leader = match tab.leader {
                Some('.' | '…') => "dot",
                Some('-') => "hyphen",
                Some('_') => "underscore",
                Some('·') => "middleDot",
                _ => "none",
            };
            out.empty("w:tab", &[("w:val", kind), ("w:leader", leader), ("w:pos", &to_twips(tab.at).to_string())]);
        }
        out.end();
    }
    spacing(out, own);
    let indents = [("w:left", own.left), ("w:right", own.right)];
    let first = own.first.map(|n| if n < 0 { ("w:hanging", -n) } else { ("w:firstLine", n) });
    if first.is_some() || indents.iter().any(|(_, n)| n.is_some()) {
        out.start("w:ind");
        for (name, value) in indents.into_iter().filter_map(|(name, n)| Some((name, n?))).chain(first) {
            out.attr(name, &to_twips(value).to_string());
        }
        out.end();
    }
    switch(out, "w:contextualSpacing", own.close);
    if let Some(align) = own.align {
        val(out, "w:jc", align_name(align));
    }
    if let Some(outline) = own.outline {
        val(out, "w:outlineLvl", &outline.min(9).to_string());
    }
}

fn spacing(out: &mut Writer, own: &Para) {
    if own.before.is_none() && own.after.is_none() && own.line.is_none() {
        return;
    }
    out.start("w:spacing");
    for (name, automatic, gap) in [("w:before", "w:beforeAutospacing", own.before), ("w:after", "w:afterAutospacing", own.after)] {
        if let Some(gap) = gap {
            out.attr(name, &to_twips(gap.max(0)).to_string());
            out.attr(automatic, "0");
        }
    }
    if let Some(line) = own.line {
        let (value, rule) = match line {
            LineHeight::Factor(n) => (i64::from(n), "auto"),
            LineHeight::AtLeast(n) => (to_twips(n), "atLeast"),
            LineHeight::Exactly(n) => (to_twips(n), "exact"),
        };
        out.attr("w:line", &value.to_string());
        out.attr("w:lineRule", rule);
    }
    out.end();
}

impl Out<'_> {
    pub fn style_key(&self, id: Option<StyleId>) -> Option<&str> {
        self.style_keys.get(id?.0 as usize).map(String::as_str)
    }

    /// A piece of XML on its own
    pub fn piece(&mut self, write: impl FnOnce(&mut Self, &mut Writer)) -> String {
        let mut out = Writer::fragment();
        write(self, &mut out);
        String::from_utf8(out.finish()).unwrap_or_default()
    }
}
