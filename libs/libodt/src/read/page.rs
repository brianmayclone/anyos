// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Page styles: size and margins of the paper, headers and footers.

use super::styles::Source;
use super::{body, props, State};
use crate::kept::Mark;
use crate::origin::{Known, Layout, Master};
use crate::value::{colour, length, number, number_kind};
use crate::{Error, NAMES};
use alloc::{rc::Rc, string::String, vec};
use libdocument::{Block, Columns, Loss, Margins, Section, SectionStart};
use libopc::xml::{Reader, Tag};

/// Reads `style:columns`, which was just started.
pub fn columns(reader: &mut Reader, tag: &Tag) -> Result<Columns, Error> {
    let count = tag.attr("fo", "column-count").and_then(number).unwrap_or(1).clamp(1, 45) as u8;
    let mut found = Columns { count, gap: tag.attr("fo", "column-gap").and_then(length).unwrap_or(0).max(0), line: false };
    reader.children(|_, tag| {
        if tag.key() == ("style", "column-sep") {
            // LibreOffice writes the style "none" for a line that it shows.
            found.line = tag.attr("style", "width").and_then(length).unwrap_or(0) > 0;
        }
        Ok::<(), Error>(())
    })?;
    if found.count == 1 {
        found = Columns::default();
    }
    Ok(found)
}

pub fn layout(source: &Source, state: &mut State) -> Result<(), Error> {
    let mut found = Layout::default();
    let mut ground = None;
    // Height of the header and the footer with their distance to the text
    let mut heights = [None, None];
    let mut reader = Reader::new(&source.xml, NAMES);
    reader.root()?;
    reader.children(|reader, tag| {
        let part = match tag.key() {
            ("style", "page-layout-properties") => {
                let page = &mut found.page;
                let fo = |name: &str| tag.attr("fo", name).and_then(length).filter(|size| *size > 0);
                (page.width, page.height) = (fo("page-width").unwrap_or(page.width), fo("page-height").unwrap_or(page.height));
                let margin = |name: &str| props::side(&tag, "margin", name).and_then(length).unwrap_or(0).max(0);
                (page.top, page.bottom, page.left, page.right) = (margin("top"), margin("bottom"), margin("left"), margin("right"));
                page.gutter = tag.attr("loext", "margin-gutter").and_then(length).unwrap_or(0).max(0);
                page.borders = props::borders(&tag, state).map(props::around).unwrap_or_default();
                found.number_kind = tag.attr("style", "num-format").map(number_kind).unwrap_or_default();
                ground = tag.attr("fo", "background-color").and_then(colour);
                return reader.children(|reader, tag| {
                    match tag.key() {
                        ("style", "columns") => found.columns = columns(reader, &tag)?,
                        ("style", "background-image") if tag.attr("xlink", "href").is_some() => state.lose_named("Pictures behind the text"),
                        _ => {}
                    }
                    Ok(())
                });
            }
            ("style", "header-style") => 0,
            ("style", "footer-style") => 1,
            _ => return Ok(()),
        };
        reader.children(|_, tag| {
            let size = |space: &str, name: &str| tag.attr(space, name).and_then(length);
            heights[part] = Some(size("fo", "min-height").or_else(|| size("svg", "height")).unwrap_or(0).max(0));
            Ok::<(), Error>(())
        })
    })?;
    // In the file the margin ends where the header begins.
    (found.page.header, found.page.footer) = (found.page.top, found.page.bottom);
    found.page.top += heights[0].unwrap_or(0);
    found.page.bottom += heights[1].unwrap_or(0);
    state.page_colour(ground);
    state.layouts.insert(source.name.clone(), Known { value: found, xml: source.xml.clone() });
    Ok(())
}

/// One page style. `parts` are the usual one, the one for left and for first pages.
#[derive(Clone, Default)]
pub struct Page {
    layout: String,
    next: Option<String>,
    headers: [Option<usize>; 3],
    footers: [Option<usize>; 3],
}

/// Reads `office:master-styles`, which was just started.
pub fn masters(reader: &mut Reader, state: &mut State) -> Result<(), Error> {
    reader.children(|reader, tag| {
        if tag.key() != ("style", "master-page") {
            state.others_of_masters.push(reader.capture()?);
            return Ok::<(), Error>(());
        }
        let name = String::from(tag.attr("style", "name").unwrap_or(""));
        let layout = String::from(tag.attr("style", "page-layout-name").unwrap_or(""));
        let next = tag.attr("style", "next-style-name").filter(|next| *next != name).map(String::from);
        let title = tag.attr("style", "display-name").map(String::from);
        let xml = reader.capture()?;
        let mut page = Page { layout: layout.clone(), next, ..Default::default() };
        let mut inner = Reader::new(&xml, NAMES);
        inner.root()?;
        inner.children(|reader, tag| {
            let (header, place) = match tag.key().1 {
                "header" => (true, 0),
                "header-left" => (true, 1),
                "header-first" => (true, 2),
                "footer" => (false, 0),
                "footer-left" => (false, 1),
                "footer-first" => (false, 2),
                _ => return Ok(()),
            };
            let is_hidden = tag.attr("style", "display") == Some("false");
            let blocks = body::story(reader, state)?;
            if is_hidden {
                if !blocks.iter().all(|block| matches!(block, Block::Paragraph(p) if p.is_empty())) {
                    state.doc.lose(Loss::Other("Hidden headers and footers".into()));
                }
                return Ok(());
            }
            let story = state.story(blocks, "", "");
            let places = if header { &mut page.headers } else { &mut page.footers };
            places[place] = Some(story);
            Ok::<(), Error>(())
        })?;
        state.first_master.get_or_insert_with(|| name.clone());
        state.known_masters.insert(name.clone(), Master { layout, title, xml });
        state.pages.insert(name, page);
        Ok(())
    })?;
    let pages = state.pages.values();
    state.doc.even_differs = pages.clone().any(|page| page.headers[1].is_some() || page.footers[1].is_some());
    state.has_margins = [
        pages.clone().any(|page| page.headers.iter().any(Option::is_some)),
        pages.clone().any(|page| page.footers.iter().any(Option::is_some)),
    ];
    Ok(())
}

