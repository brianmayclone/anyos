// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! The text: paragraphs, their runs and what stands between them.

use crate::bytes::{changes, from_units, u16_at, u32_at, u8_at};
use crate::drawing::{self, Drawings, Found};
use crate::file::{names, part, File, Format};
use crate::letters::{self, Fonts};
use crate::lists::{self, Uses};
use crate::para;
use crate::styles::Sheet;
use crate::table::Builder;
use crate::{about, section, Error};
use alloc::{collections::BTreeMap, format, rc::Rc, string::String, vec, vec::Vec};
use core::ops::Range;
use libdocument::length::twips;
use libdocument::text::LINE_BREAK;
use libdocument::{Block, Document, Letters, Loss, NoteKind, Object, Para, Paragraph, Picture, Section, Span, Story, StyleId, StyleKind};
use libdocx::office::{Fields, Step};
use libole::Container;

const CELL: u16 = 7;
const PAGE: u16 = 12;
const END: u16 = 13;

/// Something at a place of the text that is no letter
enum Event {
    Object(Object),
    /// The letters that it covers, and whether it has a mark of its own
    Note(NoteKind, Range<u32>, String, bool),
}

/// Formatting of letters with that of the piece
#[derive(Default)]
struct Run {
    own: Rc<Letters>,
    marks: letters::Marks,
}

#[derive(Default)]
struct Shape {
    style: Option<StyleId>,
    own: Para,
    marks: para::Marks,
    /// Changes of the row that ends here
    row: Vec<u8>,
}

/// Formats by where they stand, letters also by the style of their paragraph
type Formats<K, T> = BTreeMap<K, Rc<T>>;

struct Reader<'a> {
    file: &'a File,
    fonts: Fonts,
    sheet: Sheet,
    lists: Uses,
    drawings: Drawings<'a>,
    doc: Document,
    /// In the order of their places
    events: Vec<(u32, Option<Event>)>,
    /// Marks at a place without a paragraph
    waiting: Vec<Object>,
    fields: Fields,
    runs: Formats<((usize, usize), Option<StyleId>), Run>,
    shapes: Formats<(usize, usize), Shape>,
    /// Numbers of letters after which a section ends
    ends: BTreeMap<u32, usize>,
    sections: Vec<(u32, Section)>,
    /// Anchors of drawings by their place
    anchors: BTreeMap<u32, &'a [u8]>,
    /// Text boxes by the number of their shape
    boxes: BTreeMap<u32, Range<u32>>,
    /// Pictures by their place, `None` for those that are not shown
    pictures: BTreeMap<u32, Option<Rc<Picture>>>,
    /// Notes and boxes that are open
    depth: usize,
    /// Bytes that long formats and pictures may still take, against files that name
    /// the same place again and again
    budget: usize,
}

/// A note in a text box in a note is as deep as a real text gets.
const MOST_DEPTH: usize = 4;

pub fn read(bytes: &[u8]) -> Result<Document, Error> {
    let container = Container::open(bytes.to_vec())?;
    let file = File::open(&container)?;
    let settings = file.part(part::SETTINGS);
    let mut doc = Document {
        even_differs: u8_at(settings, 0).unwrap_or(0) & 1 != 0,
        tab: twips(u16_at(settings, 10).unwrap_or(720).into()),
        about: container.read("\u{5}SummaryInformation").map(|bytes| about::read(&bytes)).unwrap_or_default(),
        // Word 97 adds the gaps between paragraphs, later ones only if this is set.
        gaps_collapse: u32_at(settings, 512).is_some_and(|flags| flags & 4 == 0),
        ..Default::default()
    };
    if container.has("Macros/VBA/dir") {
        doc.lose(Loss::Macros);
    }
    let fonts = Fonts::read(file.part(part::FONTS));
    let sheet = Sheet::read(file.part(part::STYLES), &fonts, &mut doc.styles);
    let lists = lists::read(&file, &fonts, &mut doc.lists);
    sheet.set_items(&mut doc.styles, |marks| lists.item(marks, marks).flatten());
    let sections = section::read(&file);
    let budget = 4 * (file.main.len() + file.data.len()) + (64 << 20);
    let mut reader = Reader {
        file: &file, fonts, sheet, lists, doc, sections, budget,
        drawings: Drawings::read(&file),
        events: Vec::new(), waiting: Vec::new(), fields: Fields::default(), runs: BTreeMap::new(), shapes: BTreeMap::new(),
        ends: BTreeMap::new(), anchors: BTreeMap::new(), boxes: BTreeMap::new(), pictures: BTreeMap::new(), depth: 0,
    };
    reader.doc.ground = reader.drawings.ground;
    reader.all();
    Ok(reader.doc)
}

