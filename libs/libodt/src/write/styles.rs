// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Styles with names, list styles, fonts, and automatic styles.

use super::props::{self, Break};
use super::Out;
use crate::kept::references;
use crate::value::{style_name, to_length, to_number_kind};
use alloc::{collections::BTreeMap, collections::BTreeSet, format, rc::Rc, string::String, string::ToString, vec::Vec};
use libdocument::list::After;
use libdocument::{Align, Letters, ListShape, NumberKind, Style, StyleId, StyleKind};
use libopc::xml::Writer;

pub fn family(kind: StyleKind) -> &'static str {
    match kind {
        StyleKind::Letters => "text",
        _ => "paragraph",
    }
}

/// Names that LibreOffice and others know for the usual styles
fn known_name(name: &str) -> Option<&'static str> {
    Some(match &*name.to_ascii_lowercase() {
        "normal" => "Standard",
        "body text" => "Text_20_body",
        "header" => "Header",
        "footer" => "Footer",
        "title" => "Title",
        "subtitle" => "Subtitle",
        "caption" => "Caption",
        "quote" => "Quotations",
        "footnote text" => "Footnote",
        "endnote text" => "Endnote",
        "hyperlink" => "Internet_20_link",
        "emphasis" => "Emphasis",
        "strong" => "Strong_20_Emphasis",
        _ => return None,
    })
}

/// The names of all styles in the file.
pub fn names(out: &Out) -> Vec<String> {
    let mut taken = BTreeSet::new();
    out.doc.styles.list.iter().map(|style| {
        let family = family(style.kind);
        let known = out.origin.is_some_and(|o| o.styles.contains_key(&(family.into(), style.key.clone())));
        let heading = || style.name.to_ascii_lowercase().strip_prefix("heading ").map(|n| style_name(&format!("Heading {n}")));
        let mut name = if known {
            style.key.clone()
        } else {
            known_name(&style.name).map(String::from).or_else(heading).unwrap_or_else(|| style_name(&style.name))
        };
        if name.is_empty() {
            name = "Style".into();
        }
        let first = name.clone();
        let mut number = 1;
        while !taken.insert((family, name.clone())) {
            number += 1;
            name = format!("{first}_{number}");
        }
        name
    }).collect()
}

/// The children of `office:styles`
pub fn common(out: &mut Out, xml: &mut Writer) {
    let (doc, origin) = (out.doc, out.origin);
    let value = (doc.styles.letters.clone(), doc.styles.para.clone());
    match origin.and_then(|o| o.defaults.as_ref()).filter(|known| known.value == value && origin.is_some_and(|o| o.tab == doc.tab)) {
        Some(known) => xml.raw(&known.xml),
        None => {
            xml.start("style:default-style");
            xml.attr("style:family", "paragraph");
            let piece = out.piece(|out, xml| {
                let left = out.tabs_from_indent.then(|| value.1.left.unwrap_or(0));
                props::para(xml, &value.1, left, Break::None, None);
            });
            let tab = if doc.tab > 0 { doc.tab } else { 720 * libdocument::length::TWIP };
            let tab = format!(" style:tab-stop-distance=\"{}\"", to_length(tab));
            let name = "<style:paragraph-properties";
            match piece.strip_prefix(name) {
                Some(rest) => xml.raw(&format!("{name}{tab}{rest}")),
                None => xml.raw(&format!("{name}{tab}/>")),
            }
            out.use_font(&value.0);
            props::element(xml, "style:text-properties", &props::letters(&value.0));
            xml.end();
        }
    }
    for raw in origin.iter().flat_map(|o| &o.others) {
        xml.raw(raw);
        out.need(raw, 0);
    }
    for (number, style) in doc.styles.list.iter().enumerate() {
        if matches!(style.kind, StyleKind::Table | StyleKind::List) {
            continue;
        }
        let known = origin.and_then(|o| o.styles.get(&(family(style.kind).into(), style.key.clone())));
        match known.filter(|known| known.value == *style) {
            Some(known) => {
                xml.raw(&known.xml);
                out.need(&known.xml, 0);
            }
            None => one(out, xml, style, number),
        }
    }
    for number in 0..doc.lists.shapes.len() {
        // The numbers of headings have no name, they are among the other styles.
        if matches!(origin.and_then(|o| o.shapes.get(number)), Some((name, true, _)) if !name.is_empty()) {
            let raw = list(out, number);
            xml.raw(&raw);
            out.need(&raw, 0);
        }
    }
}

