// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! The slide in the middle, with handles, guides and the caret over it.

use alloc::vec::Vec;

use libanyui_client as ui;
use libpages::pixels::{fill, frame_box, rgb};
use libpages::Pane;
use libpdfraster::Surface;
use libpdfwrite::{Command, Path, Segment};
use libslides::desk::{grips, Grip, Pointer, PointerKind, AWAY};
use libslides::draw::{matrix, points};
use libslides::length::INCH;
use libslides::{outline, Desk, Kind, Length};
use libtypeset::slides::Slides;

use crate::{app, changed, paint};

/// Room around the slide, in points of the window.
const MARGIN: f64 = 28.;
/// Half the size of a handle.
const HANDLE: f64 = 5.;
/// Points of the window for an inch at 100 percent.
const DENSITY: f64 = 96.;
/// A click soon after another one, at the same place.
const DOUBLE: u32 = 450;
const BLINK: u32 = 530;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Zoom {
    /// The whole slide.
    Fit,
    Percent(u32),
}

/// What a drawn slide depends on.
type Key = (u64, usize, i64, i64, i64, usize, usize, u32);

pub struct Board {
    pub pane: Pane,
    zoom: Zoom,
    /// The slide without anything over it, as large as the canvas.
    picture: Vec<u32>,
    key: Option<Key>,
    pub dirty: bool,
    /// Since when the caret stands still, and whether it is seen.
    still: u32,
    lit: bool,
    pressed: bool,
    last: (i32, i32, u32, u32),
}

fn scale() -> f64 {
    ui::theme::get_scale_factor().max(100) as f64 / 100.
}

impl Board {
    pub fn new(win: &ui::Window) -> Self {
        let pane = Pane::new();
        pane.scroll.set_dock(ui::DOCK_FILL);
        win.add(&pane.scroll);
        // The tabulator belongs to the text.
        pane.canvas.set_console_input();
        Self { pane, zoom: Zoom::Fit, picture: Vec::new(), key: None, dirty: true, still: 0, lit: true, pressed: false, last: (0, 0, 0, 0) }
    }

    pub fn zoom(&self) -> Zoom {
        self.zoom
    }

    pub fn percent(&self) -> u32 {
        let Zoom::Percent(percent) = self.zoom else {
            let deck = app().desk.deck();
            let (w, h) = self.pane.scroll.get_size();
            let part = |room: u32, size: Length| (room as f64 - 2. * MARGIN) / (size as f64 / INCH as f64 * DENSITY).max(1.);
            return (part(w, deck.width).min(part(h, deck.height)) * 100.).clamp(5., 400.) as u32;
        };
        percent
    }

    pub fn set_zoom(&mut self, zoom: Zoom) {
        self.zoom = zoom;
        self.dirty = true;
    }

    /// Points of the window for an inch.
    fn density(&self) -> f64 {
        self.percent() as f64 * DENSITY / 100.
    }

    /// Where the slide begins, in points of the scrolled area.
    fn corner(&self, desk: &Desk) -> (f64, f64) {
        let size = |length: Length| length as f64 / INCH as f64 * self.density();
        let at = |all: u32, size: f64| ((all as f64 - size) / 2.).max(MARGIN);
        (at(self.pane.all.0, size(desk.deck().width)), at(self.pane.all.1, size(desk.deck().height)))
    }

    /// The place on the slide under a point of the canvas.
    fn place(&self, desk: &Desk, x: i32, y: i32) -> (Length, Length) {
        let (corner, offset, density) = (self.corner(desk), self.pane.offset(), self.density());
        let at = |v: i32, offset: i32, corner: f64| ((v + offset) as f64 - corner) / density * INCH as f64;
        (at(x, offset.0, corner.0) as Length, at(y, offset.1, corner.1) as Length)
    }

    /// Lets the caret begin to blink anew.
    pub fn wake(&mut self) {
        (self.still, self.lit, self.dirty) = (anyos_std::sys::uptime_ms(), true, true);
    }