impl<'a> Reader<'a> {
    fn all(&mut self) {
        let main = self.file.story(0);
        self.headers();
        self.drop_empty(main.start);
        for (n, (end, _)) in self.sections.iter().enumerate() {
            if n + 1 < self.sections.len() {
                self.ends.insert(*end, n);
            }
        }
        self.notes(NoteKind::Foot, part::FOOTNOTE_REFS, 2, part::FOOTNOTES, 1);
        self.notes(NoteKind::End, part::ENDNOTE_REFS, 2, part::ENDNOTES, 5);
        self.notes(NoteKind::Comment, part::COMMENT_REFS, 30, part::COMMENTS, 4);
        self.bookmarks();
        self.events.sort_by_key(|(at, _)| *at);
        self.shapes_of(part::SHAPES, main.start, part::BOXES, 6);
        let mut body = self.story(main);
        // Boxes in groups have no place of their own in the text.
        for range in core::mem::take(&mut self.boxes).into_values() {
            let blocks = self.box_text(range);
            body.extend(blocks);
        }
        if let (Some(Block::Paragraph(last)), false) = (body.last_mut(), self.waiting.is_empty()) {
            let last = Rc::make_mut(last);
            self.waiting.drain(..).for_each(|object| last.push_object(object, Span::default()));
        }
        self.doc.body = body;
        self.doc.section = Rc::new(self.sections.pop().map(|(_, section)| section).unwrap_or_default());
        if self.file.sizes[3] > 0 {
            self.doc.lose(Loss::Macros);
        }
    }

    /// The ranges in a part of the text that a table names, each after the one before.
    fn ranges(&self, places: &[u32], story: usize) -> Vec<Range<u32>> {
        let whole = self.file.story(story);
        let mut last = whole.start;
        let mut place = |at: &u32| {
            last = whole.start.saturating_add(*at).clamp(last, whole.end.max(last));
            last
        };
        let places: Vec<u32> = places.iter().map(&mut place).collect();
        places.windows(2).map(|pair| pair[0]..pair[1]).collect()
    }

    fn notes(&mut self, kind: NoteKind, refs: usize, size: usize, texts: usize, story: usize) {
        let refs = self.file.places(refs, size);
        let ranges = self.ranges(&self.file.places(texts, 0).at, story);
        let authors = if kind == NoteKind::Comment { self.authors() } else { vec![] };
        for (n, data) in refs.data.iter().enumerate() {
            let Some(range) = ranges.get(n) else {
                self.doc.lose(Loss::Notes);
                break;
            };
            let author = u16_at(data, 20).and_then(|number| authors.get(usize::from(number))).cloned().unwrap_or_default();
            let own = kind != NoteKind::Comment && u16_at(data, 0) == Some(0);
            self.events.push((refs.at[n], Some(Event::Note(kind, range.clone(), author, own))));
        }
    }

    fn authors(&self) -> Vec<String> {
        let bytes = self.file.part(part::AUTHORS);
        let (mut at, mut all) = (0, Vec::new());
        while let Some((name, end)) = crate::bytes::string(bytes, at) {
            all.push(from_units(&name));
            at = end;
        }
        all
    }

    fn bookmarks(&mut self) {
        let names = names(self.file.part(part::BOOKMARK_NAMES));
        let (starts, ends) = (self.file.places(part::BOOKMARK_STARTS, 4), self.file.places(part::BOOKMARK_ENDS, 0));
        for (n, name) in names.iter().enumerate() {
            let name: Rc<str> = from_units(name).into();
            let (Some(start), Some(data)) = (starts.at.get(n), starts.data.get(n)) else { break };
            let Some(end) = u16_at(data, 0).and_then(|n| ends.at.get(usize::from(n))) else { continue };
            if &*name != "_GoBack" && end >= start {
                self.events.push((*start, Some(Event::Object(Object::BookmarkStart(name.clone())))));
                self.events.push((*end, Some(Event::Object(Object::BookmarkEnd(name)))));
            }
        }
    }

