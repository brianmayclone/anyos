// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! What lies in front, and lining shapes up.

use alloc::rc::Rc;
use alloc::vec::Vec;

use super::shapes::{around, hull};
use super::Desk;
use crate::shape::Shape;
use libdocument::layout::Rect;
use libdocument::Length;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Move {
    Front,
    Forward,
    Backward,
    Back,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    Left,
    Centre,
    Right,
    Top,
    Middle,
    Bottom,
}

impl Desk {
    pub fn arrange(&mut self, way: Move) {
        let Some(slide) = self.slide() else { return };
        let chosen = |s: &Rc<Shape>| self.shapes.contains(&s.id);
        let mut all: Vec<(bool, Rc<Shape>)> = slide.shapes.iter().map(|s| (chosen(s), s.clone())).collect();
        match way {
            Move::Front => all.sort_by_key(|s| s.0),
            Move::Back => all.sort_by_key(|s| !s.0),
            Move::Forward => (1..all.len()).rev().for_each(|n| {
                if all[n - 1].0 && !all[n].0 {
                    all.swap(n - 1, n);
                }
            }),
            Move::Backward => (1..all.len()).for_each(|n| {
                if all[n].0 && !all[n - 1].0 {
                    all.swap(n - 1, n);
                }
            }),
        }
        let new: Vec<Rc<Shape>> = all.into_iter().map(|s| s.1).collect();
        if new.iter().map(|s| s.id).ne(slide.shapes.iter().map(|s| s.id)) {
            self.change_slide(|slide| slide.shapes = new);
        }
    }

    /// Several shapes line up with each other, a single one with the slide.
    pub fn align(&mut self, edge: Edge) {
        let places = self.places();
        let whole = Rect { x: 0, y: 0, w: self.deck.width, h: self.deck.height };
        let target = if places.len() > 1 { hull(places.iter().map(|p| around(&p.1))) } else { Some(whole) };
        let Some(to) = target.filter(|_| !places.is_empty()) else { return };
        self.change_places(|place| {
            let own = around(place);
            match edge {
                Edge::Left => place.area.x += to.x - own.x,
                Edge::Centre => place.area.x += to.x + to.w / 2 - own.x - own.w / 2,
                Edge::Right => place.area.x += to.right() - own.right(),
                Edge::Top => place.area.y += to.y - own.y,
                Edge::Middle => place.area.y += to.y + to.h / 2 - own.y - own.h / 2,
                Edge::Bottom => place.area.y += to.bottom() - own.bottom(),
            }
        });
    }

    /// The same gap between all neighbours. The outer ones stay.
    pub fn distribute(&mut self, down: bool) {
        let mut all: Vec<(u32, Length, Length)> = self.places().iter().map(|(id, place)| {
            let area = around(place);
            if down { (*id, area.y, area.h) } else { (*id, area.x, area.w) }
        }).collect();
        if all.len() < 3 {
            return;
        }
        all.sort_by_key(|a| a.1 + a.2 / 2);
        let (first, last) = (all[0], all[all.len() - 1]);
        let room = last.1 + last.2 - first.1 - all.iter().map(|a| a.2).sum::<Length>();
        let gap = room / (all.len() as Length - 1);
        let mut at = first.1;
        let shifts: Vec<(u32, Length)> = all.iter().map(|(id, from, size)| {
            let shift = at - from;
            at += size + gap;
            (*id, shift)
        }).collect();
        let places = self.places();
        self.change_shapes(|shape| {
            let place = places.iter().find(|p| p.0 == shape.id).map(|p| p.1);
            if let (Some(mut place), Some((_, shift))) = (place, shifts.iter().find(|s| s.0 == shape.id)) {
                *(if down { &mut place.area.y } else { &mut place.area.x }) += shift;
                shape.place = Some(place);
            }
        });
    }
}
