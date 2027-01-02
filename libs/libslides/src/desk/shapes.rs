// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Shapes: new ones, copies, groups, and their values.

use alloc::rc::Rc;
use alloc::vec::Vec;

use libdocument::layout::Rect;
use libdocument::{Length, Media};

use super::Desk;
use crate::draw::turned;
use crate::{Build, Effect, Part, Start};
use crate::shape::{free_id, Kind, Place, Shape, TURN};

/// Shapes that were copied, with the files of their pictures.
#[derive(Clone, Default)]
pub struct Clip {
    pub shapes: Vec<Rc<Shape>>,
    pub media: Vec<(usize, Media)>,
}

/// Hands every number of a picture in a shape to `change`.
pub fn each_media(shape: &mut Shape, change: &mut dyn FnMut(&mut usize)) {
    if let Some(crate::Fill::Picture { media, .. }) = &mut shape.fill {
        change(media);
    }
    match &mut shape.kind {
        Kind::Picture { media, .. } => change(media),
        Kind::Film { media, picture, .. } => {
            change(media);
            picture.iter_mut().for_each(change);
        }
        Kind::Other { picture } => picture.iter_mut().for_each(change),
        Kind::Group { shapes, .. } => shapes.iter_mut().for_each(|s| each_media(Rc::make_mut(s), change)),
        Kind::Form(_) | Kind::Line(_) | Kind::Table(_) => {}
    }
}

/// The upright box around a turned one.
pub fn around(place: &Place) -> Rect {
    let (sin, cos) = turned(place.turn);
    let (w, h) = (place.area.w as f64, place.area.h as f64);
    let (fw, fh) = ((w * cos.abs() + h * sin.abs()) as Length, (w * sin.abs() + h * cos.abs()) as Length);
    Rect { x: place.area.x + (place.area.w - fw) / 2, y: place.area.y + (place.area.h - fh) / 2, w: fw, h: fh }
}

/// The box around several ones.
pub fn hull(areas: impl Iterator<Item = Rect>) -> Option<Rect> {
    areas.reduce(|a, b| {
        let (x, y) = (a.x.min(b.x), a.y.min(b.y));
        Rect { x, y, w: a.right().max(b.right()) - x, h: a.bottom().max(b.bottom()) - y }
    })
}

/// Gives a shape and everything in it numbers from `next` on.
fn renumber(shape: &mut Shape, next: &mut u32) {
    shape.id = *next;
    *next += 1;
    if let Kind::Group { shapes, .. } = &mut shape.kind {
        shapes.iter_mut().for_each(|s| renumber(Rc::make_mut(s), next));
    }
}

impl Desk {
    /// Puts shapes on the slide and chooses them.
    pub fn insert(&mut self, shapes: Vec<Shape>) {
        self.stop_writing();
        self.begin();
        self.put(shapes);
    }

    fn put(&mut self, shapes: Vec<Shape>) {
        let Some(slide) = self.slide_mut() else { return };
        let mut next = free_id(&slide.shapes);
        let mut new = Vec::new();
        for mut shape in shapes {
            renumber(&mut shape, &mut next);
            new.push(shape.id);
            slide.shapes.push(Rc::new(shape));
        }
        self.shapes = new;
    }

    /// A place in the middle of the slide. A part of it is free of the last new shape.
    pub fn middle(&self, w: Length, h: Length) -> Place {
        let (mut x, mut y) = ((self.deck.width - w) / 2, (self.deck.height - h) / 2);
        let step = libdocument::length::INCH / 4;
        let taken = |x, y| self.slide().is_some_and(|s| s.shapes.iter().any(|s| s.place.is_some_and(|p| (p.area.x, p.area.y) == (x, y))));
        for _ in 0..20 {
            if !taken(x, y) {
                break;
            }
            (x, y) = (x + step, y + step);
        }
        Place::new(x, y, w, h)
    }

    /// A picture that no slide uses yet. It stays when the insertion is undone.
    pub fn add_media(&mut self, kind: &str, data: Vec<u8>) -> usize {
        self.deck.add_media(kind, data)
    }

