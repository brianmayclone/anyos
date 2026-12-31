// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! The text of a document. All of it is one string; tables beside it say from which
//! letter on a style, a link or an object begins. Letters count in units of UTF-16.

use crate::lists::{indent, Counter, ListStyles};
use crate::proto::Message;
use crate::store::{kind, App, Store};
use crate::styles::{Found, StyleList};
use crate::value::Signs;
use crate::{page, Error};
use alloc::{collections::BTreeMap, rc::Rc, string::String, vec, vec::Vec};
use libdocument::*;

/// Letters, objects and cells that are taken at all. A small file may name the same
/// text many times.
const MOST_LETTERS: usize = 64 << 20;
const MOST_OBJECTS: usize = 200_000;
/// A paragraph takes as much memory as many letters, a change of formatting less.
pub const PARAGRAPH: usize = 64;
const RUN: usize = 16;
const MOST_DEPTH: usize = 8;

const SECTION_BREAK: char = '\u{4}';
const PAGE_BREAK: char = '\u{5}';
const LINE: char = '\u{B}';
const COLUMN_BREAK: char = '\u{C}';
const NOTE: char = '\u{E}';

pub struct Reader<'a> {
    pub store: &'a Store,
    pub doc: Document,
    pub styles: StyleList,
    lists: ListStyles,
    pub signs: Signs,
    pub note_kind: NoteKind,
    letters: usize,
    objects: usize,
    pub depth: usize,
    /// Numbers of pictures by the names of their files
    pub files: BTreeMap<String, Option<usize>>,
}

/// From which letter on something counts, and what. `None` ends it.
struct Track {
    entries: Vec<(u64, Option<u64>)>,
    next: usize,
}

impl Track {
    fn new(table: Option<Message>) -> Track {
        let entry = |entry: Message| (entry.number(1).unwrap_or(0), entry.reference(2));
        let mut entries: Vec<_> = table.into_iter().flat_map(|table| table.messages(1)).map(entry).collect();
        entries.sort_by_key(|(at, _)| *at);
        Track { entries, next: 0 }
    }

    /// Goes on to this letter. `Some` if something else counts from here on.
    fn at(&mut self, at: u64) -> Option<Option<u64>> {
        let mut found = None;
        while let Some((_, value)) = self.entries.get(self.next).filter(|(start, _)| *start <= at) {
            found = Some(*value);
            self.next += 1;
        }
        found
    }

    fn change(&self) -> u64 {
        self.entries.get(self.next).map_or(u64::MAX, |(at, _)| *at)
    }
}

/// Two numbers for paragraphs from a letter on
fn pairs(table: Option<Message>) -> Vec<(u64, u64, u64)> {
    let number = |entry: Message, id| entry.number(id).unwrap_or(0);
    let entry = |entry| (number(entry, 1), number(entry, 2), number(entry, 3));
    let mut found: Vec<_> = table.into_iter().flat_map(|table| table.messages(1)).map(entry).collect();
    found.sort_unstable();
    found
}

fn last_at(pairs: &[(u64, u64, u64)], at: u64) -> Option<(u64, u64, u64)> {
    pairs[..pairs.partition_point(|(start, ..)| *start <= at)].last().copied()
}

/// A paragraph that is being read
#[derive(Default)]
struct Open {
    paragraph: Paragraph,
    looks: Rc<Found>,
    /// Letters that wait for their formatting
    waiting: String,
    /// A table or a text box stood in it, so that nothing is left of it when empty.
    is_cut: bool,
}

/// Formatting of the letters at a place
#[derive(Default)]
struct Now {
    letters: Option<u64>,
    link: Option<Rc<str>>,
    bookmark: Option<Rc<str>>,
    /// Pattern of a date that is always the one of today
    date: Option<String>,
    is_deleted: bool,
}

impl<'a> Reader<'a> {
    pub fn lose(&mut self, name: &str) {
        self.doc.lose(Loss::Other(String::from(name)));
    }

    /// Counts what is opened, so that no file goes round in circles.
    pub fn count_object(&mut self) -> Result<(), Error> {
        self.objects = self.objects.checked_sub(1).ok_or(Error::TooLarge)?;
        Ok(())
    }