fn one(out: &mut Out, xml: &mut Writer, style: &Style, number: usize) {
    let name = |id: Option<StyleId>| {
        let id = id.filter(|id| out.doc.styles.get(*id).is_some_and(|other| other.kind == style.kind))?;
        out.style_names.get(id.0 as usize).cloned()
    };
    let (parent, next) = (name(style.parent), name(style.next));
    xml.start("style:style");
    xml.attr("style:name", &out.style_names[number]);
    xml.attr("style:display-name", &style.name);
    xml.attr("style:family", family(style.kind));
    if let Some(parent) = &parent {
        xml.attr("style:parent-style-name", parent);
    }
    if style.kind == StyleKind::Paragraph {
        if let Some(next) = &next {
            xml.attr("style:next-style-name", next);
        }
        if let Some(level) = style.para.outline {
            xml.attr("style:default-outline-level", &if level < 9 { (level + 1).to_string() } else { String::new() });
        }
        let left = style.para.left.unwrap_or_else(|| out.doc.styles.shape(style.parent).left);
        props::para(xml, &style.para, out.tabs_from_indent.then_some(left), Break::None, None);
    }
    out.use_font(&style.letters);
    props::element(xml, "style:text-properties", &props::letters(&style.letters));
    xml.end();
}

/// The names of the list styles.
pub fn list_names(out: &Out) -> Vec<String> {
    let known = |number: usize| out.origin.and_then(|o| o.shapes.get(number)).map(|(name, ..)| name.clone()).filter(|name| !name.is_empty());
    (0..out.doc.lists.shapes.len()).map(|number| known(number).unwrap_or_else(|| out.free_style("anyL", number + 1))).collect()
}

/// A list style as XML. Unchanged ones are as they were.
pub fn list(out: &mut Out, number: usize) -> String {
    let shape = &out.doc.lists.shapes[number];
    let known = out.origin.and_then(|o| o.shapes.get(number)).map(|(.., known)| known);
    if let Some(known) = known.filter(|known| known.value == *shape && !known.xml.is_empty()) {
        return known.xml.clone();
    }
    let name = out.list_names[number].clone();
    out.piece(|out, xml| {
        xml.start("text:list-style");
        xml.attr("style:name", &name);
        levels(out, xml, shape);
        xml.end();
    })
}

fn levels(out: &mut Out, xml: &mut Writer, shape: &ListShape) {
    for (depth, level) in shape.levels.iter().enumerate() {
        let bullet = level.kind == NumberKind::Bullet;
        xml.start(if bullet { "text:list-level-style-bullet" } else { "text:list-level-style-number" });
        xml.attr("text:level", &(depth + 1).to_string());
        if bullet {
            let sign = level.text.chars().next().unwrap_or('•');
            xml.attr("text:bullet-char", sign.encode_utf8(&mut [0; 4]));
        } else {
            let (before, shown, after) = parts(&level.text, depth);
            let kind = if shown == 0 { "" } else { to_number_kind(level.kind) };
            if !before.is_empty() {
                xml.attr("style:num-prefix", before);
            }
            if !after.is_empty() {
                xml.attr("style:num-suffix", after);
            }
            xml.attr("style:num-format", kind);
            xml.attr("loext:num-list-format", &format_of(&level.text));
            if shown > 1 {
                xml.attr("text:display-levels", &shown.to_string());
            }
            if level.start != 1 {
                xml.attr("text:start-value", &level.start.to_string());
            }
        }
        xml.start("style:list-level-properties");
        xml.attr("text:list-level-position-and-space-mode", "label-alignment");
        match level.align {
            Align::Right => xml.attr("fo:text-align", "end"),
            Align::Centre => xml.attr("fo:text-align", "center"),
            _ => {}
        }
        xml.start("style:list-level-label-alignment");
        let after = match level.after {
            After::Tab => "listtab",
            After::Space => "space",
            After::Nothing => "nothing",
        };
        xml.attr("text:label-followed-by", after);
        xml.attr("fo:text-indent", &to_length(level.first));
        xml.attr("fo:margin-left", &to_length(level.left));
        xml.end();
        xml.end();
        out.use_font(&level.letters);
        props::element(xml, "style:text-properties", &props::letters(&level.letters));
        xml.end();
    }
}

/// "%1.%2)" as what stands before, how many levels are shown, and what stands after
fn parts(text: &str, depth: usize) -> (&str, usize, &str) {
    let own = format!("%{}", depth + 1);
    let Some(at) = text.find(&own) else { return (text, 0, "") };
    let after = &text[at + own.len()..];
    let (mut before, mut shown) = (&text[..at], 1);
    while let Some(rest) = before.strip_suffix('.').and_then(|rest| rest.strip_suffix(&*format!("%{}", depth + 1 - shown))).filter(|_| shown <= depth) {
        (before, shown) = (rest, shown + 1);
    }
    // Numbers in another order stand only in the newer attribute.
    let clean = |text: &str| !text.contains('%');
    (if clean(before) { before } else { "" }, shown, if clean(after) { after } else { "" })
}