    pub fn draw(&mut self, desk: &Desk, supply: &mut Slides) {
        let density = self.density();
        let content = |length: Length| (length as f64 / INCH as f64 * density + 2. * MARGIN) as u32;
        self.dirty |= self.pane.follow((content(desk.deck().width), content(desk.deck().height)));
        if desk.writing().is_some_and(|w| w.editor.selection().is_empty()) {
            let lit = anyos_std::sys::uptime_ms().wrapping_sub(self.still) / BLINK % 2 == 0 || !self.pane.canvas.has_focus();
            self.dirty |= lit != self.lit;
            self.lit = lit;
        }
        let size = self.pane.pixels();
        if !core::mem::take(&mut self.dirty) || size.0 == 0 || size.1 == 0 {
            return;
        }
        let s = scale();
        let (corner, offset) = (self.corner(desk), self.pane.offset());
        let (x, y) = ((corner.0 - offset.0 as f64) * s, (corner.1 - offset.1 as f64) * s);
        let (x, y) = (round(x), round(y));
        let width = desk.deck().width as f64 / INCH as f64 * density * s;
        let height = width * desk.deck().height as f64 / desk.deck().width.max(1) as f64;
        let ground = ui::theme::colors().window_bg | 0xFF00_0000;
        let key = (desk.version(), desk.place(), x as i64, y as i64, (width * 16.) as i64, size.0, size.1, ground);
        if self.key != Some(key) {
            self.key = Some(key);
            self.picture.clear();
            self.picture.resize(size.0 * size.1, ground);
            let mut surface = Surface { pixels: &mut self.picture, width: size.0, height: size.1 };
            paint::slide_at(desk.deck(), desk.place(), supply, &mut surface, x, y, width);
            // What reaches beyond the slide is not seen in the show either.
            let (l, t, r, b) = (x as i32, y as i32, (x + width) as i32, (y + height) as i32);
            let (w, h) = (size.0 as i32, size.1 as i32);
            for side in [[0, 0, w, t], [0, b, w, h], [0, t, l, b], [r, t, w, b]] {
                fill(&mut self.picture, size, side, ground, 255);
            }
            let line = libpages::pixels::blend(ground, ui::theme::colors().text, 50);
            frame_box(&mut self.picture, size, [l - 1, t - 1, r + 1, b + 1], line, 1);
        }
        let mut frame = self.picture.clone();
        let over = self.over(desk, INCH as f64 / density);
        let unit = width / points(desk.deck().width).max(1.);
        libpdfraster::paint(&over, [unit, 0., 0., unit, x, y], &mut Surface { pixels: &mut frame, width: size.0, height: size.1 });
        self.pane.canvas.copy_pixels_from(&frame);
    }

    /// Everything over the slide. `point` is the length of a point of the window.
    fn over(&self, desk: &Desk, point: f64) -> Vec<Command> {
        let mut out = Vec::new();
        let tc = ui::theme::colors();
        let accent = rgb(tc.accent);
        let thin = point / 12700.;
        out.push(Command::StrokeColour(accent));
        out.push(Command::LineWidth(thin * 1.5));
        let reach = (HANDLE * point) as Length;
        for (id, place) in desk.places() {
            let line = desk.shape(id).is_some_and(|s| matches!(s.kind, Kind::Line(_)));
            let writing = desk.writing().is_some_and(|w| w.shape == id);
            out.push(Command::Save);
            out.push(Command::Transform(matrix(&place, true)));
            if !line {
                out.push(Command::Stroke(outline::rectangle(points(place.area.w), points(place.area.h))));
            }
            if writing {
                self.text(desk, thin, accent, &mut out);
            }
            out.push(Command::Restore);
            if desk.chosen().len() > 1 || desk.is_dragging() {
                continue;
            }
            let all = grips(&place, line, reach * AWAY);
            for (grip, at) in all {
                let (x, y, r) = (points(at.0), points(at.1), HANDLE * thin);
                let path = match grip {
                    Grip::Turn => outline::ellipse(x, y, r, r),
                    Grip::Size(..) => outline::moved(&outline::rectangle(2. * r, 2. * r), [1., 0., 0., 1., x - r, y - r]),
                };
                out.push(Command::FillColour([1.; 3]));
                out.push(Command::FillStroke { path, even_odd: false });
            }
        }
        for guide in desk.guides() {
            let (at, from, to) = (points(guide.at), points(guide.from), points(guide.to));
            let line: Path = if guide.upright {
                alloc::vec![Segment::Move([at, from]), Segment::Line([at, to])]
            } else {
                alloc::vec![Segment::Move([from, at]), Segment::Line([to, at])]
            };
            out.push(Command::LineWidth(thin));
            out.push(Command::StrokeColour([1., 0.62, 0.]));
            out.push(Command::Stroke(line));
        }
        if let Some(area) = desk.frame() {
            let path = outline::moved(&outline::rectangle(points(area.w), points(area.h)), [1., 0., 0., 1., points(area.x), points(area.y)]);
            out.push(Command::LineWidth(thin));
            out.push(Command::StrokeColour(accent));
            out.push(Command::FillColour(accent));
            out.push(Command::FillAlpha(0.15));
            out.push(Command::FillStroke { path, even_odd: false });
        }
        out
    }

