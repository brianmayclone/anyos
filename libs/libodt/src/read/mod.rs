// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Reading: from the parts of the package to one document.

mod body;
mod fields;
mod frame;
mod lists;
mod page;
mod props;
mod styles;
pub(crate) mod table;

pub(crate) use frame::signature;

use crate::origin::{Known, Layout, Master, Origin};
use crate::value::is_true;
use crate::{Error, NAMES};
use alloc::{collections::BTreeMap, rc::Rc, string::String, vec::Vec};
use libdocument::{About, Block, Document, Letters, ListShape, Loss, Media, Para, Section, Story, Style, StyleId};
use libopc::xml::{decode, Reader};
use libopc::{Limits, Package};

/// Spaces, columns and rows that the file only counts. More than this is no text.
const MOST_REPEATED: usize = 1_000_000;

/// All that is known while a file is read
pub(crate) struct State<'p> {
    package: &'p Package,
    doc: Document,
    fonts: props::Fonts,
    /// Common styles by family and name
    styles: BTreeMap<(String, String), StyleId>,
    /// Styles for the next paragraph, whose names are not all known yet
    follows: Vec<(StyleId, String)>,
    /// Automatic styles of `styles.xml` and of `content.xml`
    automatic: [BTreeMap<(String, String), Rc<styles::Automatic>>; 2],
    /// Which of the two is being read
    part: usize,
    /// List styles by name
    shapes: BTreeMap<String, usize>,
    /// Lists of the text by their id
    list_ids: BTreeMap<String, usize>,
    /// The list that numbers headings
    outline: Option<usize>,
    /// Patterns of dates by the name of their style
    patterns: BTreeMap<String, String>,
    layouts: BTreeMap<String, Known<Layout>>,
    pages: BTreeMap<String, page::Page>,
    first_master: Option<String>,
    /// Some page has a header, or a footer
    has_margins: [bool; 2],
    no_margin: Option<usize>,
    /// The pages of the text that is being read, and the block where they began
    section: Section,
    section_from: usize,
    /// The next paragraph begins a page
    page_waits: bool,
    media: BTreeMap<String, usize>,
    comments: BTreeMap<String, usize>,
    tabs_from_indent: bool,
    repeated: usize,
    /// Places in all tables, which the writer fills
    cells: usize,
    tables: usize,
    /// Width of the text around the place that is being read
    room: i64,

    // For the origin
    known_defaults: Option<Known<(Letters, Para)>>,
    known_styles: BTreeMap<(String, String), Known<Style>>,
    known_shapes: Vec<(String, bool, Known<ListShape>)>,
    known_automatic: [BTreeMap<(String, String), String>; 2],
    known_masters: BTreeMap<String, Master>,
    known_fonts: BTreeMap<String, String>,
    others: Vec<String>,
    others_of_masters: Vec<String>,
    before: Vec<String>,
}

impl<'p> State<'p> {
    fn new(package: &'p Package) -> Self {
        State {
            package,
            doc: Document::default(),
            fonts: BTreeMap::new(),
            styles: BTreeMap::new(),
            follows: Vec::new(),
            automatic: Default::default(),
            part: 0,
            shapes: BTreeMap::new(),
            list_ids: BTreeMap::new(),
            outline: None,
            patterns: BTreeMap::new(),
            layouts: BTreeMap::new(),
            pages: BTreeMap::new(),
            first_master: None,
            has_margins: [false; 2],
            no_margin: None,
            section: Section::default(),
            section_from: 0,
            page_waits: false,
            media: BTreeMap::new(),
            comments: BTreeMap::new(),
            tabs_from_indent: true,
            repeated: 0,
            cells: 0,
            tables: 0,
            room: 0,
            known_defaults: None,
            known_styles: BTreeMap::new(),
            known_shapes: Vec::new(),
            known_automatic: Default::default(),
            known_masters: BTreeMap::new(),
            known_fonts: BTreeMap::new(),
            others: Vec::new(),
            others_of_masters: Vec::new(),
            before: Vec::new(),
        }
    }