fn format_of(text: &str) -> String {
    let mut out = String::new();
    let mut letters = text.chars().peekable();
    while let Some(letter) = letters.next() {
        out.push(letter);
        if letter == '%' {
            if let Some(digit) = letters.next_if(|c| matches!(c, '1'..='9')) {
                out.push(digit);
                out.push('%');
            }
        }
    }
    out
}

/// Styles that are made for the text of one part
#[derive(Default)]
pub struct Pool {
    names: BTreeMap<String, String>,
    count: BTreeMap<&'static str, usize>,
    /// Automatic styles of the old file that kept things name, by family and name
    needed: BTreeMap<(String, String), String>,
    pub shapes: BTreeSet<usize>,
    pub out: String,
}

impl Out<'_> {
    /// The name of an automatic style with this content. `head` has further attributes.
    pub fn automatic(&mut self, family: &str, short: &'static str, head: &str, content: &str) -> String {
        let key = format!(" style:family=\"{family}\"{head}>{content}");
        self.automatic_of("style:style", short, key)
    }

    /// The same for elements that are no `style:style`.
    pub fn automatic_of(&mut self, element: &str, short: &'static str, key: String) -> String {
        let part = self.part;
        if let Some(name) = self.pools[part].names.get(&key) {
            return name.clone();
        }
        let count = self.pools[part].count.get(short).copied().unwrap_or(0);
        let mut number = count + 1;
        let taken = |name: &str| self.origin.is_some_and(|o| o.automatic.iter().any(|all| all.keys().any(|(_, known)| known == name)));
        // Our own names are only taken if this file was written by us before.
        while number < count + 100_000 && self.has_own_names && taken(&format!("any{short}{number}")) {
            number += 1;
        }
        let name = format!("any{short}{number}");
        let pool = &mut self.pools[part];
        pool.count.insert(short, number);
        pool.out += &format!("<{element} style:name=\"{name}\"{key}</{element}>");
        pool.names.insert(key, name.clone());
        name
    }

    fn free_style(&self, start: &str, number: usize) -> String {
        let taken = |name: &String| self.origin.is_some_and(|o| o.shapes.iter().any(|(known, ..)| known == name));
        (number..).map(|n| format!("{start}{n}")).find(|name| !taken(name)).unwrap_or_default()
    }

    /// Notes which automatic styles of the old file a piece of XML names.
    pub fn need(&mut self, xml: &str, part: usize) {
        if self.origin.is_some() {
            self.need_all(references(xml), part);
        }
    }

    pub fn need_name(&mut self, name: &str, part: usize) {
        self.need_all([Rc::from(name)].to_vec(), part);
    }

    fn need_all(&mut self, mut open: Vec<Rc<str>>, part: usize) {
        let Some(origin) = self.origin else { return };
        while let Some(name) = open.pop() {
            for from in [part, 1 - part] {
                let named = origin.automatic[from].iter().filter(|((_, known), _)| **known == *name);
                let mut any = false;
                for (key, xml) in named {
                    any = true;
                    if key.0 != "page-layout" && !self.pools[part].needed.contains_key(key) {
                        self.pools[part].needed.insert(key.clone(), xml.clone());
                        open.extend(references(xml));
                    }
                }
                if any {
                    break;
                }
            }
        }
    }

    /// All automatic styles of a part.
    pub fn finish_pool(&mut self, part: usize) -> String {
        let shapes = core::mem::take(&mut self.pools[part].shapes);
        let mut lists = String::new();
        for number in shapes {
            let common = matches!(self.origin.and_then(|o| o.shapes.get(number)), Some((_, true, _)));
            let name = ("list".into(), self.list_names[number].clone());
            if !common && !self.pools[part].needed.contains_key(&name) {
                lists += &list(self, number);
            }
        }
        let pool = &mut self.pools[part];
        let mut all: String = core::mem::take(&mut pool.needed).into_values().collect();
        all += &lists;
        all += &core::mem::take(&mut pool.out);
        all
    }

    pub fn use_font(&mut self, letters: &Letters) {
        if let Some(font) = letters.font.as_ref().filter(|font| !font.is_empty()) {
            self.fonts.insert(font.clone());
        }
    }
}

/// `office:font-face-decls`
pub fn fonts(out: &Out, xml: &mut Writer) {
    xml.start("office:font-face-decls");
    let known = out.origin.map(|o| &o.fonts);
    known.into_iter().flatten().for_each(|(_, raw)| xml.raw(raw));
    for font in &out.fonts {
        if known.is_some_and(|known| known.contains_key(&**font)) {
            continue;
        }
        let quoted = if font.contains(' ') { format!("'{font}'") } else { font.to_string() };
        xml.empty("style:font-face", &[("style:name", font), ("svg:font-family", &quoted)]);
    }
    xml.end();
}
