// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Reading: from the parts of the package to one document.

mod body;
pub(crate) mod drawing;
pub(crate) mod fields;
pub(crate) mod letters;
mod numbering;
mod section;
mod styles;
pub(crate) mod table;
mod table_style;

pub(crate) use drawing::signature;

use crate::kept::{capture, Mark, Raw};
use crate::origin::{kind_number, note_number, Known, Origin, StyleMap};
use crate::value::{self, attr_number, attr_twips, on};
use crate::{Error, NAMES};
use alloc::{collections::BTreeMap, rc::Rc, string::String, vec::Vec};
use libdocument::{Block, Document, Letters, List, ListShape, Loss, NoteKind, Object, Para, Story, Style, StyleId, StyleKind};
use libopc::xml::{decode, Reader, Tag};
use libopc::{Limits, Package, Relationship};

/// All that is known while a file is read
pub(crate) struct State<'p> {
    package: &'p Package,
    doc: Document,
    /// Relationships of the part that is being read
    links: BTreeMap<String, Relationship>,
    theme: styles::Theme,
    styles: StyleMap,
    table_looks: BTreeMap<u32, table_style::TableLook>,
    /// Lists by their id
    numbers: BTreeMap<i64, usize>,
    /// The level of a list that belongs to a style
    style_levels: BTreeMap<(usize, String), u8>,
    /// Headers and footers by the name of their part
    margins: BTreeMap<String, usize>,
    /// Footnotes, endnotes and comments by their id
    notes: [BTreeMap<i64, usize>; 3],
    bookmarks: BTreeMap<i64, Rc<str>>,
    media: BTreeMap<String, usize>,
    fields: fields::Fields,
    /// Marks between two paragraphs, for the next one
    waiting: Vec<Object>,
    /// Tables around the place that is being read
    tables: usize,

    // For the origin
    defaults: String,
    latent: String,
    known_defaults: Option<Known<(Letters, Para)>>,
    known_styles: BTreeMap<(u8, String), Known<Style>>,
    known_shapes: Vec<(Known<ListShape>, i64)>,
    known_lists: Vec<(Known<List>, i64)>,
    bullets: Raw,
    lines: [String; 3],
    about: Raw,
}

