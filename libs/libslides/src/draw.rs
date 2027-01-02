// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Draws slides as commands. Points, y grows downwards from the upper left corner.

use alloc::rc::Rc;
use alloc::vec::Vec;

use libdocument::layout::{lines, Face, Measure, Paper, Rect, Run};
use libdocument::length::POINT;
use libdocument::{Border, Colour, Media};
use libpdfwrite::{Command, Path, Picture};

use crate::ink::{Ink, Theme};
use crate::lay::lay;
use crate::model::Deck;
use crate::outline::{bounds, moved, pieces, polygon, rectangle};
use crate::shape::{Dash, Fill, Gradient, Kind, Line, Outline, Place, RoleKind, Shadow, Shape, DEEPEST, TURN};
use crate::whole::{Sheet, Whole};

/// What drawing needs from the program.
pub trait Supply: Measure {
    /// A letter one unit high on a base line at 0, y grows upwards. With slope and
    /// strength of the face.
    fn outline(&mut self, face: Face, letter: char) -> Option<Rc<Path>>;
    fn picture(&mut self, media: &Media) -> Option<Picture>;
    /// What an empty placeholder asks for. Nothing in the show and on paper.
    fn prompt(&self, _role: RoleKind) -> Option<&str> {
        None
    }
    /// Somebody works on the slide. Otherwise lines without text have no bullet.
    fn is_edited(&self) -> bool {
        false
    }
}

/// Takes the commands. Files can keep each letter once and add text for searching.
pub trait Canvas {
    fn put(&mut self, command: Command);
    /// `matrix` leads from the letter to the coordinates that count at the moment.
    fn letter(&mut self, _face: Face, _letter: char, path: &Path, matrix: [f64; 6]) {
        self.put(Command::Fill { path: moved(path, matrix), even_odd: false });
    }
    /// A run of letters with their places, the end, the base line and the size.
    fn words(&mut self, _face: Face, _letters: &[(char, f64)], _end: f64, _baseline: f64, _size: f64) {}
}

impl Canvas for Vec<Command> {
    fn put(&mut self, command: Command) {
        self.push(command);
    }
}

pub fn points(length: i64) -> f64 {
    length as f64 / POINT as f64
}

fn rgb(colour: u32) -> [f64; 3] {
    [16, 8, 0].map(|s| (colour >> s & 255) as f64 / 255.)
}

pub(crate) fn turned(degrees: i32) -> (f64, f64) {
    let turn = degrees as f64 / TURN as f64 * core::f64::consts::TAU;
    (libm::sin(turn), libm::cos(turn))
}

/// From the box of a shape to the slide. Letters are never mirrored.
pub fn matrix(place: &Place, for_text: bool) -> [f64; 6] {
    let (w, h) = (points(place.area.w), points(place.area.h));
    let (x, y) = (points(place.area.x) + w / 2., points(place.area.y) + h / 2.);
    let half = if for_text && place.flip_v { TURN / 2 } else { 0 };
    let (sin, cos) = turned(place.turn + half);
    let sign = |flip: bool| if flip && !for_text { -1. } else { 1. };
    let (a, b) = (sign(place.flip_h), sign(place.flip_v));
    [cos * a, sin * a, -sin * b, cos * b, x - cos * a * w / 2. + sin * b * h / 2., y - sin * a * w / 2. - cos * b * h / 2.]
}

pub struct Painter<'a> {
    pub deck: &'a Deck,
    pub sheet: Sheet<'a>,
    pub supply: &'a mut dyn Supply,
    pub canvas: &'a mut dyn Canvas,
    /// Left out, as it is being edited or has not come yet.
    pub skip: &'a dyn Fn(u32) -> bool,
}

/// The whole slide with its ground.
pub fn slide(deck: &Deck, number: usize, supply: &mut dyn Supply, canvas: &mut dyn Canvas) {
    if let Some(slide) = deck.slides.get(number) {
        Painter { deck, sheet: Sheet::Slide(slide), supply, canvas, skip: &|_| false }.sheet();
    }
}

