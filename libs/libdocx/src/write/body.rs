// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! The text.

use super::{drawing, props, section, table, Notes, Out};
use crate::kept::{Mark, Place};
use alloc::{format, rc::Rc, string::String, string::ToString, vec::Vec};
use libdocument::text::{LINE_BREAK, OBJECT};
use libdocument::{Block, Field, FieldKind, Letters, NoteKind, Object, Paragraph, Shift, Span};
use libopc::xml::Writer;

pub fn blocks(out: &mut Out, xml: &mut Writer, blocks: &[Block]) {
    for (number, block) in blocks.iter().enumerate() {
        match block {
            Block::Paragraph(one) => paragraph(out, xml, one),
            Block::Table(one) => {
                table::write(out, xml, one);
                // Two tables without a paragraph between them would become one.
                if let Some(Block::Table(_)) = blocks.get(number + 1) {
                    xml.empty("w:p", &[]);
                }
            }
            Block::Kept(kept) => {
                if let Some(Mark::Xml(Place::Block, raw)) = Mark::of(kept) {
                    let part = out.part.clone();
                    out.raw(&raw, &part).iter().for_each(|element| xml.raw(element));
                }
            }
        }
    }
}

fn paragraph(out: &mut Out, xml: &mut Writer, one: &Paragraph) {
    xml.start("w:p");
    let style = out.style_key(one.style).map(String::from);
    if style.is_some() || !one.own.is_empty() || !one.mark.is_empty() || one.section.is_some() {
        xml.start("w:pPr");
        props::para_inner(xml, &one.own, style.as_deref(), &out.lists);
        props::letters(xml, &one.mark, None);
        if let Some(own) = &one.section {
            section::write(out, xml, own);
        }
        xml.end();
    }
    if let Some(head) = out.head.take() {
        xml.raw(&head);
    }
    let mut link: Option<&Rc<str>> = None;
    let mut objects = one.objects().iter();
    for (range, span) in one.runs() {
        if span.link.as_ref() != link {
            if link.take().is_some() {
                xml.end();
            }
            if let Some(address) = &span.link {
                open_link(out, xml, address);
                link = Some(address);
            }
        }
        run(out, xml, &one.text()[range], span, &mut objects);
    }
    if link.is_some() {
        xml.end();
    }
    xml.end();
}

fn open_link(out: &mut Out, xml: &mut Writer, address: &str) {
    xml.start("w:hyperlink");
    match address.strip_prefix('#') {
        Some(place) => xml.attr("w:anchor", place),
        None => {
            let id = out.link("hyperlink", address, true);
            xml.attr("r:id", &id);
        }
    }
}

/// Writes one `w:r` with this content.
fn in_run(xml: &mut Writer, format: &str, content: impl FnOnce(&mut Writer)) {
    xml.start("w:r");
    xml.raw(format);
    content(xml);
    xml.end();
}

fn run<'a>(out: &mut Out, xml: &mut Writer, text: &str, span: &Span, objects: &mut impl Iterator<Item = &'a Object>) {
    let style = out.style_key(span.style).map(String::from);
    let format = out.piece(|_, xml| props::letters(xml, &span.own, style.as_deref()));
    for piece in text.split_inclusive(OBJECT) {
        let letters = piece.strip_suffix(OBJECT);
        let words = letters.unwrap_or(piece);
        if !words.is_empty() {
            in_run(xml, &format, |xml| say(xml, words));
        }
        if letters.is_some() {
            if let Some(object) = objects.next() {
                object_in(out, xml, object, &format, span);
            }
        }
    }
}

fn say(xml: &mut Writer, words: &str) {
    let special = |c: char| matches!(c, '\t' | LINE_BREAK | '\u{AD}' | '\u{2011}');
    for piece in words.split_inclusive(special) {
        let last = piece.chars().next_back().filter(|c| special(*c));
        let plain = last.map_or(piece, |c| &piece[..piece.len() - c.len_utf8()]);
        if !plain.is_empty() {
            xml.start("w:t");
            xml.attr("xml:space", "preserve");
            xml.text(plain);
            xml.end();
        }
        match last {
            Some('\t') => xml.empty("w:tab", &[]),
            Some(LINE_BREAK) => xml.empty("w:br", &[]),
            Some('\u{AD}') => xml.empty("w:softHyphen", &[]),
            Some(_) => xml.empty("w:noBreakHyphen", &[]),
            None => {}
        }
    }
}

