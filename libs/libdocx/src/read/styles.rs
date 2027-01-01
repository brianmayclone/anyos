// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Styles and the fonts of the theme.

use super::table_style::{self, TableLook};
use super::{letters, State};
use crate::kept::capture;
use crate::origin::{kind_number, Known};
use crate::value::{attr_number, on};
use crate::{Error, NAMES};
use alloc::{collections::BTreeMap, rc::Rc, string::String, vec::Vec};
use libdocument::{Letters, Para, Style, StyleKind};
use libopc::xml::{decode, Reader};

const MOST_STYLES: usize = 20_000;

#[derive(Default)]
pub struct Theme {
    major: Option<Rc<str>>,
    minor: Option<Rc<str>>,
}

impl Theme {
    pub fn read(bytes: &[u8]) -> Result<Theme, Error> {
        let text = decode(bytes)?;
        let mut reader = Reader::new(&text, NAMES);
        let (mut theme, mut major) = (Theme::default(), false);
        while let Some(event) = reader.more()? {
            let libopc::xml::Event::Start(tag) = event else { continue };
            match tag.key() {
                ("a", "majorFont") => major = true,
                ("a", "minorFont") => major = false,
                ("a", "latin") => {
                    let font = tag.attr("", "typeface").filter(|name| !name.is_empty() && !name.starts_with('+')).map(Rc::from);
                    let place = if major { &mut theme.major } else { &mut theme.minor };
                    *place = place.take().or(font);
                }
                _ => {}
            }
        }
        Ok(theme)
    }

    /// For names such as "minorHAnsi".
    pub fn font(&self, name: &str) -> Option<Rc<str>> {
        if name.starts_with("major") { self.major.clone() } else { self.minor.clone() }
    }
}

/// A style before it is understood
pub struct Source {
    kind: StyleKind,
    key: String,
    default: bool,
    xml: String,
    /// Its own list, for `w:numStyleLink`
    pub list: Option<i64>,
}

/// First pass: what styles there are.
pub fn collect(bytes: &[u8], state: &mut State) -> Result<Vec<Source>, Error> {
    let text = decode(bytes)?;
    let mut reader = Reader::new(&text, NAMES);
    let mut all: Vec<Source> = Vec::new();
    reader.root()?;
    reader.children(|reader, tag| {
        match tag.key() {
            ("w", "docDefaults") => state.defaults = capture(reader)?,
            ("w", "latentStyles") => state.latent = capture(reader)?,
            ("w", "style") => {
                let kind = match tag.attr("w", "type") {
                    Some("character") => StyleKind::Letters,
                    Some("table") => StyleKind::Table,
                    Some("numbering") => StyleKind::List,
                    _ => StyleKind::Paragraph,
                };
                let Some(key) = tag.attr("w", "styleId").map(String::from) else { return Ok(()) };
                let default = tag.attr("w", "default").is_some_and(|v| crate::value::is_on(Some(v)));
                if all.len() == MOST_STYLES {
                    return Err(Error::Package(libopc::Error::TooLarge));
                }
                let xml = capture(reader)?;
                let style = Style { key: key.clone(), kind, ..Default::default() };
                // The first one of a name counts.
                if let alloc::collections::btree_map::Entry::Vacant(place) = state.styles.entry((kind_number(kind), key.clone())) {
                    let id = state.doc.styles.add(style);
                    place.insert(id);
                    let list = list_of(&xml)?;
                    all.push(Source { kind, key, default, xml, list });
                }
            }
            _ => {}
        }
        Ok(())
    })?;
    Ok(all)
}

fn list_of(xml: &str) -> Result<Option<i64>, Error> {
    let mut reader = Reader::new(xml, NAMES);
    let mut list = None;
    while let Some(event) = reader.more()? {
        if let libopc::xml::Event::Start(tag) = event {
            if tag.key() == ("w", "numId") {
                list = attr_number(&tag, "val");
            }
        }
    }
    Ok(list)
}