    pub fn count_letters(&mut self, letters: usize) -> Result<(), Error> {
        self.letters = self.letters.checked_sub(letters).ok_or(Error::TooLarge)?;
        Ok(())
    }

    /// A text without formatting in a style
    pub fn plain(&mut self, text: &str, style: Option<u64>) -> Result<Vec<Block>, Error> {
        self.count_letters(text.len() + PARAGRAPH * text.matches(['\n', '\r', '\u{2029}']).count())?;
        let looks = style.map(|id| self.styles.paragraph(self.store, id, &mut self.doc)).unwrap_or_default();
        let own = Rc::new(looks.letters.clone());
        let line = |line: &str| {
            let mut paragraph = begin(&looks);
            paragraph.push(&line.replace(LINE, "\u{2028}"), Span { own: own.clone(), ..Span::default() });
            Block::Paragraph(Rc::new(paragraph))
        };
        Ok(text.split(['\n', '\r', '\u{2029}']).map(line).collect())
    }

    /// A text by its number. `style` counts where it names none itself.
    pub fn story(&mut self, id: u64, style: Option<u64>) -> Result<Vec<Block>, Error> {
        self.sections(id, style, Vec::new())
    }

    /// The same for the body, whose sections begin at these letters
    fn sections(&mut self, id: u64, style: Option<u64>, sections: Vec<(u64, Rc<Section>)>) -> Result<Vec<Block>, Error> {
        self.count_object()?;
        let Some(storage) = self.store.of_kind(id, &kind::STORAGES) else {
            self.doc.lose(Loss::Damaged);
            return Ok(Vec::new());
        };
        if self.depth == MOST_DEPTH {
            self.lose("Text boxes in text boxes");
            return Ok(Vec::new());
        }
        self.depth += 1;
        let blocks = self.storage(storage, style, sections);
        self.depth -= 1;
        blocks
    }

