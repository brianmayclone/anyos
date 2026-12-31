// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Styles of paragraphs. Styles with a name become styles of the document, changes
//! that were made by hand (variations) become own values.

use crate::letters::{border, colour, points, Glyphs};
use crate::proto::Message;
use crate::store::{kind, Store};
use alloc::{collections::BTreeMap, format, rc::Rc, string::String, vec::Vec};
use libdocument::length::POINT;
use libdocument::*;

/// Styles that are followed upwards. A circle ends here.
const DEPTH: usize = 24;

/// `TSS.StyleArchive`
#[derive(Clone, Copy)]
struct Base<'a>(Message<'a>);

impl Base<'_> {
    fn name(self) -> Option<String> {
        self.0.text(1).filter(|name| !name.is_empty() && !self.0.flag(4).unwrap_or(false))
    }
}

fn base(message: Message) -> Base {
    Base(message.message(1).unwrap_or_default())
}

/// The style of an object. Those of a table of contents lie one step deeper.
fn style_of(store: &Store, id: u64) -> Option<Message<'_>> {
    let object = store.object(id)?;
    if object.kind == kind::CONTENTS_STYLE { object.message.message(1) } else { Some(object.message) }
}

/// The style and those it is based on, the farthest one first
pub fn chain(store: &Store, id: u64) -> Vec<(u64, Message<'_>)> {
    let mut found: Vec<(u64, Message)> = Vec::new();
    let mut next = Some(id);
    while let Some((id, style)) = next.and_then(|id| Some((id, style_of(store, id)?))) {
        if found.len() == DEPTH || found.iter().any(|(old, _)| *old == id) {
            break;
        }
        found.push((id, style));
        next = base(style).0.reference(3);
    }
    found.reverse();
    found
}

/// Formatting of a paragraph with all it is based on
#[derive(Clone, Debug, Default)]
struct Looks {
    glyphs: Glyphs,
    para: Para,
    left: f64,
    first: f64,
    has_side: bool,
}

impl Looks {
    fn put(&mut self, style: Message, losses: &mut Vec<&'static str>) {
        if let Some(letters) = style.message(11) {
            self.glyphs.put(letters);
        }
        let Some(from) = style.message(12) else { return };
        let para = &mut self.para;
        if let Some(align) = from.number(1) {
            self.has_side = align < 4;
            para.align = Some(match align {
                1 => Align::Right,
                2 => Align::Centre,
                3 => Align::Justify,
                _ => Align::Left,
            });
        }
        if from.message(6).is_some() || from.flag(5) == Some(true) {
            para.ground = Some(from.message(6).map_or(Colour::Auto, colour));
        }
        // Both indents count from the edge of the text.
        (self.left, self.first) = (from.float(11).unwrap_or(self.left), from.float(7).unwrap_or(self.first));
        if from.float(11).or(from.float(7)).is_some() {
            para.left = Some(points(self.left));
            para.first = Some(points(self.first - self.left));
        }
        let length = |field: u32, old: Option<Length>| from.float(field).map(points).or(old);
        para.right = length(19, para.right);
        para.after = length(20, para.after).map(|gap| gap.max(0));
        para.before = length(21, para.before).map(|gap| gap.max(0));
        para.keep_lines = from.flag(9).or(para.keep_lines);
        para.keep_next = from.flag(10).or(para.keep_next);
        para.page_before = from.flag(14).or(para.page_before);
        para.widows = from.flag(26).or(para.widows);
        if let Some(line) = from.message(13) {
            let amount = line.float(2).unwrap_or(1.0).max(0.0);
            para.line = Some(match line.number(1).unwrap_or(0) {
                1 => LineHeight::AtLeast(points(amount)),
                2 | 3 => LineHeight::Exactly(points(amount).max(POINT)),
                4 => LineHeight::Factor(240),
                _ => LineHeight::Factor((amount.clamp(0.1, 20.0) * 240.0 + 0.5) as i32),
            });
        }
        if let Some(level) = from.signed(27) {
            para.outline = Some(if (1..=9).contains(&level) { level as u8 - 1 } else { 9 });
        }
        if let Some(tabs) = from.message(25) {
            let tab = |tab: Message| Tab {
                at: points(tab.float(1).unwrap_or(0.0)),
                kind: [TabKind::Left, TabKind::Centre, TabKind::Right, TabKind::Decimal]
                    [(tab.number(2).unwrap_or(0) as usize).min(3)],
                leader: tab.text(3).and_then(|text| text.trim().chars().next()),
            };
            para.tabs = Some(tabs.messages(1).take(100).map(tab).collect());
        }
        if let Some(line) = from.message(32) {
            let line = border(line);
            let sides = from.number(15).unwrap_or(0);
            let at = |yes: bool| if yes { line } else { Border::default() };
            let all = sides == 4;
            let borders = Borders {
                top: at(matches!(sides, 1 | 3 | 4)),
                bottom: at(matches!(sides, 2..=4)),
                left: at(all),
                right: at(all),
            };
            para.borders = Some(borders);
        } else if from.number(15) == Some(0) {
            para.borders = Some(Borders::default());
        }
        if from.number(38) == Some(1) {
            losses.push("Text from right to left");
        }
    }
}

/// What a paragraph gets from its style
#[derive(Clone, Debug, Default)]
pub struct Found {
    pub style: Option<StyleId>,
    /// Beyond the named style
    pub own: Para,
    pub letters: Letters,
    /// In half points
    pub size: u16,
    /// Indents with all styles
    pub left: Length,
    pub first: Length,
    /// The side follows the content: numbers in tables stand on the right.
    pub is_natural: bool,
}