/// Second pass, when lists and all names are known.
pub fn read(sources: Vec<Source>, state: &mut State) -> Result<(), Error> {
    let (own, para) = defaults(state)?;
    state.doc.styles.letters = own.clone();
    state.doc.styles.para = para.clone();
    if !state.defaults.is_empty() {
        let xml = core::mem::take(&mut state.defaults);
        state.known_defaults = Some(Known { value: (own, para), xml });
    }
    let mut looks: BTreeMap<u32, TableLook> = BTreeMap::new();
    // Losses in a style count only when it is changed; the file keeps its own form.
    let losses = state.doc.losses.clone();
    for source in &sources {
        let id = state.styles[&(kind_number(source.kind), source.key.clone())];
        let mut style = Style { key: source.key.clone(), kind: source.kind, ..Default::default() };
        let mut names = [None, None];
        let (mut hidden, mut listed) = (false, false);
        let mut look = TableLook::default();
        let mut reader = Reader::new(&source.xml, NAMES);
        reader.root()?;
        reader.children(|reader, tag| {
            let val = tag.attr("w", "val");
            match tag.key() {
                ("w", "name") => style.name = val.unwrap_or("").into(),
                ("w", "basedOn") => names[0] = val.map(String::from),
                ("w", "next") => names[1] = val.map(String::from),
                ("w", "semiHidden") => hidden = on(&tag),
                ("w", "qFormat") => listed = on(&tag),
                ("w", "rPr") => style.letters = letters::letters(reader, state)?.0,
                ("w", "pPr") => {
                    style.para = letters::para(reader, state, |_, _| Ok(()))?.own;
                    // A style without a level has the one that names it.
                    if let Some(Some(item)) = &mut style.para.item {
                        if let Some(level) = state.style_levels.get(&(item.list, source.key.clone())) {
                            item.level = *level;
                        }
                    }
                }
                ("w", "tblPr" | "tcPr" | "tblStylePr") => table_style::read(reader, &tag, state, &mut look)?,
                _ => {}
            }
            Ok::<(), Error>(())
        })?;
        style.shown = listed && !hidden;
        style.parent = names[0].as_deref().and_then(|key| state.style(source.kind, key)).filter(|parent| *parent != id);
        style.next = names[1].as_deref().and_then(|key| state.style(source.kind, key));
        if source.default && source.kind == StyleKind::Paragraph && state.doc.styles.usual.is_none() {
            state.doc.styles.usual = Some(id);
        }
        if source.kind == StyleKind::Table {
            look.letters = style.letters.clone();
            look.para = style.para.clone();
            looks.insert(id.0, look);
        }
        let key = (kind_number(source.kind), source.key.clone());
        state.known_styles.insert(key, Known { value: style.clone(), xml: source.xml.clone() });
        state.doc.styles.list[id.0 as usize] = style;
    }
    state.doc.losses = losses;
    state.table_looks = table_style::inherit(looks, &state.doc.styles);
    Ok(())
}

/// Without a word of the file, Word takes Times New Roman with 10 points.
fn defaults(state: &mut State) -> Result<(Letters, Para), Error> {
    let mut own = Letters { font: Some(Rc::from("Times New Roman")), size: Some(20), ..Default::default() };
    let mut para = Para::default();
    let xml = state.defaults.clone();
    if xml.is_empty() {
        return Ok((own, para));
    }
    let mut reader = Reader::new(&xml, NAMES);
    reader.root()?;
    reader.children(|reader, _| {
        reader.children(|reader, tag| {
            match tag.key() {
                ("w", "rPr") => own.put(&letters::letters(reader, state)?.0),
                ("w", "pPr") => para = letters::para(reader, state, |_, _| Ok(()))?.own,
                _ => {}
            }
            Ok::<(), Error>(())
        })
    })?;
    Ok((own, para))
}

impl Source {
    pub fn is_list(&self, key: &str) -> bool {
        self.kind == StyleKind::List && self.key == key
    }
}
