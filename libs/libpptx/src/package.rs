// SPDX-License-Identifier: MIT
//! PresentationML package structure. Slide order is independent of part names.
use crate::{master, slide, text};
use alloc::{
    collections::{BTreeMap, BTreeSet},
    format,
    string::{String, ToString},
    vec::Vec,
};
use libopc::{
    xml::{self, Reader, Writer},
    Builder, Error, Package,
};
use libslides::{Deck, Layout, LayoutKind, Master, Text};

pub const NAMES: &[(&str, &str)] = &[
    ("p", "http://schemas.openxmlformats.org/presentationml/2006/main"),
    ("a", "http://schemas.openxmlformats.org/drawingml/2006/main"),
    ("r", "http://schemas.openxmlformats.org/officeDocument/2006/relationships"),
    ("p14", crate::transition::P14),
    ("mc", crate::transition::MC),
    ("p", "http://purl.oclc.org/ooxml/presentationml/main"),
    ("a", "http://purl.oclc.org/ooxml/drawingml/main"),
    ("r", "http://purl.oclc.org/ooxml/officeDocument/relationships"),
];
const MAIN: &str = "ppt/presentation.xml";
const NOTES_MASTER: &str = "ppt/notesMasters/notesMaster1.xml";
const TYPE: &str = "application/vnd.openxmlformats-officedocument.presentationml.";
const MAX_SLIDES: usize = 10000;

pub fn root(name: &str) -> Writer {
    let mut w = Writer::new();
    w.start(name);
    for &(prefix, uri) in &NAMES[..3] {
        w.attr(&format!("xmlns:{prefix}"), uri);
    }
    w
}

pub struct Index {
    pub slides: Vec<String>,
    pub masters: Vec<String>,
    pub size: (u32, u32),
    pub levels: Option<alloc::rc::Rc<libslides::Levels>>,
}

pub fn index(pkg: &Package, lists: &mut libdocument::list::Lists) -> Result<Index, Error> {
    let part = pkg.related("", "officeDocument")?.ok_or(Error::Missing)?;
    let bytes = pkg.read(&part)?;
    let xml = xml::decode(&bytes)?;
    let mut r = Reader::new(&xml, NAMES);
    if r.root()?.key() != ("p", "presentation") {
        return Err(Error::Damaged);
    }
    let mut links = BTreeMap::new();
    let mut masters = Vec::new();
    let mut master_links = BTreeMap::new();
    for rel in pkg.relationships(&part)? {
        if rel.kind == "slideMaster" && !rel.external {
            master_links.insert(rel.id, rel.target);
            continue;
        }
        if rel.kind == "slide" && !rel.external && links.insert(rel.id, rel.target).is_some() {
            return Err(Error::Damaged);
        }
    }
    let mut seen = BTreeSet::new();
    let mut slides = Vec::new();
    let mut levels = None;
    let mut size = (9144000, 6858000);
    r.children::<Error>(|r, t| {
        match t.key() {
            ("p", "defaultTextStyle") => levels = text::read_levels(r, lists)?,
            ("p", "sldSz") => {
                let dim = |k| {
                    t.attr("", k)
                        .and_then(|v| v.parse::<u32>().ok())
                        .filter(|n| (914400..=51206400).contains(n))
                        .ok_or(Error::Damaged)
                };
                size = (dim("cx")?, dim("cy")?);
            }
            ("p", "sldMasterIdLst") => r.children::<Error>(|_, t| {
                if t.key() == ("p", "sldMasterId") {
                    let id = t.attr("r", "id").ok_or(Error::Damaged)?;
                    masters.push(master_links.remove(id).ok_or(Error::Damaged)?);
                }
                Ok(())
            })?,
            ("p", "sldIdLst") => r.children::<Error>(|_, tag| {
                if tag.key() != ("p", "sldId") {
                    return Ok(());
                }
                if slides.len() >= MAX_SLIDES {
                    return Err(Error::TooLarge);
                }
                let id = tag.attr("r", "id").ok_or(Error::Damaged)?;
                let target = links.remove(id).ok_or(Error::Damaged)?;
                if !pkg.has(&target) || !seen.insert(target.to_ascii_lowercase()) {
                    return Err(Error::Damaged);
                }
                slides.push(target);
                Ok(())
            })?,
            _ => {}
        }
        Ok(())
    })?;
    while let Some(e) = r.more()? {
        if !matches!(e,xml::Event::Text(t) if t.trim().is_empty()) {
            return Err(Error::Damaged);
        }
    }
    Ok(Index { slides, size, masters, levels })
}

pub fn slide_name(n: usize) -> String {
    format!("ppt/slides/slide{n}.xml")
}

