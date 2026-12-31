// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Leads from places on a page to places in the text and back.

use alloc::vec::Vec;

use super::measure::Rect;
use super::page::{Address, Item};
use super::Layout;
use crate::length::Length;
use crate::model::Wrap;

/// Where the caret stands on a page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Caret {
    pub page: usize,
    pub x: Length,
    pub y: Length,
    pub height: Length,
}

impl Layout {
    /// The place of a letter. A story that is on several pages is looked for on `near` first.
    pub fn caret(&self, address: &Address, at: usize, near: usize) -> Option<Caret> {
        let order = (near < self.pages.len()).then_some(near).into_iter().chain(0..self.pages.len());
        let mut end = None;
        for page in order {
            for (_, line, x, y) in self.pages[page].lines().filter(|(own, ..)| *own == address) {
                if at < line.start || at > line.end {
                    continue;
                }
                let stop = line.stops.iter().rev().find(|s| s.0 <= at).or(line.stops.first());
                let Some(stop) = stop else { continue };
                let caret = Caret { page, x: x + stop.1, y, height: line.height };
                // The end of a line is the start of the next one, if there is one.
                if at < line.end || line.start == line.end {
                    return Some(caret);
                }
                end = Some(caret);
            }
            if address.story != 0 && end.is_some() {
                break;
            }
        }
        end
    }

    /// The letter that is closest to a place. Without `body`, headers and notes count too.
    pub fn hit(&self, page: usize, x: Length, y: Length, stories: bool) -> Option<(Address, usize)> {
        let own = self.pages.get(page)?;
        let cell = own.cells.iter().filter(|c| c.area.has(x, y) && (stories || c.table.story == 0)).max_by_key(|c| c.table.path.len());
        let mut best: Option<((Length, Length), &Address, usize)> = None;
        for (address, line, left, top) in own.lines() {
            if !stories && address.story != 0 {
                continue;
            }
            if let Some(cell) = cell {
                let depth = cell.table.path.len();
                let path = &address.path;
                let inside = address.story == cell.table.story && path.len() > depth + 1 && path.starts_with(&cell.table.path)
                    && (path[depth] as usize, path[depth + 1] as usize) == (cell.row, cell.cell);
                if !inside {
                    continue;
                }
            }
            let down = if y < top { top - y } else { (y - top - line.height + 1).max(0) };
            let (first, last) = (left + line.stops.first()?.1, left + line.stops.last()?.1);
            let across = if x < first { first - x } else { (x - last).max(0) };
            if best.as_ref().is_some_and(|b| b.0 <= (down, across)) {
                continue;
            }
            // The nearest gap between two letters.
            let stop = line.stops.iter().min_by_key(|s| (left + s.1 - x).abs())?;
            best = Some(((down, across), address, stop.0));
        }
        best.map(|(_, address, at)| (address.clone(), at))
    }

    /// First and last place of the line that has this letter.
    pub fn line_ends(&self, address: &Address, at: usize, near: usize) -> Option<(usize, usize)> {
        let order = (near < self.pages.len()).then_some(near).into_iter().chain(0..self.pages.len());
        let mut end = None;
        for page in order {
            for (_, line, ..) in self.pages[page].lines().filter(|(own, ..)| *own == address) {
                if at < line.start || at > line.end {
                    continue;
                }
                let ends = (line.stops.first()?.0, line.stops.last()?.0);
                if at < line.end || line.start == line.end {
                    return Some(ends);
                }
                end = Some(ends);
            }
        }
        end
    }

