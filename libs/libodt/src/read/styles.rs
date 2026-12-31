// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Styles with names, and automatic ones that stand for formatting in the text.

use super::props::{self, Breaks};
use super::{lists, State};
use crate::origin::Known;
use crate::value::{self, is_true};
use crate::{Error, NAMES};
use alloc::{collections::BTreeMap, rc::Rc, string::String, vec::Vec};
use libdocument::{Colour, Length, Letters, Para, Style, StyleId, StyleKind};
use libopc::xml::{Reader, Tag};

/// Formatting that a piece of the text names
#[derive(Clone, Debug, Default)]
pub struct Automatic {
    pub parent: Option<StyleId>,
    pub letters: Letters,
    pub para: Para,
    pub breaks: Breaks,
    /// The page style that begins with this paragraph or table
    pub master: Option<String>,
    /// Properties of tables, columns, rows, cells, sections and frames
    pub others: Attributes,
    pub columns: Option<libdocument::Columns>,
}

/// Attributes by the short name of their namespace and their own one
#[derive(Clone, Debug, Default)]
pub struct Attributes(BTreeMap<(String, String), String>);

impl Attributes {
    pub fn take(&mut self, tag: &Tag) {
        self.0.extend(tag.attrs.iter().map(|a| ((a.key.0.into(), a.key.1.into()), a.value.clone().into_owned())));
    }

    pub fn get(&self, space: &str, name: &str) -> Option<&str> {
        self.0.get(&(space.into(), name.into())).map(String::as_str)
    }

    pub fn length(&self, space: &str, name: &str) -> Option<Length> {
        self.get(space, name).and_then(value::length)
    }
}

pub struct Source {
    pub family: String,
    pub name: String,
    pub xml: String,
}

/// The styles below the element that was just started, each as XML of its own.
pub fn collect(reader: &mut Reader) -> Result<Vec<Source>, Error> {
    let mut found = Vec::new();
    reader.children(|reader, tag| {
        let family = match tag.key() {
            ("style", "style") => tag.attr("style", "family").unwrap_or(""),
            ("style", "default-style") => "default",
            ("text", "list-style") => "list",
            ("text", "outline-style") => "outline",
            ("style", "page-layout") => "page-layout",
            ("number", "date-style" | "time-style") => "date",
            _ => "",
        };
        let family = String::from(family);
        let name = String::from(tag.attr("style", "name").or_else(|| tag.attr("draw", "name")).unwrap_or(""));
        found.push(Source { family, name, xml: reader.capture()? });
        Ok::<(), Error>(())
    })?;
    Ok(found)
}

fn kind(family: &str) -> Option<StyleKind> {
    match family {
        "paragraph" => Some(StyleKind::Paragraph),
        "text" => Some(StyleKind::Letters),
        _ => None,
    }
}

/// Reads the children of a style. `parent` is known already.
fn content(reader: &mut Reader, state: &mut State, parent: Option<StyleId>) -> Result<Automatic, Error> {
    let mut found = Automatic { parent, ..Default::default() };
    let below = state.doc.styles.look(parent).size;
    reader.children(|reader, tag| {
        match tag.key() {
            ("style", "text-properties") => found.letters = props::letters(&tag, state, below),
            ("style", "paragraph-properties") => (found.para, found.breaks) = props::para(reader, &tag, state)?,
            ("style", _) => {
                found.others.take(&tag);
                reader.children(|reader, tag| {
                    if tag.key() == ("style", "columns") {
                        found.columns = Some(super::page::columns(reader, &tag)?);
                    }
                    Ok::<(), Error>(())
                })?;
            }
            _ => {}
        }
        Ok::<(), Error>(())
    })?;
    Ok(found)
}

