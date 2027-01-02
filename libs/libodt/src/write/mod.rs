// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Writing: one document to the parts of a package.

mod body;
mod frame;
mod page;
mod props;
mod styles;
mod table;

use crate::kept::{files, Mark};
use crate::{Error, Origin, FORMAT, NAMES};
use alloc::{collections::BTreeMap, collections::BTreeSet, format, rc::Rc, string::String, vec::Vec};
use libdocument::{Block, Document, FieldKind, Kept, Loss, NoteKind, Object};
use libopc::{xml::Writer, Builder};

const TEXT: &str = "application/vnd.oasis.opendocument.text";
const FORMULA: &str = "urn:oasis:names:tc:opendocument:xmlns:of:1.2";

pub(crate) struct Out<'a> {
    doc: &'a Document,
    origin: Option<&'a Origin>,
    package: Builder,
    style_names: Vec<String>,
    list_names: Vec<String>,
    fonts: BTreeSet<Rc<str>>,
    /// For `styles.xml` and `content.xml`
    pools: [styles::Pool; 2],
    /// Which of the two is being written
    part: usize,
    has_own_names: bool,
    tabs_from_indent: bool,
    masters: Vec<page::Master>,
    media: BTreeMap<usize, String>,
    frames: usize,
    sections: usize,
    section_names: BTreeSet<String>,
    /// Cells of all tables, which the reader limits
    cells: usize,
    /// The id of the last `text:list` by list, and the last list by shape
    list_ids: BTreeMap<usize, String>,
    last_lists: BTreeMap<usize, usize>,
    begun: BTreeSet<(usize, usize)>,
    lists: usize,
    notes: usize,
    /// Inside of a note or a comment
    in_note: bool,
    in_comment: bool,
    /// Comments with an end in the text, and those whose start is written
    ends: BTreeSet<usize>,
    open_comments: BTreeSet<usize>,
    /// Bookmarks with both ends: how many of the two are written
    bookmarks: BTreeMap<Rc<str>, u8>,
    /// For the next paragraph or table
    begins: page::Plan,
}