impl Painter<'_> {
    pub fn sheet(&mut self) {
        self.behind();
        self.shapes();
    }

    /// The ground and what comes from layout and master.
    pub fn behind(&mut self) {
        let (w, h) = (points(self.deck.width), points(self.deck.height));
        let (deck, sheet) = (self.deck, self.sheet);
        let theme = deck.theme(sheet);
        self.canvas.put(Command::FillColour([1.; 3]));
        self.canvas.put(Command::Fill { path: rectangle(w, h), even_odd: false });
        self.fill(&rectangle(w, h), &deck.ground(sheet), &theme, w, h);
        let (layout, with_master) = match sheet {
            Sheet::Slide(slide) if slide.with_master => (Some(slide.layout), true),
            Sheet::Layout(id) => (None, deck.layout(id).is_some_and(|l| l.with_master)),
            _ => (None, false),
        };
        let master = match sheet {
            Sheet::Slide(slide) => slide.layout,
            Sheet::Layout(id) => id,
            Sheet::Master(_) => return,
        };
        let with_master = with_master && layout.and_then(|id| deck.layout(id)).is_none_or(|l| l.with_master);
        let plain = |shapes: &[Rc<Shape>]| shapes.iter().filter(|s| s.role.is_none()).cloned().collect::<Vec<_>>();
        if let (true, Some(own)) = (with_master, deck.master(master)) {
            self.list(Sheet::Master(master.master), &plain(&own.shapes));
        }
        if let (Some(id), Some(own)) = (layout, layout.and_then(|id| deck.layout(id))) {
            self.list(Sheet::Layout(id), &plain(&own.shapes));
        }
    }

    fn list(&mut self, sheet: Sheet, shapes: &[Rc<Shape>]) {
        let mut below = Painter { deck: self.deck, sheet, supply: &mut *self.supply, canvas: &mut *self.canvas, skip: &|_| false };
        shapes.iter().for_each(|s| below.shape(s, 0));
    }

    /// The shapes of the sheet itself.
    pub fn shapes(&mut self) {
        let shapes = match self.sheet {
            Sheet::Slide(slide) => &slide.shapes,
            Sheet::Layout(id) => match self.deck.layout(id) {
                Some(layout) => &layout.shapes,
                None => return,
            },
            Sheet::Master(number) => match self.deck.masters.get(number) {
                Some(master) => &master.shapes,
                None => return,
            },
        };
        shapes.iter().for_each(|s| self.shape(s, 0));
    }

    pub fn shape(&mut self, shape: &Shape, depth: usize) {
        if shape.hidden || depth > DEEPEST || (self.skip)(shape.id) {
            return;
        }
        let whole = self.deck.whole(self.sheet, shape);
        let (w, h) = (points(whole.place.area.w), points(whole.place.area.h));
        self.canvas.put(Command::Save);
        self.canvas.put(Command::Transform(matrix(&whole.place, false)));
        match &shape.kind {
            Kind::Form(outline) => self.form(outline, &whole, w, h),
            Kind::Line(outline) => pieces(outline, w, h).iter().for_each(|p| self.stroke(&p.path, &whole.line, &whole.theme)),
            Kind::Picture { media, crop, outline } => {
                if let Some(shadow) = &whole.shadow {
                    self.shadow(&outline_path(outline, w, h), shadow, &whole);
                }
                let fill = Fill::Picture { media: *media, crop: *crop, tile: false };
                for piece in pieces(outline, w, h) {
                    self.fill(&piece.path, &whole.fill, &whole.theme, w, h);
                    self.fill(&piece.path, &fill, &whole.theme, w, h);
                    self.stroke(&piece.path, &whole.line, &whole.theme);
                }
            }
            Kind::Group { inner, shapes } => {
                let scale = |outer: i64, inner: i64| if inner > 0 { outer as f64 / inner as f64 } else { 1. };
                let (x, y) = (scale(whole.place.area.w, inner.w), scale(whole.place.area.h, inner.h));
                self.canvas.put(Command::Transform([x, 0., 0., y, -points(inner.x) * x, -points(inner.y) * y]));
                shapes.iter().for_each(|s| self.shape(s, depth + 1));
            }
            Kind::Film { picture, .. } | Kind::Other { picture } => match picture {
                Some(media) => self.fill(&rectangle(w, h), &Fill::Picture { media: *media, crop: [0; 4], tile: false }, &whole.theme, w, h),
                None => self.frame(shape.kept.as_ref().map_or("", |k| &k.label), w, h),
            },
            Kind::Table(_) => {}
        }
        self.canvas.put(Command::Restore);
        self.writing(shape, &whole);
    }

    fn form(&mut self, outline: &Outline, whole: &Whole, w: f64, h: f64) {
        if let Some(shadow) = whole.shadow.as_ref().filter(|_| whole.fill != Fill::None) {
            self.shadow(&outline_path(outline, w, h), shadow, whole);
        }
        for piece in pieces(outline, w, h) {
            if piece.fill {
                self.fill(&piece.path, &whole.fill, &whole.theme, w, h);
            }
            if piece.stroke {
                self.stroke(&piece.path, &whole.line, &whole.theme);
            }
        }
    }

    /// Text or table, over the shape.
    fn writing(&mut self, shape: &Shape, whole: &Whole) {
        let table;
        let prompt;
        let blocks = match (&shape.kind, &shape.text) {
            (Kind::Table(own), _) => {
                table = [libdocument::Block::Table(own.clone())];
                &table[..]
            }
            (_, Some(text)) if !text.is_empty() => &text.blocks[..],
            _ => {
                let Some(text) = shape.role.and_then(|r| self.supply.prompt(r.kind)) else { return };
                prompt = [libdocument::Block::text(text)];
                self.canvas.put(Command::BeginGroup);
                self.text(whole, &prompt, true);
                self.canvas.put(Command::EndGroup);
                return;
            }
        };
        self.text(whole, blocks, false);
    }

    fn text(&mut self, whole: &Whole, blocks: &[libdocument::Block], faint: bool) {
        let finished;
        let blocks = if self.supply.is_edited() { blocks } else {
            finished = without_idle_bullets(blocks);
            &finished[..]
        };
        let laid = lay(whole, blocks, &self.deck.lists, self.supply);
        self.canvas.put(Command::Save);
        self.canvas.put(Command::Transform(matrix(&whole.place, true)));
        self.canvas.put(Command::FillAlpha(if faint { 0.45 } else { 1. }));
        if let Some(page) = laid.page() {
            let mut sheet = Writing { supply: self.supply, canvas: self.canvas, deck: self.deck, x: points(laid.x), y: points(laid.y) };
            page.draw(&laid.document, &mut sheet);
        }
        self.canvas.put(Command::Restore);
    }

    fn fill(&mut self, path: &Path, fill: &Fill, theme: &Theme, w: f64, h: f64) {
        match fill {
            Fill::None => {}
            Fill::Even(ink) => {
                self.colour(ink, theme);
                self.canvas.put(Command::Fill { path: path.clone(), even_odd: false });
            }
            Fill::Gradient(gradient) => {
                self.canvas.put(Command::Save);
                self.canvas.put(Command::Clip { path: path.clone(), even_odd: false });
                self.canvas.put(Command::FillAlpha(gradient.stops.first().map_or(1., |s| s.1.alpha as f64 / 255.)));
                self.canvas.put(shade(gradient, theme, w, h));
                self.canvas.put(Command::Restore);
            }
            Fill::Picture { media, crop, tile } => self.picture(path, *media, *crop, *tile, w, h),
        }
    }

    fn picture(&mut self, path: &Path, media: usize, crop: [i32; 4], tile: bool, w: f64, h: f64) {
        let Some(picture) = self.deck.media.get(media).and_then(|m| self.supply.picture(m)) else { return self.frame("", w, h) };
        self.canvas.put(Command::Save);
        self.canvas.put(Command::Clip { path: path.clone(), even_odd: false });
        let mut one = |x: f64, y: f64, w: f64, h: f64| {
            self.canvas.put(Command::Save);
            self.canvas.put(Command::Transform([w, 0., 0., -h, x, y + h]));
            self.canvas.put(Command::Picture(picture.clone()));
            self.canvas.put(Command::Restore);
        };
        if tile {
            // At 96 pixels to the inch. Very small ones would take too many commands.
            let (pw, ph) = (picture.width as f64 * 0.75, picture.height as f64 * 0.75);
            let (pw, ph) = (pw.max(w / 40.), ph.max(h / 40.));
            let count = |whole: f64, part: f64| libm::ceil(whole / part.max(0.1)).clamp(1., 41.) as usize;
            for row in 0..count(h, ph) {
                (0..count(w, pw)).for_each(|column| one(column as f64 * pw, row as f64 * ph, pw, ph));
            }
        } else {
            // The whole picture is laid out so that the part that is left fills the box.
            let [l, t, r, b] = crop.map(|c| c as f64 / 1000.);
            let (pw, ph) = (w / (1. - l - r).max(0.001), h / (1. - t - b).max(0.001));
            one(-l * pw, -t * ph, pw, ph);
        }
        self.canvas.put(Command::Restore);
    }

    fn colour(&mut self, ink: &Ink, theme: &Theme) {
        self.canvas.put(Command::FillColour(rgb(ink.resolve(theme))));
        self.canvas.put(Command::FillAlpha(ink.alpha as f64 / 255.));
    }

    fn stroke(&mut self, path: &Path, line: &Line, theme: &Theme) {
        let Some(ink) = line.ink else { return };
        let width = points(line.width).max(0.25);
        let (path, tips) = crate::tips::with(path, line, width);
        self.canvas.put(Command::StrokeColour(rgb(ink.resolve(theme))));
        self.canvas.put(Command::StrokeAlpha(ink.alpha as f64 / 255.));
        self.canvas.put(Command::LineWidth(width));
        let dotted = line.dash == Dash::Dots;
        self.canvas.put(Command::LineCap(if line.round || dotted { 1 } else { 0 }));
        self.canvas.put(Command::LineJoin(if line.round { 1 } else { 0 }));
        let dashes: &[f64] = match line.dash {
            Dash::Solid => &[],
            Dash::Dots => &[0.01, 2.],
            Dash::Dashes => &[4., 3.],
            Dash::Long => &[8., 3.],
            Dash::DashDot => &[4., 3., 1., 3.],
        };
        self.canvas.put(Command::Dash(0., dashes.iter().map(|d| d * width).collect()));
        self.canvas.put(Command::Stroke(path));
        if !tips.is_empty() {
            self.canvas.put(Command::Dash(0., Vec::new()));
            self.colour(&ink, theme);
        }
        for tip in tips {
            self.canvas.put(if tip.1 { Command::Fill { path: tip.0, even_odd: false } } else { Command::Stroke(tip.0) });
        }
    }

    /// Several pale copies, each a little larger, look soft.
    fn shadow(&mut self, path: &Path, shadow: &Shadow, whole: &Whole) {
        const STEPS: i32 = 7;
        let Some([l, t, r, b]) = bounds(path).filter(|b| b[2] > b[0] && b[3] > b[1]) else { return };
        // The light does not turn with the shape.
        let (sin, cos) = turned(shadow.turn - whole.place.turn);
        let (dx, dy) = (cos * points(shadow.away), sin * points(shadow.away));
        let blur = points(shadow.blur);
        let steps = if blur < 0.5 { 1 } else { STEPS };
        let alpha = shadow.ink.alpha as f64 / 255.;
        self.canvas.put(Command::FillColour(rgb(shadow.ink.resolve(&whole.theme))));
        self.canvas.put(Command::FillAlpha(1. - libm::pow(1. - alpha.min(0.99), 1. / steps as f64)));
        for step in 0..steps {
            let grow = if steps == 1 { 0. } else { blur * (step as f64 / (steps - 1) as f64 - 0.5) };
            let (x, y) = (((r - l + 2. * grow) / (r - l)).max(0.), ((b - t + 2. * grow) / (b - t)).max(0.));
            let (cx, cy) = ((l + r) / 2., (t + b) / 2.);
            let path = moved(path, [x, 0., 0., y, cx - cx * x + dx, cy - cy * y + dy]);
            self.canvas.put(Command::Fill { path, even_odd: false });
        }
    }

    /// Something that is there but cannot be shown.
    fn frame(&mut self, label: &str, w: f64, h: f64) {
        self.canvas.put(Command::FillColour(rgb(0xF3F4F6)));
        self.canvas.put(Command::FillAlpha(1.));
        self.canvas.put(Command::StrokeColour(rgb(0x9CA3AF)));
        self.canvas.put(Command::LineWidth(0.75));
        self.canvas.put(Command::FillStroke { path: rectangle(w, h), even_odd: false });
        let size = (h * 0.5).min(14.);
        let label = self.supply.name(label);
        let face = self.supply.face("", false, false);
        let em = libdocument::layout::EM as f64;
        let wide: f64 = label.chars().map(|c| self.supply.advance(face, c) as f64 / em * size).sum();
        let mut x = ((w - wide) / 2.).max(4.);
        self.canvas.put(Command::FillColour(rgb(0x4B5563)));
        for letter in label.chars() {
            if let Some(path) = self.supply.outline(face, letter) {
                self.canvas.letter(face, letter, &path, [size, 0., 0., -size, x, h / 2. + size * 0.36]);
            }
            x += self.supply.advance(face, letter) as f64 / em * size;
        }
    }
}