#[derive(Default)]
pub struct StyleList {
    paragraphs: BTreeMap<u64, Rc<Found>>,
    named: BTreeMap<u64, StyleId>,
    letters: BTreeMap<(u64, u16), Rc<Letters>>,
    /// Distance of tab stops
    pub tab: Option<Length>,
}

/// The usual English name, by which other programs know the style. The file has it
/// in "text-12-paragraphstyle-Heading 2".
fn usual_name(style: Base) -> Option<String> {
    let key = style.0.text(2)?;
    let name = key.split_once("-paragraphstyle-")?.1;
    match name {
        "Title" | "Subtitle" => Some(String::from(name)),
        "Header & Footer" => Some(String::from("header")),
        _ => {
            let level: u8 = name.strip_prefix("Heading ")?.parse().ok()?;
            (1..=9).contains(&level).then(|| format!("heading {level}"))
        }
    }
}

impl StyleList {
    /// Takes over the styles that a user may choose, not only those in use.
    pub fn read_all(&mut self, store: &Store, sheet: Option<u64>, doc: &mut Document) {
        let Some(sheet) = sheet.and_then(|id| store.object(id)) else { return };
        let mut found: Vec<(u32, u64)> = Vec::new();
        for id in sheet.message.references(1).take(20_000) {
            let Some(style) = store.object(id).filter(|object| object.kind == 2022) else { continue };
            let base = base(style.message);
            let key = base.0.text(2).unwrap_or_default();
            let place = key.strip_prefix("text-").and_then(|rest| rest.split_once("-paragraphstyle-"));
            if let (Some((place, name)), Some(_)) = (place, base.name()) {
                if !name.starts_with("Table ") && !name.starts_with("Label") && !name.starts_with("Shape ") {
                    found.push((place.parse().unwrap_or(u32::MAX), id));
                }
            }
        }
        found.sort_unstable();
        for (_, id) in found {
            self.paragraph(store, id, doc);
        }
        let text = doc.styles.list.iter().position(|style| style.key.starts_with("Body"));
        doc.styles.usual = text.map(|n| StyleId(n as u32));
    }

    pub fn paragraph(&mut self, store: &Store, id: u64, doc: &mut Document) -> Rc<Found> {
        if let Some(found) = self.paragraphs.get(&id) {
            return found.clone();
        }
        let chain = chain(store, id);
        let mut losses = Vec::new();
        let (mut looks, mut below) = (Looks::default(), Looks::default());
        let mut style = None;
        for (id, message) in &chain {
            looks.put(*message, &mut losses);
            if self.tab.is_none() {
                self.tab = message.message(12).and_then(|para| para.float(4)).filter(|tab| *tab >= 1.0).map(points);
            }
            if let Some(name) = base(*message).name() {
                style = Some(self.named(*id, name, base(*message), &looks, doc));
                below = looks.clone();
            }
        }
        if looks.glyphs.has_effects {
            losses.push("Outlines and shadows of letters");
        }
        losses.into_iter().for_each(|name| doc.lose(Loss::Other(String::from(name))));
        // Own values are those that the named style does not have.
        let default_size = Look::default().size;
        let size = looks.glyphs.own.size.unwrap_or(default_size);
        let (mut shape, mut named) = (Shape::default(), Shape::default());
        shape.put(&looks.para);
        named.put(&below.para);
        let (mut look, mut named_look) = (Look::default(), Look::default());
        look.put(&looks.glyphs.letters(size));
        named_look.put(&below.glyphs.letters(below.glyphs.own.size.unwrap_or(default_size)));
        let found = Rc::new(Found {
            style,
            own: shape.beyond(&named),
            letters: look.beyond(&named_look),
            size,
            left: shape.left,
            first: shape.first,
            is_natural: !looks.has_side,
        });
        self.paragraphs.insert(id, found.clone());
        found
    }

    fn named(&mut self, id: u64, name: String, base: Base, looks: &Looks, doc: &mut Document) -> StyleId {
        if let Some(style) = self.named.get(&id) {
            return *style;
        }
        let usual = usual_name(base);
        let key = base.0.text(2).and_then(|key| Some(String::from(key.split_once("-paragraphstyle-")?.1)));
        let key: String = key.unwrap_or_else(|| name.clone()).chars().filter(|c| c.is_alphanumeric()).collect();
        let taken = |key: &str, doc: &Document| key.is_empty() || doc.styles.by_key(key, StyleKind::Paragraph).is_some();
        let key = if taken(&key, doc) { format!("{key}{id}") } else { key };
        let size = looks.glyphs.own.size.unwrap_or(Look::default().size);
        let style = doc.styles.add(Style {
            key,
            name: usual.unwrap_or(name),
            kind: StyleKind::Paragraph,
            letters: looks.glyphs.letters(size),
            para: looks.para.clone(),
            shown: true,
            ..Style::default()
        });
        self.named.insert(id, style);
        style
    }

    /// Letters with a style of their own, in a paragraph whose letters have this size
    pub fn letters(&mut self, store: &Store, id: u64, size: u16, doc: &mut Document) -> Rc<Letters> {
        if let Some(letters) = self.letters.get(&(id, size)) {
            return letters.clone();
        }
        let mut glyphs = Glyphs::default();
        for (_, style) in chain(store, id) {
            if let Some(from) = style.message(11) {
                glyphs.put(from);
            }
        }
        if glyphs.has_effects {
            doc.lose(Loss::Other(String::from("Outlines and shadows of letters")));
        }
        let letters = Rc::new(glyphs.letters(size));
        self.letters.insert((id, size), letters.clone());
        letters
    }
}