impl Out<'_> {
    /// A piece of XML on its own.
    fn piece(&mut self, write: impl FnOnce(&mut Self, &mut Writer)) -> String {
        let mut xml = Writer::fragment();
        write(self, &mut xml);
        String::from_utf8(xml.finish()).unwrap_or_default()
    }

    /// Kept XML of this format, with the styles that it names.
    fn raw(&mut self, xml: &mut Writer, kept: &str) {
        // Without the old file nothing is there that it could show.
        if self.origin.is_none() && !files(kept).is_ok_and(|files| files.is_empty()) {
            return;
        }
        xml.raw(kept);
        self.need(kept, self.part);
    }

    /// The name of a picture in the file.
    fn media(&mut self, number: usize) -> Option<String> {
        let media = self.doc.media.get(number)?;
        if let Some(name) = self.media.get(&number) {
            return Some(name.clone());
        }
        let end: String = media.kind.chars().filter(char::is_ascii_alphanumeric).take(8).collect();
        let end = if end.is_empty() { "bin".into() } else { end };
        let taken = |name: &String| self.package.has(name) || self.origin.is_some_and(|o| o.package.has(name));
        let name = (self.media.len() + 1..).map(|n| format!("Pictures/picture{n}.{end}")).find(|name| !taken(name))?;
        let kind = match &*end {
            "svg" => "image/svg+xml".into(),
            "jpg" => "image/jpeg".into(),
            "emf" | "wmf" => format!("image/x-{end}"),
            _ => format!("image/{end}"),
        };
        self.package.add(&name, &kind, media.data.to_vec());
        self.media.insert(number, name.clone());
        Some(name)
    }

    fn version(&self) -> String {
        let known = self.origin.and_then(|o| o.package.version());
        known.filter(|version| version.len() < 8).unwrap_or("1.3").into()
    }

    /// The start of a part with all its namespaces.
    fn root(&self, element: &str) -> Writer {
        let mut xml = Writer::new();
        xml.start(element);
        for (short, uri) in NAMES {
            xml.attr(&format!("xmlns:{short}"), uri);
        }
        xml.attr("xmlns:of", FORMULA);
        xml.attr("office:version", &self.version());
        xml
    }

    /// Files of the old package that a finished part shows.
    fn bring(&mut self, part: &[u8]) -> Result<(), Error> {
        let Some(origin) = self.origin else { return Ok(()) };
        for name in files(core::str::from_utf8(part).unwrap_or(""))? {
            let folder = format!("{}/", name.trim_end_matches('/'));
            if origin.package.has(&name) {
                self.package.keep(&origin.package, &name)?;
            } else if origin.package.names().any(|known| known.starts_with(&folder)) {
                self.package.keep_folder(&origin.package, &folder)?;
            }
        }
        Ok(())
    }

    /// Everything of the old file that has nothing to do with the text.
    fn keep_others(&mut self) -> Result<(), Error> {
        let Some(origin) = self.origin else { return Ok(()) };
        // What the user took out of the text must not stay in the file unseen.
        let ours = ["content.xml", "styles.xml", "meta.xml", "mimetype", "layout-cache"];
        let folders = ["META-INF/", "Pictures/", "Thumbnails/", "ObjectReplacements/", "Object ", "Obj"];
        for name in origin.package.names() {
            let on_demand = folders.iter().any(|folder| name.starts_with(folder));
            if !on_demand && !ours.contains(&name) && !name.ends_with('/') {
                self.package.keep(&origin.package, name)?;
            }
        }
        Ok(())
    }

    fn settings(&mut self) {
        let sums = if self.doc.gaps_collapse { "false" } else { "true" };
        const NAME: &str = "config:name=\"AddParaTableSpacing\"";
        if let Some(origin) = self.origin.filter(|o| o.package.has("settings.xml")) {
            if origin.gaps_collapse == self.doc.gaps_collapse {
                return;
            }
            let old = origin.package.read("settings.xml").ok().and_then(|bytes| String::from_utf8(bytes).ok()).unwrap_or_default();
            let value = old.find(NAME).and_then(|at| {
                let start = at + old[at..].find('>')? + 1;
                Some((start, start + old[start..].find('<')?))
            });
            if let Some((start, end)) = value {
                self.package.replace("settings.xml", format!("{}{sums}{}", &old[..start], &old[end..]).into_bytes());
                return;
            }
        }
        let mut xml = self.root("office:document-settings");
        xml.start("office:settings");
        xml.start("config:config-item-set");
        xml.attr("config:name", "ooo:configuration-settings");
        for (name, value) in [("AddParaTableSpacing", sums), ("TabsRelativeToIndent", if self.tabs_from_indent { "true" } else { "false" })] {
            xml.start("config:config-item");
            xml.attr("config:name", name);
            xml.attr("config:type", "boolean");
            xml.text(value);
            xml.end();
        }
        let bytes = xml.finish();
        // The name of the set has a prefix of its own.
        let text = String::from_utf8(bytes).unwrap_or_default().replacen(" xmlns:of=", " xmlns:ooo=\"http://openoffice.org/2004/office\" xmlns:of=", 1);
        self.package.add("settings.xml", "text/xml", text.into_bytes());
    }

    fn about(&mut self) {
        let about = &self.doc.about;
        let mut xml = self.root("office:document-meta");
        xml.start("office:meta");
        let mut put = |name: &str, value: &str| {
            if !value.trim().is_empty() {
                xml.start(name);
                xml.text(value);
                xml.end();
            }
        };
        put("dc:title", &about.title);
        put("dc:subject", &about.subject);
        put("dc:description", &about.comment);
        put("meta:initial-creator", &about.author);
        about.keywords.split([',', ';']).for_each(|word| put("meta:keyword", word.trim()));
        for (name, date) in [("meta:creation-date", &about.created), ("dc:date", &about.changed)] {
            if is_date(date) {
                put(name, date);
            }
        }
        if let Some(origin) = self.origin {
            xml.raw(&origin.about.xml);
        }
        self.package.add("meta.xml", "text/xml", xml.finish());
    }
}

/// "2026-12-31T18:35:00", also with parts of a second or a zone. Others make a file invalid.
fn is_date(text: &str) -> bool {
    let shape = b"0000-00-00T00:00:00";
    let bytes = text.as_bytes();
    let day = bytes.len() == 10 || bytes.len() >= shape.len();
    day && bytes.len() < 40 && bytes.iter().zip(shape).all(|(b, s)| if *s == b'0' { b.is_ascii_digit() } else { b == s })
        && bytes.iter().skip(shape.len()).all(|b| b.is_ascii_digit() || matches!(b, b'.' | b'Z' | b'+' | b'-' | b':'))
}