    /// Changes the chosen shapes as one step.
    pub fn change_shapes(&mut self, change: impl FnMut(&mut Shape)) {
        if !self.shapes.is_empty() {
            self.begin();
            self.update_shapes(change);
        }
    }

    pub(super) fn update_shapes(&mut self, mut change: impl FnMut(&mut Shape)) {
        let chosen = self.shapes.clone();
        if let Some(slide) = self.slide_mut() {
            slide.shapes.iter_mut().filter(|s| chosen.contains(&s.id)).for_each(|s| change(Rc::make_mut(s)));
        }
        self.renew_writing();
    }

    /// Lets the chosen shapes come, go or stand out in the show. `None` takes that away.
    pub fn set_build(&mut self, part: Part, effect: Option<Effect>) {
        let chosen = self.shapes.clone();
        if chosen.is_empty() {
            return;
        }
        self.begin();
        let Some(slide) = self.slide_mut() else { return };
        for shape in chosen {
            let own = slide.builds.iter().position(|b| b.shape == shape && b.part == part && b.paragraph.is_none());
            match (own, effect) {
                (Some(own), Some(effect)) => slide.builds[own].effect = effect,
                (Some(own), None) => drop(slide.builds.remove(own)),
                (None, Some(effect)) => slide.builds.push(Build { shape, paragraph: None, part, effect, start: Start::Click, delay: 0, time: 500 }),
                (None, None) => {}
            }
        }
    }

    /// Changes this build of the chosen shapes, if they have it.
    pub fn change_builds(&mut self, part: Part, change: impl Fn(&mut Build)) {
        let chosen = self.shapes.clone();
        self.begin();
        if let Some(slide) = self.slide_mut() {
            slide.builds.iter_mut().filter(|b| b.part == part && chosen.contains(&b.shape)).for_each(change);
        }
    }

    /// Changes the places of the chosen shapes, also of those that have none of their own.
    pub fn change_places(&mut self, mut change: impl FnMut(&mut Place)) {
        let places = self.places();
        self.change_shapes(|shape| {
            if let Some((_, mut place)) = places.iter().find(|p| p.0 == shape.id).copied() {
                change(&mut place);
                place.turn = place.turn.rem_euclid(TURN);
                shape.place = Some(place);
            }
        });
    }

    /// Places of the chosen shapes, from the back to the front.
    pub fn places(&self) -> Vec<(u32, Place)> {
        let Some(slide) = self.slide() else { return Vec::new() };
        slide.shapes.iter().filter(|s| self.shapes.contains(&s.id)).filter_map(|s| Some((s.id, self.whole(s)?.place))).collect()
    }

    pub fn delete_shapes(&mut self) {
        if self.shapes.is_empty() {
            return;
        }
        self.stop_writing();
        self.begin();
        let chosen = core::mem::take(&mut self.shapes);
        if let Some(slide) = self.slide_mut() {
            slide.shapes.retain(|s| !chosen.contains(&s.id));
            slide.builds.retain(|b| !chosen.contains(&b.shape));
        }
    }

    pub fn copy(&self) -> Clip {
        let mut clip = Clip::default();
        let Some(slide) = self.slide() else { return clip };
        for shape in slide.shapes.iter().filter(|s| self.shapes.contains(&s.id)) {
            let mut shape = (**shape).clone();
            // Elsewhere its placeholder may be another one.
            shape.place = self.whole(&shape).map(|w| w.place);
            each_media(&mut shape, &mut |number| {
                if let Some(media) = self.deck.media.get(*number).filter(|_| !clip.media.iter().any(|m| m.0 == *number)) {
                    clip.media.push((*number, media.clone()));
                }
            });
            clip.shapes.push(Rc::new(shape));
        }
        clip
    }

    pub fn paste(&mut self, clip: &Clip, away: Length) {
        if clip.shapes.is_empty() {
            return;
        }
        self.stop_writing();
        self.begin();
        let numbers: Vec<(usize, usize)> = clip.media.iter().map(|(old, m)| (*old, self.deck.add_media(&m.kind, (*m.data).clone()))).collect();
        let shapes = clip.shapes.iter().map(|shape| {
            let mut shape = (**shape).clone();
            each_media(&mut shape, &mut |number| {
                if let Some(new) = numbers.iter().find(|n| n.0 == *number) {
                    *number = new.1;
                }
            });
            if let Some(place) = &mut shape.place {
                (place.area.x, place.area.y) = (place.area.x + away, place.area.y + away);
            }
            shape
        }).collect();
        self.put(shapes);
    }

