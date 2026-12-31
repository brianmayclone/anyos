// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Writing: one document to the parts of a package.

mod body;
mod drawing;
pub(crate) mod props;
mod section;
mod settings;
mod styles;
mod table;

use crate::kept::{Link, Raw};
use crate::origin::note_number;
use crate::{Error, Origin, FORMAT};
use alloc::{collections::BTreeMap, format, string::String, string::ToString, vec, vec::Vec};
use body::Pairs;
use libdocument::{Block, Colour, Document, FieldKind, Kept, Loss, NoteKind, Object};
use libopc::{xml::Writer, Builder};

/// Which notes a part of the file may have
#[derive(Clone, Copy, PartialEq, Eq)]
enum Notes {
    /// The text itself
    All,
    /// Footnotes and endnotes
    Comments,
    /// Headers and comments
    None,
}

const MAIN: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const RELATIONS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const TYPE: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.";
const MACROS: &str = "application/vnd.ms-word.document.macroEnabled.main+xml";

/// Parts that are written anew, or only when the text still refers to them. What
/// the user took out of the document must not stay in the file unseen.
const ON_DEMAND: &[&str] = &[
    "styles", "numbering", "settings", "header", "footer", "footnotes", "endnotes", "comments", "commentsExtended", "commentsIds",
    "commentsExtensible", "image", "hyperlink", "chart", "chartEx", "chartex", "diagramData", "diagramLayout", "diagramQuickStyle",
    "diagramColors", "diagramDrawing", "oleObject", "package", "aFChunk", "control", "video", "audio", "media", "subDocument", "frame",
];

pub(crate) struct Out<'a> {
    doc: &'a Document,
    origin: Option<&'a Origin>,
    package: Builder,
    /// The part that is being written
    part: String,
    /// Ids by part, kind and target
    links: BTreeMap<(String, String, String), String>,
    style_keys: Vec<String>,
    /// Ids of the lists
    lists: Vec<i64>,
    media: BTreeMap<usize, String>,
    embedded: usize,
    drawings: usize,
    bookmarks: u32,
    /// Ids of notes by story
    notes: BTreeMap<usize, i64>,
    /// Notes that the text refers to
    used: [Vec<usize>; 3],
    /// Parts of the headers and footers by story
    margins: BTreeMap<(&'static str, usize), String>,
    takes_notes: Notes,
    pairs: Pairs,
    /// Goes to the start of the next paragraph
    head: Option<String>,
}