    /// Selected letters and the caret, from the corner of the shape.
    fn text(&self, desk: &Desk, thin: f64, accent: [f64; 3], out: &mut Vec<Command>) {
        let Some(writing) = desk.writing() else { return };
        out.push(Command::Save);
        out.push(Command::FillColour(accent));
        out.push(Command::FillAlpha(0.3));
        let area = |x: Length, y: Length, w: f64, h: Length| outline::moved(&outline::rectangle(w, points(h)), [1., 0., 0., 1., points(x), points(y)]);
        for mark in writing.marks() {
            out.push(Command::Fill { path: area(mark.x, mark.y, points(mark.w).max(2. * thin), mark.h), even_odd: false });
        }
        out.push(Command::Restore);
        if let Some(caret) = writing.caret().filter(|_| self.lit && writing.editor.selection().is_empty()) {
            // Seen on light and on dark slides.
            out.push(Command::FillColour(accent));
            out.push(Command::Fill { path: area(caret.x, caret.y, 2. * thin, caret.h), even_odd: false });
        }
    }
}

fn round(v: f64) -> f64 {
    (v + if v < 0. { -0.5 } else { 0.5 }) as i64 as f64
}

pub fn connect() {
    let pane = &app().board.pane;
    pane.canvas.on_mouse_down(|x, y, button| {
        let a = app();
        let now = anyos_std::sys::uptime_ms();
        let board = &mut a.board;
        let (lx, ly, time, count) = board.last;
        let again = now.wrapping_sub(time) < DOUBLE && (x - lx).abs() < 5 && (y - ly).abs() < 5;
        let count = if again { count + 1 } else { 1 };
        board.last = (x, y, now, count);
        board.pressed = button == 1;
        a.inspector.finish();
        a.focus();
        let kind = match count {
            1 => PointerKind::Down,
            2 => PointerKind::Double,
            _ => PointerKind::Triple,
        };
        send(kind, x, y, button == 2);
        // An empty place for a picture asks for one.
        if count == 2 && button == 1 && crate::insert::wants_picture() {
            app().board.pressed = false;
            send(PointerKind::Up, x, y, false);
            crate::insert::picture();
        }
    });
    pane.canvas.on_mouse_move(|x, y| {
        if app().board.pressed {
            send(PointerKind::Move, x, y, false);
        }
    });
    pane.canvas.on_mouse_up(|x, y, _| {
        if core::mem::take(&mut app().board.pressed) {
            send(PointerKind::Up, x, y, false);
        }
    });
    pane.scroll.on_scroll(|_| {
        let board = &mut app().board;
        board.dirty |= board.pane.stick();
    });
}

fn send(kind: PointerKind, x: i32, y: i32, second: bool) {
    let a = app();
    // The letters must be where the pointer meets them.
    a.desk.lay(&mut a.supply);
    let keys = ui::get_modifiers();
    let pointer = Pointer {
        kind, second,
        at: a.board.place(&a.desk, x, y),
        pressed: a.board.pressed,
        shift: keys & ui::MOD_SHIFT != 0,
        ctrl: keys & ui::MOD_CTRL != 0,
        alt: keys & ui::MOD_ALT != 0,
        reach: (HANDLE * INCH as f64 / a.board.density()) as Length,
    };
    if a.desk.pointer(pointer) {
        a.board.wake();
        changed();
    }
}
