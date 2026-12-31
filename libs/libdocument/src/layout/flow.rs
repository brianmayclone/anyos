// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Fills pages with the body of a document, column by column.

use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;

use super::builder::{around, decorate, hinders, same_box, Areas, Builder};
use super::line::{Break, Broken};
use super::measure::Rect;
use super::page::{Address, Item, Page, Strip};
use crate::format::{Border, Shape};
use crate::length::{Length, CENTIMETRE, POINT, TWIP};
use crate::list::number;
use crate::model::{Block, NoteKind, Object, Wrap};
use crate::page::{Margins, Section, SectionStart};
use crate::style::StyleId;
use crate::text::Paragraph;

/// Documents end here, whatever a file says.
pub const MOST_PAGES: usize = 5000;
/// Paragraphs that are kept together with the one after them.
const CHAIN: usize = 40;
/// Above the notes at the bottom of a page.
const NOTE_GAP: Length = 6 * POINT;

/// A section whose missing headers come from the ones before.
pub struct Whole {
    pub section: Rc<Section>,
    pub headers: Margins,
    pub footers: Margins,
}

pub fn sections(builder: &Builder) -> Vec<Whole> {
    let ends = builder.document.body.iter().filter_map(|b| match b {
        Block::Paragraph(p) => p.section.clone(),
        _ => None,
    });
    let mut all: Vec<Whole> = Vec::new();
    for section in ends.chain([builder.document.section.clone()]) {
        let fill = |own: Margins, before: Option<Margins>| {
            let before = before.unwrap_or_default();
            Margins { usual: own.usual.or(before.usual), first: own.first.or(before.first), even: own.even.or(before.even) }
        };
        let headers = fill(section.headers, all.last().map(|w| w.headers));
        let footers = fill(section.footers, all.last().map(|w| w.footers));
        all.push(Whole { section, headers, footers });
    }
    all
}

/// The part of a page that is filled now.
struct Column {
    number: usize,
    x: Length,
    w: Length,
    y: Length,
    bottom: Length,
    /// Nothing is in it yet.
    fresh: bool,
    /// It began because the one before was full.
    full: bool,
}

pub struct Flow<'b, 'a> {
    builder: &'b mut Builder<'a>,
    sections: &'b [Whole],
    at: usize,
    /// The first page of the section.
    first: bool,
    /// Where the columns of the section begin on this page.
    top: Length,
    column: Column,
    pages: Vec<Page>,
    taken: Vec<(Rect, Wrap)>,
    notes: Vec<Strip>,
    after: Length,
    last: Option<(Shape, Option<StyleId>)>,
}

impl<'b, 'a> Flow<'b, 'a> {
    pub fn run(builder: &'b mut Builder<'a>, sections: &'b [Whole]) -> Vec<Page> {
        let column = Column { number: 0, x: 0, w: 0, y: 0, bottom: 0, fresh: true, full: false };
        let mut flow = Flow {
            builder,
            sections,
            at: 0,
            first: true,
            top: 0,
            column,
            pages: Vec::new(),
            taken: Vec::new(),
            notes: Vec::new(),
            after: 0,
            last: None,
        };
        flow.page();
        let document = flow.builder.document;
        flow.blocks(&document.body, 0);
        let ends: Vec<usize> = notes_of(&document.body, NoteKind::End);
        if !ends.is_empty() {
            flow.after = 0;
            flow.column.y += 2 * NOTE_GAP;
            let line = Rect { x: flow.column.x, y: flow.column.y - NOTE_GAP, w: 5 * CENTIMETRE, h: POINT / 2 };
            flow.put(Item::Rule { area: line, border: Border { width: POINT / 2, ..Default::default() } });
            for story in ends {
                if let Some(own) = document.stories.get(story) {
                    flow.blocks(&own.blocks, story + 1);
                }
            }
        }
        flow.close_page();
        flow.pages
    }