    fn shapes_of(&mut self, anchors: usize, start: u32, boxes: usize, story: usize) {
        let places = self.file.places(anchors, 26);
        self.anchors = places.data.iter().zip(&places.at).map(|(data, at)| (start.saturating_add(*at), *data)).collect();
        let places = self.file.places(boxes, 22);
        let ranges = self.ranges(&places.at, story);
        let shape = |(data, range): (&&[u8], Range<u32>)| Some((u32_at(data, 14).filter(|id| *id != 0)?, range));
        self.boxes = places.data.iter().zip(ranges).filter_map(shape).collect();
    }

    fn headers(&mut self) {
        let ranges = self.ranges(&self.file.places(part::HEADERS, 0).at, 2);
        self.shapes_of(part::HEADER_SHAPES, self.file.story(2).start, part::HEADER_BOXES, 7);
        for number in 0..self.sections.len() {
            let mut found = [None; 6];
            for (n, found) in found.iter_mut().enumerate() {
                let Some(mut range) = ranges.get(6 + 6 * number + n).cloned().filter(|range| !range.is_empty()) else { continue };
                // The last end of a paragraph only guards the text.
                if self.file.units(range.clone()).ends_with(&[END, END]) {
                    range.end -= 1;
                }
                let blocks = self.story(range);
                self.doc.stories.push(Story { blocks, ..Default::default() });
                *found = Some(self.doc.stories.len() - 1);
            }
            let section = &mut self.sections[number].1;
            let [even_head, head, even_foot, foot, first_head, first_foot] = found;
            (section.headers.even, section.headers.usual, section.headers.first) = (even_head, head, first_head);
            (section.footers.even, section.footers.usual, section.footers.first) = (even_foot, foot, first_foot);
        }
        if self.boxes.values().any(|range| self.file.units(range.clone()).iter().any(|unit| *unit > 32)) {
            self.doc.lose(Loss::Other("Text in shapes of headers".into()));
        }
    }

    /// Takes away sections without text. The next one shows their headers.
    fn drop_empty(&mut self, mut start: u32) {
        let mut before: Option<Section> = None;
        let count = self.sections.len();
        for (n, (end, mut section)) in core::mem::take(&mut self.sections).into_iter().enumerate() {
            if let Some(before) = before.take() {
                for (own, other) in [(&mut section.headers, before.headers), (&mut section.footers, before.footers)] {
                    own.usual = own.usual.or(other.usual);
                    own.first = own.first.or(other.first);
                    own.even = own.even.or(other.even);
                }
            }
            if end <= start && n + 1 < count {
                before = Some(section);
            } else {
                start = end;
                self.sections.push((end, section));
            }
        }
    }

    /// Formatting of the paragraph that ends with this letter
    fn shape(&mut self, end: u32) -> Rc<Shape> {
        let format = self.file.paragraph(end);
        if let Some(shape) = self.shapes.get(&format.key) {
            return shape.clone();
        }
        let number = u16_at(format.own, 0).unwrap_or(0).into();
        let is_paragraph = |id: &StyleId| self.doc.styles.get(*id).is_some_and(|style| style.kind == StyleKind::Paragraph);
        let style = self.sheet.id(number).filter(is_paragraph);
        let mut shape = Shape { style, ..Default::default() };
        let mut own = format.own.get(2..).unwrap_or(&[]);
        // A long list stands in the data stream.
        if let Some(at) = changes(own).find(|change| matches!(change.code, 0x6645 | 0x6646)).map(|change| change.long() as usize) {
            let list = u16_at(&self.file.data, at).and_then(|size| self.file.data.get(at + 2..at + 2 + usize::from(size)));
            match list.filter(|list| list.len() <= self.budget) {
                Some(list) => {
                    self.budget -= list.len();
                    own = list;
                }
                None => self.doc.lose(Loss::Damaged),
            }
        }
        let tabs = self.doc.styles.shape(style).tabs;
        para::put(&mut shape.own, &mut shape.marks, own, &tabs);
        let tabs = shape.own.tabs.clone().unwrap_or(tabs);
        para::put(&mut shape.own, &mut shape.marks, format.piece, &tabs);
        shape.own.item = self.lists.item(&shape.marks, &self.sheet.marks(number));
        if shape.marks.row_end || shape.marks.inner_row_end {
            shape.row = own.to_vec();
        }
        let shape = Rc::new(shape);
        self.shapes.insert(format.key, shape.clone());
        shape
    }