/// The common styles, parents before children.
pub fn common(sources: Vec<Source>, state: &mut State) -> Result<(), Error> {
    // The usual values of the format, which are not those of the model.
    state.doc.styles.para = Para { widows: Some(false), ..Default::default() };
    let mut waiting: BTreeMap<(String, String), (Source, Option<String>)> = BTreeMap::new();
    let mut order = Vec::new();
    let mut list_styles = Vec::new();
    for source in sources {
        let mut reader = Reader::new(&source.xml, NAMES);
        let tag = reader.root()?;
        match &*source.family {
            "default" if tag.attr("style", "family") == Some("paragraph") => {
                let found = content(&mut reader, state, None)?;
                state.doc.styles.letters.put(&found.letters);
                state.doc.styles.para.put(&found.para);
                let left = state.doc.styles.para.left.unwrap_or(0);
                state.move_tabs_of_defaults(left);
                state.tab_of(&source.xml)?;
                let value = (state.doc.styles.letters.clone(), state.doc.styles.para.clone());
                state.known_defaults = Some(Known { value, xml: source.xml });
            }
            "paragraph" | "text" => {
                let parent = tag.attr("style", "parent-style-name").filter(|name| !name.is_empty()).map(String::from);
                let key = (source.family.clone(), source.name.clone());
                order.push(key.clone());
                waiting.insert(key, (source, parent));
            }
            "list" => list_styles.push(source),
            "outline" => {
                lists::outline(&source, state)?;
                state.others.push(source.xml);
            }
            "date" => {
                super::fields::pattern(&source, state)?;
                state.others.push(source.xml);
            }
            _ => state.others.push(source.xml),
        }
    }
    let mut next = Vec::new();
    for key in order {
        // Climbs to the first parent that is not read yet. Every step takes one away,
        // so a circle ends as well.
        let mut at = Some(key);
        while let Some(key) = at.take() {
            let Some((source, parent)) = waiting.remove(&key) else { continue };
            at = parent.as_ref().map(|name| (key.0.clone(), name.clone())).filter(|key| waiting.contains_key(key));
            next.push((source, parent));
        }
        while let Some((source, parent)) = next.pop() {
            one(source, parent, state)?;
        }
    }
    // They name styles for letters.
    for source in list_styles {
        lists::shape(source, true, state)?;
    }
    state.doc.styles.usual = state.styles.get(&("paragraph".into(), "Standard".into())).copied();
    let follows = core::mem::take(&mut state.follows);
    for (id, name) in follows {
        let next = state.styles.get(&("paragraph".into(), name)).copied();
        state.doc.styles.list[id.0 as usize].next = next;
        let style = &state.doc.styles.list[id.0 as usize];
        if let Some(known) = state.known_styles.get_mut(&("paragraph".into(), style.key.clone())) {
            known.value.next = next;
        }
    }
    Ok(())
}

fn one(source: Source, parent: Option<String>, state: &mut State) -> Result<(), Error> {
    let key = (source.family.clone(), source.name.clone());
    let parent = parent.and_then(|name| state.styles.get(&(source.family.clone(), name)).copied());
    let mut reader = Reader::new(&source.xml, NAMES);
    let tag = reader.root()?;
    let mut found = content(&mut reader, state, parent)?;
    let left = found.para.left.unwrap_or_else(|| state.doc.styles.shape(parent).left);
    if state.tabs_from_indent {
        props::move_tabs(&mut found.para, left);
    }
    let level = tag.attr("style", "default-outline-level").and_then(value::number);
    found.para.outline = level.map(|level| if level > 0 { (level - 1).min(8) as u8 } else { 9 });
    let id = state.doc.styles.add(Style {
        key: source.name.clone(),
        name: tag.attr("style", "display-name").map_or_else(|| shown_name(&source.name), String::from),
        kind: kind(&source.family).unwrap_or_default(),
        parent,
        next: None,
        letters: found.letters,
        para: found.para,
        shown: !is_true(tag.attr("style", "hidden").or_else(|| tag.attr("loext", "hidden"))),
    });
    if let Some(next) = tag.attr("style", "next-style-name").filter(|_| source.family == "paragraph") {
        state.follows.push((id, next.into()));
    }
    state.styles.insert(key.clone(), id);
    let value = state.doc.styles.list[id.0 as usize].clone();
    state.known_styles.insert(key, Known { value, xml: source.xml });
    Ok(())
}

