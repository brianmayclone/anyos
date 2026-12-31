// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Formatting of the selection, and what an inspector shows about it.

use alloc::rc::Rc;
use alloc::vec::Vec;

use super::{Editor, Kind};
use crate::format::{Item, Letters, Look, Para, Shape};
use crate::length::TWIP;
use crate::list::{ListShape, NumberKind, LEVELS};
use crate::style::StyleId;
use crate::text::{Paragraph, Span};

/// What all of the selection has in common. `None` where it differs.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Now {
    pub letters: Letters,
    pub para: Para,
    /// The style of the paragraphs.
    pub style: Option<StyleId>,
    pub link: Option<Rc<str>>,
    pub list: Option<NumberKind>,
}

impl Editor {
    pub fn shape(&self, paragraph: &Paragraph) -> Shape {
        crate::layout::shape(&self.document, paragraph)
    }

    fn look(&self, paragraph: &Paragraph, span: Option<&Span>) -> Look {
        let mut look = self.document.styles.look(paragraph.style);
        match span {
            Some(span) => {
                self.document.styles.over(&mut look, span.style);
                look.put(&span.own);
            }
            None => look.put(&paragraph.mark),
        }
        look
    }

    pub fn now(&self) -> Now {
        let all = |look: &Look| {
            // Everything is set in the difference to a look that has nothing in common.
            let mut letters = look.beyond(&Look::default());
            let usual = Look::default();
            macro_rules! fill { ($($name:ident),*) => { $(letters.$name.get_or_insert(usual.$name.clone());)* } }
            fill!(font, size, bold, italic, strike, underline, shift, caps, small_caps, hidden, colour, ground, spacing, language);
            letters
        };
        let mut found: Option<Now> = None;
        for (address, range) in self.selected() {
            let Some(paragraph) = self.paragraph(&address) else { continue };
            let shape = self.shape(paragraph);
            let style = paragraph.style.or(self.document.styles.usual);
            let list = shape.item.and_then(|i| self.document.lists.level(i)).map(|l| l.kind);
            let para = whole(&shape);
            let spans: Vec<&Span> = if range.is_empty() {
                paragraph.span_at(range.start).into_iter().collect()
            } else {
                paragraph.runs().filter(|(r, _)| r.start < range.end && r.end > range.start).map(|r| r.1).collect()
            };
            let looks: Vec<(Look, Option<Rc<str>>)> = if spans.is_empty() {
                alloc::vec![(self.look(paragraph, None), None)]
            } else {
                spans.iter().map(|s| (self.look(paragraph, Some(s)), s.link.clone())).collect()
            };
            for (look, link) in looks {
                let one = Now { letters: all(&look), para: para.clone(), style, link, list };
                match &mut found {
                    None => found = Some(one),
                    Some(now) => {
                        now.letters.common(&one.letters);
                        now.para.common(&one.para);
                        now.style = now.style.filter(|s| Some(*s) == one.style);
                        now.link = now.link.take().filter(|l| Some(l) == one.link.as_ref());
                        now.list = now.list.filter(|l| Some(*l) == one.list);
                    }
                }
            }
        }
        let mut now = found.unwrap_or_default();
        if let Some(pending) = &self.pending {
            now.letters.put(pending);
        }
        now
    }

    /// Without a selection the next letters get the formatting.
    pub fn format(&mut self, letters: &Letters) {
        if self.selection.is_empty() {
            self.pending.get_or_insert_default().put(letters);
            return;
        }
        self.begin(Kind::Other);
        for (address, range) in self.selected() {
            let Some(paragraph) = self.paragraph_mut(&address) else { continue };
            let end = range.end == paragraph.text().len();
            paragraph.format(range, |span| Rc::make_mut(&mut span.own).put(letters));
            if end {
                paragraph.mark.put(letters);
            }
        }
        self.end(Kind::Other);
    }

    /// Takes away what the letters have beyond their style.
    pub fn plain(&mut self) {
        self.begin(Kind::Other);
        for (address, range) in self.selected() {
            let Some(paragraph) = self.paragraph_mut(&address) else { continue };
            let range = if range.is_empty() { 0..paragraph.text().len() } else { range };
            paragraph.format(range, |span| (span.own, span.style) = (Rc::default(), None));
            paragraph.mark = Letters::default();
            let kept = Para { item: paragraph.own.item, ..Default::default() };
            paragraph.own = kept;
        }
        self.pending = None;
        self.end(Kind::Other);
    }

    pub fn set_link(&mut self, link: Option<&str>) {
        self.begin(Kind::Other);
        let link: Option<Rc<str>> = link.map(Rc::from);
        let selected = self.selected();
        for (address, mut range) in selected {
            let Some(paragraph) = self.paragraph_mut(&address) else { continue };
            if range.is_empty() {
                // The whole link that the caret is in.
                let run = paragraph.runs().find(|(r, s)| s.link.is_some() && r.start <= range.start && r.end >= range.start);
                range = run.map_or(range, |r| r.0);
            }
            paragraph.format(range, |span| span.link = link.clone());
        }
        self.end(Kind::Other);
    }