impl Out<'_> {
    /// The id of a link of the part that is being written.
    fn link(&mut self, kind: &str, target: &str, external: bool) -> String {
        let part = self.part.clone();
        let key = (part.clone(), String::from(kind), String::from(target));
        if let Some(id) = self.links.get(&key) {
            return id.clone();
        }
        let id = if external { self.package.relate_external(&part, kind, target) } else { self.package.relate(&part, kind, target) };
        self.links.insert(key, id.clone());
        id
    }

    /// Kept elements with the ids of this file. Brings the parts that they need.
    fn raw(&mut self, raw: &Raw, part: &str) -> Vec<String> {
        // Without its file nothing is there that it could refer to.
        let origin = match self.origin {
            Some(origin) => origin,
            None if raw.links.iter().all(|link| link.external) => {
                return raw.elements(|link| self.link(&link.uri, &link.target, true));
            }
            None => return Vec::new(),
        };
        let outside = core::mem::replace(&mut self.part, part.into());
        let elements = raw.elements(|Link { uri, target, external }| {
            if !external && !target.starts_with('#') {
                // A part that is missing in the file was missing before as well.
                let _ = self.package.keep(&origin.package, target);
            }
            self.link(uri, target, *external)
        });
        self.part = outside;
        elements
    }

    /// A name that neither this file nor the old one has.
    fn free_name(&self, start: &str, end: &str) -> String {
        let taken = |name: &str| self.package.has(name) || self.origin.is_some_and(|o| o.package.has(name));
        (1..).map(|n| format!("{start}{n}.{end}")).find(|name| !taken(name)).unwrap_or_default()
    }

    /// The id of a picture for the part that is being written.
    fn media(&mut self, number: usize) -> Option<String> {
        let media = self.doc.media.get(number)?;
        if !self.media.contains_key(&number) {
            let end: String = media.kind.chars().filter(char::is_ascii_alphanumeric).take(8).collect();
            let end = if end.is_empty() { "bin".into() } else { end };
            let name = self.free_name("word/media/picture", &end);
            let kind = match &*end {
                "emf" | "wmf" => format!("image/x-{end}"),
                "svg" => "image/svg+xml".into(),
                "jpg" => "image/jpeg".into(),
                "tif" => "image/tiff".into(),
                _ => format!("image/{end}"),
            };
            self.package.add(&name, &kind, media.data.to_vec());
            self.media.insert(number, name);
        }
        let name = self.media[&number].clone();
        Some(self.link("image", &name, false))
    }

    /// Adds a spreadsheet and gives its id.
    fn embed(&mut self, data: &[u8]) -> String {
        self.embedded += 1;
        let name = self.free_name("word/embeddings/sheet", "xlsx");
        self.package.add(&name, "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", data.to_vec());
        self.link("package", &name, false)
    }

    /// Notes that the text refers to are written, each once.
    fn use_note(&mut self, kind: NoteKind, story: usize) -> bool {
        let used = &mut self.used[note_number(kind)];
        let new = !used.contains(&story);
        if new {
            used.push(story);
        }
        new
    }

    fn note_id(&mut self, story: usize) -> i64 {
        // Numbers of all kinds of notes together, so that they never meet.
        let next = self.notes.values().max().copied().unwrap_or(0).max(self.origin_notes()) + 1;
        let known = self.origin.and_then(|o| o.notes.get(&story)).copied();
        *self.notes.entry(story).or_insert(known.unwrap_or(next))
    }

    fn origin_notes(&self) -> i64 {
        self.origin.and_then(|o| o.notes.values().max()).copied().unwrap_or(0)
    }

    /// Id of a header or footer, which is written when it is first asked for.
    fn margin(&mut self, kind: &'static str, story: usize) -> Option<String> {
        let blocks = &self.doc.stories.get(story)?.blocks;
        if !self.margins.contains_key(&(kind, story)) {
            let name = format!("word/{kind}{}.xml", self.margins.len() + 1);
            self.margins.insert((kind, story), name.clone());
            let bytes = self.root(&name, if kind == "header" { "w:hdr" } else { "w:ftr" }, Notes::None, |out, xml| {
                body::blocks(out, xml, blocks);
                end_with_paragraph(xml, blocks);
            });
            self.package.add(&name, &format!("{TYPE}{kind}+xml"), bytes);
        }
        let name = self.margins[&(kind, story)].clone();
        Some(self.link(kind, &name, false))
    }

    /// Writes a part of its own, in the middle of another one.
    fn root(&mut self, part: &str, element: &str, takes_notes: Notes, write: impl FnOnce(&mut Self, &mut Writer)) -> Vec<u8> {
        let part = core::mem::replace(&mut self.part, part.into());
        let takes_notes = core::mem::replace(&mut self.takes_notes, takes_notes);
        let pairs = core::mem::take(&mut self.pairs);
        let head = self.head.take();
        let mut xml = Writer::new();
        xml.start(element);
        for (name, uri) in [
            ("xmlns:w", MAIN),
            ("xmlns:r", RELATIONS),
            ("xmlns:wp", "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing"),
        ] {
            xml.attr(name, uri);
        }
        write(self, &mut xml);
        (self.part, self.takes_notes, self.pairs, self.head) = (part, takes_notes, pairs, head);
        xml.finish()
    }

    fn start_story(&mut self, blocks: &[Block]) {
        self.pairs = Pairs::find(blocks, &mut self.bookmarks);
    }

    /// `footnotes.xml`, `endnotes.xml` or `comments.xml`
    fn write_notes(&mut self, kind: NoteKind) {
        let number = note_number(kind);
        let stories = core::mem::take(&mut self.used[number]);
        let lines = self.origin.map_or("", |o| &*o.lines[number]);
        if stories.is_empty() && lines.is_empty() {
            return;
        }
        let (name, one, mark) = [
            ("footnotes", "w:footnote", "footnoteRef"), ("endnotes", "w:endnote", "endnoteRef"), ("comments", "w:comment", "annotationRef"),
        ][number];
        let part = format!("word/{name}.xml");
        let takes = if kind == NoteKind::Comment { Notes::None } else { Notes::Comments };
        let bytes = self.root(&part, &format!("w:{name}"), takes, |out, xml| {
            if !lines.is_empty() {
                xml.raw(lines);
            } else if kind != NoteKind::Comment {
                for (id, kind, line) in [("-1", "separator", "w:separator"), ("0", "continuationSeparator", "w:continuationSeparator")] {
                    xml.start(one);
                    xml.attr("w:type", kind);
                    xml.attr("w:id", id);
                    xml.raw(&format!("<w:p><w:r><{line}/></w:r></w:p>"));
                    xml.end();
                }
            }
            for story in stories {
                let id = out.note_id(story);
                let story = &out.doc.stories[story];
                xml.start(one);
                xml.attr("w:id", &id.to_string());
                if kind == NoteKind::Comment {
                    xml.attr("w:author", &story.author);
                    if settings::is_date(&story.date) {
                        xml.attr("w:date", &story.date);
                    }
                }
                let format = if kind == NoteKind::Comment { "" } else { "<w:rPr><w:vertAlign w:val=\"superscript\"/></w:rPr>" };
                out.head = Some(format!("<w:r>{format}<w:{mark}/></w:r>"));
                out.start_story(&story.blocks);
                body::blocks(out, xml, &story.blocks);
                out.head = None;
                end_with_paragraph(xml, &story.blocks);
                xml.end();
            }
        });
        self.package.add(&part, &format!("{TYPE}{name}+xml"), bytes);
        self.link(name, &part, false);
    }

    /// Everything of the old file that has nothing to do with the text.
    fn keep_others(&mut self) -> Result<(), Error> {
        let Some(origin) = self.origin else { return Ok(()) };
        for link in origin.package.relationships("")? {
            let own = matches!(&*link.kind, "officeDocument" | "core-properties" | "thumbnail");
            if !own && !link.external && origin.package.has(&link.target) {
                self.package.keep(&origin.package, &link.target)?;
                self.package.relate("", &link.uri, &link.target);
            }
        }
        for link in origin.package.relationships(&origin.main)? {
            if !ON_DEMAND.contains(&&*link.kind) && !link.external && origin.package.has(&link.target) {
                self.package.keep(&origin.package, &link.target)?;
                self.link(&link.uri, &link.target, false);
            }
        }
        Ok(())
    }
}

