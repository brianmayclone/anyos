// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! What is on a page, and parts of pages that are put together before their place is known.

use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::ops::Range;

use super::line::{lift, Broken, Content, Line};
use super::measure::{Paper, Rect, Run};
use crate::format::{Border, Colour};
use crate::length::Length;
use crate::model::{Document, Wrap};

/// A paragraph of the document. `path` leads there: the number of a block, and inside
/// of tables row, cell and block again.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Address {
    /// 0 is the body, n + 1 the story n.
    pub story: usize,
    pub path: Rc<[u32]>,
}

impl Address {
    pub fn body(block: usize) -> Self {
        Self { story: 0, path: Rc::new([block as u32]) }
    }
    /// The paragraph with this number in a cell of the table at `self`.
    pub fn inside(&self, row: usize, cell: usize, block: usize) -> Self {
        let path: Vec<u32> = self.path.iter().copied().chain([row as u32, cell as u32, block as u32]).collect();
        Self { story: self.story, path: path.into() }
    }
}

#[derive(Clone, Debug)]
pub enum Item {
    /// Lines of a paragraph. `x` and `y` are the place of its upper left corner,
    /// also if it begins on a page before.
    Text { x: Length, y: Length, broken: Rc<Broken>, lines: Range<usize>, address: Address },
    Fill { area: Rect, colour: u32 },
    Rule { area: Rect, border: Border },
    /// A picture with a place of its own. `at` is its letter in the paragraph.
    Picture { area: Rect, media: usize, crop: [i32; 4], address: Address, at: usize, wrap: Wrap },
}

#[derive(Clone, Debug)]
pub struct CellArea {
    pub area: Rect,
    /// The table, then row and cell.
    pub table: Address,
    pub row: usize,
    pub cell: usize,
    /// Drawn where the cell is cut between two pages.
    pub edge: Border,
}

/// Items with places relative to a corner that is not known yet.
#[derive(Clone, Debug, Default)]
pub struct Strip {
    pub items: Vec<Item>,
    pub cells: Vec<CellArea>,
    pub height: Length,
}

#[derive(Clone, Debug, Default)]
pub struct Page {
    /// As it is printed, which need not be its place in the document.
    pub number: i32,
    pub shown: String,
    pub width: Length,
    pub height: Length,
    /// The area of the body.
    pub text: Rect,
    /// Number of the section.
    pub section: usize,
    pub items: Vec<Item>,
    pub cells: Vec<CellArea>,
}

impl Item {
    pub fn shift(&mut self, dx: Length, dy: Length) {
        match self {
            Item::Text { x, y, .. } => {
                *x += dx;
                *y += dy;
            }
            Item::Fill { area, .. } | Item::Rule { area, .. } | Item::Picture { area, .. } => {
                area.x += dx;
                area.y += dy;
            }
        }
    }
}

impl Strip {
    pub fn shift(&mut self, dx: Length, dy: Length) {
        self.items.iter_mut().for_each(|i| i.shift(dx, dy));
        for cell in &mut self.cells {
            cell.area.x += dx;
            cell.area.y += dy;
        }
    }

    /// Adds another strip at a place inside of this one.
    pub fn take(&mut self, mut other: Strip, x: Length, y: Length) {
        other.shift(x, y);
        self.items.append(&mut other.items);
        self.cells.append(&mut other.cells);
    }

    /// Keeps what lies above `limit` and gives the rest. Nothing if no line fits.
    pub fn split(&mut self, limit: Length) -> Option<Strip> {
        // The rest begins with the highest line that does not fit.
        let mut begin = limit;
        let mut fits = false;
        for item in &self.items {
            let Item::Text { y, broken, lines, .. } = item else { continue };
            for line in &broken.lines[lines.clone()] {
                if y + line.y + line.height <= limit {
                    fits = true;
                } else {
                    begin = begin.min(y + line.y);
                }
            }
        }
        if !fits || begin <= 0 {
            return None;
        }
        let mut rest = Strip { height: self.height - begin, ..Default::default() };
        let mut kept = Vec::new();
        for item in self.items.drain(..) {
            match item {
                Item::Text { x, y, broken, lines, address } => {
                    let cut = lines.start + broken.lines[lines.clone()].iter().take_while(|l| y + l.y + l.height <= limit).count();
                    if cut > lines.start {
                        kept.push(Item::Text { x, y, broken: broken.clone(), lines: lines.start..cut, address: address.clone() });
                    }
                    if cut < lines.end {
                        rest.items.push(Item::Text { x, y: y - begin, broken, lines: cut..lines.end, address });
                    }
                }
                Item::Fill { area, colour } => {
                    let (upper, lower) = halves(area, limit, begin);
                    kept.extend(upper.map(|area| Item::Fill { area, colour }));
                    rest.items.extend(lower.map(|area| Item::Fill { area, colour }));
                }
                Item::Rule { area, border } => {
                    let (upper, lower) = halves(area, limit, begin);
                    kept.extend(upper.map(|area| Item::Rule { area, border }));
                    rest.items.extend(lower.map(|area| Item::Rule { area, border }));
                }
                mut other if other_top(&other) >= limit => {
                    other.shift(0, -begin);
                    rest.items.push(other);
                }
                other => kept.push(other),
            }
        }
        for cell in core::mem::take(&mut self.cells) {
            let (upper, lower) = halves(cell.area, limit, begin);
            if let (Some(upper), Some(lower)) = (upper, lower) {
                if cell.edge.width > 0 {
                    let line = |area: Rect, y| Item::Rule { area: Rect { y, h: cell.edge.width, ..area }, border: cell.edge };
                    kept.push(line(upper, upper.bottom()));
                    rest.items.push(line(lower, lower.y));
                }
            }
            self.cells.extend(upper.map(|area| CellArea { area, ..cell.clone() }));
            rest.cells.extend(lower.map(|area| CellArea { area, ..cell }));
        }
        self.items = kept;
        self.height = limit;
        Some(rest)
    }
}

