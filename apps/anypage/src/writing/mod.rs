// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! A text document in the window: the bridge between `libdocument` and `libpages`.

mod keys;
mod pointer;

use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;

use libdocument::edit::Place;
use libdocument::layout::{Address, Layout, Page, Rect};
use libdocument::length::{Length, POINT};
use libdocument::{Block, Document, Editor, Object};
use libpages::{Area, Heading, Key, Mark, MarkColour, Paged, Pointer, Progress, Reaction, Subject, Surface};
use libtypeset::{Fonts, Pictures, Screen};

pub struct Writing {
    pub editor: Editor,
    pub fonts: Fonts,
    pub pictures: RefCell<Pictures>,
    pub layout: Layout,
    /// Changes with the picture of each page.
    versions: Vec<u64>,
    newest: u64,
    /// The page of the caret.
    pub page: usize,
    /// A picture that is selected: where its letter is.
    pub chosen: Option<(Address, usize)>,
    /// Its size while a corner is dragged.
    pulled: Option<(Length, Length)>,
    drag: pointer::Drag,
}

/// Points of a page, and back.
fn points(length: Length) -> f64 {
    length as f64 / POINT as f64
}
fn length(points: f64) -> Length {
    (points * POINT as f64) as Length
}
fn area(area: Rect) -> libpages::Rect {
    [points(area.x), points(area.y), points(area.right()), points(area.bottom())]
}

impl Writing {
    pub fn new(document: Document, fonts: Fonts) -> Self {
        let mut new = Self {
            editor: Editor::new(document),
            fonts,
            pictures: RefCell::new(Pictures::new(libtypeset::decode::decode)),
            layout: Layout::default(),
            versions: Vec::new(),
            newest: 0,
            page: 0,
            chosen: None,
            pulled: None,
            drag: pointer::Drag::None,
        };
        new.arrange();
        new
    }

    pub fn open(&mut self, document: Document) {
        self.editor = Editor::new(document);
        self.layout.reset();
        (self.page, self.chosen, self.pulled, self.drag) = (0, None, None, pointer::Drag::None);
        self.arrange();
    }

    /// Breaks the text into pages again. Says whether their number or size has changed.
    fn arrange(&mut self) -> bool {
        if self.editor.take_stale() {
            self.layout.reset();
        }
        let old = self.layout.pages.clone();
        self.layout.update(self.editor.document(), &mut self.fonts);
        let new = &self.layout.pages;
        self.versions.resize(new.len(), 0);
        for (number, page) in new.iter().enumerate() {
            if !old.get(number).is_some_and(|o| o.looks_like(page)) {
                self.newest += 1;
                self.versions[number] = self.newest;
            }
        }
        let size = |p: &Page| (p.width, p.height);
        old.len() != new.len() || old.iter().zip(new).any(|(a, b)| size(a) != size(b))
    }

    /// After each change of the document.
    pub fn changed(&mut self) -> Reaction {
        let pages = self.arrange();
        if self.picture().is_none() {
            self.chosen = None;
        }
        let shown = self.moved();
        Reaction { pages, ..shown }
    }

    /// After a move of the caret.
    pub fn moved(&mut self) -> Reaction {
        let caret = &self.editor.selection().caret;
        let place = self.layout.caret(&caret.address, caret.at, self.page);
        if let Some(place) = place {
            self.page = place.page;
        }
        let reveal = place.map(|c| (c.page, area(Rect { x: c.x, y: c.y, w: 0, h: c.height })));
        Reaction { reveal, ..Reaction::subject() }
    }

    /// The picture that is selected.
    pub fn picture(&self) -> Option<&libdocument::Picture> {
        let (address, at) = self.chosen.as_ref()?;
        match self.editor.paragraph(address)?.object_at(*at)? {
            Object::Picture(picture) => Some(picture),
            Object::Embedded(embedded) => Some(&embedded.picture),
            _ => None,
        }
    }

    /// A table of anyCal is selected.
    pub fn is_spreadsheet(&self) -> bool {
        let object = self.chosen.as_ref().and_then(|(address, at)| self.editor.paragraph(address)?.object_at(*at));
        object.and_then(crate::tables::embedded).is_some()
    }

    pub fn change_picture(&mut self, change: impl FnOnce(&mut libdocument::Picture)) {
        let Some((address, at)) = self.chosen.clone() else { return };
        self.editor.change_object(&address, at, |object| {
            match object {
                Object::Picture(picture) => change(alloc::rc::Rc::make_mut(picture)),
                Object::Embedded(embedded) => change(&mut alloc::rc::Rc::make_mut(embedded).picture),
                _ => {}
            }
        });
    }

    fn picture_area(&self) -> Option<(usize, Rect)> {
        let (address, at) = self.chosen.as_ref()?;
        let (page, area) = self.layout.object_area(address, *at)?;
        Some((page, self.pulled.map_or(area, |(w, h)| Rect { w, h, ..area })))
    }