/// A story ends with a paragraph.
fn end_with_paragraph(xml: &mut Writer, blocks: &[Block]) {
    if !matches!(blocks.last(), Some(Block::Paragraph(_))) {
        xml.empty("w:p", &[]);
    }
}

/// Makes a DOCX file. With `origin`, what is not known here comes back unchanged.
/// If that has macros, the file must be called DOCM, see [`Origin::has_macros`].
pub fn write(document: &Document, origin: Option<&Origin>) -> Result<Vec<u8>, Error> {
    let main: String = "word/document.xml".into();
    let mut out = Out {
        doc: document,
        origin,
        package: Builder::opc(),
        part: main.clone(),
        links: BTreeMap::new(),
        style_keys: Vec::new(),
        lists: Vec::new(),
        media: BTreeMap::new(),
        embedded: 0,
        drawings: 0,
        bookmarks: 0,
        notes: BTreeMap::new(),
        used: Default::default(),
        margins: BTreeMap::new(),
        takes_notes: Notes::All,
        pairs: Pairs::default(),
        head: None,
    };
    out.style_keys = styles::keys(&out);
    out.lists = styles::list_ids(&out);
    out.package.relate("", "officeDocument", &main);
    out.keep_others()?;

    let bytes = out.root(&main, "w:document", Notes::All, |out, xml| {
        if let Colour::Rgb(_) = document.ground {
            xml.empty("w:background", &[("w:color", &crate::value::hex(document.ground))]);
        }
        xml.start("w:body");
        out.start_story(&document.body);
        body::blocks(out, xml, &document.body);
        section::write(out, xml, &document.section);
        xml.end();
    });
    let macros = origin.is_some_and(Origin::has_macros);
    // Added below the relationships that the text has made.
    let kind = if macros { MACROS.to_string() } else { format!("{TYPE}document.main+xml") };
    out.package.add(&main, &kind, bytes);
    for kind in [NoteKind::Foot, NoteKind::End, NoteKind::Comment] {
        out.write_notes(kind);
    }
    let part = "word/styles.xml";
    let bytes = styles::styles(&out);
    out.package.add(part, &format!("{TYPE}styles+xml"), bytes);
    out.link("styles", part, false);
    let part = "word/numbering.xml";
    if let Some(bytes) = styles::numbering(&mut out, part) {
        out.package.add(part, &format!("{TYPE}numbering+xml"), bytes);
        out.link("numbering", part, false);
    }
    settings::write(&mut out)?;
    settings::about(&mut out);
    Ok(out.package.finish()?)
}

