// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! The pointer on the pages: sets the caret, selects, resizes pictures.

use libdocument::edit::{Place, Selection};
use libdocument::length::{Length, POINT};
use libpages::{Pointer, PointerKind, Reaction};

use super::{length, points, Writing};

#[derive(Clone, Copy, PartialEq)]
pub enum Drag {
    None,
    Text,
    /// Where a corner of a picture was taken, the size of the picture and the direction
    /// in which it grows.
    Corner { from: [f64; 2], size: (Length, Length), way: (f64, f64) },
}

impl Writing {
    pub(super) fn point(&mut self, e: Pointer) -> Reaction {
        match e.kind {
            PointerKind::Move if e.pressed => self.drag_to(e),
            PointerKind::Move => Reaction::default(),
            PointerKind::Up => {
                let last = core::mem::replace(&mut self.drag, Drag::None);
                match (last, self.pulled.take()) {
                    (Drag::Corner { .. }, Some((width, height))) => {
                        self.change_picture(|p| (p.width, p.height) = (width, height));
                        self.changed()
                    }
                    _ => Reaction::default(),
                }
            }
            _ => self.click(e),
        }
    }

    fn click(&mut self, e: Pointer) -> Reaction {
        self.editor.pause();
        if let Some(corner) = self.corner(&e).filter(|_| e.button == 1) {
            self.drag = corner;
            return Reaction { used: true, ..Default::default() };
        }
        let (x, y) = (length(e.at[0]), length(e.at[1]));
        let Some(text) = self.layout.pages.get(e.page).map(|p| p.text) else { return Reaction::default() };
        // Headers and notes are entered with a double click and left with a click into the text.
        let inside = y >= text.y && y < text.bottom();
        if e.kind == PointerKind::Double && !inside && self.editor.selection().caret.address.story == 0 {
            return self.enter_margin(e.page, y >= text.bottom());
        }
        let stories = e.kind != PointerKind::Down || self.editor.selection().caret.address.story != 0 && !inside;
        self.page = e.page;
        self.chosen = None;
        if let Some((address, at, _)) = self.layout.picture(e.page, x, y) {
            self.editor.place(Place::new(address.clone(), at), false);
            self.chosen = Some((address, at));
            if e.kind == PointerKind::Double && self.is_spreadsheet() {
                crate::tables::edit(false);
            }
            return Reaction::subject();
        }
        let Some((address, at)) = self.layout.hit(e.page, x, y, stories) else { return Reaction::subject() };
        let place = Place::new(address, at);
        match e.kind {
            PointerKind::Double => self.editor.select_word(place),
            PointerKind::Triple => self.editor.select_paragraph(place.address),
            // The menu is for what is selected.
            _ if e.button == 2 && self.is_selected(&place) => {}
            _ => {
                self.editor.place(place, e.shift);
                self.drag = Drag::Text;
            }
        }
        Reaction::subject()
    }

    fn is_selected(&self, place: &Place) -> bool {
        let selection = self.editor.selection();
        let (start, end) = selection.ends();
        !selection.is_empty() && start <= place && place <= end
    }

    fn drag_to(&mut self, e: Pointer) -> Reaction {
        match self.drag {
            Drag::None => Reaction::default(),
            Drag::Text => {
                let anchor = self.editor.selection().anchor.clone();
                let story = anchor.address.story;
                let hit = self.layout.hit(e.over, length(e.over_at[0]), length(e.over_at[1]), story != 0);
                let Some((address, at)) = hit.filter(|h| h.0.story == story) else { return Reaction::default() };
                let caret = Place::new(address, at);
                if caret == self.editor.selection().caret {
                    return Reaction::default();
                }
                self.page = e.over;
                self.editor.select(Selection { anchor, caret });
                Reaction::subject()
            }
            Drag::Corner { from, size, way } => {
                // The proportions stay. The larger movement counts.
                let part = |all: Length, moved: f64, way: f64| (points(all) + moved * way) / points(all.max(1));
                let factor = part(size.0, e.at[0] - from[0], way.0).max(part(size.1, e.at[1] - from[1], way.1));
                let paper = self.layout.pages.get(e.page).map_or(size, |p| (p.width, p.height));
                let most = (paper.0 as f64 / size.0.max(1) as f64).min(paper.1 as f64 / size.1.max(1) as f64);
                let least = 6. * POINT as f64 / size.0.min(size.1).max(1) as f64;
                let factor = factor.max(least).min(most.max(least));
                self.pulled = Some(((size.0 as f64 * factor) as Length, (size.1 as f64 * factor) as Length));
                Reaction::redraw()
            }
        }
    }

    fn corner(&self, e: &Pointer) -> Option<Drag> {
        let (page, area) = self.picture_area().filter(|a| a.0 == e.page)?;
        let [left, top, right, bottom] = super::area(area);
        let near = |a: f64, b: f64| (a - b).abs() <= libpages::marks::HANDLE * e.reach;
        let across = if near(right, e.at[0]) { 1. } else if near(left, e.at[0]) { -1. } else { return None };
        let down = if near(bottom, e.at[1]) { 1. } else if near(top, e.at[1]) { -1. } else { return None };
        debug_assert!(page < self.layout.pages.len());
        Some(Drag::Corner { from: e.at, size: (area.w, area.h), way: (across, down) })
    }
}
