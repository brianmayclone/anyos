// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! The show: one slide after the other, as large as the display.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use anyos_std::i18n::t;
use libanyui_client as ui;
use libslides::Desk;
use libtypeset::slides::Slides;

use crate::{app, changed, paint};

/// The pointer goes away after this time without a move.
const IDLE: u32 = 2500;
const BLACK: u32 = 0xFF00_0000;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Seen {
    /// A place in the order of the show.
    Slide(usize),
    Even(u32),
    /// After the last slide.
    End,
}

pub struct Show {
    win: ui::Window,
    canvas: ui::Canvas,
    /// Places of the slides that are not skipped.
    order: Vec<usize>,
    at: usize,
    seen: Seen,
    drawn: Option<(Seen, usize, usize)>,
    /// Pictures of this slide and its neighbours.
    ready: BTreeMap<usize, (usize, usize, Vec<u32>)>,
    size: (usize, usize),
    /// Digits of the number of a slide.
    number: usize,
    moved: (i32, i32, u32),
    pointer: bool,
    /// It ends with the next tick, never inside of an event of its own window.
    over: bool,
}

pub fn begin(from: usize) {
    let a = app();
    if a.show.is_some() {
        return;
    }
    a.inspector.finish();
    a.desk.choose(Vec::new());
    let order: Vec<usize> = a.desk.deck().slides.iter().enumerate().filter(|(_, s)| !s.hidden).map(|(n, _)| n).collect();
    if order.is_empty() {
        return crate::dialogs::complain(t("All slides are skipped. Show at least one again first."));
    }
    let at = order.iter().position(|n| *n >= from).unwrap_or(order.len() - 1);
    let (w, h) = ui::screen_size();
    let win = ui::Window::new_with_flags(crate::NAME, 0, 0, w, h, ui::WIN_FLAG_BORDERLESS | ui::WIN_FLAG_NOT_RESIZABLE);
    win.set_color(BLACK);
    let canvas = ui::Canvas::new(w, h);
    canvas.set_dock(ui::DOCK_FILL);
    canvas.set_interactive(true);
    win.add(&canvas);
    win.on_key_down(|e| key(e));
    canvas.on_mouse_down(|_, _, button| with(|show| if button == 2 { show.go(-1) } else { show.go(1) }));
    canvas.on_mouse_move(|x, y| with(|show| {
        if (x, y) != (show.moved.0, show.moved.1) {
            let first = show.moved.2 == 0;
            show.moved = (x, y, anyos_std::sys::uptime_ms().max(1));
            // The window opens under the pointer, which is no move.
            if !first && !show.pointer {
                show.pointer = true;
                show.win.set_cursor_visible(true);
            }
        }
    }));
    canvas.on_wheel(|delta| with(|show| show.go(if delta < 0 { -1 } else { 1 })));
    // The system can end full screen by itself.
    win.on_fullscreen_exit(|_| with(|show| show.over = true));
    win.on_close_request(|_| with(|show| show.over = true));
    win.enter_fullscreen_with_escape();
    win.set_cursor_visible(false);
    canvas.focus();
    a.show = Some(Show {
        win, canvas, order, at, seen: Seen::Slide(at), drawn: None, ready: BTreeMap::new(), size: (0, 0), number: 0,
        moved: (0, 0, 0), pointer: false, over: false,
    });
}

fn with(change: impl FnOnce(&mut Show)) {
    if let Some(show) = &mut app().show {
        change(show);
    }
}

/// Draws what is new, and goes back to the editor after the end.
pub fn tick() {
    let a = app();
    match &mut a.show {
        Some(show) if !show.over => show.tick(&a.desk, &mut a.supply),
        _ => end(),
    }
}

/// The editor shows the slide that was seen last.
fn end() {
    let a = app();
    let Some(show) = a.show.take() else { return };
    a.desk.go_to(show.order[show.at]);
    show.win.set_cursor_visible(true);
    show.win.exit_fullscreen();
    show.win.destroy();
    a.list.choose(Vec::new());
    changed();
    a.focus();
}