fn outline_path(outline: &Outline, w: f64, h: f64) -> Path {
    pieces(outline, w, h).into_iter().filter(|p| p.fill).flat_map(|p| p.path).collect()
}

/// A gradient over a box. The commands have colours at equal distances only.
fn shade(gradient: &Gradient, theme: &Theme, w: f64, h: f64) -> Command {
    const STEPS: u16 = 40;
    let stops = &gradient.stops;
    let colour = |at: u16| {
        let next = stops.partition_point(|s| s.0 < at);
        let (Some(a), Some(b)) = (stops.get(next.saturating_sub(1)), stops.get(next).or(stops.last())) else { return [1.; 3] };
        let part = if b.0 > a.0 { (at.clamp(a.0, b.0) - a.0) as f64 / (b.0 - a.0) as f64 } else { 0. };
        let (a, b) = (rgb(a.1.resolve(theme)), rgb(b.1.resolve(theme)));
        core::array::from_fn(|n| a[n] + (b[n] - a[n]) * part)
    };
    let colours = (0..=STEPS).map(|n| colour(n * (1000 / STEPS))).collect();
    let (x, y) = (w / 2., h / 2.);
    match gradient.turn {
        Some(turn) => {
            let (sin, cos) = turned(turn);
            // So long that the corners have the first and the last colour.
            let half = (w * cos.abs() + h * sin.abs()) / 2.;
            Command::Linear { points: [[x - cos * half, y - sin * half], [x + cos * half, y + sin * half]], extend: [true; 2], colours }
        }
        None => Command::Radial { circles: [[x, y, 0.], [x, y, libm::hypot(x, y)]], extend: [true; 2], colours },
    }
}

