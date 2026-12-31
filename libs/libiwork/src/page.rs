// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Pages, columns, headers and footers.

use crate::letters::points;
use crate::proto::Message;
use crate::store::kind;
use crate::text::Reader;
use crate::value::Signs;
use crate::Error;
use alloc::{rc::Rc, vec::Vec};
use libdocument::length::POINT;
use libdocument::*;

const MOST_SECTIONS: usize = 10_000;

/// Signs in numbers, from the settings of the language
pub fn signs(root: Message) -> Signs {
    let locale = root.message(15).and_then(|root| root.message(1)).and_then(|root| root.message(17));
    let sign = |id: u32, usual: char| locale.and_then(|l| l.text(id)?.chars().next()).unwrap_or(usual);
    let usual = Signs::default();
    Signs { point: sign(32, usual.point), group: sign(33, usual.group) }
}

fn setup(root: Message) -> PageSetup {
    let usual = PageSetup::default();
    let length = |id: u32, usual: Length| root.float(id).map_or(usual, |size| points(size.max(0.0)));
    let mut page = PageSetup {
        width: length(30, usual.width).max(36 * POINT),
        height: length(31, usual.height).max(36 * POINT),
        left: length(32, usual.left),
        right: length(33, usual.right),
        top: length(34, usual.top),
        bottom: length(35, usual.bottom),
        header: length(36, usual.header),
        footer: length(37, usual.footer),
        ..usual
    };
    if root.number(42) == Some(1) && page.width < page.height {
        core::mem::swap(&mut page.width, &mut page.height);
    }
    page
}

impl<'a> Reader<'a> {
    /// The sections of the body with their first letters. Another number of columns
    /// is a section here, too.
    pub fn pages(&mut self, root: Message, settings: Message, body: Message) -> Result<Vec<(u64, Rc<Section>)>, Error> {
        let entries = |id: u32| -> Vec<(u64, Option<u64>)> {
            let entry = |entry: Message| (entry.number(1).unwrap_or(0), entry.reference(2));
            let mut found: Vec<_> = body.message(id).into_iter().flat_map(|table| table.messages(1)).map(entry).collect();
            found.sort_unstable();
            found.dedup_by_key(|(at, _)| *at);
            found
        };
        let (sections, layouts) = (entries(17), entries(12));
        let mut starts: Vec<u64> = sections.iter().chain(&layouts).map(|(at, _)| *at).collect();
        starts.push(0);
        starts.sort_unstable();
        starts.dedup();
        if starts.len() > MOST_SECTIONS {
            return Err(Error::TooLarge);
        }
        let page = setup(root);
        let value = |list: &[(u64, Option<u64>)], at: u64| list[..list.partition_point(|(start, _)| *start <= at)].iter().rev().find_map(|(_, id)| *id);
        let mut found: Vec<(u64, Rc<Section>)> = Vec::new();
        let mut old = None;
        for at in starts {
            let mut section = Section { page: page.clone(), ..Section::default() };
            let id = value(&sections, at);
            if at > 0 && !sections.iter().any(|(start, _)| *start == at) {
                section.start = SectionStart::Continuous;
            }
            if let Some(from) = id.and_then(|id| self.store.of_kind(id, &[kind::PAGES_SECTION])) {
                section.first_differs = from.flag(18).unwrap_or(false);
                self.doc.even_differs |= from.flag(19).unwrap_or(false);
                if old != id {
                    self.margins(root, settings, from, &mut section)?;
                    // Without this flag the number goes on.
                    if from.number(21).unwrap_or(0) != 0 {
                        section.number = from.number(22).and_then(|number| i32::try_from(number).ok());
                    }
                    if from.number(20).unwrap_or(0) != 0 {
                        self.lose("Sections that begin on a left or right page");
                    }
                }
                old = id;
            }
            section.columns = value(&layouts, at).map(|id| self.columns(id)).unwrap_or_default();
            found.push((at, Rc::new(section)));
        }
        Ok(found)
    }

    fn columns(&mut self, id: u64) -> Columns {
        let chain = crate::styles::chain(self.store, id);
        let columns = chain.iter().rev().find_map(|(_, style)| style.message(11)?.message(7));
        let mut found = Columns::default();
        let Some(columns) = columns else { return found };
        if let Some(equal) = columns.message(1) {
            found.count = equal.number(1).unwrap_or(1).clamp(1, 20) as u8;
            found.gap = equal.float(2).map_or(found.gap, |gap| points(gap.max(0.0)));
        } else if let Some(other) = columns.message(2) {
            let more: Vec<Message> = other.messages(2).take(19).collect();
            found.count = more.len() as u8 + 1;
            found.gap = more.first().and_then(|gap| gap.float(1)).map_or(found.gap, |gap| points(gap.max(0.0)));
            if !more.is_empty() {
                self.lose("Columns of different widths");
            }
        }
        found
    }