    fn section(&self) -> &'b Whole {
        &self.sections[self.at.min(self.sections.len() - 1)]
    }

    fn put(&mut self, item: Item) {
        if let Some(page) = self.pages.last_mut() {
            page.items.push(item);
        }
    }

    fn close_page(&mut self) {
        let notes = core::mem::take(&mut self.notes);
        let Some(page) = self.pages.last_mut() else { return };
        let height: Length = notes.iter().map(|n| n.height).sum();
        let mut y = page.text.bottom() - height;
        if !notes.is_empty() {
            let area = Rect { x: page.text.x, y: y - NOTE_GAP / 2, w: 5 * CENTIMETRE.min(page.text.w / 5), h: POINT / 2 };
            page.items.push(Item::Rule { area, border: Border { width: POINT / 2, ..Default::default() } });
        }
        for note in notes {
            let mut all = Strip { items: core::mem::take(&mut page.items), cells: core::mem::take(&mut page.cells), height: 0 };
            let own = note.height;
            all.take(note, page.text.x, y);
            (page.items, page.cells) = (all.items, all.cells);
            y += own;
        }
    }

    /// Begins a page of the section.
    fn page(&mut self) {
        self.close_page();
        let whole = self.section();
        let setup = &whole.section.page;
        let last = self.pages.last().map_or(0, |p| p.number);
        let begins = self.first.then_some(whole.section.number).flatten();
        let number_here = begins.unwrap_or(last.saturating_add(1));
        let (width, height) = (setup.width.clamp(CENTIMETRE, 200 * CENTIMETRE), setup.height.clamp(CENTIMETRE, 200 * CENTIMETRE));
        let mut page = Page {
            number: number_here,
            shown: number(whole.section.number_kind, number_here),
            width,
            height,
            section: self.at,
            ..Default::default()
        };
        let left = (setup.left + setup.gutter).clamp(0, width - CENTIMETRE / 2);
        let w = (width - left - setup.right.max(0)).max(CENTIMETRE / 2);
        self.builder.page = Some(page.shown.clone());
        // A high header pushes the text down.
        let mut above = 0;
        let mut below = 0;
        if let Some(header) = self.header(false, number_here) {
            above = setup.header + header.height;
        }
        if let Some(footer) = self.header(true, number_here) {
            below = setup.footer + footer.height;
        }
        let top = setup.top.abs().max(if setup.top < 0 { 0 } else { above }).min(height / 2);
        let bottom = (height - setup.bottom.abs().max(if setup.bottom < 0 { 0 } else { below })).max(top + CENTIMETRE);
        page.text = Rect { x: left, y: top, w, h: bottom - top };
        self.first = false;
        self.pages.push(page);
        self.taken.clear();
        self.top = top;
        self.begin_column(0, bottom);
    }

    fn header(&mut self, footer: bool, number: i32) -> Option<Strip> {
        let first = self.first;
        header(self.builder, self.section(), footer, first, number)
    }

    fn begin_column(&mut self, number: usize, bottom: Length) {
        let columns = self.section().section.columns;
        let text = self.pages.last().map_or(Rect::default(), |p| p.text);
        let count = columns.count.clamp(1, 12) as Length;
        let gap = columns.gap.clamp(0, text.w / count);
        let w = ((text.w - gap * (count - 1)) / count).max(CENTIMETRE / 2);
        let x = text.x + number as Length * (w + gap);
        if number > 0 && columns.line {
            let area = Rect { x: x - gap / 2, y: self.top, w: POINT / 2, h: bottom - self.top };
            self.put(Item::Rule { area, border: Border { width: POINT / 2, ..Default::default() } });
        }
        self.column = Column { number, x, w, y: self.top, bottom, fresh: true, full: false };
        self.after = 0;
        self.last = None;
    }

    /// Goes to the next column, or to the next page if this was the last one.
    fn next(&mut self, then: Option<Break>) {
        let count = self.section().section.columns.count.max(1) as usize;
        if self.column.number + 1 < count && then != Some(Break::Page) {
            self.begin_column(self.column.number + 1, self.column.bottom);
        } else {
            self.page();
        }
        self.column.full = then.is_none();
    }

    fn end_section(&mut self) {
        self.at += 1;
        self.first = true;
        let start = self.section().section.start;
        let odd = self.pages.last().is_some_and(|p| p.number % 2 != 0);
        match start {
            SectionStart::Continuous => {
                self.top = self.column.y + self.after;
                let bottom = self.column.bottom;
                let page = self.pages.last_mut().map(|p| p.text);
                // Other margins hold from here on, the paper stays.
                if let (Some(page), Some(text)) = (self.pages.last_mut(), page) {
                    let setup = &self.sections[self.at.min(self.sections.len() - 1)].section.page;
                    let x = setup.left.clamp(0, page.width - CENTIMETRE / 2);
                    page.text = Rect { x, w: (page.width - x - setup.right.max(0)).max(CENTIMETRE / 2), ..text };
                }
                self.first = false;
                self.begin_column(0, bottom);
                self.column.fresh = self.top <= self.pages.last().map_or(0, |p| p.text.y);
            }
            SectionStart::NewColumn => self.next(Some(Break::Column)),
            SectionStart::EvenPage | SectionStart::OddPage => {
                self.page();
                if odd == (start == SectionStart::OddPage) && self.section().section.number.is_none() {
                    self.first = true;
                    self.page();
                }
            }
            SectionStart::NewPage => self.page(),
        }
    }

    fn blocks(&mut self, blocks: &[Block], story: usize) {
        for (number, block) in blocks.iter().enumerate() {
            if self.pages.len() >= MOST_PAGES {
                return;
            }
            let address = Address { story, path: Rc::new([number as u32]) };
            match block {
                Block::Paragraph(paragraph) => {
                    self.paragraph(blocks, number, &address, paragraph);
                    if story == 0 && paragraph.section.is_some() {
                        self.end_section();
                    }
                }
                Block::Table(table) => {
                    let groups = self.builder.table(table, &address, self.column.w);
                    self.table(groups);
                }
                Block::Kept(_) => {}
            }
        }
    }

    /// How much room the paragraph needs so that it may begin here.
    fn needed(&mut self, blocks: &[Block], first: usize, story: usize) -> Length {
        let mut height = 0;
        let mut after = 0;
        for (number, block) in blocks.iter().enumerate().skip(first).take(CHAIN) {
            let address = Address { story, path: Rc::new([number as u32]) };
            match block {
                Block::Paragraph(paragraph) => {
                    let (shape, broken) = self.builder.paragraph(&address, paragraph, self.column.w);
                    if number > first {
                        height += self.builder.gap(after, shape.before);
                    }
                    let lines = broken.lines.len();
                    if shape.keep_next && number + 1 < blocks.len() && paragraph.section.is_none() {
                        height += broken.height;
                        after = shape.after;
                        continue;
                    }
                    let least = if shape.keep_lines || shape.widows && lines <= 3 { lines } else if shape.widows { 2 } else { 1 };
                    return height + broken.lines[..least.min(lines)].last().map_or(0, |l| l.y + l.height);
                }
                Block::Table(table) => {
                    let groups = self.builder.table(table, &address, self.column.w);
                    let least = groups.iter().take_while(|g| g.header).count() + 1;
                    return height + after + groups.iter().take(least).map(|g| g.strip.height).sum::<Length>();
                }
                Block::Kept(_) => {}
            }
        }
        height
    }

    fn paragraph(&mut self, blocks: &[Block], number: usize, address: &Address, paragraph: &Rc<Paragraph>) {
        let (shape, broken) = self.builder.paragraph(address, paragraph, self.column.w);
        if shape.page_before && !self.column.fresh {
            self.next(Some(Break::Page));
        }
        let close = self.last.as_ref().is_some_and(|l| l.1 == paragraph.style && l.0.close && shape.close);
        let mut gap = if close { 0 } else { self.builder.gap(self.after, shape.before) };
        if self.column.fresh && self.column.full {
            gap = 0;
        }
        if !self.column.fresh {
            let need = self.needed(blocks, number, address.story);
            let room = self.column.bottom - self.column.y - gap;
            // What is higher than a page need not be kept together.
            if need > room && need <= self.column.bottom - self.top {
                self.next(None);
                gap = 0;
            }
        }
        self.column.y += gap;
        self.after = 0;
        // The width may be another one after a change of the page.
        let (shape, mut broken) = if self.column.fresh { self.builder.paragraph(address, paragraph, self.column.w) } else { (shape, broken) };
        let mut wrapped = self.anchor(address, paragraph);
        if wrapped || hinders(&self.taken, self.place(), broken.height) {
            broken = self.wrap(address, paragraph, &shape, 0);
            wrapped = true;
        }
        let same = |other: Option<&Block>, flow: &Self| matches!(other, Some(Block::Paragraph(p)) if same_box(&shape, &flow.builder.shape_of(p)));
        let above = number > 0 && self.last.is_some() && same(blocks.get(number - 1), self);
        let below = same(blocks.get(number + 1), self);
        let mut from = 0;
        let mut cut = false;
        let marks = foot_notes(paragraph);
        while from < broken.lines.len() {
            // One paragraph can have any number of page breaks.
            if self.pages.len() > MOST_PAGES {
                break;
            }
            let (count, notes) = if cut { (0, Vec::new()) } else { self.fitting(&broken, from, &marks, &shape) };
            if count == 0 {
                cut = false;
                self.next(None);
                if wrapped {
                    // The rest has other room on the new page.
                    let start = broken.lines[from].start;
                    broken = if from == 0 { self.builder.paragraph(address, paragraph, self.column.w).1 } else {
                        Rc::new(self.builder.broken(address, paragraph, &shape, self.column.w, start, |room, _| room))
                    };
                    from = 0;
                    wrapped = false;
                }
                continue;
            }
            for note in notes {
                self.column.bottom -= note.height + if self.notes.is_empty() { NOTE_GAP } else { 0 };
                self.notes.push(note);
            }
            let (first, last) = (&broken.lines[from], &broken.lines[from + count - 1]);
            let (origin, height, then) = (first.y, last.y + last.height - first.y, last.then);
            // A gap above the first line comes from a picture in the way.
            let origin = if from == 0 { 0 } else { origin };
            let height = if from == 0 { last.y + last.height } else { height };
            let area = Rect { h: height, ..self.place() };
            let ends = (from == 0 && !above, from + count == broken.lines.len() && !below);
            if let Some(page) = self.pages.last_mut() {
                decorate(&shape, area, ends, &mut page.items);
            }
            self.put(Item::Text { x: area.x, y: area.y - origin, broken: broken.clone(), lines: from..from + count, address: address.clone() });
            self.column.y += height;
            self.column.fresh = false;
            from += count;
            if then.is_some() {
                self.next(then);
            } else {
                cut = from < broken.lines.len();
            }
        }
        if !self.column.fresh {
            self.after = shape.after;
        }
        self.last = Some(((*shape).clone(), paragraph.style));
    }

    fn place(&self) -> Rect {
        Rect { x: self.column.x, y: self.column.y, w: self.column.w, h: 0 }
    }

    /// Puts the pictures of a paragraph on the page. Says whether one is in the way of its text.
    fn anchor(&mut self, address: &Address, paragraph: &Paragraph) -> bool {
        let Some(page) = self.pages.last() else { return false };
        let areas = Areas { page: Rect { x: 0, y: 0, w: page.width, h: page.height }, margin: page.text, text: self.place() };
        let mut near = false;
        for (item, room, wrap) in self.builder.floats(address, paragraph, areas) {
            self.put(item);
            near |= matches!(wrap, Wrap::Around | Wrap::Between);
            self.taken.push((room, wrap));
        }
        near
    }

    fn wrap(&mut self, address: &Address, paragraph: &Paragraph, shape: &Shape, start: usize) -> Rc<Broken> {
        let (column, taken) = (self.place(), core::mem::take(&mut self.taken));
        let broken = self.builder.broken(address, paragraph, shape, column.w, start, |room, height| around(&taken, column, column.y, room, height));
        self.taken = taken;
        Rc::new(broken)
    }

    /// How many lines fit into the column, and the notes that come with them.
    fn fitting(&mut self, broken: &Broken, from: usize, marks: &[(usize, usize)], shape: &Shape) -> (usize, Vec<Strip>) {
        let origin = if from == 0 { 0 } else { broken.lines[from].y };
        let room = self.column.bottom - self.column.y;
        let mut notes: Vec<(usize, Strip)> = Vec::new();
        let mut high = if self.notes.is_empty() { NOTE_GAP } else { 0 };
        let mut count = 0;
        for line in &broken.lines[from..] {
            let own = self.notes_in(marks, line.start..line.end);
            let more: Length = own.iter().map(|n| n.height).sum();
            let all = if notes.is_empty() && own.is_empty() { 0 } else { high + more };
            // Rounding of heights must not cost a line.
            if line.y + line.height - origin + all > room + TWIP {
                break;
            }
            high += more;
            notes.extend(own.into_iter().map(|n| (count, n)));
            count += 1;
            if line.then.is_some() {
                break;
            }
        }
        let rest = broken.lines.len() - from - count;
        let broken_here = count > 0 && broken.lines[from + count - 1].then.is_some();
        if rest > 0 && !broken_here && !self.column.fresh && shape.keep_lines && from == 0 {
            count = 0;
        }
        if rest > 0 && !broken_here && shape.widows {
            if rest == 1 && count > 1 {
                count -= 1;
            }
            if from == 0 && count == 1 && !self.column.fresh {
                count = 0;
            }
        }
        if count == 0 && self.column.fresh {
            count = 1;
        }
        notes.retain(|n| n.0 < count);
        (count, notes.into_iter().map(|n| n.1).collect())
    }

    fn notes_in(&mut self, marks: &[(usize, usize)], range: core::ops::Range<usize>) -> Vec<Strip> {
        let first = marks.partition_point(|m| m.0 < range.start);
        marks[first..].iter().take_while(|m| m.0 < range.end).filter_map(|m| self.note(m.1)).collect()
    }

    fn note(&mut self, story: usize) -> Option<Strip> {
        let blocks = &self.builder.document.stories.get(story)?.blocks;
        let width = self.pages.last()?.text.w;
        Some(self.builder.strip(blocks, story + 1, &[], width))
    }

    fn table(&mut self, groups: Vec<super::table::Group>) {
        self.column.y += self.after;
        self.after = 0;
        self.last = None;
        let count = groups.iter().take_while(|g| g.header).count();
        let headers: Vec<Strip> = if count < groups.len() { groups[..count].iter().map(|g| g.strip.clone()).collect() } else { Vec::new() };
        let head: Length = headers.iter().map(|h| h.height).sum();
        for (number, group) in groups.into_iter().enumerate() {
            let mut strip = group.strip;
            // The titles stay with the first row below them.
            let with = if number == 0 && count > 0 { head } else { strip.height };
            loop {
                if self.pages.len() >= MOST_PAGES {
                    return;
                }
                let room = self.column.bottom - self.column.y;
                if strip.height.max(with.min(self.column.bottom - self.top)) <= room + TWIP {
                    self.lay(strip);
                    break;
                }
                let whole = group.whole && strip.height + head <= self.column.bottom - self.top;
                let rest = if whole || group.header { None } else { strip.split(room) };
                match rest {
                    Some(rest) => {
                        self.lay(strip);
                        strip = rest;
                    }
                    None if self.column.fresh => {
                        // Higher than a page and without a place to cut.
                        self.lay(strip);
                        break;
                    }
                    None => {}
                }
                self.next(None);
                if number >= count && !headers.is_empty() && head < (self.column.bottom - self.top) / 2 {
                    headers.iter().cloned().for_each(|h| self.lay(h));
                    self.column.fresh = true;
                }
            }
        }
    }

    fn lay(&mut self, strip: Strip) {
        let (x, y, height) = (self.column.x, self.column.y, strip.height);
        if let Some(page) = self.pages.last_mut() {
            let mut all = Strip { items: core::mem::take(&mut page.items), cells: core::mem::take(&mut page.cells), height: 0 };
            all.take(strip, x, y);
            (page.items, page.cells) = (all.items, all.cells);
        }
        self.column.y += height;
        self.column.fresh = false;
    }
}

