// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Small pictures of the pages on the left. They are drawn when there is time.

use alloc::vec::Vec;
use libanyui_client as ui;
use libdocument::length::POINT;
use libpages::pixels::{copy, fill, frame_box};
use libpages::{Layout as Column, Pane};
use libtypeset::Screen;
use ui::Widget;

use crate::app;

const WIDTH: u32 = 164;
/// Below each page, for its number.
const NUMBER: f64 = 20.;
const GAP: f64 = 12.;
/// Windows that are narrower have no room for it.
const LEAST: u32 = 900;

struct Picture {
    version: u64,
    width: usize,
    height: usize,
    pixels: Vec<u32>,
}

pub struct Thumbs {
    pub pane: Pane,
    column: Column,
    pictures: Vec<Option<Picture>>,
    wanted: bool,
    shown: bool,
    pub stale: bool,
    /// The page that was marked last.
    page: usize,
}

impl Thumbs {
    pub fn new(win: &ui::Window) -> Self {
        let pane = Pane::new();
        pane.scroll.set_dock(ui::DOCK_LEFT);
        pane.scroll.set_size(WIDTH, 300);
        pane.scroll.set_color(ui::theme::colors().sidebar_bg);
        win.add(&pane.scroll);
        pane.scroll.on_scroll(|_| {
            let thumbs = &mut app().thumbs;
            thumbs.stale |= thumbs.pane.stick();
        });
        pane.canvas.on_mouse_down(|_, y, button| {
            if button > 1 {
                return;
            }
            let thumbs = &app().thumbs;
            let page = thumbs.column.page_at((y + thumbs.pane.offset().1) as f64);
            app().view.go_to(page);
            app().view.focus();
        });
        Self { pane, column: Column::default(), pictures: Vec::new(), wanted: true, shown: true, stale: true, page: usize::MAX }
    }

    pub fn toggle(&mut self) {
        self.wanted = !self.shown;
        self.set(self.wanted);
    }

    fn set(&mut self, on: bool) {
        self.shown = on;
        self.pane.scroll.set_visible(on);
        self.stale = true;
    }

    pub fn fit(&mut self, width: u32) {
        self.set(self.wanted && width >= LEAST);
    }

    /// Draws one page that is out of date, or shows what is there.
    pub fn step(&mut self) {
        if !self.shown {
            return;
        }
        let view = &mut app().view;
        let points = |l| l as f64 / POINT as f64;
        let sizes: Vec<(f64, f64)> = view.layout.pages.iter().map(|p| (points(p.width), points(p.height))).collect();
        let widest = sizes.iter().fold(1f64, |m, s| m.max(s.0));
        let room = self.pane.room().0 as f64;
        let scale = ((room - 4. * GAP) / widest).max(0.02);
        self.column = Column::place(&sizes, scale, room, GAP, NUMBER);
        self.stale |= self.pane.follow(self.column.size);
        self.pictures.resize_with(sizes.len(), || None);
        if self.page != view.page {
            self.page = view.page;
            self.stale = true;
            self.reveal();
        }
        let top = self.pane.offset().1 as f64;
        let seen = self.column.between(top, top + self.pane.seen.1 as f64);
        if core::mem::take(&mut self.stale) {
            self.draw(seen.clone());
        }
        // The letters go first: while someone types, thumbnails wait.
        let version = app().editor.version();
        let old = seen.into_iter().find(|n| self.pictures[*n].as_ref().is_none_or(|p| p.version != version));
        if let Some(number) = old {
            self.picture(number, version);
            self.stale = true;
        }
    }

    fn density(&self) -> f64 {
        ui::theme::get_scale_factor().max(100) as f64 / 100.
    }

    fn picture(&mut self, number: usize, version: u64) {
        let view = &mut app().view;
        let (Some(place), Some(page)) = (self.column.pages.get(number), view.layout.pages.get(number)) else { return };
        let fine = self.density();
        let (width, height) = ((place.w * fine) as usize, (place.h * fine) as usize);
        let mut pixels = alloc::vec![0xFFFF_FFFFu32; width * height];
        if width > 0 && height > 0 {
            let density = (self.column.scale * 72. * fine * 100. + 0.5) as u32;
            let mut screen = Screen { pixels: &mut pixels, width, height, x: 0, y: 0, density, document: app().editor.document(), pictures: &mut view.pictures };
            screen.page(page);
        }
        self.pictures[number] = Some(Picture { version, width, height, pixels });
    }

    fn reveal(&mut self) {
        let Some(place) = self.column.pages.get(self.page) else { return };
        let (x, y) = self.pane.offset();
        let bottom = place.y + place.h + NUMBER;
        if place.y < y as f64 {
            self.pane.scroll_to(x, (place.y - GAP) as i32);
        } else if bottom > (y as u32 + self.pane.seen.1) as f64 {
            self.pane.scroll_to(x, (bottom - self.pane.seen.1 as f64) as i32);
        }
    }

    fn draw(&self, seen: core::ops::Range<usize>) {
        let (width, height) = self.pane.pixels();
        if width == 0 || height == 0 {
            return;
        }
        let tc = ui::theme::colors();
        let mut pixels = alloc::vec![tc.sidebar_bg; width * height];
        let size = (width, height);
        let fine = self.density();
        let top = self.pane.offset().1 as f64;
        for number in seen {
            let place = self.column.pages[number];
            let pixel = |points: f64| (points * fine + 0.5) as i32;
            let (x, y) = (pixel(place.x), ((place.y - top) * fine) as i32);
            let (w, h) = (pixel(place.w), pixel(place.h));
            let chosen = number == self.page;
            let line = if chosen { pixel(2.) } else { 1 };
            let edge = if chosen { tc.accent } else { tc.separator };
            frame_box(&mut pixels, size, [x - line, y - line, x + w + line, y + h + line], edge, line);
            fill(&mut pixels, size, [x, y, x + w, y + h], 0xFF_FFFF, 255);
            if let Some(own) = &self.pictures[number] {
                copy(&mut pixels, size, &own.pixels, own.width, own.height, x, y);
            }
            let label = alloc::format!("{}", number + 1);
            let letters = libfont_size(fine);
            let wide = ui::measure_text(&label, 0, letters).0 as i32;
            let colour = if chosen { tc.text } else { tc.text_secondary };
            libtypeset::label(&mut pixels, size, (x + (w - wide) / 2, y + h + pixel(4.)), colour, letters, &label);
        }
        self.pane.canvas.copy_pixels_from(&pixels);
    }
}

/// Letters of 11 points on this display.
fn libfont_size(fine: f64) -> u16 {
    (11. * fine + 0.5) as u16
}