    fn lose(&mut self, what: Loss) {
        self.doc.lose(what);
    }

    fn lose_named(&mut self, what: &str) {
        if !self.doc.losses.iter().any(|known| matches!(known, Loss::Other(name) if name == what)) {
            self.doc.lose(Loss::Other(what.into()));
        }
    }

    /// How many of `count` equal things may still be made. The first one stands in the file.
    fn repeat(&mut self, count: usize) -> Result<usize, Error> {
        self.repeated = self.repeated.saturating_add(count.saturating_sub(1));
        if self.repeated > MOST_REPEATED { Err(libopc::Error::TooLarge.into()) } else { Ok(count) }
    }

    fn more_cells(&mut self, count: usize) -> Result<(), Error> {
        self.cells = self.cells.saturating_add(count);
        if self.cells > crate::MOST_CELLS { Err(libopc::Error::TooLarge.into()) } else { Ok(()) }
    }

    fn story(&mut self, blocks: Vec<Block>, author: &str, date: &str) -> usize {
        self.doc.stories.push(Story { blocks, author: author.into(), date: date.into() });
        self.doc.stories.len() - 1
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
        self.doc.media.push(Media { kind: frame::kind(part, &data), data: Rc::new(data) });
        let number = self.doc.media.len() - 1;
        self.media.insert(part.into(), number);
        Ok(Some(number))
    }

    fn read_fonts(&mut self, reader: &mut Reader) -> Result<(), Error> {
        reader.children(|reader, tag| {
            let Some(name) = tag.attr("style", "name").map(String::from) else { return Ok(()) };
            let family = props::family(tag.attr("svg", "font-family").unwrap_or(&name));
            self.fonts.insert(name.clone(), Rc::from(family));
            self.known_fonts.insert(name, reader.capture()?);
            Ok(())
        })
    }

    fn read_settings(&mut self, bytes: &[u8]) -> Result<(), Error> {
        let text = decode(bytes)?;
        let mut reader = Reader::new(&text, NAMES);
        while let Some(event) = reader.more()? {
            let libopc::xml::Event::Start(tag) = event else { continue };
            if tag.key() != ("config", "config-item") {
                continue;
            }
            match tag.attr("config", "name") {
                Some("AddParaTableSpacing") => self.doc.gaps_collapse = reader.text()?.trim() == "false",
                Some("TabsRelativeToIndent") => self.tabs_from_indent = is_true(Some(reader.text()?.trim())),
                _ => {}
            }
        }
        Ok(())
    }

    fn read_about(&mut self, bytes: &[u8]) -> Result<Known<About>, Error> {
        let text = decode(bytes)?;
        let mut reader = Reader::new(&text, NAMES);
        let (mut about, mut rest, mut last) = (About::default(), String::new(), String::new());
        while let Some(event) = reader.more()? {
            let libopc::xml::Event::Start(tag) = event else { continue };
            let place = match tag.key() {
                ("office", "document-meta" | "meta") => continue,
                ("dc", "title") => &mut about.title,
                ("dc", "subject") => &mut about.subject,
                ("dc", "description") => &mut about.comment,
                ("meta", "initial-creator") => &mut about.author,
                ("dc", "creator") => &mut last,
                ("meta", "creation-date") => &mut about.created,
                ("dc", "date") => &mut about.changed,
                ("meta", "keyword") => {
                    if !about.keywords.is_empty() {
                        about.keywords += ", ";
                    }
                    about.keywords += &reader.text()?;
                    continue;
                }
                // They are no longer true after a change.
                ("meta", "document-statistic") => {
                    reader.skip()?;
                    continue;
                }
                _ => {
                    rest += &reader.capture()?;
                    continue;
                }
            };
            *place = reader.text()?;
        }
        if about.author.is_empty() {
            about.author = last;
        }
        self.doc.about = about.clone();
        Ok(Known { value: about, xml: rest })
    }