impl State<'_> {
    fn lose(&mut self, what: Loss) {
        self.doc.lose(what);
    }

    fn lose_named(&mut self, what: &str) {
        if !self.doc.losses.iter().any(|known| matches!(known, Loss::Other(name) if name == what)) {
            self.doc.lose(Loss::Other(what.into()));
        }
    }

    fn style(&self, kind: StyleKind, key: &str) -> Option<StyleId> {
        self.styles.get(&(kind_number(kind), key.into())).copied()
    }

    fn note(&self, kind: NoteKind, id: i64) -> Option<usize> {
        self.notes[note_number(kind)].get(&id).copied()
    }

    /// The object for the start or end of a bookmark or a comment.
    fn mark(&mut self, tag: &Tag) -> Option<Object> {
        let id = attr_number(tag, "id")?;
        match tag.key().1 {
            "bookmarkStart" => {
                let name: Rc<str> = Rc::from(tag.attr("w", "name")?);
                self.bookmarks.insert(id, name.clone());
                Some(Object::BookmarkStart(name))
            }
            "bookmarkEnd" => self.bookmarks.remove(&id).map(Object::BookmarkEnd),
            "commentRangeStart" => Some(Object::Kept(Mark::CommentStart(self.note(NoteKind::Comment, id)?).keep(""))),
            "commentRangeEnd" => Some(Object::Kept(Mark::CommentEnd(self.note(NoteKind::Comment, id)?).keep(""))),
            _ => None,
        }
    }

    fn waiting_mark(&mut self, tag: &Tag) {
        let mark = self.mark(tag);
        self.waiting.extend(mark);
    }

    /// The number of a picture, which is read only once.
    fn media(&mut self, part: &str) -> Result<Option<usize>, Error> {
        if let Some(number) = self.media.get(part) {
            return Ok(Some(*number));
        }
        let data = match self.package.read(part) {
            Ok(data) => data,
            Err(libopc::Error::Missing) => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        let kind = drawing::kind(part, &data);
        let number = self.doc.media.len();
        self.doc.media.push(libdocument::Media { kind, data: Rc::new(data) });
        self.media.insert(part.into(), number);
        Ok(Some(number))
    }

    /// Makes `part` the one that is being read. Gives its content.
    fn enter(&mut self, part: &str) -> Result<Vec<u8>, Error> {
        self.links = self.package.relationships(part)?.into_iter().map(|link| (link.id.clone(), link)).collect();
        Ok(self.package.read(part)?)
    }

    fn story(&mut self, blocks: Vec<Block>, author: &str, date: &str) -> usize {
        self.doc.stories.push(Story { blocks, author: author.into(), date: date.into() });
        self.doc.stories.len() - 1
    }

    /// Footnotes, endnotes or comments
    fn read_notes(&mut self, part: &str, kind: NoteKind) -> Result<(), Error> {
        let bytes = self.enter(part)?;
        let text = decode(&bytes)?;
        let mut reader = Reader::new(&text, NAMES);
        reader.root()?;
        reader.children(|reader, tag| {
            let Some(id) = attr_number(&tag, "id") else { return Ok(()) };
            // The line above the notes is one of them in the file.
            if matches!(tag.attr("w", "type"), Some(name) if name != "normal") {
                self.lines[note_number(kind)] += &capture(reader)?;
                return Ok(());
            }
            let blocks = body::story(reader, self)?;
            let story = self.story(blocks, tag.attr("w", "author").unwrap_or(""), tag.attr("w", "date").unwrap_or(""));
            self.notes[note_number(kind)].insert(id, story);
            Ok(())
        })
    }

    fn read_settings(&mut self, bytes: &[u8]) -> Result<(), Error> {
        let text = decode(bytes)?;
        let mut reader = Reader::new(&text, NAMES);
        reader.root()?;
        reader.children(|reader, tag| {
            match tag.key() {
                ("w", "compat") => reader.children(|_, tag| {
                    if tag.key() == ("w", "doNotUseHTMLParagraphAutoSpacing") {
                        self.doc.gaps_collapse = !on(&tag);
                    }
                    Ok::<(), Error>(())
                })?,
                ("w", "evenAndOddHeaders") => self.doc.even_differs = on(&tag),
                ("w", "defaultTabStop") => self.doc.tab = attr_twips(&tag, "val").unwrap_or(0).max(0),
                _ => {}
            }
            Ok(())
        })
    }

    fn read_about(&mut self, bytes: &[u8]) -> Result<(), Error> {
        let text = decode(bytes)?;
        let mut reader = Reader::new(&text, NAMES);
        reader.root()?;
        let about = &mut self.doc.about;
        reader.children(|reader, tag| {
            let place = match tag.key() {
                ("dc", "title") => &mut about.title,
                ("dc", "subject") => &mut about.subject,
                ("dc", "creator") => &mut about.author,
                ("cp", "keywords") => &mut about.keywords,
                ("dc", "description") => &mut about.comment,
                ("dcterms", "created") => &mut about.created,
                ("dcterms", "modified") => &mut about.changed,
                _ => {
                    self.about.add(Raw::capture(reader, &BTreeMap::new())?);
                    return Ok(());
                }
            };
            *place = reader.text()?;
            Ok(())
        })
    }
}