/// What a DOCX file cannot take from this document.
pub fn losses(document: &Document) -> Vec<Loss> {
    let mut found: Vec<Loss> = Vec::new();
    let mut lose = |label: &str| {
        let loss = Loss::Other(label.into());
        if !label.is_empty() && !found.contains(&loss) {
            found.push(loss);
        }
    };
    let mut foreign = |kept: &Kept| {
        if kept.format != FORMAT {
            lose(&kept.label);
        }
    };
    let stories = document.stories.iter().map(|story| &story.blocks);
    for blocks in core::iter::once(&document.body).chain(stories) {
        each_kept(blocks, &mut foreign);
    }
    found.extend(lost_notes(document));
    found
}

/// Notes at places where a DOCX file has none, see [`Notes`].
fn lost_notes(document: &Document) -> Vec<Loss> {
    let stories = || document.stories.iter().map(|story| &story.blocks);
    let mut kinds: Vec<Option<NoteKind>> = vec![None; document.stories.len()];
    for blocks in core::iter::once(&document.body).chain(stories()) {
        body::each_object(blocks, &mut |object| {
            if let Object::Note { kind, story } = object {
                kinds.get_mut(*story).map(|own| *own = Some(*kind));
            }
        });
    }
    let mut found = Vec::new();
    for (n, blocks) in stories().enumerate() {
        body::each_object(blocks, &mut |object| {
            let Object::Note { kind, .. } = object else { return };
            let is_comment = *kind == NoteKind::Comment;
            let loss = if is_comment { Loss::Comments } else { Loss::Notes };
            let fits = is_comment && matches!(kinds[n], Some(NoteKind::Foot | NoteKind::End));
            if !fits && !found.contains(&loss) {
                found.push(loss);
            }
        });
    }
    found
}

fn each_kept(blocks: &[Block], each: &mut impl FnMut(&Kept)) {
    for block in blocks {
        match block {
            Block::Kept(kept) => each(kept),
            Block::Paragraph(one) => one.objects().iter().for_each(|object| match object {
                Object::Kept(kept) => each(kept),
                Object::Embedded(embedded) if embedded.kind != "xlsx" => {
                    each(&Kept { format: "", label: "Embedded object".into(), data: Vec::new() });
                }
                Object::Field(field) if matches!(&field.kind, FieldKind::Other(text) if text.starts_with('<')) => {
                    each(&Kept { format: "", label: "Fields that count again".into(), data: Vec::new() });
                }
                _ => {}
            }),
            Block::Table(table) => table.rows.iter().flat_map(|row| &row.cells).for_each(|cell| {
                cell.kept.iter().for_each(|kept| each(kept));
                each_kept(&cell.blocks, each);
            }),
        }
    }
}