/// Where the marks of footnotes stand in a paragraph, and their stories.
fn foot_notes(paragraph: &Paragraph) -> Vec<(usize, usize)> {
    if paragraph.objects().is_empty() {
        return Vec::new();
    }
    let marks = paragraph.text().match_indices(crate::text::OBJECT).zip(paragraph.objects());
    marks.filter_map(|((at, _), object)| match object {
        Object::Note { kind: NoteKind::Foot, story } => Some((at, *story)),
        _ => None,
    }).collect()
}

/// Stories of the notes of a kind, in the order of the text.
fn notes_of(blocks: &[Block], kind: NoteKind) -> Vec<usize> {
    let mut found = Vec::new();
    super::builder::each_paragraph(blocks, 0, &[], &mut |_, paragraph| {
        found.extend(paragraph.objects().iter().filter_map(|o| match o {
            Object::Note { kind: own, story } if *own == kind => Some(*story),
            _ => None,
        }));
    });
    found
}

/// The story that is the header or footer of a page, laid out.
pub fn header(builder: &mut Builder, whole: &Whole, footer: bool, first: bool, number: i32) -> Option<Strip> {
    let own = if footer { &whole.footers } else { &whole.headers };
    let story = if first && whole.section.first_differs {
        own.first
    } else if builder.document.even_differs && number % 2 == 0 {
        own.even
    } else {
        own.usual
    }?;
    let setup = &whole.section.page;
    let width = (setup.width - setup.left - setup.gutter - setup.right).max(CENTIMETRE / 2);
    let blocks = &builder.document.stories.get(story)?.blocks;
    Some(builder.strip(blocks, story + 1, &[], width))
}

/// Adds headers, footers and the frame of the paper, now that the number of pages is known.
pub fn finish(builder: &mut Builder, sections: &[Whole], pages: &mut [Page]) {
    builder.pages = Some(alloc::format!("{}", pages.len()));
    let mut before = usize::MAX;
    for page in pages {
        let first = page.section != before;
        before = page.section;
        let whole = &sections[page.section.min(sections.len() - 1)];
        let setup = &whole.section.page;
        builder.page = Some(String::from(page.shown.as_str()));
        for footer in [false, true] {
            let Some(strip) = header(builder, whole, footer, first, page.number) else { continue };
            let y = if footer { page.height - setup.footer - strip.height } else { setup.header };
            let mut all = Strip { items: core::mem::take(&mut page.items), cells: core::mem::take(&mut page.cells), height: 0 };
            all.take(strip, setup.left + setup.gutter, y);
            (page.items, page.cells) = (all.items, all.cells);
        }
        if !setup.borders.is_none() {
            let gap = 24 * POINT;
            let area = Rect { x: gap, y: gap, w: page.width - 2 * gap, h: page.height - 2 * gap };
            super::builder::frame(area, &setup.borders, &mut page.items);
        }
    }
}