/// Takes the page of a text. `x` and `y` lead to its corner.
struct Writing<'a> {
    supply: &'a mut dyn Supply,
    canvas: &'a mut dyn Canvas,
    deck: &'a Deck,
    x: f64,
    y: f64,
}

impl Writing<'_> {
    fn block(&mut self, area: Rect, colour: u32) {
        let (l, t) = (self.x + points(area.x), self.y + points(area.y));
        let (r, b) = (l + points(area.w), t + points(area.h));
        self.canvas.put(Command::FillColour(rgb(colour)));
        self.canvas.put(Command::Fill { path: polygon(&[[l, t], [r, t], [r, b], [l, b]]), even_odd: false });
    }
}

impl Paper for Writing<'_> {
    fn letters(&mut self, run: &Run) {
        let colour = if let Colour::Rgb(colour) = run.look.colour { colour } else { 0 };
        let size = points(run.em);
        let (x, y) = (self.x + points(run.x), self.y + points(run.baseline));
        self.canvas.put(Command::FillColour(rgb(colour)));
        let letters: Vec<(char, f64)> = run.text.chars().zip(run.places).map(|(c, place)| (c, x + points(*place))).collect();
        self.canvas.words(run.face, &letters, x + points(run.width), y, size);
        for (letter, x) in letters.into_iter().filter(|(c, _)| !c.is_whitespace()) {
            if let Some(path) = self.supply.outline(run.face, letter) {
                self.canvas.letter(run.face, letter, &path, [size, 0., 0., -size, x, y]);
            }
        }
        lines(run, |area, dash| dash.parts(area, |part| self.block(part, colour)));
    }

    fn fill(&mut self, area: Rect, colour: u32) {
        self.block(area, colour);
    }

    fn rule(&mut self, area: Rect, border: &Border) {
        self.block(area, if let Colour::Rgb(colour) = border.colour { colour } else { 0 });
    }

    fn picture(&mut self, area: Rect, media: usize, _: [i32; 4]) {
        let Some(picture) = self.deck.media.get(media).and_then(|m| self.supply.picture(m)) else { return };
        let (w, h) = (points(area.w), points(area.h));
        self.canvas.put(Command::Save);
        self.canvas.put(Command::Transform([w, 0., 0., -h, self.x + points(area.x), self.y + points(area.y) + h]));
        self.canvas.put(Command::Picture(picture));
        self.canvas.put(Command::Restore);
    }

    fn frame(&mut self, area: Rect, _: &str) {
        self.block(area, 0xE5E7EB);
    }
}

fn without_idle_bullets(blocks: &[libdocument::Block]) -> Vec<libdocument::Block> {
    let mut blocks = blocks.to_vec();
    for block in &mut blocks {
        if let libdocument::Block::Paragraph(paragraph) = block {
            if paragraph.is_empty() {
                Rc::make_mut(paragraph).own.item = Some(None);
            }
        }
    }
    blocks
}