fn step(xml: &mut Writer, format: &str, kind: &str) {
    in_run(xml, format, |xml| xml.empty("w:fldChar", &[("w:fldCharType", kind)]));
}

fn begin_field(xml: &mut Writer, format: &str, instruction: &str) {
    step(xml, format, "begin");
    in_run(xml, format, |xml| {
        xml.start("w:instrText");
        xml.attr("xml:space", "preserve");
        xml.text(instruction);
        xml.end();
    });
    step(xml, format, "separate");
}

fn instruction(kind: &FieldKind) -> String {
    match kind {
        FieldKind::PageNumber => " PAGE ".into(),
        FieldKind::PageCount => " NUMPAGES ".into(),
        FieldKind::Date(pattern) if pattern.is_empty() => " DATE ".into(),
        FieldKind::Date(pattern) => format!(" DATE \\@ \"{}\" ", pattern.replace('"', "'")),
        FieldKind::PageOf(name) => format!(" PAGEREF {name} \\h "),
        FieldKind::TextOf(name) => format!(" REF {name} \\h "),
        FieldKind::Other(text) => text.clone(),
    }
}

fn object_in(out: &mut Out, xml: &mut Writer, object: &Object, format: &str, span: &Span) {
    match object {
        Object::Picture(picture) => drawing::picture(out, xml, picture, format),
        Object::Embedded(embedded) => drawing::embedded(out, xml, embedded, format),
        // A field of another format: its last text stays.
        Object::Field(Field { kind: FieldKind::Other(text), shown }) if text.starts_with('<') => {
            in_run(xml, format, |xml| say(xml, shown));
        }
        Object::Field(Field { kind, shown }) => {
            begin_field(xml, format, &instruction(kind));
            if !shown.is_empty() {
                in_run(xml, format, |xml| say(xml, shown));
            }
            step(xml, format, "end");
        }
        Object::PageBreak => in_run(xml, format, |xml| xml.empty("w:br", &[("w:type", "page")])),
        Object::ColumnBreak => in_run(xml, format, |xml| xml.empty("w:br", &[("w:type", "column")])),
        Object::Note { kind, story } => note(out, xml, *kind, *story, format, span),
        Object::BookmarkStart(name) => {
            if let Some(id) = out.pairs.start_bookmark(name) {
                xml.empty("w:bookmarkStart", &[("w:id", &id.to_string()), ("w:name", name)]);
            }
        }
        Object::BookmarkEnd(name) => {
            if let Some(id) = out.pairs.end_bookmark(name) {
                xml.empty("w:bookmarkEnd", &[("w:id", &id.to_string())]);
            }
        }
        Object::Kept(kept) => match Mark::of(kept) {
            Some(Mark::Xml(place, raw)) => {
                let part = out.part.clone();
                let elements = out.raw(&raw, &part);
                if place == Place::Run {
                    in_run(xml, format, |xml| elements.iter().for_each(|element| xml.raw(element)));
                } else if place == Place::Line {
                    elements.iter().for_each(|element| xml.raw(element));
                }
            }
            Some(Mark::FieldStart(instruction)) => {
                if out.pairs.next_field() {
                    begin_field(xml, format, &instruction);
                }
            }
            Some(Mark::FieldEnd) => {
                if out.pairs.next_field() {
                    step(xml, format, "end");
                }
            }
            Some(Mark::CommentStart(story)) if out.pairs.comments.contains(&story) => {
                let id = out.note_id(story).to_string();
                xml.empty("w:commentRangeStart", &[("w:id", &id)]);
            }
            Some(Mark::CommentEnd(story)) if out.pairs.comments.contains(&story) => {
                let id = out.note_id(story).to_string();
                xml.empty("w:commentRangeEnd", &[("w:id", &id)]);
            }
            _ => {}
        },
    }
}