    fn run(&mut self, format: Format, style: Option<StyleId>) -> Rc<Run> {
        if let Some(run) = self.runs.get(&(format.key, style)) {
            return run.clone();
        }
        let mut below = self.doc.styles.look(style);
        let named = changes(format.own).chain(changes(format.piece)).filter(|change| change.code == 0x4A30).last();
        self.doc.styles.over(&mut below, named.and_then(|change| self.sheet.id(change.word().into())));
        let (mut own, mut marks) = (Letters::default(), letters::Marks::default());
        for list in [format.own, format.piece] {
            letters::put(&mut own, &mut marks, list, &below, &self.fonts);
        }
        let run = Rc::new(Run { own: Rc::new(own), marks });
        self.runs.insert((format.key, style), run.clone());
        run
    }

    /// The number after the last letter of the paragraph
    fn end(&self, range: Range<u32>) -> u32 {
        let units = self.file.units(range.clone());
        let next = |(n, unit): (usize, &u16)| {
            let after = range.start + n as u32 + 1;
            (matches!(*unit, END | CELL) || *unit == PAGE && self.ends.contains_key(&after)).then_some(after)
        };
        units.iter().enumerate().find_map(next).unwrap_or(range.start + units.len().max(1) as u32)
    }

    fn story(&mut self, range: Range<u32>) -> Vec<Block> {
        if self.depth == MOST_DEPTH {
            self.doc.lose(Loss::Other("Notes and text boxes deep inside of others".into()));
            return vec![Block::Paragraph(Rc::default())];
        }
        self.depth += 1;
        let outside = core::mem::take(&mut self.fields);
        let mut tables = Builder::default();
        let end = range.end.min(self.file.text.len() as u32);
        let mut at = range.start;
        while at < end {
            let next = self.end(at..end);
            let shape = self.shape(next - 1);
            let last = self.file.units(next - 1..next).first().copied().unwrap_or(0);
            let depth = shape.marks.depth.unwrap_or(shape.marks.in_table.into()).max(shape.marks.in_table.into()) as usize;
            if tables.depth(depth) {
                self.doc.lose(Loss::DeepTables);
            }
            let fits = depth <= libdocument::DEEPEST_TABLE;
            let row = if depth > 1 { shape.marks.inner_row_end } else { last == CELL && shape.marks.row_end };
            if row && depth > 0 {
                if fits {
                    tables.end_row(&shape.row);
                }
            } else {
                let (paragraph, boxes) = self.paragraph(at..next, &shape);
                tables.push(Block::Paragraph(Rc::new(paragraph)));
                boxes.into_iter().for_each(|block| tables.push(block));
                if fits && if depth > 1 { shape.marks.inner_cell_end } else { last == CELL } {
                    tables.end_cell();
                }
            }
            at = next;
        }
        self.fields = outside;
        self.depth -= 1;
        tables.finish()
    }

    fn box_text(&mut self, range: Range<u32>) -> Vec<Block> {
        if self.file.units(range.clone()).iter().all(|unit| *unit <= 32) {
            return vec![];
        }
        self.doc.lose(Loss::Other("Text boxes, their text stands between the paragraphs".into()));
        self.story(range)
    }

    /// The paragraph, and the text of boxes that stand at it
    fn paragraph(&mut self, range: Range<u32>, shape: &Shape) -> (Paragraph, Vec<Block>) {
        let mut line = Line::default();
        for object in core::mem::take(&mut self.waiting) {
            line.out.push_object(object, Span::default());
        }
        let last = range.end - 1;
        let has_end = matches!(self.file.units(last..range.end), [END | CELL]) || self.ends.contains_key(&range.end);
        let stop = if has_end { last } else { range.end };
        let mut at = range.start;
        while at < stop {
            let (format, end) = self.file.letter(at);
            line.run = self.run(format, shape.style);
            self.events_at(at, &mut line);
            let next = self.events.partition_point(|(place, _)| *place <= at);
            let next = self.events.get(next).map_or(u32::MAX, |(place, _)| *place);
            let end = end.min(stop).min(next);
            self.letters(at..end, &mut line);
            at = end;
        }
        let run = self.run(self.file.letter(last).0, shape.style);
        if has_end {
            line.run = run.clone();
            self.events_at(last, &mut line);
        }
        if run.marks.deleted || run.marks.inserted {
            self.doc.lose(Loss::TrackedChanges);
        }
        let span = self.span(&line);
        for field in self.fields.end_line() {
            line.out.push_object(Object::Field(field), span.clone());
        }
        (line.out.style, line.out.own, line.out.mark) = (shape.style, shape.own.clone(), (*run.own).clone());
        line.out.section = self.ends.get(&range.end).map(|n| Rc::new(self.sections[*n].1.clone()));
        (line.out, line.boxes)
    }