impl State<'_> {
    /// The page style with this name, or the first one, as a section.
    pub fn page(&mut self, name: Option<&str>) -> Section {
        let name = name.filter(|name| self.pages.contains_key(*name)).map(String::from).or_else(|| {
            let standard = self.pages.contains_key("Standard").then(|| "Standard".into());
            standard.or_else(|| self.first_master.clone())
        });
        let Some((name, page)) = name.and_then(|name| Some((name.clone(), self.pages.get(&name)?.clone()))) else {
            return Section::default();
        };
        let layout = self.layouts.get(&page.layout).map(|known| known.value.clone()).unwrap_or_default();
        let mut section = Section {
            page: layout.page,
            columns: layout.columns,
            number_kind: layout.number_kind,
            kept: Some(Mark::Rest(vec![("page".into(), name)], String::new()).keep("")),
            ..Default::default()
        };
        let next = page.next.as_ref().and_then(|name| self.pages.get(name)).cloned();
        if let Some(next) = next {
            // The page style is for one page, all others have the next one.
            let other = self.layouts.get(&next.layout).map(|known| known.value.clone()).unwrap_or_default();
            if other.page != section.page || other.columns != section.columns || next.next.is_some() {
                self.lose_named("Different kinds of pages after each other");
            }
            section.first_differs = true;
            section.headers = self.margins(&next.headers, true, page.headers[0]);
            section.footers = self.margins(&next.footers, false, page.footers[0]);
            (section.page, section.columns, section.number_kind) = (other.page, other.columns, other.number_kind);
            section.kept = Some(Mark::Rest(vec![("page".into(), page.next.unwrap_or_default())], String::new()).keep(""));
        } else {
            section.first_differs = page.headers[2].is_some() || page.footers[2].is_some();
            section.headers = self.margins(&page.headers, true, page.headers[2]);
            section.footers = self.margins(&page.footers, false, page.footers[2]);
        }
        if !section.first_differs {
            (section.headers.first, section.footers.first) = (None, None);
        }
        section
    }

    /// In the model a missing header is the one of the pages before, here it is none.
    fn margins(&mut self, places: &[Option<usize>; 3], header: bool, first: Option<usize>) -> Margins {
        if !self.has_margins[usize::from(!header)] {
            return Margins::default();
        }
        let mut or_empty = |story: Option<usize>| {
            Some(story.unwrap_or_else(|| *self.no_margin.get_or_insert_with(|| {
                self.doc.stories.push(Default::default());
                self.doc.stories.len() - 1
            })))
        };
        let usual = or_empty(places[0]);
        let first = or_empty(first);
        let even = if self.doc.even_differs { places[1].or(usual) } else { None };
        Margins { usual, first, even }
    }

    /// Ends the part of the text with its own pages before the next block.
    pub fn new_section(&mut self, next: Section, out: &mut alloc::vec::Vec<Block>) {
        let last = core::mem::replace(&mut self.section, next);
        if out.len() == self.section_from {
            return;
        }
        if !matches!(out.last(), Some(Block::Paragraph(_))) {
            // Only a paragraph can end a section. This one does not go to the file.
            let mut glue = libdocument::Paragraph::default();
            glue.push_object(libdocument::Object::Kept(Mark::Xml(String::new()).keep("")), Default::default());
            glue.mark.size = Some(2);
            glue.own.after = Some(0);
            out.push(Block::Paragraph(Rc::new(glue)));
        }
        if let Some(Block::Paragraph(end)) = out.last_mut() {
            Rc::make_mut(end).section = Some(Rc::new(last));
        }
        self.section_from = out.len();
    }

    /// The pages stay, only the columns change. `start` is how the file begins the part.
    pub fn same_page(&self, columns: Columns, start: Option<&str>) -> Section {
        let mut attrs = match self.section.kept.as_deref().and_then(Mark::of) {
            Some(Mark::Rest(attrs, _)) => attrs,
            _ => vec![],
        };
        attrs.retain(|(name, _)| name == "page");
        attrs.extend(start.map(|xml| ("section".into(), xml.into())));
        let kept = Some(Mark::Rest(attrs, String::new()).keep(""));
        Section { start: SectionStart::Continuous, columns, number: None, kept, ..self.section.clone() }
    }
}
