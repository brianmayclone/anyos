// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! The pointer on the slide: chooses, moves, sizes and turns shapes, selects text.

use alloc::vec::Vec;

use libdocument::layout::Rect;
use libdocument::{Length, Selection};

use super::grip::{angle, grips, hits, resized, Grip};
use super::shapes::{around, hull};
use super::snap::snap;
use super::writing::takes_text;
use super::Desk;
use crate::shape::{Kind, Place};

type At = (Length, Length);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerKind {
    Down,
    /// The second click at the same place. It comes instead of `Down`.
    Double,
    Triple,
    Move,
    Up,
}

#[derive(Clone, Copy, Debug)]
pub struct Pointer {
    pub kind: PointerKind,
    pub at: At,
    /// A button is down.
    pub pressed: bool,
    /// The one for menus.
    pub second: bool,
    pub shift: bool,
    pub ctrl: bool,
    /// Turns lining up off.
    pub alt: bool,
    /// Half the size of a handle on the slide. It stays the same on the display.
    pub reach: Length,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cursor {
    Arrow,
    Text,
    Move,
    Turn,
    /// By the direction in which it lies, in eighths of a turn from the top.
    Size(u8),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Drag {
    #[default]
    None,
    /// A shape was pressed and has not moved yet. True: a click leads into its text.
    Ready { from: At, enter: bool },
    Move { from: At, places: Vec<(u32, Place)>, all: Rect },
    Size { id: u32, x: i8, y: i8, old: Place, line: bool, began: bool },
    Turn { id: u32, old: Place, began: bool },
    Text,
    /// Chooses everything that the frame touches, and keeps what was chosen.
    Frame { from: At, to: At, before: Vec<u32> },
}

/// Handles for turning are this many reaches above the shape.
pub const AWAY: Length = 5;

impl Desk {
    /// The frame that chooses shapes.
    pub fn frame(&self) -> Option<Rect> {
        let Drag::Frame { from, to, .. } = &self.drag else { return None };
        Some(between(*from, *to))
    }

    /// A shape is being moved, sized or turned.
    pub fn is_dragging(&self) -> bool {
        matches!(self.drag, Drag::Move { .. } | Drag::Size { began: true, .. } | Drag::Turn { began: true, .. })
    }

    /// The foremost shape at a place.
    pub fn shape_at(&self, at: At, reach: Length) -> Option<u32> {
        let slide = self.slide()?;
        slide.shapes.iter().rev().filter(|s| !s.hidden).find(|s| {
            let line = matches!(s.kind, Kind::Line(_));
            self.whole(s).is_some_and(|w| hits(&w.place, line, at, reach))
        }).map(|s| s.id)
    }

    /// The handle at a place, if one shape is chosen.
    fn grip_at(&self, at: At, reach: Length) -> Option<(u32, Grip, Place, bool)> {
        let [id] = self.shapes[..] else { return None };
        let shape = self.shape(id)?;
        let (place, line) = (self.whole(shape)?.place, matches!(shape.kind, Kind::Line(_)));
        let near = |p: At| (p.0 - at.0).abs() <= reach * 3 / 2 && (p.1 - at.1).abs() <= reach * 3 / 2;
        grips(&place, line, reach * AWAY).into_iter().find(|g| near(g.1)).map(|g| (id, g.0, place, line))
    }

    pub fn cursor(&self, at: At, reach: Length) -> Cursor {
        if let Some((_, grip, place, _)) = self.grip_at(at, reach) {
            return match grip {
                Grip::Turn => Cursor::Turn,
                Grip::Size(x, y) => {
                    let eighth = [[7, 0, 1], [6, 0, 2], [5, 4, 3]][(y + 1) as usize][(x + 1) as usize];
                    let turned = (place.turn + crate::shape::TURN / 16) / (crate::shape::TURN / 8);
                    Cursor::Size(((eighth + turned).rem_euclid(8)) as u8)
                }
            };
        }
        match self.shape_at(at, reach) {
            Some(id) if self.text.as_ref().is_some_and(|t| t.shape == id) => Cursor::Text,
            Some(_) => Cursor::Move,
            None => Cursor::Arrow,
        }
    }

    /// Says whether something has changed that is seen.
    pub fn pointer(&mut self, e: Pointer) -> bool {
        match e.kind {
            PointerKind::Move if e.pressed => self.drag_to(e),
            PointerKind::Move => false,
            PointerKind::Up => self.drop(e),
            _ => {
                self.press(e);
                true
            }
        }
    }

    fn press(&mut self, e: Pointer) {
        self.drag = Drag::None;
        if !e.second {
            if let Some((id, grip, old, line)) = self.grip_at(e.at, e.reach) {
                self.drag = match grip {
                    Grip::Turn => Drag::Turn { id, old, began: false },
                    Grip::Size(x, y) => Drag::Size { id, x, y, old, line, began: false },
                };
                return;
            }
        }
        let under = self.shape_at(e.at, e.reach);
        let in_text = self.text.as_ref().filter(|t| Some(t.shape) == under);
        if let Some(caret) = in_text.and_then(|t| t.hit(e.at)) {
            let keep = e.second && !self.text.as_ref().is_some_and(|t| t.editor.selection().is_empty());
            self.select(|editor| match e.kind {
                PointerKind::Double => editor.select_word(caret),
                PointerKind::Triple => editor.select_paragraph(caret.address),
                _ if keep => {}
                _ => editor.place(caret, e.shift),
            });
            if !e.second {
                self.drag = Drag::Text;
            }
            return;
        }
        let Some(id) = under else {
            let before = if e.shift || e.ctrl { self.shapes.clone() } else { Vec::new() };
            self.choose(before.clone());
            if !e.second {
                self.drag = Drag::Frame { from: e.at, to: e.at, before };
            }
            return;
        };
        if e.kind != PointerKind::Down && !e.second {
            if self.shape(id).is_some_and(|s| takes_text(s)) {
                self.write_in(id);
            }
            return;
        }
        let known = self.shapes.contains(&id);
        self.stop_writing();
        if e.shift || e.ctrl {
            if known { self.shapes.retain(|s| *s != id) } else { self.shapes.push(id) }
        } else if !known {
            self.shapes = alloc::vec![id];
        }
        // An empty placeholder is there to be written in.
        let empty = self.shape(id).is_some_and(|s| takes_text(s) && s.role.is_some() && s.text.as_ref().is_none_or(|t| t.is_empty()));
        if !e.second {
            self.drag = Drag::Ready { from: e.at, enter: empty && !e.shift && !e.ctrl };
        }
    }

    fn drag_to(&mut self, e: Pointer) -> bool {
        match core::mem::take(&mut self.drag) {
            Drag::None => false,
            Drag::Ready { from, enter } => {
                let far = (e.at.0 - from.0).abs().max((e.at.1 - from.1).abs()) > e.reach / 2;
                let places = self.places();
                let all = hull(places.iter().map(|p| around(&p.1)));
                match all.filter(|_| far) {
                    Some(all) => {
                        self.begin();
                        self.drag = Drag::Move { from, places, all };
                        self.drag_to(e)
                    }
                    None => {
                        self.drag = Drag::Ready { from, enter };
                        false
                    }
                }
            }
            Drag::Move { from, places, all } => {
                let (mut dx, mut dy) = (e.at.0 - from.0, e.at.1 - from.1);
                if e.shift {
                    // Only along one direction.
                    if dx.abs() > dy.abs() { dy = 0 } else { dx = 0 }
                }
                self.guides.clear();
                if !e.alt {
                    let others = self.others();
                    let now = Rect { x: all.x + dx, y: all.y + dy, ..all };
                    let (sx, _) = snap(&now, &others, true, [!e.shift || dx != 0; 3], e.reach);
                    let (sy, _) = snap(&now, &others, false, [!e.shift || dy != 0; 3], e.reach);
                    (dx, dy) = (dx + sx, dy + sy);
                    let now = Rect { x: all.x + dx, y: all.y + dy, ..all };
                    self.guides.extend(snap(&now, &others, true, [true; 3], 0).1);
                    self.guides.extend(snap(&now, &others, false, [true; 3], 0).1);
                }
                self.touch();
                self.update_shapes(|shape| {
                    if let Some((_, mut place)) = places.iter().find(|p| p.0 == shape.id).copied() {
                        (place.area.x, place.area.y) = (place.area.x + dx, place.area.y + dy);
                        shape.place = Some(place);
                    }
                });
                self.drag = Drag::Move { from, places, all };
                true
            }
            Drag::Size { id, x, y, old, line, began } => {
                if began { self.touch() } else { self.begin() }
                let picture = self.shape(id).is_some_and(|s| matches!(s.kind, Kind::Picture { .. } | Kind::Group { .. }));
                let ratio = x != 0 && y != 0 && !line && picture != e.shift;
                let mut at = e.at;
                self.guides.clear();
                if old.turn == 0 && !e.alt && !ratio {
                    // The point itself lines up. It is an area without a size.
                    let others = self.others();
                    let point = Rect { x: at.0, y: at.1, w: 0, h: 0 };
                    let (sx, across) = if x != 0 { snap(&point, &others, true, [true; 3], e.reach) } else { (0, Vec::new()) };
                    let (sy, down) = if y != 0 { snap(&point, &others, false, [true; 3], e.reach) } else { (0, Vec::new()) };
                    at = (at.0 + sx, at.1 + sy);
                    self.guides = across.into_iter().chain(down).collect();
                }
                let place = resized(&old, x, y, at, ratio, line);
                self.update_shapes(|shape| shape.place = Some(place));
                self.drag = Drag::Size { id, x, y, old, line, began: true };
                true
            }
            Drag::Turn { id, old, began } => {
                if began { self.touch() } else { self.begin() }
                let place = Place { turn: angle(&old, e.at, e.shift), ..old };
                self.update_shapes(|shape| shape.place = Some(place));
                self.drag = Drag::Turn { id, old, began: true };
                true
            }
            Drag::Text => {
                self.drag = Drag::Text;
                let Some(caret) = self.text.as_ref().and_then(|t| t.hit(e.at)) else { return false };
                self.select(|editor| {
                    let anchor = editor.selection().anchor.clone();
                    editor.select(Selection { anchor, caret });
                });
                true
            }
            Drag::Frame { from, before, .. } => {
                let area = between(from, e.at);
                let touched = |place: &Place| {
                    let own = around(place);
                    own.x <= area.right() && own.right() >= area.x && own.y <= area.bottom() && own.bottom() >= area.y
                };
                let mut chosen = before.clone();
                if let Some(slide) = self.slide().cloned() {
                    let new = slide.shapes.iter().filter(|s| !s.hidden && !before.contains(&s.id));
                    chosen.extend(new.filter(|s| self.whole(s).is_some_and(|w| touched(&w.place))).map(|s| s.id));
                }
                self.shapes = chosen;
                self.drag = Drag::Frame { from, to: e.at, before };
                true
            }
        }
    }

    fn drop(&mut self, _: Pointer) -> bool {
        self.guides.clear();
        match core::mem::take(&mut self.drag) {
            Drag::None | Drag::Text => false,
            Drag::Ready { enter, .. } => {
                if let (true, Some(id)) = (enter, self.shapes.last().copied()) {
                    self.write_in(id);
                }
                true
            }
            _ => true,
        }
    }

    /// What a dragged shape can line up with.
    fn others(&self) -> Vec<Rect> {
        let whole = Rect { x: 0, y: 0, w: self.deck.width, h: self.deck.height };
        let Some(slide) = self.slide() else { return Vec::new() };
        let free = slide.shapes.iter().filter(|s| !s.hidden && !self.shapes.contains(&s.id));
        core::iter::once(whole).chain(free.filter_map(|s| Some(around(&self.whole(s)?.place)))).collect()
    }

    /// Moves the chosen shapes with the keys.
    pub fn nudge(&mut self, dx: Length, dy: Length) {
        self.change_places(|place| (place.area.x, place.area.y) = (place.area.x + dx, place.area.y + dy));
    }
}

fn between(a: At, b: At) -> Rect {
    Rect { x: a.0.min(b.0), y: a.1.min(b.1), w: (a.0 - b.0).abs(), h: (a.1 - b.1).abs() }
}