/// Reads a DOCX, DOCM, DOTX or DOTM file.
pub fn read(bytes: &[u8]) -> Result<(Document, Origin), Error> {
    let package = Package::open(bytes.to_vec(), &Limits::default())?;
    let main = package.related("", "officeDocument")?.ok_or(Error::NotADocument)?;
    if !package.content_type(&main).is_some_and(|kind| kind.contains("wordprocessingml") || kind.contains("ms-word")) {
        return Err(Error::NotADocument);
    }
    let mut state = State {
        package: &package,
        // As HTML does it, unless the settings say otherwise.
        doc: Document { gaps_collapse: true, ..Default::default() },
        links: BTreeMap::new(),
        theme: Default::default(),
        styles: BTreeMap::new(),
        table_looks: BTreeMap::new(),
        numbers: BTreeMap::new(),
        style_levels: BTreeMap::new(),
        margins: BTreeMap::new(),
        notes: Default::default(),
        bookmarks: BTreeMap::new(),
        media: BTreeMap::new(),
        fields: Default::default(),
        waiting: Vec::new(),
        tables: 0,
        defaults: String::new(),
        latent: String::new(),
        known_defaults: None,
        known_styles: BTreeMap::new(),
        known_shapes: Vec::new(),
        known_lists: Vec::new(),
        bullets: Raw::default(),
        lines: Default::default(),
        about: Raw::default(),
    };
    let links = package.relationships(&main)?;
    let part = |kind: &str| links.iter().find(|link| link.kind == kind && !link.external && package.has(&link.target));
    let content = |kind: &str| part(kind).map(|link| package.read(&link.target)).transpose();

    if let Some(bytes) = content("theme")? {
        // Only fonts come from it.
        state.theme = styles::Theme::read(&bytes).unwrap_or_default();
    }
    let sources = content("styles")?.map(|bytes| styles::collect(&bytes, &mut state)).transpose()?.unwrap_or_default();
    if let Some(link) = part("numbering") {
        let bytes = state.enter(&link.target)?;
        numbering::read(&bytes, &sources, &mut state)?;
    }
    styles::read(sources, &mut state)?;
    if let Some(bytes) = content("settings")? {
        state.read_settings(&bytes)?;
    }
    if content("commentsExtended")?.is_some_and(|bytes| decode(&bytes).is_ok_and(|text| text.contains("paraIdParent"))) {
        state.lose_named("Answers to comments");
    }
    // Comments first: others may refer to them.
    for (kind, name) in [(NoteKind::Comment, "comments"), (NoteKind::Foot, "footnotes"), (NoteKind::End, "endnotes")] {
        if let Some(link) = part(name) {
            state.read_notes(&link.target, kind)?;
        }
    }
    for link in links.iter().filter(|link| matches!(&*link.kind, "header" | "footer") && !link.external) {
        if state.margins.contains_key(&link.target) || !package.has(&link.target) {
            continue;
        }
        let bytes = state.enter(&link.target)?;
        let text = decode(&bytes)?;
        let mut reader = Reader::new(&text, NAMES);
        reader.root()?;
        let blocks = body::story(&mut reader, &mut state)?;
        let story = state.story(blocks, "", "");
        state.margins.insert(link.target.clone(), story);
    }
    let bytes = state.enter(&main)?;
    let text = decode(&bytes)?;
    let mut reader = Reader::new(&text, NAMES);
    if reader.root()?.key() != ("w", "document") {
        return Err(Error::NotADocument);
    }
    reader.children(|reader, tag| {
        match tag.key() {
            ("w", "background") => state.doc.ground = tag.attr("w", "color").and_then(value::colour).unwrap_or_default(),
            ("w", "body") => state.doc.body = body::story(reader, &mut state)?,
            _ => {}
        }
        Ok::<(), Error>(())
    })?;
    if state.doc.body.is_empty() {
        state.doc.body.push(Block::Paragraph(Rc::default()));
    }
    if let Some(core) = package.related("", "core-properties")? {
        match package.read(&core) {
            Ok(bytes) => state.read_about(&bytes)?,
            Err(libopc::Error::Missing) => {}
            Err(error) => return Err(error.into()),
        }
    }
    let notes = state.notes.iter().flatten().map(|(id, story)| (*story, *id)).collect();
    let tables = state.table_looks.iter().map(|(id, look)| (*id, table::lines_of(look))).collect();
    let State { doc, known_styles, known_defaults, latent, known_shapes, known_lists, bullets, lines, about, .. } = state;
    let origin = Origin {
        main,
        styles: known_styles,
        defaults: known_defaults,
        latent,
        shapes: known_shapes,
        lists: known_lists,
        bullets,
        notes,
        lines,
        about,
        tables,
        even_differs: doc.even_differs,
        tab: doc.tab,
        package,
    };
    Ok((doc, origin))
}
