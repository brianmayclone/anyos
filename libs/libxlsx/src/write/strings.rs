//! Texts that cells share.
use super::{bit, number, styles::colour, MAIN};
use alloc::{borrow::Cow, collections::BTreeMap, format, string::{String, ToString}, sync::Arc, vec::Vec};
use libopc::xml::Writer;
use libsheet::style::{Font, Underline};

/// Fonts of the parts of a text, each from a byte on.
type Runs = Vec<(u32, Font)>;

#[derive(Default)]
pub struct Strings {
    list: Vec<(Arc<str>, Runs)>,
    find: BTreeMap<Arc<str>, usize>,
    uses: usize,
}

impl Strings {
    pub fn place(&mut self, text: &Arc<str>, runs: Option<&Runs>) -> usize {
        self.uses += 1;
        if let Some(runs) = runs.filter(|runs| !runs.is_empty()) {
            self.list.push((text.clone(), runs.clone()));
            return self.list.len() - 1;
        }
        if let Some(&place) = self.find.get(text) {
            return place;
        }
        self.list.push((text.clone(), Vec::new()));
        self.find.insert(text.clone(), self.list.len() - 1);
        self.list.len() - 1
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    pub fn write(&self) -> Vec<u8> {
        let mut out = Writer::new();
        out.start("sst");
        out.attr("xmlns", MAIN);
        out.attr("count", &self.uses.to_string());
        out.attr("uniqueCount", &self.list.len().to_string());
        for (text, runs) in &self.list {
            out.start("si");
            rich(&mut out, text, runs);
            out.end();
        }
        out.finish()
    }
}

fn rich(out: &mut Writer, all: &str, runs: &Runs) {
    let first = runs.first().map_or(all.len(), |(start, _)| *start as usize);
    if runs.is_empty() || first > 0 {
        let Some(head) = all.get(..first) else { return text(out, all) };
        if runs.is_empty() {
            return text(out, head);
        }
        out.start("r");
        text(out, head);
        out.end();
    }
    for (place, (start, font)) in runs.iter().enumerate() {
        let end = runs.get(place + 1).map_or(all.len(), |(next, _)| *next as usize);
        let Some(part) = all.get(*start as usize..end).filter(|part| !part.is_empty()) else { continue };
        out.start("r");
        out.start("rPr");
        font_parts(out, font, "rFont");
        out.end();
        text(out, part);
        out.end();
    }
}

pub fn text(out: &mut Writer, text: &str) {
    out.start("t");
    if text.starts_with(char::is_whitespace) || text.ends_with(char::is_whitespace) || text.contains('\n') {
        out.attr("xml:space", "preserve");
    }
    out.text(&escape(text));
    out.end();
}

/// The parts of a font in the order of the standard for cells.
pub fn font_parts(out: &mut Writer, font: &Font, name: &str) {
    for (set, tag) in [(font.bold, "b"), (font.italic, "i"), (font.strike, "strike")] {
        if set {
            out.empty(tag, &[]);
        }
    }
    match font.underline {
        Underline::None => {}
        Underline::Single => out.empty("u", &[]),
        Underline::Double => out.empty("u", &[("val", "double")]),
    }
    out.empty("sz", &[("val", &number(f64::from(font.size) / 100.0))]);
    if let Some(own) = &font.colour {
        colour(out, "color", own);
    }
    out.empty(name, &[("val", if font.name.is_empty() { "Calibri" } else { &font.name })]);
}

/// Letters that XML cannot hold become `_x000D_`, and what looks like that is marked.
pub fn escape(text: &str) -> Cow<'_, str> {
    let special = |c: char| c < ' ' && c != '\n' && c != '\t' || matches!(c, '\u{FFFE}' | '\u{FFFF}');
    if !text.contains(special) && !text.contains("_x") {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len() + 8);
    for (at, letter) in text.char_indices() {
        let code = || text.as_bytes().get(at + 1..at + 7).is_some_and(|c| c[0] == b'x' && c[5] == b'_' && c[1..5].iter().all(u8::is_ascii_hexdigit));
        if special(letter) {
            out.push_str(&format!("_x{:04X}_", u32::from(letter)));
        } else if letter == '_' && code() {
            out.push_str("_x005F_");
        } else {
            out.push(letter);
        }
    }
    Cow::Owned(out)
}

/// For attributes with a flag.
pub fn flag(out: &mut Writer, name: &str, on: bool, usual: bool) {
    if on != usual {
        out.attr(name, bit(on));
    }
}