fn note(out: &mut Out, xml: &mut Writer, kind: NoteKind, story: usize, format: &str, span: &Span) {
    let fits = match out.takes_notes {
        Notes::All => true,
        Notes::Comments => kind == NoteKind::Comment,
        Notes::None => false,
    };
    if !fits || out.doc.stories.get(story).is_none() || !out.use_note(kind, story) {
        return;
    }
    let id = out.note_id(story).to_string();
    let raised;
    // A new note gets the usual look. One of the file has the look that it had.
    let new = out.origin.is_none_or(|o| !o.notes.contains_key(&story));
    let format = if new && kind != NoteKind::Comment && span.style.is_none() && span.own.shift.is_none() {
        let own = Letters { shift: Some(Shift::Super), ..(*span.own).clone() };
        raised = out.piece(|_, xml| props::letters(xml, &own, None));
        &raised
    } else {
        format
    };
    let name = match kind {
        NoteKind::Foot => "w:footnoteReference",
        NoteKind::End => "w:endnoteReference",
        NoteKind::Comment => "w:commentReference",
    };
    in_run(xml, format, |xml| xml.empty(name, &[("w:id", &id)]));
}

/// Marks that come in pairs. After a change by the user one half may be missing,
/// and Word would call the file damaged.
#[derive(Default)]
pub struct Pairs {
    /// For each start and end of a field in the order of the text: is it whole?
    fields: Vec<bool>,
    next: usize,
    /// Comments with a start, an end and a sign in the text
    pub comments: Vec<usize>,
    /// Names with both ends, and whether each was written
    bookmarks: Vec<(Rc<str>, u32, u8)>,
}

impl Pairs {
    /// Looks through a story before it is written. `ids` counts bookmarks of the file.
    pub fn find(blocks: &[Block], ids: &mut u32) -> Pairs {
        let mut pairs = Pairs::default();
        let mut open = Vec::new();
        let (mut starts, mut ends, mut signs) = (Vec::new(), Vec::new(), Vec::new());
        let mut names: alloc::collections::BTreeMap<Rc<str>, u8> = Default::default();
        each_object(blocks, &mut |object| match object {
            Object::BookmarkStart(name) => drop(names.entry(name.clone()).or_insert(1)),
            Object::BookmarkEnd(name) => {
                if let Some(state) = names.get_mut(name) {
                    *state = 2;
                }
            }
            Object::Note { kind: NoteKind::Comment, story } => signs.push(*story),
            Object::Kept(kept) => match Mark::of(kept) {
                Some(Mark::FieldStart(_)) => {
                    open.push(pairs.fields.len());
                    pairs.fields.push(false);
                }
                Some(Mark::FieldEnd) => {
                    let start = open.pop();
                    if let Some(start) = start {
                        pairs.fields[start] = true;
                    }
                    pairs.fields.push(start.is_some());
                }
                Some(Mark::CommentStart(story)) => starts.push(story),
                Some(Mark::CommentEnd(story)) => ends.push(story),
                _ => {}
            },
            _ => {}
        });
        let once = |list: &[usize], story: &usize| list.iter().filter(|s| *s == story).count() == 1;
        starts.retain(|story| once(&ends, story) && once(&signs, story));
        starts.sort_unstable();
        let whole = starts.clone();
        starts.retain(|story| once(&whole, story));
        pairs.comments = starts;
        for (name, state) in names {
            if state == 2 {
                *ids += 1;
                pairs.bookmarks.push((name, *ids, 0));
            }
        }
        pairs
    }

    fn next_field(&mut self) -> bool {
        self.next += 1;
        self.fields.get(self.next - 1).copied().unwrap_or(false)
    }

    fn bookmark(&mut self, name: &str, from: u8) -> Option<u32> {
        let place = self.bookmarks.binary_search_by(|(known, ..)| (**known).cmp(name)).ok()?;
        let (_, id, state) = &mut self.bookmarks[place];
        (*state == from).then(|| {
            *state += 1;
            *id
        })
    }

    fn start_bookmark(&mut self, name: &str) -> Option<u32> {
        self.bookmark(name, 0)
    }

    fn end_bookmark(&mut self, name: &str) -> Option<u32> {
        self.bookmark(name, 1)
    }
}

pub fn each_object<'a>(blocks: &'a [Block], each: &mut impl FnMut(&'a Object)) {
    for block in blocks {
        match block {
            Block::Paragraph(one) => one.objects().iter().for_each(&mut *each),
            Block::Table(table) => table.rows.iter().flat_map(|row| &row.cells).for_each(|cell| each_object(&cell.blocks, each)),
            Block::Kept(_) => {}
        }
    }
}
