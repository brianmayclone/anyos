// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Slides: new ones, their order, their layout, and another template.

use alloc::rc::Rc;
use alloc::vec::Vec;

use super::Desk;
use crate::model::{LayoutId, LayoutKind, Slide};
use crate::shape::{Shape, RoleKind};
use crate::templates;

impl Desk {
    /// A new slide after the one that is shown. Without a layout it takes the one that
    /// fits: after a first slide one with a text.
    pub fn add_slide(&mut self, layout: Option<LayoutId>) {
        self.stop_writing();
        let now = self.slide().map_or(LayoutId::default(), |s| s.layout);
        let usual = || {
            let kind = self.deck.layout(now).map(|l| l.kind);
            if !matches!(kind, Some(LayoutKind::Title | LayoutKind::Section)) {
                return now;
            }
            let layouts = &self.deck.masters[now.master].layouts;
            LayoutId { layout: layouts.iter().position(|l| l.kind == LayoutKind::TitleBody).unwrap_or(now.layout), ..now }
        };
        let id = layout.unwrap_or_else(usual);
        self.begin();
        let at = if self.deck.slides.is_empty() { 0 } else { self.place() + 1 };
        let new = templates::slide(&self.deck, id);
        self.slide = self.deck.add(at, new);
        self.shapes.clear();
    }

    pub fn duplicate_slides(&mut self, places: &[usize]) {
        let copies: Vec<Slide> = self.at(places);
        self.insert_slides(places.iter().max().map_or(0, |p| p + 1), copies);
    }

    pub fn at(&self, places: &[usize]) -> Vec<Slide> {
        places.iter().filter_map(|p| self.deck.slides.get(*p)).map(|s| (**s).clone()).collect()
    }

    /// Slides of this presentation, which get numbers of their own.
    pub fn insert_slides(&mut self, at: usize, slides: Vec<Slide>) {
        if slides.is_empty() {
            return;
        }
        self.stop_writing();
        self.begin();
        let mut first = None;
        for (n, slide) in slides.into_iter().enumerate() {
            let id = self.deck.add(at + n, slide);
            first.get_or_insert(id);
        }
        self.slide = first.unwrap_or(self.slide);
        self.shapes.clear();
    }

    /// The last slide stays.
    pub fn delete_slides(&mut self, places: &[usize]) -> bool {
        let gone: Vec<u32> = places.iter().filter_map(|p| self.deck.slides.get(*p)).map(|s| s.id).collect();
        if gone.is_empty() || gone.len() >= self.deck.slides.len() {
            return false;
        }
        self.stop_writing();
        self.begin();
        let place = self.place();
        let before = self.deck.slides[..place].iter().filter(|s| gone.contains(&s.id)).count();
        self.deck.slides.retain(|s| !gone.contains(&s.id));
        if gone.contains(&self.slide) {
            self.slide = self.deck.slides[(place - before).min(self.deck.slides.len() - 1)].id;
            self.shapes.clear();
        }
        true
    }

    /// In front of the slide that is at `to` now.
    pub fn move_slides(&mut self, places: &[usize], to: usize) -> bool {
        let moved: Vec<u32> = places.iter().filter_map(|p| self.deck.slides.get(*p)).map(|s| s.id).collect();
        let (mut picked, mut rest, mut target) = (Vec::new(), Vec::new(), 0);
        for (place, slide) in self.deck.slides.iter().enumerate() {
            if place == to {
                target = rest.len();
            }
            if moved.contains(&slide.id) { picked.push(slide.clone()) } else { rest.push(slide.clone()) }
        }
        if to >= self.deck.slides.len() {
            target = rest.len();
        }
        rest.splice(target..target, picked);
        if rest.iter().map(|s| s.id).eq(self.deck.slides.iter().map(|s| s.id)) {
            return false;
        }
        self.stop_writing();
        self.begin();
        self.deck.slides = rest;
        true
    }