fn other_top(item: &Item) -> Length {
    match item {
        Item::Picture { area, .. } => area.bottom(),
        _ => 0,
    }
}

/// The parts of an area above `limit` and below `begin`, the latter from there.
fn halves(area: Rect, limit: Length, begin: Length) -> (Option<Rect>, Option<Rect>) {
    let upper = (area.y < limit).then(|| Rect { h: area.h.min(limit - area.y), ..area });
    let top = area.y.max(begin);
    // What ends exactly at the cut is not begun again.
    let lower = (area.bottom() > limit).then(|| Rect { y: top - begin, h: area.bottom() - top, ..area });
    (upper, lower)
}

impl Page {
    /// Draws everything from the back to the front.
    pub fn draw(&self, document: &Document, paper: &mut dyn Paper) {
        if let Colour::Rgb(colour) = document.ground {
            paper.fill(Rect { x: 0, y: 0, w: self.width, h: self.height }, colour);
        }
        let pictures = |paper: &mut dyn Paper, front: bool| {
            for item in &self.items {
                if let Item::Picture { area, media, crop, wrap, .. } = item {
                    if front == (*wrap != Wrap::Behind) {
                        paper.picture(*area, *media, *crop);
                    }
                }
            }
        };
        for item in &self.items {
            if let Item::Fill { area, colour } = item {
                paper.fill(*area, *colour);
            }
        }
        pictures(paper, false);
        for item in &self.items {
            match item {
                Item::Text { x, y, broken, lines, .. } => {
                    for line in &broken.lines[lines.clone()] {
                        draw_line(line, *x, *y + line.y, paper);
                    }
                }
                Item::Rule { area, border } => paper.rule(*area, border),
                _ => {}
            }
        }
        pictures(paper, true);
    }

    /// Does the other page look the same? Where the text stands in the document does not count.
    pub fn looks_like(&self, other: &Page) -> bool {
        let size = |p: &Page| (p.width, p.height);
        size(self) == size(other) && self.items.len() == other.items.len() && self.items.iter().zip(&other.items).all(|pair| match pair {
            (Item::Text { x, y, broken, lines, .. }, Item::Text { x: ox, y: oy, broken: other, lines: ol, .. }) => {
                (x, y, lines) == (ox, oy, ol) && (Rc::ptr_eq(broken, other) || broken == other)
            }
            (Item::Fill { area, colour }, Item::Fill { area: oa, colour: oc }) => (area, colour) == (oa, oc),
            (Item::Rule { area, border }, Item::Rule { area: oa, border: ob }) => (area, border) == (oa, ob),
            (Item::Picture { area, media, crop, wrap, .. }, Item::Picture { area: oa, media: om, crop: oc, wrap: ow, .. }) => {
                (area, media, crop, wrap) == (oa, om, oc, ow)
            }
            _ => false,
        })
    }

    /// Lines of the page with their place.
    pub fn lines(&self) -> impl Iterator<Item = (&Address, &Line, Length, Length)> {
        self.items.iter().filter_map(|item| match item {
            Item::Text { x, y, broken, lines, address } => Some((address, broken, *x, *y, lines.clone())),
            _ => None,
        }).flat_map(|(address, broken, x, y, lines)| broken.lines[lines].iter().map(move |l| (address, l, x, y + l.y)))
    }
}

fn draw_line(line: &Line, x: Length, y: Length, paper: &mut dyn Paper) {
    for piece in &line.pieces {
        if let (Colour::Rgb(colour), true) = (piece.look.ground, piece.width > 0) {
            paper.fill(Rect { x: x + piece.x, y, w: piece.width, h: line.height }, colour);
        }
    }
    let baseline = y + line.ascent;
    for piece in &line.pieces {
        match &piece.content {
            Content::Letters { text, places } => paper.letters(&Run {
                face: piece.face,
                look: &piece.look,
                em: piece.em,
                x: x + piece.x,
                baseline: baseline - lift(&piece.look),
                width: piece.width,
                text,
                places,
                link: piece.link,
            }),
            Content::Picture { media, crop, height } => {
                paper.picture(Rect { x: x + piece.x, y: baseline - height, w: piece.width, h: *height }, *media, *crop);
            }
            Content::Frame { label, height } => {
                paper.frame(Rect { x: x + piece.x, y: baseline - height / 5 * 4, w: piece.width, h: *height }, label);
            }
        }
    }
}
