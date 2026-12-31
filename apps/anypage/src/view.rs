// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! The pages of the document in the middle of the window.

use alloc::vec::Vec;

use libanyui_client as ui;
use libdocument::edit::Place;
use libdocument::layout::{Address, Layout, Rect};
use libdocument::length::{Length, POINT};
use libdocument::Object;
use libpages::pixels::{fill, frame_box};
use libpages::{Layout as Column, Pane, Zoom};
use libtypeset::{Fonts, Pictures, Screen};
use ui::Widget;

use crate::app;

pub struct View {
    pub pane: Pane,
    pub fonts: Fonts,
    pub pictures: Pictures,
    pub layout: Layout,
    pub column: Column,
    pub zoom: Zoom,
    /// The page of the caret.
    pub page: usize,
    /// A picture that is selected: where its letter is.
    pub chosen: Option<(Address, usize)>,
    /// Its size while a corner is dragged.
    pub pulled: Option<(Length, Length)>,
    /// The pages in the window without caret and selection.
    base: Vec<u32>,
    /// `base` is out of date, or only what is drawn over it.
    pub dirty: bool,
    pub marked: bool,
    lit: bool,
    room: (u32, u32),
}

/// Pixels of the handles of a picture, at 100 %.
pub const HANDLE: i32 = 9;

impl View {
    pub fn new(win: &ui::Window, fonts: Fonts) -> Self {
        let pane = Pane::new();
        pane.scroll.set_dock(ui::DOCK_FILL);
        pane.scroll.set_color(ground());
        win.add(&pane.scroll);
        Self {
            pane,
            fonts,
            pictures: Pictures::new(crate::pictures::decode),
            layout: Layout::default(),
            column: Column::default(),
            zoom: Zoom::Percent(100),
            page: 0,
            chosen: None,
            pulled: None,
            base: Vec::new(),
            dirty: true,
            marked: true,
            lit: true,
            room: (0, 0),
        }
    }

    pub fn focus(&self) {
        self.pane.canvas.focus();
    }

    pub fn percent(&self) -> u32 {
        (self.column.scale / libpages::layout::FULL * 100. + 0.5) as u32
    }

    /// Breaks the text into pages again. Paragraphs that did not change keep their lines.
    pub fn arrange(&mut self) {
        let editor = &mut app().editor;
        if editor.take_stale() {
            self.layout.reset();
        }
        self.layout.update(editor.document(), &mut self.fonts);
        if let Some((address, at)) = &self.chosen {
            let there = editor.paragraph(address).and_then(|p| p.object_at(*at));
            if !matches!(there, Some(Object::Picture(_))) {
                self.chosen = None;
            }
        }
        self.place();
    }

    /// Where the pages lie at this zoom.
    pub fn place(&mut self) {
        let points = |l: Length| l as f64 / POINT as f64;
        let sizes: Vec<(f64, f64)> = self.layout.pages.iter().map(|p| (points(p.width), points(p.height))).collect();
        self.column = Column::new(&sizes, self.zoom, self.pane.room());
        self.pane.follow(self.column.size);
        self.dirty = true;
    }

    /// Another zoom, with the same place in the middle or under the pointer.
    pub fn zoom_to(&mut self, zoom: Zoom, at: Option<(i32, i32)>) {
        let (px, py) = at.unwrap_or((self.pane.seen.0 as i32 / 2, self.pane.seen.1 as i32 / 2));
        let old = self.at(px, py);
        self.zoom = zoom;
        self.place();
        if let Some((page, x, y)) = old {
            let (x, y) = self.to_window(page, x, y);
            let (sx, sy) = self.pane.offset();
            self.pane.scroll_to(sx + x as i32 - px, sy + y as i32 - py);
        }
    }

    // ── Places ───────────────────────────────────────────────────────

    /// The page at a place of the window and the place on it.
    pub fn at(&self, x: i32, y: i32) -> Option<(usize, Length, Length)> {
        let (sx, sy) = self.pane.offset();
        let page = self.column.page_at((y + sy) as f64);
        self.on_page(page, x + sx, y + sy)
    }

    pub fn on_page(&self, page: usize, x: i32, y: i32) -> Option<(usize, Length, Length)> {
        let place = self.column.pages.get(page)?;
        let lengths = |points: f64| (points / self.column.scale * POINT as f64) as Length;
        Some((page, lengths(x as f64 - place.x), lengths(y as f64 - place.y)))
    }

    /// The same way back.
    pub fn to_window(&self, page: usize, x: Length, y: Length) -> (f64, f64) {
        let (sx, sy) = self.pane.offset();
        let Some(place) = self.column.pages.get(page) else { return (0., 0.) };
        let points = |l: Length| l as f64 / POINT as f64 * self.column.scale;
        (place.x + points(x) - sx as f64, place.y + points(y) - sy as f64)
    }

    /// The selected picture: its page and its area.
    pub fn chosen_area(&self) -> Option<(usize, Rect)> {
        let (address, at) = self.chosen.as_ref()?;
        let near = self.layout.object_area(address, *at)?;
        Some(match self.pulled {
            Some((w, h)) => (near.0, Rect { w, h, ..near.1 }),
            None => near,
        })
    }

