// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! What only the speaker sees: this slide, the next one, notes and time.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use anyos_std::i18n::{t, tf};
use anyos_std::{sys, timezone};
use libanyui_client as ui;
use libslides::{text, Desk};
use libtypeset::slides::Slides;

use crate::paint;

const MARGIN: i32 = 24;
const HEAD: i32 = 56;
const CAPTION: i32 = 26;

pub struct Speaker {
    /// The slide that the audience sees. The show itself draws here without a second display.
    pub now: ui::Canvas,
    next: ui::Canvas,
    caption: ui::Label,
    notes: ui::TextArea,
    place: ui::Label,
    passed: ui::Label,
    clock: ui::Label,
    since: u32,
    /// Seconds that are on the display.
    told: Option<u32>,
}

fn label(win: &ui::Window, size: u32, colour: u32, [x, y, w, h]: [i32; 4], align: u32) -> ui::Label {
    let label = ui::Label::new("");
    label.set_position(x, y);
    label.set_size(w.max(1) as u32, h as u32);
    label.set_font_size(size);
    label.set_text_color(colour);
    label.set_text_align(align);
    win.add(&label);
    label
}

fn canvas(win: &ui::Window, [x, y, w, h]: [i32; 4]) -> ui::Canvas {
    let canvas = ui::Canvas::new(w.max(1) as u32, h.max(1) as u32);
    canvas.set_position(x, y);
    canvas.set_size(w.max(1) as u32, h.max(1) as u32);
    win.add(&canvas);
    canvas
}

impl Speaker {
    /// `shape`: width and height of the slides.
    pub fn new(win: &ui::Window, (w, h): (u32, u32), shape: (i64, i64)) -> Self {
        let tc = ui::theme::colors();
        win.set_color(tc.window_bg);
        let (w, h) = (w as i32, h as i32);
        let high = |wide: i32| (wide as i64 * shape.1 / shape.0.max(1)) as i32;
        let third = (w - 2 * MARGIN) / 3;
        let place = label(win, 15, tc.text_secondary, [MARGIN, MARGIN, third, 24], ui::TEXT_ALIGN_LEFT);
        let passed = label(win, 20, tc.text, [MARGIN + third, MARGIN - 4, third, 30], ui::TEXT_ALIGN_CENTER);
        let clock = label(win, 15, tc.text_secondary, [MARGIN + 2 * third, MARGIN, third, 24], ui::TEXT_ALIGN_RIGHT);
        let top = MARGIN + HEAD;
        let room = h - top - CAPTION - MARGIN;
        let large = (w - 3 * MARGIN) * 62 / 100;
        let now = canvas(win, [MARGIN, top + CAPTION, large, high(large).min(room)]);
        now.set_interactive(true);
        label(win, 13, tc.text_secondary, [MARGIN, top, large, 20], ui::TEXT_ALIGN_LEFT).set_text(t("Now"));
        let (x, small) = (2 * MARGIN + large, w - 3 * MARGIN - large);
        let caption = label(win, 13, tc.text_secondary, [x, top, small, 20], ui::TEXT_ALIGN_LEFT);
        let next = canvas(win, [x, top + CAPTION, small, high(small).min(room / 2)]);
        let below = top + CAPTION + high(small).min(room / 2) + MARGIN;
        label(win, 13, tc.text_secondary, [x, below, small, 20], ui::TEXT_ALIGN_LEFT).set_text(t("Notes"));
        let notes = ui::TextArea::new();
        notes.set_state(crate::notes::WRAPS);
        notes.set_read_only(true);
        notes.set_position(x, below + CAPTION);
        notes.set_size(small.max(1) as u32, (h - below - CAPTION - MARGIN).max(40) as u32);
        notes.set_font_size(18);
        win.add(&notes);
        Self { now, next, caption, notes, place, passed, clock, since: sys::uptime_ms(), told: None }
    }

    /// Another slide is seen. `next` comes after it.
    pub fn turn(&self, desk: &Desk, at: usize, next: Option<usize>, supply: &mut Slides) {
        let deck = desk.deck();
        self.place.set_text(&tf("Slide {} of {}", &[&(at + 1), &deck.slides.len()]));
        self.notes.set_text(&deck.slides.get(at).map_or_else(String::new, |s| text::plain(&s.notes)));
        self.caption.set_text(t(if next.is_some() { "Next slide" } else { "This is the last slide" }));
        let size = (self.next.get_stride() as usize, self.next.get_height() as usize);
        let mut frame = alloc::vec![ui::theme::colors().window_bg; size.0 * size.1];
        if let Some(next) = next {
            let (w, h, pixels) = paint::fitted(deck, next, supply, size.0, size.1, false, &|_| false);
            libpages::pixels::copy(&mut frame, size, &pixels, w, h, 0, 0);
        }
        self.next.copy_pixels_from(&frame);
    }

    /// Shows the display of the audience, smaller.
    pub fn mirror(&self, frame: &[u32], (w, h): (usize, usize)) {
        let (width, height) = (self.now.get_stride() as usize, self.now.get_height() as usize);
        if width == 0 || height == 0 || frame.len() != w * h || frame.is_empty() {
            return;
        }
        // As large as it fits, in the upper left corner.
        let (pw, ph) = if w * height > h * width { (width, (h * width / w).max(1)) } else { ((w * height / h).max(1), height) };
        let mut small: Vec<u32> = alloc::vec![ui::theme::colors().window_bg; width * height];
        for y in 0..ph {
            let from = &frame[y * h / ph * w..][..w];
            for (x, o) in small[y * width..][..pw].iter_mut().enumerate() {
                *o = from[x * w / pw];
            }
        }
        self.now.copy_pixels_from(&small);
    }

    pub fn tick(&mut self) {
        // The notes scroll with the wheel, the keys belong to the show.
        if self.notes.has_focus() {
            self.now.focus();
        }
        let passed = sys::uptime_ms().wrapping_sub(self.since) / 1000;
        if self.told == Some(passed) {
            return;
        }
        self.told = Some(passed);
        let (hours, minutes, seconds) = (passed / 3600, passed / 60 % 60, passed % 60);
        self.passed.set_text(&if hours > 0 { format!("{hours}:{minutes:02}:{seconds:02}") } else { format!("{minutes:02}:{seconds:02}") });
        let now = timezone::now();
        self.clock.set_text(&format!("{:02}:{:02}", now.hour, now.minute));
    }
}