    fn events_at(&mut self, at: u32, line: &mut Line) {
        let first = self.events.partition_point(|(place, _)| *place < at);
        let mut number = first;
        while self.events.get(number).is_some_and(|(place, _)| *place == at) {
            match self.events[number].1.take() {
                Some(Event::Object(object)) => line.out.push_object(object, Span::default()),
                Some(Event::Note(kind, range, author, own)) => {
                    if own {
                        self.doc.lose(Loss::Other("Own marks of notes".into()));
                    }
                    let blocks = self.story(range);
                    self.doc.stories.push(Story { blocks, author, ..Default::default() });
                    let story = self.doc.stories.len() - 1;
                    self.put(line, Object::Note { kind, story });
                }
                None => {}
            }
            number += 1;
        }
    }

    fn span(&self, line: &Line) -> Span {
        // The first style for letters only says that there is none.
        let style = line.run.marks.style.filter(|number| *number != 10).and_then(|number| self.sheet.id(number.into()));
        let style = style.filter(|id| self.doc.styles.get(*id).is_some_and(|style| style.kind == StyleKind::Letters));
        Span { end: 0, style, own: line.run.own.clone(), link: self.fields.link() }
    }

    fn put(&mut self, line: &mut Line, object: Object) {
        if self.fields.takes_text() {
            self.doc.lose(Loss::Other("Pictures in fields".into()));
            return;
        }
        let span = self.span(line);
        line.out.push_object(object, span);
    }

    fn say(&mut self, line: &mut Line, text: &mut String) {
        if !text.is_empty() && !self.fields.take(text) {
            let span = self.span(line);
            line.out.push(text, span);
        }
        text.clear();
    }

    fn step(&mut self, line: &mut Line, step: Step) {
        let span = self.span(line);
        let (objects, lost) = self.fields.step(step);
        objects.into_iter().for_each(|object| line.out.push_object(object, span.clone()));
        if lost {
            self.doc.lose(Loss::Other("Fields inside of fields".into()));
        }
    }

    fn letters(&mut self, range: Range<u32>, line: &mut Line) {
        let marks = line.run.marks.clone();
        if marks.deleted || marks.inserted {
            self.doc.lose(Loss::TrackedChanges);
        }
        if marks.deleted {
            return;
        }
        let symbols = line.run.own.font.clone().filter(|font| matches!(&**font, "Symbol" | "Wingdings"));
        let plain = |letter: char| symbols.as_deref().and_then(|font| libdocx::office::symbol(font, letter)).unwrap_or(letter);
        let units = self.file.units(range.clone());
        let mut text = String::new();
        let mut at = range.start;
        for letter in char::decode_utf16(units.iter().copied()).map(|c| c.unwrap_or('\u{FFFD}')) {
            let code = letter as u32;
            match code {
                0x13..=0x15 => {
                    self.say(line, &mut text);
                    let instruction = self.fields.instruction().map(str::trim_start).unwrap_or("");
                    let is_shape = instruction.split_whitespace().next() == Some("SHAPE");
                    if instruction.starts_with("FORM") {
                        self.doc.lose(Loss::Forms);
                    }
                    if matches!(code, 0x14 | 0x15) && ["EMBED ", "LINK ", "CONTROL "].iter().any(|word| instruction.starts_with(word)) {
                        // The picture of it stays.
                        self.fields.show_only();
                        self.doc.lose(Loss::Other("Embedded objects".into()));
                        if code == 0x14 {
                            continue;
                        }
                    }
                    if code == 0x14 && is_shape {
                        self.fields.show_only();
                        line.frame = Frame::Open;
                        continue;
                    }
                    if code == 0x15 {
                        line.frame = Frame::None;
                    }
                    self.step(line, [Step::Begin, Step::Separate, Step::End].into_iter().nth(code as usize - 0x13).unwrap_or(Step::End));
                }
                0x01 if marks.special => {
                    self.say(line, &mut text);
                    if line.frame == Frame::Shown {
                        line.frame = Frame::Open;
                    } else {
                        self.picture_in_line(line, &marks);
                    }
                }
                0x08 if marks.special => {
                    self.say(line, &mut text);
                    self.drawing(line, at);
                }
                0x28 if marks.special && marks.symbol.is_some() => {
                    let (font, letter) = marks.symbol.unwrap_or_default();
                    let font = self.fonts.name(font).unwrap_or_default();
                    match char::from_u32(letter.into()).and_then(|letter| libdocx::office::symbol(&font, letter)) {
                        Some(letter) => text.push(letter),
                        None => {
                            text.push('\u{FFFD}');
                            self.doc.lose(Loss::Other(format!("Symbols of the font {font}")));
                        }
                    }
                }
                0x09 => text.push('\t'),
                0x0B => text.push(LINE_BREAK),
                0x0C | 0x0E => {
                    self.say(line, &mut text);
                    self.put(line, if code == 0x0C { Object::PageBreak } else { Object::ColumnBreak });
                }
                0x1E => text.push('\u{2011}'),
                0x1F => text.push('\u{AD}'),
                // Marks of notes, and what has no meaning
                0..=0x1F => {}
                _ if self.fields.wants_instruction() => {
                    self.step(line, Step::Instruction(letter.encode_utf8(&mut [0; 4])));
                }
                _ => text.push(plain(letter)),
            }
            at += letter.len_utf16() as u32;
        }
        self.say(line, &mut text);
    }