    /// Scrolls until the caret can be seen.
    pub fn reveal(&mut self) {
        let caret = &app().editor.selection().caret;
        let Some(caret) = self.layout.caret(&caret.address, caret.at, self.page) else { return };
        self.page = caret.page;
        let (x, top) = self.to_window(caret.page, caret.x, caret.y);
        let (_, bottom) = self.to_window(caret.page, caret.x, caret.y + caret.height);
        let (sx, sy) = self.pane.offset();
        let (w, h) = (self.pane.seen.0 as f64, self.pane.seen.1 as f64);
        const ROOM: f64 = 24.;
        let mut to = (sx, sy);
        if top < ROOM {
            to.1 += (top - ROOM) as i32;
        } else if bottom > h - ROOM {
            to.1 += (bottom - h + ROOM) as i32;
        }
        if x < ROOM {
            to.0 += (x - ROOM) as i32;
        } else if x > w - ROOM {
            to.0 += (x - w + ROOM) as i32;
        }
        if to != (sx, sy) {
            self.pane.scroll_to(to.0, to.1);
            self.dirty = true;
        }
        self.lit = true;
    }

    /// Shows the top of a page and puts the caret there.
    pub fn go_to(&mut self, page: usize) {
        let Some(text) = self.layout.pages.get(page).map(|p| p.text) else { return };
        if let Some((address, at)) = self.layout.hit(page, text.x, text.y, false) {
            app().editor.place(Place::new(address, at), false);
        }
        if let Some(place) = self.column.pages.get(page) {
            let x = self.pane.offset().0;
            self.pane.scroll_to(x, (place.y - libpages::layout::GAP) as i32);
        }
        self.page = page;
        self.dirty = true;
        crate::refresh();
    }

    // ── Drawing ──────────────────────────────────────────────────────

    pub fn blink(&mut self) {
        self.lit = !self.lit || !self.pane.canvas.has_focus();
        self.marked = true;
    }

    pub fn draw(&mut self) {
        let room = self.pane.scroll.get_size();
        if room != self.room {
            self.room = room;
            self.place();
        }
        self.dirty |= self.pane.follow(self.column.size);
        let (width, height) = self.pane.pixels();
        if width == 0 || height == 0 {
            return;
        }
        if core::mem::take(&mut self.dirty) || self.base.len() != width * height {
            self.pages(width, height);
            self.marked = true;
        }
        if core::mem::take(&mut self.marked) {
            let mut pixels = self.base.clone();
            self.marks(&mut pixels, (width, height));
            self.pane.canvas.copy_pixels_from(&pixels);
        }
    }

    fn scale(&self) -> f64 {
        ui::theme::get_scale_factor().max(100) as f64 / 100.
    }

    fn pages(&mut self, width: usize, height: usize) {
        self.base.clear();
        self.base.resize(width * height, ground());
        let scale = self.scale();
        let (sx, sy) = self.pane.offset();
        let shown = self.column.between(sy as f64, sy as f64 + self.pane.seen.1 as f64);
        let edge = ui::theme::colors().separator;
        for number in shown {
            let (Some(page), Some(place)) = (self.layout.pages.get(number), self.column.pages.get(number)) else { continue };
            let pixel = |points: f64| round(points * scale);
            let (x, y) = (pixel(place.x - sx as f64), pixel(place.y - sy as f64));
            let (w, h) = (pixel(place.w), pixel(place.h));
            fill(&mut self.base, (width, height), [x - 1, y - 1, x + w + 1, y + h + 1], edge, 255);
            fill(&mut self.base, (width, height), [x, y, x + w, y + h], 0xFF_FFFF, 255);
            let mut screen = Screen {
                pixels: &mut self.base,
                width,
                height,
                x,
                y,
                density: (self.column.scale * 72. * scale * 100. + 0.5) as u32,
                document: app().editor.document(),
                pictures: &mut self.pictures,
            };
            screen.page(page);
        }
    }

    /// Selection, caret and handles over the finished pages.
    fn marks(&self, on: &mut [u32], size: (usize, usize)) {
        let scale = self.scale();
        let accent = ui::theme::colors().accent & 0xFF_FFFF;
        let area = |page: usize, r: Rect| {
            let (a, b) = (self.to_window(page, r.x, r.y), self.to_window(page, r.right(), r.bottom()));
            [a.0, a.1, b.0, b.1].map(|v| round(v * scale))
        };
        if let Some((page, picture)) = self.chosen_area() {
            let [left, top, right, bottom] = area(page, picture);
            let line = round(scale * 1.5).max(1);
            frame_box(on, size, [left - line, top - line, right + line, bottom + line], accent, line);
            let half = round(HANDLE as f64 * scale / 2.);
            for (x, y) in [(left, top), (right, top), (left, bottom), (right, bottom)] {
                fill(on, size, [x - half, y - half, x + half, y + half], accent, 255);
                fill(on, size, [x - half + line, y - half + line, x + half - line, y + half - line], 0xFF_FFFF, 255);
            }
            return;
        }
        let editor = &app().editor;
        let selection = editor.selection();
        if selection.is_empty() {
            let caret = &selection.caret;
            if !self.lit {
                return;
            }
            if let Some(c) = self.layout.caret(&caret.address, caret.at, self.page) {
                let edges = area(c.page, Rect { x: c.x, y: c.y, w: 0, h: c.height });
                let wide = round(1.5 * scale).max(1);
                fill(on, size, [edges[0] - wide / 2, edges[1], edges[0] - wide / 2 + wide, edges[3]], accent, 255);
            }
            return;
        }
        for (address, range) in editor.selected() {
            // Only what the window shows costs time.
            for (page, mut mark) in self.layout.areas(&address, range.start, range.end) {
                let empty = range.start == range.end || mark.w == 0;
                if empty {
                    mark.w = 5 * POINT;
                }
                fill(on, size, area(page, mark), accent, 70);
            }
        }
    }
}

fn round(value: f64) -> i32 {
    (value + if value < 0. { -0.5 } else { 0.5 }) as i32
}

fn ground() -> u32 {
    ui::theme::colors().editor_bg
}
