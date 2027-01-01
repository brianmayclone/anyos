// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Pages as a PDF file. Letters are drawn as outlines, with the
//! text over them unseen, so that it can be searched and copied.

use alloc::collections::BTreeMap;
use alloc::vec;
use alloc::vec::Vec;
use core::ops::Range;

use libdocument::layout::{Layout, Paper, Rect, Run};
use libdocument::length::POINT;
use libdocument::{Border, Colour, Document};
use libpdfwrite::{layout::truetype, Command, Picture, Segment, Writer};

use crate::fonts::{Fonts, LEAN, SLOPED, THICK};
use crate::pictures::{part, Pictures};
use crate::{ink, lines};

/// Pictures have no more pixels than this on an edge.
const EDGE: usize = 2400;

struct Pdf<'a> {
    writer: Writer,
    shapes: BTreeMap<(u32, char, bool), Option<usize>>,
    height: f64,
    document: &'a Document,
    pictures: &'a mut Pictures,
    others: [u32; 4],
    colour: Option<u32>,
}

/// The pages of the range, counted from 0. Nothing without a page.
pub fn pdf(title: &str, document: &Document, layout: &Layout, range: Range<usize>, fonts: &Fonts, pictures: &mut Pictures) -> Option<Vec<u8>> {
    let system = fonts.system;
    let mut out = Pdf {
        writer: Writer::new(),
        shapes: BTreeMap::new(),
        height: 0.,
        document,
        pictures,
        others: [system.regular, system.symbols, system.mono, system.east],
        colour: None,
    };
    let pages = layout.pages.get(range)?;
    for page in pages {
        out.height = points(page.height);
        out.colour = None;
        out.writer.begin_page([0., 0., points(page.width), out.height]);
        page.draw(document, &mut out);
        out.writer.end_page();
    }
    (!pages.is_empty()).then(|| out.writer.finish(title))
}

fn points(length: i64) -> f64 {
    length as f64 / POINT as f64
}

impl Pdf<'_> {
    fn colour(&mut self, colour: u32) {
        if self.colour.replace(colour) != Some(colour) {
            self.writer.draw(&Command::FillColour([16, 8, 0].map(|s| (colour >> s & 255) as f64 / 255.)));
        }
    }

    fn rectangle(&mut self, area: Rect, colour: u32) {
        self.colour(colour);
        let (x, w) = (points(area.x), points(area.w));
        let (y, h) = (self.height - points(area.y) - points(area.h), points(area.h));
        let path = vec![Segment::Move([x, y]), Segment::Line([x + w, y]), Segment::Line([x + w, y + h]), Segment::Line([x, y + h]), Segment::Close];
        self.writer.draw(&Command::Fill { path, even_odd: false });
    }

    /// The outline or the picture of a letter, kept once for the whole file.
    fn shape(&mut self, font: u32, letter: char, emoji: bool) -> Option<usize> {
        if let Some(known) = self.shapes.get(&(font, letter, emoji)) {
            return *known;
        }
        if let Some(c) = libfont_client::coloured(font, letter, emoji) {
            let picture = Picture { width: c.width, height: c.height, pixels: c.pixels.into(), stencil: false };
            let shape = Some(self.writer.stamp(&picture, c.area));
            self.shapes.insert((font, letter, emoji), shape);
            return shape;
        }
        let fonts = core::iter::once(font).chain(self.others);
        let outline = fonts.into_iter().find_map(|f| libfont_client::outline(f, letter).filter(|o| !o.points.is_empty()));
        let shape = outline.map(|o| self.writer.shape(&truetype(&o.points, 1. / o.units_per_em.max(1) as f64), false));
        self.shapes.insert((font, letter, emoji), shape);
        shape
    }
}

impl Paper for Pdf<'_> {
    fn letters(&mut self, run: &Run) {
        let colour = ink(run);
        let size = points(run.em);
        let lean = if run.face & SLOPED != 0 { LEAN * size } else { 0. };
        let y = self.height - points(run.baseline);
        let letters: Vec<(char, f64)> = run.text.chars().zip(run.places).map(|(c, place)| (c, points(run.x + place))).collect();
        self.writer.words(Fonts::font(run.face), &letters, points(run.x + run.width), y, size);
        let mut next = run.text.chars().skip(1);
        for (letter, place) in run.text.chars().zip(run.places) {
            // The selector behind a sign asks for the emoji.
            let emoji = next.next() == Some('\u{fe0f}');
            if letter.is_whitespace() || matches!(letter, '\u{200b}'..='\u{200f}' | '\u{fe00}'..='\u{fe0f}') {
                continue;
            }
            let Some(shape) = self.shape(Fonts::font(run.face), letter, emoji) else { continue };
            self.colour(colour);
            let x = points(run.x + place);
            self.writer.place(shape, [size, 0., lean, size, x, y]);
            if run.face & THICK != 0 {
                self.writer.place(shape, [size, 0., lean, size, x + size / 40., y]);
            }
        }
        lines(run, |area, dash| dash.parts(area, |part| self.rectangle(part, colour)));
    }

    fn fill(&mut self, area: Rect, colour: u32) {
        self.rectangle(area, colour);
    }

    fn rule(&mut self, area: Rect, border: &Border) {
        self.rectangle(area, if let Colour::Rgb(colour) = border.colour { colour } else { 0 });
    }

    fn picture(&mut self, area: Rect, media: usize, crop: [i32; 4]) {
        let Some(bitmap) = self.pictures.get(self.document, media) else { return self.frame(area, "") };
        let [left, top, right, bottom] = part(&bitmap, crop);
        let step = (right - left).max(bottom - top).div_ceil(EDGE);
        let (width, height) = ((right - left).div_ceil(step), (bottom - top).div_ceil(step));
        let mut pixels = Vec::with_capacity(width * height * 4);
        for y in (top..bottom).step_by(step) {
            for x in (left..right).step_by(step) {
                let [a, r, g, b] = bitmap.pixels[y * bitmap.width + x].to_be_bytes();
                pixels.extend([r, g, b, a]);
            }
        }
        self.writer.draw(&Command::Save);
        let y = self.height - points(area.y) - points(area.h);
        self.writer.draw(&Command::Transform([points(area.w), 0., 0., points(area.h), points(area.x), y]));
        self.writer.draw(&Command::Picture(Picture { width, height, pixels: pixels.into(), stencil: false }));
        self.writer.draw(&Command::Restore);
    }

    fn frame(&mut self, area: Rect, _: &str) {
        // Only its place is known. Paper shows a thin frame.
        let line = POINT / 2;
        for part in [
            Rect { h: line, ..area },
            Rect { y: area.bottom() - line, h: line, ..area },
            Rect { w: line, ..area },
            Rect { x: area.right() - line, w: line, ..area },
        ] {
            self.rectangle(part, 0x9CA3AF);
        }
    }
}