    fn storage(&mut self, from: Message<'a>, style: Option<u64>, sections: Vec<(u64, Rc<Section>)>) -> Result<Vec<Block>, Error> {
        let mut text = String::new();
        for (id, value) in from.fields() {
            if let (3, crate::proto::Value::Bytes(part)) = (id, value) {
                self.count_letters(part.len())?;
                text += &String::from_utf8_lossy(part);
            }
        }
        let track = |id: u32| Track::new(from.message(id));
        let [mut styles, mut list_styles, mut letters, mut smart] = [5, 7, 8, 11].map(track);
        let [mut bookmarks, mut deletions, insertions] = [15, 22, 21].map(track);
        let attachments = Track::new(from.message(9)).entries;
        let notes = Track::new(from.message(16)).entries;
        if insertions.entries.iter().chain(&deletions.entries).any(|(_, change)| change.is_some()) {
            self.doc.lose(Loss::TrackedChanges);
        }
        let (levels, starts) = (pairs(from.message(6)), pairs(from.message(14)));
        let comments = self.comments(from);
        let (mut comments, mut sections) = (comments.into_iter().peekable(), sections.into_iter().peekable());
        let (mut style, mut list_style) = (style, None);
        let mut section = sections.next().map(|(_, section)| section);
        let mut counter = Counter::default();
        let (mut open, mut now) = (Open::default(), Now::default());
        let mut blocks: Vec<Block> = Vec::new();
        let (mut at, mut change) = (0u64, 0u64);
        let (mut begins, mut on_new_page) = (true, false);
        // The end closes the last paragraph.
        for sign in text.chars().chain(core::iter::once('\n')) {
            if at >= change {
                self.count_letters(RUN)?;
                self.flush(&mut open, &mut now);
                if let Some(id) = letters.at(at) {
                    now.letters = id;
                }
                if let Some(id) = deletions.at(at) {
                    now.is_deleted = id.is_some();
                }
                let marks = [smart.at(at), bookmarks.at(at)];
                if marks.iter().any(Option::is_some) {
                    self.end_marks(&mut open, &mut now, marks[0].is_some());
                    for id in marks.into_iter().flatten().flatten() {
                        self.begin_mark(id, &mut open, &mut now);
                    }
                }
                while let Some((_, id)) = comments.next_if(|(end, _)| *end <= at) {
                    let story = self.comment(id)?;
                    if let Some(story) = story {
                        open.paragraph.push_object(Object::Note { kind: NoteKind::Comment, story }, Span::default());
                    }
                }
                if let Some(id) = styles.at(at).flatten() {
                    style = Some(id);
                }
                if let Some(id) = list_styles.at(at).flatten() {
                    list_style = Some(id);
                }
                let next_comment = comments.peek().map_or(u64::MAX, |(end, _)| *end);
                let tracks = [&styles, &list_styles, &letters, &smart, &bookmarks, &deletions];
                change = tracks.iter().map(|track| track.change()).min().unwrap_or(u64::MAX).min(next_comment);
            }
            if begins {
                begins = false;
                if let Some((_, next)) = sections.next_if(|(start, _)| *start <= at) {
                    end_section(&mut blocks, section.replace(next));
                }
                let marks = core::mem::take(&mut open.paragraph);
                self.begin(&mut open, style);
                // A comment that ends with the paragraph before belongs to this one.
                for object in marks.objects() {
                    open.paragraph.push_object(object.clone(), Span::default());
                }
                let level = last_at(&levels, at).map_or(0, |(_, level, _)| level.min(8) as u8);
                let start = last_at(&starts, at).filter(|(start, ..)| *start == at).map_or(0, |(_, first, _)| first);
                self.item(&mut open, &mut counter, list_style, level, start);
                if core::mem::take(&mut on_new_page) {
                    open.paragraph.own.page_before = Some(true);
                }
            }
            match sign {
                '\n' | '\r' | '\u{2029}' | SECTION_BREAK | PAGE_BREAK | COLUMN_BREAK => {
                    self.count_letters(PARAGRAPH)?;
                    self.flush(&mut open, &mut now);
                    if sign == COLUMN_BREAK {
                        open.paragraph.push_object(Object::ColumnBreak, Span::default());
                    }
                    on_new_page = sign == PAGE_BREAK;
                    let is_table = |block: Option<&Block>| matches!(block, Some(Block::Table(_)));
                    let is_needed = !open.is_cut || !open.paragraph.is_empty() || (blocks.is_empty() || is_table(blocks.last()));
                    let is_moved = open.paragraph.own.page_before == Some(true) && open.is_cut;
                    if is_needed && !now.is_deleted || is_moved {
                        let paragraph = core::mem::take(&mut open.paragraph);
                        blocks.push(Block::Paragraph(Rc::new(paragraph)));
                    } else if now.is_deleted {
                        // The end is gone, so the next paragraph goes on with this one.
                        at += 1;
                        continue;
                    }
                    open.paragraph = Paragraph::default();
                    open.is_cut = false;
                    begins = true;
                }
                _ if now.is_deleted => {}
                LINE => open.waiting.push(LINE_BREAK),
                NOTE | OBJECT => {
                    self.flush(&mut open, &mut now);
                    let list = if sign == NOTE { &notes } else { &attachments };
                    let found = list.binary_search_by_key(&at, |(at, _)| *at).ok().and_then(|n| list[n].1);
                    let Some(id) = found else {
                        self.doc.lose(Loss::Damaged);
                        at += 1;
                        continue;
                    };
                    let (object, parts) = self.attachment(id)?;
                    if let Some(object) = object {
                        let span = self.span(&open, &now);
                        open.paragraph.push_object(object, span);
                    }
                    if !parts.is_empty() {
                        // What stood before them stays before them.
                        if !open.paragraph.is_empty() || matches!((blocks.last(), &parts[0]), (Some(Block::Table(_)), Block::Table(_))) {
                            let looks = open.looks.clone();
                            let mut rest = begin(&looks);
                            rest.own.item = open.paragraph.own.item.map(|_| None);
                            let before = core::mem::replace(&mut open.paragraph, rest);
                            blocks.push(Block::Paragraph(Rc::new(before)));
                        }
                        blocks.extend(parts);
                        open.is_cut = true;
                    }
                }
                _ => open.waiting.push(sign),
            }
            at += sign.len_utf16() as u64;
        }
        for (_, next) in sections {
            end_section(&mut blocks, section.replace(next));
        }
        if let Some(section) = section {
            self.doc.section = section;
        }
        Ok(blocks)
    }