    fn margins(&mut self, root: Message, settings: Message, from: Message, section: &mut Section) -> Result<(), Error> {
        let is_single = root.flag(21).unwrap_or(false);
        let mut read = |at: u32, field: u32, setting: u32| -> Result<Option<usize>, Error> {
            if settings.flag(setting) == Some(false) {
                return Ok(None);
            }
            let master = from.reference(at).and_then(|id| self.store.of_kind(id, &[kind::PAGES_MASTER]));
            let parts: Vec<u64> = master.into_iter().flat_map(|master| master.references(field)).take(3).collect();
            let blocks = self.margin(&parts, is_single, &section.page)?;
            // An empty one is needed all the same: it hides the one of the section before.
            self.doc.stories.push(Story { blocks, ..Story::default() });
            Ok(Some(self.doc.stories.len() - 1))
        };
        // The usual pages are those with odd numbers.
        (section.headers.usual, section.footers.usual) = (read(25, 1, 2)?, read(25, 2, 3)?);
        (section.headers.even, section.footers.even) = (section.headers.usual, section.footers.usual);
        if from.flag(19).unwrap_or(false) {
            (section.headers.even, section.footers.even) = (read(24, 1, 2)?, read(24, 2, 3)?);
        }
        if from.flag(28).unwrap_or(false) {
            section.first_differs = true;
        } else if section.first_differs {
            (section.headers.first, section.footers.first) = (read(23, 1, 2)?, read(23, 2, 3)?);
        }
        if section.first_differs && section.headers.first.is_none() {
            let hidden = self.doc.stories.len();
            self.doc.stories.push(Story { blocks: alloc::vec![Block::Paragraph(Rc::default())], ..Story::default() });
            (section.headers.first, section.footers.first) = (Some(hidden), Some(hidden));
        }
        for id in [23, 24, 25] {
            let master = from.reference(id).and_then(|id| self.store.of_kind(id, &[kind::PAGES_MASTER]));
            if master.is_some_and(|master| master.references(3).next().is_some()) {
                self.lose("Objects in the background of all pages");
            }
        }
        Ok(())
    }

    /// The left, middle and right part of a header become one paragraph with tabs.
    fn margin(&mut self, parts: &[u64], is_single: bool, page: &PageSetup) -> Result<Vec<Block>, Error> {
        let mut stories = Vec::new();
        for part in parts {
            stories.push(self.story(*part, None)?);
        }
        let has_text = |blocks: &Vec<Block>| blocks.iter().any(|b| !matches!(b, Block::Paragraph(p) if p.is_empty()));
        let filled = stories.iter().filter(|blocks| has_text(blocks)).count();
        if is_single || filled == 0 {
            let first = stories.into_iter().find(has_text).unwrap_or_default();
            return Ok(if first.is_empty() { alloc::vec![Block::Paragraph(Rc::default())] } else { first });
        }
        let is_line = |blocks: &Vec<Block>| matches!(&blocks[..], [] | [Block::Paragraph(_)]);
        let sides = [Align::Left, Align::Centre, Align::Right];
        if filled == 1 || !stories.iter().all(is_line) {
            let mut all = Vec::new();
            for (blocks, side) in stories.into_iter().zip(sides).filter(|(blocks, _)| has_text(blocks)) {
                all.extend(blocks.into_iter().map(|block| match block {
                    Block::Paragraph(mut paragraph) => {
                        Rc::make_mut(&mut paragraph).own.align = Some(side);
                        Block::Paragraph(paragraph)
                    }
                    other => other,
                }));
            }
            return Ok(all);
        }
        let width = (page.width - page.left - page.right).max(0);
        let mut line = Paragraph::default();
        for (n, blocks) in stories.into_iter().enumerate() {
            let Some(Block::Paragraph(part)) = blocks.into_iter().next() else { continue };
            if n == 0 {
                (line.style, line.own, line.mark) = (part.style, part.own.clone(), part.mark.clone());
                line.own.align = Some(Align::Left);
            } else {
                line.push("\t", Span { own: Rc::new(line.mark.clone()), ..Span::default() });
            }
            let end = line.text().len();
            line.replace(end..end, &part);
        }
        let tab = |at, kind| Tab { at, kind, leader: None };
        line.own.tabs = Some(alloc::vec![tab(width / 2, TabKind::Centre), tab(width, TabKind::Right)]);
        Ok(alloc::vec![Block::Paragraph(Rc::new(line))])
    }
}