/// "Heading_20_1" as "Heading 1"
fn shown_name(name: &str) -> String {
    let mut out = String::new();
    let mut rest = name;
    while let Some(at) = rest.find('_') {
        out += &rest[..at];
        rest = &rest[at + 1..];
        let code = rest.split_once('_').and_then(|(hex, after)| Some((char::from_u32(u32::from_str_radix(hex, 16).ok()?)?, after)));
        match code {
            Some((letter, after)) if !letter.is_control() => {
                out.push(letter);
                rest = after;
            }
            _ => out.push('_'),
        }
    }
    out + rest
}

/// Automatic styles of one part
pub fn automatic(sources: Vec<Source>, part: usize, state: &mut State) -> Result<(), Error> {
    for source in sources {
        match &*source.family {
            "list" => {
                let (name, xml) = (source.name.clone(), source.xml.clone());
                lists::shape(source, false, state)?;
                state.known_automatic[part].insert(("list".into(), name), xml);
                continue;
            }
            "page-layout" => super::page::layout(&source, state)?,
            "date" => super::fields::pattern(&source, state)?,
            "" => {}
            family => {
                let mut reader = Reader::new(&source.xml, NAMES);
                let tag = reader.root()?;
                let parent = tag.attr("style", "parent-style-name").and_then(|name| state.styles.get(&(family.into(), name.into()))).copied();
                let mut found = content(&mut reader, state, parent)?;
                found.master = tag.attr("style", "master-page-name").filter(|name| !name.is_empty()).map(String::from);
                state.automatic[part].insert((family.into(), source.name.clone()), Rc::new(found));
            }
        }
        state.known_automatic[part].insert((source.family, source.name), source.xml);
    }
    Ok(())
}

/// The letters that a style and its parents set.
pub fn set_by(state: &State, id: Option<StyleId>) -> Letters {
    let mut line = Vec::new();
    let mut next = id;
    while let Some(style) = next.and_then(|id| state.doc.styles.get(id)).filter(|_| line.len() < 24) {
        line.push(&style.letters);
        next = style.parent;
    }
    let mut all = Letters::default();
    line.into_iter().rev().for_each(|letters| all.put(letters));
    all
}

/// Takes away everything that `other` sets as well.
pub fn without(own: &mut Letters, other: &Letters) {
    macro_rules! each {
        ($($name:ident)*) => { $(if other.$name.is_some() { own.$name = None; })* };
    }
    each!(font size bold italic strike underline shift caps small_caps hidden colour ground spacing language);
}

impl State<'_> {
    fn move_tabs_of_defaults(&mut self, left: Length) {
        if self.tabs_from_indent {
            props::move_tabs(&mut self.doc.styles.para, left);
        }
    }

    /// The distance of tab stops stands with the usual paragraph.
    fn tab_of(&mut self, xml: &str) -> Result<(), Error> {
        let mut reader = Reader::new(xml, NAMES);
        reader.root()?;
        reader.children(|_, tag| {
            if let Some(tab) = tag.attr("style", "tab-stop-distance").and_then(value::length) {
                self.doc.tab = tab.max(0);
            }
            Ok(())
        })
    }

    pub fn find(&self, family: &str, name: Option<&str>) -> Option<Rc<Automatic>> {
        let key = (String::from(family), String::from(name?));
        self.automatic[self.part].get(&key).or_else(|| self.automatic[1 - self.part].get(&key)).cloned()
    }

    /// The common style and the formatting that a name in the text stands for.
    pub fn named(&self, family: &str, name: Option<&str>) -> Rc<Automatic> {
        self.find(family, name).unwrap_or_else(|| {
            let parent = name.and_then(|name| self.styles.get(&(family.into(), name.into()))).copied();
            Rc::new(Automatic { parent, ..Default::default() })
        })
    }

    pub fn page_colour(&mut self, colour: Option<Colour>) {
        if let (Some(colour @ Colour::Rgb(_)), Colour::Auto) = (colour, self.doc.ground) {
            self.doc.ground = colour;
        }
    }
}