    /// The section of the page with the caret.
    pub fn section(&self) -> usize {
        self.layout.pages.get(self.page).map_or(0, |p| p.section)
    }

    /// The headings of the body with the numbers of their paragraphs.
    pub fn headings(&self) -> Vec<(usize, Heading)> {
        let mut found = Vec::new();
        let document = self.editor.document();
        for (number, block) in document.body.iter().enumerate() {
            let Block::Paragraph(paragraph) = block else { continue };
            let level = self.editor.shape(paragraph).outline;
            if level < 9 && !paragraph.is_empty() {
                let place = self.layout.caret(&Address::body(number), 0, 0);
                let text: String = paragraph.text().chars().filter(|c| *c != libdocument::text::OBJECT).collect();
                found.extend(place.map(|c| (number, Heading { text, level, page: c.page, y: points(c.y) })));
            }
        }
        found
    }

    /// Puts the caret on a page that is shown without it.
    pub fn go_to(&mut self, page: usize) {
        let Some(text) = self.layout.pages.get(page).map(|p| p.text) else { return };
        self.page = page;
        self.chosen = None;
        if let Some((address, at)) = self.layout.hit(page, text.x, text.y, false) {
            self.editor.place(Place::new(address, at), false);
        }
    }

    /// Into the header or footer of a page. An empty one is made.
    pub fn enter_margin(&mut self, page: usize, footer: bool) -> Reaction {
        self.page = page;
        self.chosen = None;
        let story = self.editor.make_margin(self.section(), footer);
        if let Some(address) = self.editor.first_of(story) {
            let end = self.editor.paragraph(&address).map_or(0, |p| p.text().len());
            self.editor.place(Place::new(address, end), false);
        }
        self.changed()
    }
}

impl Paged for Writing {
    fn pages(&self) -> usize {
        self.layout.pages.len()
    }
    fn page_id(&self, page: usize) -> u64 {
        page as u64
    }
    fn size(&self, page: usize) -> (f64, f64) {
        self.layout.pages.get(page).map_or((1., 1.), |p| (points(p.width), points(p.height)))
    }
    fn version(&self, page: usize) -> u64 {
        self.versions.get(page).copied().unwrap_or(0)
    }

    fn paint(&self, page: usize, view: [f64; 6], _: Area, on: &mut Surface) {
        let Some(page) = self.layout.pages.get(page) else { return };
        let whole = |v: f64| (v + if v < 0. { -0.5 } else { 0.5 }) as i32;
        let mut screen = Screen {
            pixels: on.pixels,
            width: on.width,
            height: on.height,
            x: whole(view[4]),
            y: whole(view[5]),
            density: (view[0] * 7200. + 0.5) as u32,
            document: self.editor.document(),
            pictures: &mut self.pictures.borrow_mut(),
        };
        screen.page(page);
    }

    fn marks(&self, page: usize) -> Vec<Mark> {
        if let Some((own, picture)) = self.picture_area() {
            return if own == page { alloc::vec![Mark::Frame { area: area(picture), handles: true }] } else { Vec::new() };
        }
        let selection = self.editor.selection();
        if selection.is_empty() {
            let caret = self.layout.caret(&selection.caret.address, selection.caret.at, self.page).filter(|c| c.page == page);
            return caret.map(|c| {
                let x = points(c.x);
                Mark::Caret { top: [x, points(c.y)], bottom: [x, points(c.y + c.height)] }
            }).into_iter().collect();
        }
        let mut quads = Vec::new();
        for (address, range) in self.editor.selected() {
            for mut own in self.layout.areas(&address, range.start, range.end, page) {
                // The end of a paragraph can be seen too.
                own.w = own.w.max(4 * POINT);
                let [l, t, r, b] = area(own);
                quads.push([[l, t], [r, t], [r, b], [l, b]]);
            }
        }
        alloc::vec![Mark::Areas { quads, colour: MarkColour::Accent }]
    }

    fn pointer(&mut self, event: Pointer) -> Reaction {
        self.point(event)
    }
    fn key(&mut self, event: Key) -> Reaction {
        self.press(event)
    }

    /// The bar of the window searches with [`crate::find`].
    fn find(&mut self, _: &libpages::Search) {}
    fn find_step(&mut self) -> Progress {
        Progress { done: true, ..Default::default() }
    }
    fn find_next(&mut self, _: bool) -> Reaction {
        Reaction::default()
    }

    fn outline(&self) -> Vec<Heading> {
        self.headings().into_iter().map(|h| h.1).collect()
    }

    fn subject(&self) -> Subject {
        if self.chosen.is_some() {
            Subject::Picture
        } else if self.editor.in_table().is_some() {
            Subject::Table
        } else {
            Subject::Text
        }
    }
}