    fn picture_in_line(&mut self, line: &mut Line, marks: &letters::Marks) {
        let Some(at) = marks.picture else { return };
        // Fields of forms and links have data of another kind here.
        if self.file.data.is_empty() || self.fields.wants_instruction() {
            return;
        }
        if !self.pictures.contains_key(&at) {
            let Some(found) = drawing::in_line(&self.file.data, at, &mut self.budget) else {
                self.doc.lose(Loss::Shapes);
                return;
            };
            self.add_picture(found, at);
        }
        self.picture(line, at);
    }

    fn drawing(&mut self, line: &mut Line, at: u32) {
        let Some(anchor) = self.anchors.get(&at).copied() else {
            self.doc.lose(Loss::Shapes);
            return;
        };
        let id = u32_at(anchor, 0).unwrap_or(0);
        // The number tells apart these pictures and those of the data stream.
        let key = id | 1 << 31;
        if self.pictures.contains_key(&key) {
            return self.picture(line, key);
        }
        match self.drawings.at(anchor) {
            Some(mut found) => {
                if line.frame != Frame::None {
                    found.picture.float = None;
                }
                self.add_picture(found, key);
                self.picture(line, key);
            }
            None => {
                self.doc.lose(Loss::Shapes);
                if let Some(range) = self.boxes.remove(&id) {
                    let blocks = self.box_text(range);
                    line.boxes.extend(blocks);
                }
            }
        }
    }

    fn add_picture(&mut self, found: Found, key: u32) {
        let Found { mut picture, media } = found;
        let media = media.unpack(&mut self.budget);
        let picture = media.map(|(kind, data)| {
            picture.media = self.doc.add_media(&kind, data);
            Rc::new(picture)
        });
        self.pictures.insert(key, picture);
    }

    fn picture(&mut self, line: &mut Line, key: u32) {
        match self.pictures.get(&key).cloned().flatten() {
            Some(picture) => {
                if line.frame != Frame::None && picture.float.is_none() {
                    line.frame = Frame::Shown;
                }
                self.put(line, Object::Picture(picture));
            }
            None => self.doc.lose(Loss::Other("Pictures that are not in the file".into())),
        }
    }
}

/// The value of a `SHAPE` field: a drawing that stands in the line like a letter. Its
/// anchor comes first, then an empty picture that only keeps the room for it.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Frame {
    #[default]
    None,
    Open,
    /// The picture is there, what keeps the room is to come.
    Shown,
}

/// The paragraph that is being read
#[derive(Default)]
struct Line {
    frame: Frame,
    out: Paragraph,
    run: Rc<Run>,
    boxes: Vec<Block>,
}