fn key(e: &ui::KeyEvent) {
    let letter = char::from_u32(e.char_code).unwrap_or(' ').to_ascii_lowercase();
    let Some(show) = &mut app().show else { return };
    if let Some(digit) = letter.to_digit(10) {
        show.number = (show.number * 10 + digit as usize).min(99_999);
        return;
    }
    let number = core::mem::take(&mut show.number);
    match (e.keycode, letter) {
        (ui::KEY_ESCAPE, _) => show.over = true,
        (ui::KEY_ENTER, _) if number > 0 => {
            // Skipped slides can be reached with their number only through the next one.
            let place = show.order.iter().position(|n| *n + 1 >= number).unwrap_or(show.order.len() - 1);
            show.turn_to(place);
        }
        (ui::KEY_RIGHT | ui::KEY_DOWN | ui::KEY_PAGE_DOWN | ui::KEY_ENTER | ui::KEY_SPACE, _) | (_, 'n') => show.go(1),
        (ui::KEY_LEFT | ui::KEY_UP | ui::KEY_PAGE_UP | ui::KEY_BACKSPACE, _) | (_, 'p') => show.go(-1),
        (ui::KEY_HOME, _) => show.turn_to(0),
        (ui::KEY_END, _) => show.turn_to(show.order.len() - 1),
        (_, 'b' | '.') => show.blank(BLACK),
        (_, 'w' | ',') => show.blank(0xFFFF_FFFF),
        _ if e.char_code == ' ' as u32 => show.go(1),
        _ => {}
    }
}

impl Show {
    fn turn_to(&mut self, at: usize) {
        self.at = at;
        self.seen = Seen::Slide(at);
    }

    /// The same key shows the slide again.
    fn blank(&mut self, colour: u32) {
        self.seen = if self.seen == Seen::Even(colour) { Seen::Slide(self.at) } else { Seen::Even(colour) };
    }

    fn go(&mut self, by: i32) {
        match self.seen {
            Seen::Even(_) => self.turn_to(self.at),
            Seen::End if by > 0 => self.over = true,
            Seen::End => self.turn_to(self.at),
            Seen::Slide(at) if by < 0 => self.turn_to(at.saturating_sub(1)),
            Seen::Slide(at) if at + 1 < self.order.len() => self.turn_to(at + 1),
            Seen::Slide(_) if app().desk.deck().repeat => self.turn_to(0),
            Seen::Slide(_) => self.seen = Seen::End,
        }
    }

    fn tick(&mut self, desk: &Desk, supply: &mut Slides) {
        if self.pointer && anyos_std::sys::uptime_ms().wrapping_sub(self.moved.2) > IDLE {
            self.pointer = false;
            self.win.set_cursor_visible(false);
        }
        let size = (self.canvas.get_stride() as usize, self.canvas.get_height() as usize);
        if size.0 == 0 || size.1 == 0 {
            return;
        }
        if size != self.size {
            self.size = size;
            self.ready.clear();
        }
        if self.drawn != Some((self.seen, size.0, size.1)) {
            // Before the next one is made, however fast somebody turns the slides.
            self.tidy();
            if let Seen::Slide(at) = self.seen {
                self.make(at, desk, supply);
            }
            self.drawn = Some((self.seen, size.0, size.1));
            self.present();
            return;
        }
        // Nothing to do: the neighbours are made, so that they come at once.
        let (at, last) = (self.at, self.order.len() - 1);
        self.tidy();
        for near in [(at + 1).min(last), at.saturating_sub(1)] {
            if self.make(near, desk, supply) {
                return;
            }
        }
    }

    /// Only this slide and its neighbours stay, pictures of a whole display are large.
    fn tidy(&mut self) {
        let at = self.at;
        self.ready.retain(|n, _| n.abs_diff(at) <= 1);
    }

    /// Says whether there was something to make.
    fn make(&mut self, at: usize, desk: &Desk, supply: &mut Slides) -> bool {
        if self.ready.contains_key(&at) {
            return false;
        }
        let picture = paint::fitted(desk.deck(), self.order[at], supply, self.size.0, self.size.1, false);
        self.ready.insert(at, picture);
        true
    }

    fn present(&self) {
        let (w, h) = self.size;
        let ground = if let Seen::Even(colour) = self.seen { colour } else { BLACK };
        let mut frame = alloc::vec![ground; w * h];
        if let Seen::Slide(at) = self.seen {
            if let Some((pw, ph, pixels)) = self.ready.get(&at) {
                libpages::pixels::copy(&mut frame, (w, h), pixels, *pw, *ph, (w - pw) as i32 / 2, (h - ph) as i32 / 2);
            }
        }
        self.canvas.copy_pixels_from(&frame);
        if self.seen == Seen::End {
            let text = t("End of the show. Click to leave it.");
            let wide = ui::measure_text(text, 0, 16).0 as i32;
            self.canvas.draw_text((w as i32 - wide) / 2, 24, 0xFFB0_B0B0, 0, 16, text);
        }
    }
}