    fn begin(&mut self, open: &mut Open, style: Option<u64>) {
        open.looks = style.map(|id| self.styles.paragraph(self.store, id, &mut self.doc)).unwrap_or_default();
        open.paragraph = begin(&open.looks);
    }

    fn item(&mut self, open: &mut Open, counter: &mut Counter, style: Option<u64>, level: u8, start: u64) {
        let Some(id) = style else { return };
        let shape = self.lists.shape(self.store, id, open.looks.size, &mut self.doc);
        // A level without a sign is plain text.
        let has_sign = shape.and_then(|shape| self.doc.lists.shapes[shape].levels.get(usize::from(level)));
        let has_sign = has_sign.is_some_and(|level| level.kind != NumberKind::None);
        if let Some(item) = counter.next(id, shape.filter(|_| has_sign), level, start, &mut self.doc) {
            open.paragraph.own.item = Some(Some(item));
            indent(&self.doc, item, open.looks.left, open.looks.first, &mut open.paragraph.own);
        }
    }

    fn span(&mut self, open: &Open, now: &Now) -> Span {
        let mut own = open.looks.letters.clone();
        if let Some(id) = now.letters {
            own.put(&self.styles.letters(self.store, id, open.looks.size, &mut self.doc));
        }
        Span { own: Rc::new(own), link: now.link.clone(), ..Span::default() }
    }

    fn flush(&mut self, open: &mut Open, now: &mut Now) {
        if open.waiting.is_empty() {
            return;
        }
        let text = core::mem::take(&mut open.waiting);
        let span = self.span(open, now);
        match &now.date {
            Some(pattern) => {
                let field = Field { kind: FieldKind::Date(pattern.clone()), shown: text };
                open.paragraph.push_object(Object::Field(field), span);
            }
            None => open.paragraph.push(&text, span),
        }
    }

    fn begin_mark(&mut self, id: u64, open: &mut Open, now: &mut Now) {
        let Some(mark) = self.store.object(id) else { return };
        match mark.kind {
            kind::LINK => now.link = mark.message.text(2).filter(|url| !url.is_empty()).map(Rc::from),
            kind::DATE if mark.message.number(6) == Some(1) => now.date = mark.message.text(2),
            kind::BOOKMARK => {
                if let Some(name) = mark.message.text(2).filter(|name| !name.is_empty()) {
                    let name: Rc<str> = Rc::from(name);
                    open.paragraph.push_object(Object::BookmarkStart(name.clone()), Span::default());
                    now.bookmark = Some(name);
                }
            }
            kind::MERGE_FIELD => self.lose("Fields for form letters"),
            _ => {}
        }
    }

    fn end_marks(&mut self, open: &mut Open, now: &mut Now, is_field: bool) {
        if is_field {
            (now.link, now.date) = (None, None);
        }
        if let Some(name) = now.bookmark.take() {
            open.paragraph.push_object(Object::BookmarkEnd(name), Span::default());
        }
    }

    /// Comments with the letter behind the text that they are about
    fn comments(&mut self, from: Message) -> Vec<(u64, u64)> {
        let mut found = Vec::new();
        let old = Track::new(from.message(23)).entries;
        for (n, (_, id)) in old.iter().enumerate() {
            let end = old.get(n + 1).map_or(u64::MAX - 1, |(end, _)| *end);
            found.extend(id.map(|id| (end, id)));
        }
        for entry in from.message(25).into_iter().flat_map(|table| table.messages(1)) {
            if let (Some(range), Some(id)) = (entry.message(1), entry.reference(2)) {
                let end = range.number(1).unwrap_or(0).saturating_add(range.number(2).unwrap_or(0));
                found.push((end, id));
            }
        }
        if from.message(26).is_some_and(|marks| marks.messages(1).next().is_some()) {
            self.lose("Drawings by hand");
        }
        found.sort_unstable();
        // One comment may stand at several pieces of a text, the last one counts.
        let mut seen = alloc::collections::BTreeSet::new();
        let mut kept: Vec<_> = found.into_iter().rev().filter(|(_, id)| seen.insert(*id)).collect();
        kept.reverse();
        kept
    }