/// Makes an ODT file. With `origin`, what is not known here comes back unchanged.
pub fn write(document: &Document, origin: Option<&Origin>) -> Result<Vec<u8>, Error> {
    let version = origin.and_then(|o| o.package.version()).filter(|version| version.len() < 8).unwrap_or("1.3");
    let own_name = |name: &str| name.starts_with("any");
    let mut out = Out {
        doc: document,
        origin,
        package: Builder::odf(TEXT, version),
        style_names: Vec::new(),
        list_names: Vec::new(),
        fonts: BTreeSet::new(),
        pools: Default::default(),
        part: 1,
        has_own_names: origin.is_some_and(|o| o.automatic.iter().any(|all| all.keys().any(|(_, name)| own_name(name)))),
        tabs_from_indent: origin.is_none_or(|o| o.tabs_from_indent),
        masters: Vec::new(),
        media: BTreeMap::new(),
        frames: 0,
        sections: 0,
        section_names: BTreeSet::new(),
        cells: 0,
        list_ids: BTreeMap::new(),
        last_lists: BTreeMap::new(),
        begun: BTreeSet::new(),
        lists: 0,
        notes: 0,
        in_note: false,
        in_comment: false,
        ends: BTreeSet::new(),
        open_comments: BTreeSet::new(),
        bookmarks: BTreeMap::new(),
        begins: page::Plan::default(),
    };
    out.style_names = styles::names(&out);
    out.list_names = styles::list_names(&out);
    out.keep_others()?;
    body::find_pairs(&mut out);

    let plans = page::plan(&mut out);
    let text = out.piece(|out, xml| body::text(out, xml, &plans));
    // The reader would not take it again.
    if out.cells > crate::MOST_CELLS {
        return Err(libopc::Error::TooLarge.into());
    }
    let before = origin.map(|o| &o.before[..]).unwrap_or_default();
    let (scripts, before): (Vec<&String>, Vec<&String>) = before.iter().partition(|xml| xml.starts_with("<office:scripts"));
    before.iter().for_each(|xml| out.need(xml, 1));

    out.part = 0;
    let (layouts, masters) = page::write(&mut out);
    let common = out.piece(styles::common);
    let automatic = out.finish_pool(0);
    let mut xml = out.root("office:document-styles");
    styles::fonts(&out, &mut xml);
    for (name, content) in [("office:styles", &common), ("office:automatic-styles", &(automatic + &layouts)), ("office:master-styles", &masters)] {
        xml.start(name);
        xml.raw(content);
        xml.end();
    }
    let bytes = xml.finish();
    out.bring(&bytes)?;
    out.package.add("styles.xml", "text/xml", bytes);

    out.part = 1;
    let automatic = out.finish_pool(1);
    let mut xml = out.root("office:document-content");
    scripts.iter().for_each(|raw| xml.raw(raw));
    styles::fonts(&out, &mut xml);
    xml.start("office:automatic-styles");
    xml.raw(&automatic);
    xml.end();
    xml.start("office:body");
    xml.start("office:text");
    before.iter().for_each(|raw| xml.raw(raw));
    xml.raw(&text);
    let bytes = xml.finish();
    if bytes.len() > libopc::Limits::default().part {
        return Err(libopc::Error::TooLarge.into());
    }
    out.bring(&bytes)?;
    out.package.add("content.xml", "text/xml", bytes);
    out.settings();
    out.about();
    Ok(out.package.finish()?)
}

/// What an ODT file cannot take from this document.
pub fn losses(document: &Document) -> Vec<Loss> {
    let mut found: Vec<Loss> = Vec::new();
    let mut lose = |label: &str| {
        let loss = Loss::Other(label.into());
        if !label.is_empty() && !found.contains(&loss) {
            found.push(loss);
        }
    };
    let stories = document.stories.iter().map(|story| &story.blocks);
    for blocks in core::iter::once(&document.body).chain(stories) {
        each_loss(blocks, &mut lose);
    }
    found.extend(lost_notes(document));
    found
}

/// Notes stand only in the text, and no comment stands in another one.
fn lost_notes(document: &Document) -> Vec<Loss> {
    let stories = || document.stories.iter().map(|story| &story.blocks);
    let mut comments = alloc::vec![false; document.stories.len()];
    for blocks in core::iter::once(&document.body).chain(stories()) {
        body::each_object(blocks, &mut |object| {
            if let Object::Note { kind: NoteKind::Comment, story } = object {
                comments.get_mut(*story).map(|own| *own = true);
            }
        });
    }
    let mut found = Vec::new();
    for (blocks, in_comment) in stories().zip(&comments) {
        body::each_object(blocks, &mut |object| {
            let loss = match object {
                Object::Note { kind: NoteKind::Comment, .. } if *in_comment => Loss::Comments,
                Object::Note { kind: NoteKind::Foot | NoteKind::End, .. } => Loss::Notes,
                _ => return,
            };
            if !found.contains(&loss) {
                found.push(loss);
            }
        });
    }
    found
}

fn each_loss(blocks: &[Block], lose: &mut impl FnMut(&str)) {
    let foreign = |kept: &Kept| if kept.format == FORMAT { String::new() } else { kept.label.clone() };
    for block in blocks {
        match block {
            Block::Kept(kept) => lose(&foreign(kept)),
            Block::Paragraph(one) => one.objects().iter().for_each(|object| match object {
                Object::Kept(kept) => lose(&foreign(kept)),
                // The picture of it stays.
                Object::Embedded(_) => lose("Embedded object"),
                Object::Field(field) if matches!(&field.kind, FieldKind::Other(text) if !text.starts_with('<')) => {
                    lose("Fields that count again");
                }
                _ => {}
            }),
            Block::Table(table) => table.rows.iter().flat_map(|row| &row.cells).for_each(|cell| {
                cell.kept.iter().for_each(|kept| lose(&foreign(kept)));
                each_loss(&cell.blocks, lose);
            }),
        }
    }
}

/// The mark in something kept, if it is one of this format.
fn mark(kept: &Kept) -> Option<Mark> {
    Mark::of(kept)
}