pub fn write(deck: &Deck) -> Result<Vec<u8>, Error> {
    let count = deck.slides.len();
    let size = (
        u32::try_from(deck.width).map_err(|_| Error::Damaged)?,
        u32::try_from(deck.height).map_err(|_| Error::Damaged)?,
    );
    let notes = deck.slides.iter().any(|s| !s.notes.is_empty());
    if count > MAX_SLIDES {
        return Err(Error::TooLarge);
    }
    if ![size.0, size.1].iter().all(|n| (914400..=51206400).contains(n)) {
        return Err(Error::Damaged);
    }
    let mut b = Builder::opc();
    let mut media = crate::images::Images::new(&deck.media);
    b.relate("", "officeDocument", MAIN);
    let mut w = root("p:presentation");
    w.start("p:sldMasterIdLst");
    let mut layouts = BTreeMap::new();
    let empty = Master::default();
    let blank = Layout { kind: LayoutKind::Blank, ..Layout::default() };
    let mut sequence = 2147483648u32;
    for i in 0..deck.masters.len().max(1) {
        let m = deck.masters.get(i).map(|v| v.as_ref()).unwrap_or(&empty);
        let path = format!("ppt/slideMasters/slideMaster{}.xml", i + 1);
        let theme = format!("ppt/theme/theme{}.xml", i + 1);
        let id = b.relate(MAIN, "slideMaster", &path);
        w.empty("p:sldMasterId", &[("id", &sequence.to_string()), ("r:id", &id)]);
        sequence += 1;
        b.relate(&path, "theme", &theme);
        b.add(&theme, "application/vnd.openxmlformats-officedocument.theme+xml", master::theme(&m.theme));
        let mut mw = root("p:sldMaster");
        slide::emit(&mut mw, &mut b, &path, &m.name, Some(&m.ground), &m.shapes, &mut media, &deck.lists)?;
        mw.raw(MAP);
        mw.start("p:sldLayoutIdLst");
        for j in 0..m.layouts.len().max(1) {
            let l = m.layouts.get(j).map(|v| v.as_ref()).unwrap_or(&blank);
            let name = format!("ppt/slideLayouts/slideLayout{}.xml", layouts.len() + 1);
            let link = b.relate(&path, "slideLayout", &name);
            mw.empty("p:sldLayoutId", &[("id", &sequence.to_string()), ("r:id", &link)]);
            sequence += 1;
            b.relate(&name, "slideMaster", &path);
            let mut lw = root("p:sldLayout");
            lw.attr("type", slide::KINDS.iter().find(|(k, _)| *k == l.kind).map_or("cust", |pair| pair.1));
            lw.attr("preserve", "1");
            if !l.with_master {
                lw.attr("showMasterSp", "0");
            }
            slide::emit(&mut lw, &mut b, &name, &l.name, l.ground.as_ref(), &l.shapes, &mut media, &deck.lists)?;
            b.add(&name, &format!("{TYPE}slideLayout+xml"), lw.finish());
            layouts.insert((i, j), name);
        }
        mw.end();
        mw.start("p:txStyles");
        text::write_levels(&mut mw, "p:titleStyle", &m.title, &deck.lists);
        text::write_levels(&mut mw, "p:bodyStyle", &m.body, &deck.lists);
        text::write_levels(&mut mw, "p:otherStyle", &m.other, &deck.lists);
        b.add(&path, &format!("{TYPE}slideMaster+xml"), mw.finish());
    }
    w.end();
    if notes {
        let id = b.relate(MAIN, "notesMaster", NOTES_MASTER);
        w.start("p:notesMasterIdLst");
        w.empty("p:notesMasterId", &[("r:id", &id)]);
        w.end();
        b.relate(NOTES_MASTER, "theme", "ppt/theme/theme1.xml");
        let mut m = root("p:notesMaster");
        start_tree(&mut m);
        m.end();
        m.end();
        m.raw(MAP);
        b.add(NOTES_MASTER, &format!("{TYPE}notesMaster+xml"), m.finish());
    }
    w.start("p:sldIdLst");
    for n in 1..=count {
        let name = slide_name(n);
        let id = b.relate(MAIN, "slide", &name);
        let s = &deck.slides[n - 1];
        b.relate(&name, "slideLayout", layouts.get(&(s.layout.master, s.layout.layout)).ok_or(Error::Missing)?);
        let mut sw = root("p:sld");
        if s.hidden {
            sw.attr("show", "0");
        }
        if !s.with_master {
            sw.attr("showMasterSp", "0");
        }
        slide::emit(&mut sw, &mut b, &name, &s.name, s.ground.as_ref(), &s.shapes, &mut media, &deck.lists)?;
        crate::transition::write(&mut sw, s.change);
        crate::timing::write(&mut sw, s)?;
        b.add(&name, &format!("{TYPE}slide+xml"), sw.finish());
        if !s.notes.is_empty() {
            add_notes(&mut b, n, &Text { blocks: s.notes.clone(), ..Text::default() }, &deck.lists);
        }
        w.empty("p:sldId", &[("id", &(255 + n).to_string()), ("r:id", &id)]);
    }
    w.end();
    w.empty("p:sldSz", &[("cx", &size.0.to_string()), ("cy", &size.1.to_string())]);
    w.empty("p:notesSz", &[("cx", "6858000"), ("cy", "9144000")]);
    text::write_levels(&mut w, "p:defaultTextStyle", &deck.levels, &deck.lists);
    b.add(MAIN, &format!("{TYPE}presentation.main+xml"), w.finish());
    let output = b.finish()?;
    // Never return a successful export which the same reader refuses to reopen.
    crate::parts::read(&output)?;
    Ok(output)
}

pub fn start_tree(w: &mut Writer) {
    w.start("p:cSld");
    tree(w);
}

pub fn tree(w: &mut Writer) {
    w.start("p:spTree");
    w.raw(r#"<p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>"#);
}

pub fn add_notes(b: &mut Builder, n: usize, notes: &Text, lists: &libdocument::list::Lists) {
    let name = format!("ppt/notesSlides/notesSlide{n}.xml");
    let slide = slide_name(n);
    b.relate(&slide, "notesSlide", &name);
    b.relate(&name, "slide", &slide);
    b.relate(&name, "notesMaster", NOTES_MASTER);
    let mut w = root("p:notes");
    start_tree(&mut w);
    w.start("p:sp");
    w.raw(r#"<p:nvSpPr><p:cNvPr id="2" name="Notes"/><p:cNvSpPr/><p:nvPr><p:ph type="body" idx="1"/></p:nvPr></p:nvSpPr><p:spPr/>"#);
    text::write(&mut w, notes, lists);
    b.add(&name, &format!("{TYPE}notesSlide+xml"), w.finish());
}

const MAP: &str = r#"<p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/>"#;