    pub fn can_group(&self) -> bool {
        self.shapes.len() > 1 && self.shapes.iter().filter_map(|id| self.shape(*id)).all(|s| s.role.is_none())
    }

    pub fn group(&mut self) {
        if !self.can_group() {
            return;
        }
        let places = self.places();
        let Some(area) = hull(places.iter().map(|p| around(&p.1))) else { return };
        self.stop_writing();
        self.begin();
        let chosen = core::mem::take(&mut self.shapes);
        let Some(slide) = self.slide_mut() else { return };
        let inner: Vec<Rc<Shape>> = slide.shapes.iter().filter(|s| chosen.contains(&s.id)).cloned().collect();
        let front = slide.shapes.iter().rposition(|s| chosen.contains(&s.id)).map_or(0, |n| n + 1 - inner.len());
        slide.shapes.retain(|s| !chosen.contains(&s.id));
        let id = free_id(&slide.shapes).max(chosen.iter().max().map_or(0, |m| m + 1));
        let group = Shape { id, place: Some(Place { area, ..Default::default() }), kind: Kind::Group { inner: area, shapes: inner }, ..Default::default() };
        slide.shapes.insert(front.min(slide.shapes.len()), Rc::new(group));
        self.shapes = alloc::vec![id];
    }

    pub fn can_ungroup(&self) -> bool {
        self.shapes.iter().filter_map(|id| self.shape(*id)).any(|s| matches!(s.kind, Kind::Group { .. }))
    }

    pub fn ungroup(&mut self) {
        if !self.can_ungroup() {
            return;
        }
        self.stop_writing();
        self.begin();
        let chosen = core::mem::take(&mut self.shapes);
        let Some(slide) = self.slide_mut() else { return };
        let mut free = Vec::new();
        slide.shapes = core::mem::take(&mut slide.shapes).into_iter().flat_map(|shape| match (&shape.kind, shape.place) {
            (Kind::Group { inner, shapes }, Some(place)) if chosen.contains(&shape.id) => {
                let out: Vec<Rc<Shape>> = shapes.iter().map(|s| Rc::new(released(s, inner, &place))).collect();
                free.extend(out.iter().map(|s| s.id));
                out
            }
            _ => alloc::vec![shape],
        }).collect();
        self.shapes = free;
    }
}

/// A shape of a group at the place that it has on the slide.
fn released(shape: &Shape, inner: &Rect, group: &Place) -> Shape {
    let mut shape = shape.clone();
    let Some(own) = &mut shape.place else { return shape };
    let scale = |outer: Length, inner: Length| if inner > 0 { outer as f64 / inner as f64 } else { 1. };
    let (x, y) = (scale(group.area.w, inner.w), scale(group.area.h, inner.h));
    // From the middle of the group to the middle of the shape.
    let (mut dx, mut dy) = (
        ((own.area.x - inner.x) as f64 + own.area.w as f64 / 2.) * x - group.area.w as f64 / 2.,
        ((own.area.y - inner.y) as f64 + own.area.h as f64 / 2.) * y - group.area.h as f64 / 2.,
    );
    if group.flip_h {
        (dx, own.flip_h, own.turn) = (-dx, !own.flip_h, -own.turn);
    }
    if group.flip_v {
        (dy, own.flip_v, own.turn) = (-dy, !own.flip_v, -own.turn);
    }
    let (sin, cos) = turned(group.turn);
    let (dx, dy) = (dx * cos - dy * sin, dx * sin + dy * cos);
    let (w, h) = (own.area.w as f64 * x, own.area.h as f64 * y);
    let (cx, cy) = (group.area.x as f64 + group.area.w as f64 / 2. + dx, group.area.y as f64 + group.area.h as f64 / 2. + dy);
    own.area = Rect { x: (cx - w / 2.) as Length, y: (cy - h / 2.) as Length, w: w as Length, h: h as Length };
    own.turn = (own.turn + group.turn).rem_euclid(TURN);
    shape
}