    pub fn arrange(&mut self, para: &Para) {
        self.each(|paragraph| paragraph.own.put(para));
    }

    pub(super) fn each(&mut self, mut change: impl FnMut(&mut Paragraph)) {
        self.begin(Kind::Other);
        for (address, _) in self.selected() {
            if let Some(paragraph) = self.paragraph_mut(&address) {
                change(paragraph);
            }
        }
        self.end(Kind::Other);
    }

    pub fn set_style(&mut self, style: StyleId) {
        let letters = self.document.styles.get(style).is_some_and(|s| s.kind == crate::style::StyleKind::Letters);
        if letters {
            self.begin(Kind::Other);
            for (address, range) in self.selected() {
                if let Some(paragraph) = self.paragraph_mut(&address) {
                    paragraph.format(range, |span| (span.style, span.own) = (Some(style), Rc::default()));
                }
            }
            return self.end(Kind::Other);
        }
        self.each(|paragraph| {
            paragraph.style = Some(style);
            let item = paragraph.own.item;
            paragraph.own = Para { item, ..Default::default() };
        });
    }

    /// Makes a list of the selected paragraphs, or ends it with `None`.
    pub fn set_list(&mut self, kind: Option<NumberKind>) {
        let Some(kind) = kind else {
            return self.each(|p| {
                p.own.item = Some(None);
                (p.own.left, p.own.first) = (None, None);
            });
        };
        let of = |kind| if kind == NumberKind::Bullet { ListShape::bullets() } else { ListShape::numbers() };
        let mut shape = of(kind);
        shape.levels[0].kind = kind;
        // The list above goes on if it is of the same kind.
        let first = self.selected().first().map(|s| s.0.clone());
        let near = first.and_then(|a| {
            let above = a.beside(a.number().checked_sub(1)?);
            let item = self.shape(self.paragraph(&above)?).item?;
            (self.document.lists.level(Item { level: 0, ..item })?.kind == kind).then_some(item.list)
        });
        self.begin(Kind::Other);
        let list = near.unwrap_or_else(|| {
            let list = self.document.lists.add(shape);
            self.lists = Rc::new(self.document.lists.clone());
            list
        });
        for (address, _) in self.selected() {
            let level = self.paragraph(&address).and_then(|p| self.shape(p).item).map_or(0, |i| i.level);
            if let Some(paragraph) = self.paragraph_mut(&address) {
                paragraph.own.item = Some(Some(Item { list, level }));
                (paragraph.own.left, paragraph.own.first) = (None, None);
            }
        }
        self.end(Kind::Other);
    }

    /// Moves items to another level, and other paragraphs by one step to the side.
    pub fn indent(&mut self, by: i32) {
        let shapes: Vec<Shape> = self.selected().iter().filter_map(|(a, _)| self.paragraph(a)).map(|p| self.shape(p)).collect();
        let mut shapes = shapes.into_iter();
        self.each(|paragraph| {
            let Some(shape) = shapes.next() else { return };
            if let Some(item) = shape.item {
                let level = (item.level as i32 + by).clamp(0, LEVELS as i32 - 1) as u8;
                paragraph.own.item = Some(Some(Item { level, ..item }));
                (paragraph.own.left, paragraph.own.first) = (None, None);
            } else {
                paragraph.own.left = Some((shape.left + by as i64 * 720 * TWIP).max(0));
            }
        });
    }

    /// Gives the style the formatting of the paragraph at the caret.
    pub fn update_style(&mut self, style: StyleId) {
        let Some(paragraph) = self.paragraph(&self.selection.caret.address).cloned() else { return };
        let span = paragraph.span_at(self.selection.caret.at).cloned();
        self.change(|document| {
            let Some(own) = document.styles.list.get_mut(style.0 as usize) else { return };
            if let Some(span) = &span {
                own.letters.put(&span.own);
            }
            let item = own.para.item;
            own.para.put(&paragraph.own);
            own.para.item = item;
        });
        let address = self.selection.caret.address.clone();
        if let Some(paragraph) = self.paragraph_mut(&address) {
            let end = paragraph.text().len();
            if let Some(own) = span.map(|s| s.own) {
                paragraph.format(0..end, |s| if s.own == own { s.own = Rc::default() });
            }
            paragraph.own = Para { item: paragraph.own.item, ..Default::default() };
        }
    }
}

fn whole(shape: &Shape) -> Para {
    let Shape { align, left, right, first, before, after, close, line, keep_next, keep_lines, widows, page_before, outline, tabs, borders, ground, item } = shape.clone();
    Para {
        align: Some(align),
        left: Some(left),
        right: Some(right),
        first: Some(first),
        before: Some(before),
        after: Some(after),
        close: Some(close),
        line: Some(line),
        keep_next: Some(keep_next),
        keep_lines: Some(keep_lines),
        widows: Some(widows),
        page_before: Some(page_before),
        outline: Some(outline),
        tabs: Some(tabs),
        borders: Some(borders),
        ground: Some(ground),
        item: Some(item),
    }
}