    /// `styles.xml`, or the parts of `content.xml` that are like it
    fn read_styles(&mut self, bytes: &[u8]) -> Result<(), Error> {
        let text = decode(bytes)?;
        let mut reader = Reader::new(&text, NAMES);
        reader.root()?;
        reader.children(|reader, tag| {
            match tag.key() {
                ("office", "font-face-decls") => self.read_fonts(reader)?,
                ("office", "styles") => styles::common(styles::collect(reader)?, self)?,
                ("office", "automatic-styles") => styles::automatic(styles::collect(reader)?, self.part, self)?,
                ("office", "master-styles") => page::masters(reader, self)?,
                _ => {}
            }
            Ok(())
        })
    }

    fn read_content(&mut self, bytes: &[u8]) -> Result<(), Error> {
        let text = decode(bytes)?;
        let mut reader = Reader::new(&text, NAMES);
        if reader.root()?.key() != ("office", "document-content") {
            return Err(Error::NotADocument);
        }
        let mut found = false;
        reader.children(|reader, tag| {
            match tag.key() {
                ("office", "font-face-decls") => self.read_fonts(reader)?,
                ("office", "automatic-styles") => styles::automatic(styles::collect(reader)?, 1, self)?,
                ("office", "scripts") => self.before.insert(0, reader.capture()?),
                ("office", "body") => reader.children(|reader, tag| {
                    if tag.key() == ("office", "text") {
                        found = true;
                        self.section = self.page(None);
                        self.doc.body = body::text(reader, self)?;
                    }
                    Ok::<(), Error>(())
                })?,
                _ => {}
            }
            Ok::<(), Error>(())
        })?;
        if found { Ok(()) } else { Err(Error::NotADocument) }
    }
}

/// Reads an ODT or OTT file.
pub fn read(bytes: &[u8]) -> Result<(Document, Origin), Error> {
    let package = Package::open(bytes.to_vec(), &Limits::default())?;
    let kind = package.mimetype().or_else(|| package.content_type("/").map(String::from));
    if !kind.is_some_and(|kind| kind.starts_with("application/vnd.oasis.opendocument.text")) {
        return Err(Error::NotADocument);
    }
    let mut state = State::new(&package);
    let part = |name: &str| match package.read(name) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(libopc::Error::Missing) => Ok(None),
        Err(error) => Err(Error::from(error)),
    };
    if let Some(bytes) = part("settings.xml")? {
        state.read_settings(&bytes)?;
    }
    if let Some(bytes) = part("styles.xml")? {
        state.read_styles(&bytes)?;
    }
    state.part = 1;
    state.read_content(&part("content.xml")?.ok_or(Error::NotADocument)?)?;
    let about = match part("meta.xml")? {
        Some(bytes) => state.read_about(&bytes)?,
        None => Known { value: About::default(), xml: String::new() },
    };
    if package.has("META-INF/documentsignatures.xml") {
        state.lose_named("Digital signature");
    }
    let State { mut doc, section, outline, tabs_from_indent, .. } = state;
    doc.section = Rc::new(section);
    if doc.body.is_empty() {
        doc.body.push(Block::Paragraph(Rc::default()));
    }
    let sections = state.automatic[1].iter().filter(|((family, _), _)| family == "section");
    let columns = sections.filter_map(|((_, name), style)| Some((name.clone(), style.columns?))).collect();
    let origin = Origin {
        columns,
        styles: state.known_styles,
        defaults: state.known_defaults,
        others: state.others,
        fonts: state.known_fonts,
        shapes: state.known_shapes,
        outline,
        automatic: state.known_automatic,
        layouts: state.layouts,
        masters: state.known_masters,
        others_of_masters: state.others_of_masters,
        before: state.before,
        about,
        gaps_collapse: doc.gaps_collapse,
        tabs_from_indent,
        tab: doc.tab,
        ground: doc.ground,
        package,
    };
    Ok((doc, origin))
}