    /// Leaves slides out of the show, or shows them again.
    pub fn hide_slides(&mut self, places: &[usize]) {
        let hide = places.iter().filter_map(|p| self.deck.slides.get(*p)).any(|s| !s.hidden);
        self.begin();
        for place in places {
            if let Some(slide) = self.deck.slides.get_mut(*place) {
                Rc::make_mut(slide).hidden = hide;
            }
        }
    }

    /// How the slides at these places come in.
    pub fn set_change(&mut self, places: &[usize], set: impl Fn(&mut crate::Transition)) {
        self.begin();
        for place in places {
            if let Some(slide) = self.deck.slides.get_mut(*place) {
                set(&mut Rc::make_mut(slide).change);
            }
        }
    }

    pub fn set_layout(&mut self, places: &[usize], id: LayoutId) {
        self.stop_writing();
        self.begin();
        for place in places {
            self.lay_out(*place, id);
        }
        self.settle();
    }

    /// Gives a slide the placeholders of a layout. What was written stays.
    fn lay_out(&mut self, place: usize, id: LayoutId) {
        let wanted = templates::slide(&self.deck, id).shapes;
        let Some(slide) = self.deck.slides.get_mut(place).map(Rc::make_mut) else { return };
        slide.layout = id;
        let title = |kind: RoleKind| matches!(kind, RoleKind::Title | RoleKind::CentredTitle);
        let in_margin = |kind: RoleKind| matches!(kind, RoleKind::Date | RoleKind::Footer | RoleKind::Number | RoleKind::Header);
        let mut open: Vec<Rc<Shape>> = wanted;
        for shape in &mut slide.shapes {
            let Some(role) = shape.role.filter(|r| !in_margin(r.kind)) else { continue };
            // The first place for the same kind of text is taken.
            let fits = open.iter().position(|o| o.role.is_some_and(|o| title(o.kind) == title(role.kind)));
            if let Some(new) = fits.map(|n| open.remove(n)) {
                Rc::make_mut(shape).role = new.role;
            }
        }
        // Empty ones without a place go, others stay where they were written.
        let layout = self.deck.masters.get(id.master).and_then(|m| m.layouts.get(id.layout));
        let known = |shape: &Shape| shape.role.is_none_or(|r| in_margin(r.kind) || layout.is_some_and(|l| l.shapes.iter().any(|s| s.role == Some(r))));
        slide.shapes.retain(|s| known(s) || s.text.as_ref().is_some_and(|t| !t.is_empty()));
        for mut shape in open {
            Rc::make_mut(&mut shape).id = crate::shape::free_id(&slide.shapes);
            slide.shapes.push(shape);
        }
    }

    /// Another look for all slides.
    pub fn set_template(&mut self, number: usize) {
        self.stop_writing();
        self.begin();
        let master = templates::master(number, &mut self.deck);
        let kinds: Vec<LayoutKind> = self.deck.slides.iter().map(|s| self.deck.layout(s.layout).map_or(LayoutKind::Other, |l| l.kind)).collect();
        let layouts: Vec<LayoutKind> = master.layouts.iter().map(|l| l.kind).collect();
        self.deck.masters = alloc::vec![Rc::new(master)];
        for (place, kind) in kinds.into_iter().enumerate() {
            let find = |kind| layouts.iter().position(|l| *l == kind);
            let layout = find(kind).or_else(|| find(LayoutKind::TitleBody)).unwrap_or(0);
            self.lay_out(place, LayoutId { master: 0, layout });
        }
        self.settle();
    }

    /// Notes of the slide that is shown. Typing them is one step.
    pub fn set_notes(&mut self, text: &str) {
        let now = self.slide().map_or_else(Default::default, |s| crate::text::plain(&s.notes));
        if now == text {
            return;
        }
        if self.noted == self.version { self.touch() } else { self.begin() }
        self.noted = self.version;
        if let Some(slide) = self.slide_mut() {
            slide.notes = if text.is_empty() { Vec::new() } else { crate::Text::new(text).blocks };
        }
    }
}