    /// The place above or below. `far` goes by about a page.
    pub fn vertical(&self, address: &Address, now: Caret, x: Length, down: bool, far: bool) -> Option<(Address, usize)> {
        let story = address.story;
        let height = self.pages.get(now.page)?.text.h;
        let (mut page, mut wanted) = (now.page, if down { now.y + now.height } else { now.y });
        if far {
            wanted = if down { now.y + height * 9 / 10 } else { now.y - height * 9 / 10 };
        }
        loop {
            let own = self.pages.get(page)?;
            // The nearest row of lines in this direction, then the line of it at x.
            let mut best: Option<((Length, Length), &Address, usize)> = None;
            for (address, line, left, top) in own.lines().filter(|l| l.0.story == story) {
                let far_down = if down { top - wanted } else { wanted - top - line.height };
                if far_down < -(line.height / 4) {
                    continue;
                }
                let (first, last) = (left + line.stops.first()?.1, left + line.stops.last()?.1);
                let across = if x < first { first - x } else { (x - last).max(0) };
                // Lines beside each other differ a little in height.
                let row = far_down.max(0) / (line.height / 2).max(1);
                if best.as_ref().is_some_and(|b| b.0 <= (row, across)) {
                    continue;
                }
                let stop = line.stops.iter().min_by_key(|s| (left + s.1 - x).abs())?;
                best = Some(((row, across), address, stop.0));
            }
            if let Some((_, address, at)) = best {
                return Some((address.clone(), at));
            }
            if story != 0 {
                return None;
            }
            page = if down { page + 1 } else { page.checked_sub(1)? };
            let next = self.pages.get(page)?;
            wanted = if down { next.text.y + (wanted - own.text.bottom()).max(0) } else { next.text.bottom() + (wanted - own.text.y).min(0) };
        }
    }

    /// The picture at a place, with its area. The one in front counts.
    pub fn picture(&self, page: usize, x: Length, y: Length) -> Option<(Address, usize, Rect)> {
        let own = self.pages.get(page)?;
        let floating = own.items.iter().rev().filter_map(|item| match item {
            Item::Picture { area, address, at, wrap, .. } if area.has(x, y) && *wrap != Wrap::Behind => Some((address.clone(), *at, *area)),
            _ => None,
        });
        let standing = own.lines().filter(|(_, line, _, top)| y >= *top && y < top + line.height).find_map(|(address, line, left, top)| {
            line.pieces.iter().find_map(|piece| {
                let super::Content::Picture { height, .. } = &piece.content else { return None };
                let area = Rect { x: left + piece.x, y: top + line.ascent - height, w: piece.width, h: *height };
                let at = line.stops.iter().rev().find(|s| s.1 <= piece.x)?.0;
                area.has(x, y).then(|| (address.clone(), at, area))
            })
        });
        floating.chain(standing).next()
    }

    /// The page and the area of a picture whose letter is at `at`.
    pub fn object_area(&self, address: &Address, at: usize) -> Option<(usize, Rect)> {
        self.pages.iter().enumerate().find_map(|(page, own)| {
            let floating = own.items.iter().find_map(|item| match item {
                Item::Picture { area, address: a, at: own, .. } if a == address && *own == at => Some(*area),
                _ => None,
            });
            let standing = || own.lines().filter(|(a, ..)| *a == address).find_map(|(_, line, left, top)| {
                line.pieces.iter().find_map(|piece| {
                    let super::Content::Picture { height, .. } = &piece.content else { return None };
                    let own = line.stops.iter().rev().find(|s| s.1 <= piece.x)?.0;
                    (own == at).then(|| Rect { x: left + piece.x, y: top + line.ascent - height, w: piece.width, h: *height })
                })
            });
            floating.or_else(standing).map(|area| (page, area))
        })
    }

    /// Areas of the letters from `from` to `to` of a paragraph, for a selection.
    pub fn areas(&self, address: &Address, from: usize, to: usize) -> Vec<(usize, Rect)> {
        let mut found = Vec::new();
        for (page, own) in self.pages.iter().enumerate() {
            for (_, line, x, y) in own.lines().filter(|(own, ..)| *own == address) {
                if from > line.end || to < line.start || from == line.end && from != line.start {
                    continue;
                }
                let place = |at: usize| line.stops.iter().find(|s| s.0 >= at).or(line.stops.last()).map_or(0, |s| s.1);
                let left = place(from.max(line.start));
                // A line that goes on is marked up to its last letter.
                let right = if to >= line.end { line.pieces.last().map_or(0, |p| p.x + p.width).max(place(line.end)) } else { place(to) };
                found.push((page, Rect { x: x + left, y, w: (right - left).max(0), h: line.height }));
            }
        }
        found
    }
}