    /// The story of a comment by the number of its highlight
    fn comment(&mut self, id: u64) -> Result<Option<usize>, Error> {
        let id = self.store.of_kind(id, &[kind::HIGHLIGHT]).and_then(|mark| mark.reference(1));
        let Some(comment) = id.and_then(|id| self.store.object(id)).filter(|c| c.message.bytes(1).is_some_and(|t| !t.is_empty())) else {
            self.lose("Highlighted text");
            return Ok(None);
        };
        let mut story = Story { author: self.author(comment.message), ..Story::default() };
        let mut parts = vec![(None, comment.message)];
        let answers = comment.message.references(4).take(1000).filter_map(|id| self.store.object(id));
        parts.extend(answers.map(|answer| (Some(self.author(answer.message)), answer.message)));
        for (author, part) in parts {
            let text = part.text(1).unwrap_or_default();
            self.count_letters(text.len() + PARAGRAPH * text.lines().count())?;
            let text = author.map(|author| alloc::format!("{author}: {text}")).unwrap_or(text);
            story.blocks.extend(text.lines().map(Block::text));
        }
        self.doc.stories.push(story);
        Ok(Some(self.doc.stories.len() - 1))
    }

    fn author(&self, comment: Message) -> String {
        comment.reference(3).and_then(|id| self.store.object(id)?.message.text(1)).unwrap_or_default()
    }
}

fn begin(looks: &Found) -> Paragraph {
    let mut new = Paragraph::default();
    (new.style, new.own, new.mark) = (looks.style, looks.own.clone(), looks.letters.clone());
    new
}

/// Marks the last paragraph as the end of a section.
fn end_section(blocks: &mut Vec<Block>, section: Option<Rc<Section>>) {
    if !matches!(blocks.last(), Some(Block::Paragraph(last)) if last.section.is_none()) {
        blocks.push(Block::Paragraph(Rc::default()));
    }
    if let Some(Block::Paragraph(last)) = blocks.last_mut() {
        Rc::make_mut(last).section = section;
    }
}

/// Reads a Pages file.
pub fn read(bytes: Vec<u8>) -> Result<Document, Error> {
    let store = Store::open(bytes)?;
    if store.app() != Some(App::Pages) {
        return Err(Error::NotADocument);
    }
    let root = store.of_kind(1, &[kind::PAGES_DOCUMENT]).ok_or(Error::Damaged)?;
    let settings = root.reference(7).and_then(|id| store.object(id)).map(|object| object.message).unwrap_or_default();
    let mut reader = Reader {
        store: &store,
        doc: Document::default(),
        styles: StyleList::default(),
        lists: ListStyles::default(),
        signs: page::signs(root),
        note_kind: if matches!(settings.number(30), Some(1 | 2)) { NoteKind::End } else { NoteKind::Foot },
        letters: MOST_LETTERS,
        objects: MOST_OBJECTS,
        depth: 0,
        files: BTreeMap::new(),
    };
    reader.styles.read_all(&store, root.reference(2), &mut reader.doc);
    let body = root.reference(4).ok_or(Error::Damaged)?;
    let storage = store.of_kind(body, &kind::STORAGES).ok_or(Error::Damaged)?;
    let sections = reader.pages(root, settings, storage)?;
    let mut blocks = reader.sections(body, None, sections)?;
    reader.floating(root, &mut blocks)?;
    if !matches!(blocks.last(), Some(Block::Paragraph(_))) {
        blocks.push(Block::Paragraph(Rc::default()));
    }
    let mut doc = reader.doc;
    doc.body = blocks;
    doc.tab = reader.styles.tab.unwrap_or(0);
    // The larger gap counts, as between all paragraphs of the program.
    doc.gaps_collapse = true;
    if store.is_exhausted() {
        return Err(Error::TooLarge);
    }
    if store.is_damaged() {
        doc.lose(Loss::Damaged);
    }
    Ok(doc)
}
