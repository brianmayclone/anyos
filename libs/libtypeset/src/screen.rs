// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Pages as pixels of a window. Letters come from the font engine, word by word,
//! each word at the place that the layout gave it.

use alloc::string::String;
use alloc::vec::Vec;

use libdocument::layout::{Page, Paper, Rect, Run};
use libdocument::length::INCH;
use libdocument::{Border, Colour, Document, Length};

use crate::fonts::{Fonts, LEAN, SLOPED, THICK};
use crate::pictures::{part, Pictures};
use crate::{ink, lines};

/// Letters smaller than this are drawn as grey bars.
const TINY: i64 = 300;

pub struct Screen<'a> {
    /// 0xAARRGGBB, `width` in a row.
    pub pixels: &'a mut [u32],
    pub width: usize,
    pub height: usize,
    /// Where the corner of the page is.
    pub x: i32,
    pub y: i32,
    /// Pixels for an inch, in hundredths.
    pub density: u32,
    pub document: &'a Document,
    pub pictures: &'a mut Pictures,
}

impl Screen<'_> {
    pub fn page(&mut self, page: &Page) {
        page.draw(self.document, self);
    }

    /// Hundredths of a pixel, rounded.
    fn fine(&self, length: Length) -> i64 {
        (length * self.density as i64 + INCH / 2).div_euclid(INCH)
    }

    fn across(&self, x: Length) -> i64 {
        self.x as i64 + (self.fine(x) + 50).div_euclid(100)
    }

    fn down(&self, y: Length) -> i64 {
        self.y as i64 + (self.fine(y) + 50).div_euclid(100)
    }

    fn area(&self, area: Rect) -> [i64; 4] {
        [self.across(area.x), self.down(area.y), self.across(area.right()), self.down(area.bottom())]
    }

    fn rectangle(&mut self, [left, top, right, bottom]: [i64; 4], colour: u32) {
        let (left, right) = (left.clamp(0, self.width as i64) as usize, right.clamp(0, self.width as i64) as usize);
        for y in top.max(0)..bottom.min(self.height as i64) {
            if left < right {
                self.pixels[y as usize * self.width..][left..right].fill(0xFF00_0000 | colour);
            }
        }
    }

    /// A thin line is at least one pixel.
    fn line(&mut self, area: Rect, colour: u32) {
        let mut edges = self.area(area);
        edges[2] = edges[2].max(edges[0] + 1);
        edges[3] = edges[3].max(edges[1] + 1);
        self.rectangle(edges, colour);
    }

    fn word(&mut self, run: &Run, text: &str, place: Length, size: u16, colour: u32) {
        let font = Fonts::font(run.face);
        let above = libfont_client::ascent(font, size).unwrap_or(0) as i64;
        let (x, y) = (self.across(run.x + place), self.down(run.baseline) - above);
        let high = libfont_client::line_height(font, size) as i64;
        let wide = self.fine(run.width) / 100 + 2 * high;
        if y > self.height as i64 || y + high < 0 || x > self.width as i64 || x + wide < 0 {
            return;
        }
        let colour = 0xFF00_0000 | colour;
        if run.face & SLOPED == 0 {
            for shift in 0..=(run.face & THICK != 0) as i64 {
                libfont_client::draw_string_buf(self.pixels.as_mut_ptr(), self.width as u32, self.height as u32, (x + shift) as i32, y as i32, colour, font, size, text);
            }
            return;
        }
        // Drawn upright on a clear ground first, then moved row by row.
        let (w, h) = ((libfont_client::measure(font, size, text).0 as usize + 4).min(8000), (high as usize + 2).min(2000));
        let mut mask = alloc::vec![0xFFFF_FFFFu32; w * h];
        for shift in 0..=(run.face & THICK != 0) as i32 {
            libfont_client::draw_string_buf(mask.as_mut_ptr(), w as u32, h as u32, 1 + shift, 0, 0xFF00_0000, font, size, text);
        }
        for row in 0..h {
            let target = y + row as i64;
            if target < 0 || target >= self.height as i64 {
                continue;
            }
            let lean = ((above - row as i64) as f64 * LEAN) as i64;
            for column in 0..w {
                let cover = 255 - (mask[row * w + column] >> 8 & 255);
                let at = x - 1 + lean + column as i64;
                if cover > 0 && at >= 0 && at < self.width as i64 {
                    let pixel = &mut self.pixels[target as usize * self.width + at as usize];
                    *pixel = blend(*pixel, colour, cover);
                }
            }
        }
    }
}

/// `alpha` parts of 255 of `over` on an opaque pixel.
pub(crate) fn blend(below: u32, over: u32, alpha: u32) -> u32 {
    let mix = |shift: u32| ((over >> shift & 255) * alpha + (below >> shift & 255) * (255 - alpha) + 127) / 255 << shift;
    0xFF00_0000 | mix(16) | mix(8) | mix(0)
}

impl Paper for Screen<'_> {
    fn letters(&mut self, run: &Run) {
        let colour = ink(run);
        let hundredths = self.fine(run.em);
        if hundredths < TINY {
            // Thumbnails: where the text is, not what it says.
            let edges = [self.across(run.x), self.down(run.baseline - run.em / 2), self.across(run.x + run.width), self.down(run.baseline)];
            if !run.text.trim().is_empty() {
                let soft = blend(0xFFFF_FFFF, colour, 90) & 0xFF_FFFF;
                self.rectangle([edges[0], edges[1], edges[2], edges[3].max(edges[1] + 1)], soft);
            }
            return;
        }
        let size = libfont_client::exact_size(hundredths.min(60_000) as u32);
        // Leaders stand on a grid of their own.
        let mut first = run.text.chars();
        let leader = matches!((first.next(), first.next()), (Some(a), Some(b)) if a == b && !a.is_alphanumeric());
        let alone = run.look.spacing != 0 || leader;
        let mut word = String::new();
        let mut start = 0;
        for (letter, place) in run.text.chars().zip(run.places) {
            let ends = letter == ' ' || alone;
            if ends && !word.is_empty() {
                self.word(run, &word, start, size, colour);
                word.clear();
            }
            if letter != ' ' {
                if word.is_empty() {
                    start = *place;
                }
                word.push(letter);
            }
        }
        if !word.is_empty() {
            self.word(run, &word, start, size, colour);
        }
        let mut parts = Vec::new();
        lines(run, |area, dash| dash.parts(area, |part| parts.push(part)));
        parts.into_iter().for_each(|part| self.line(part, colour));
    }

    fn fill(&mut self, area: Rect, colour: u32) {
        let edges = self.area(area);
        self.rectangle(edges, colour);
    }

    fn rule(&mut self, area: Rect, border: &Border) {
        self.line(area, if let Colour::Rgb(colour) = border.colour { colour } else { 0 });
    }

    fn picture(&mut self, area: Rect, media: usize, crop: [i32; 4]) {
        let [left, top, right, bottom] = self.area(area);
        let Some(bitmap) = self.pictures.get(self.document, media) else { return self.frame(area, "") };
        if right <= left || bottom <= top {
            return;
        }
        let from = part(&bitmap, crop);
        let (w, h) = ((from[2] - from[0]) as i64, (from[3] - from[1]) as i64);
        if w < right - left && h < bottom - top {
            let line = |y: i64| &bitmap.pixels[(from[1] + y as usize) * bitmap.width + from[0]..];
            for y in top.max(0)..bottom.min(self.height as i64) {
                let (row, down) = between(y - top, bottom - top, h);
                let rows = [line(row), line((row + 1).min(h - 1))];
                for x in left.max(0)..right.min(self.width as i64) {
                    let (column, across) = between(x - left, right - left, w);
                    let columns = [column as usize, (column + 1).min(w - 1) as usize];
                    let four = [rows[0][columns[0]], rows[0][columns[1]], rows[1][columns[0]], rows[1][columns[1]]];
                    let (colour, alpha) = mixed(four, across, down);
                    let pixel = &mut self.pixels[y as usize * self.width + x as usize];
                    *pixel = blend(*pixel, colour, alpha);
                }
            }
            return;
        }
        for y in top.max(0)..bottom.min(self.height as i64) {
            // The mean of all pixels that fall into one.
            let rows = span(y - top, bottom - top, h);
            for x in left.max(0)..right.min(self.width as i64) {
                let columns = span(x - left, right - left, w);
                let mut sum = [0u64; 4];
                for row in rows.0..rows.1 {
                    let line = &bitmap.pixels[(from[1] + row) * bitmap.width + from[0]..];
                    for pixel in &line[columns.0..columns.1] {
                        let alpha = (pixel >> 24) as u64;
                        sum[3] += alpha;
                        for (n, shift) in [16, 8, 0].into_iter().enumerate() {
                            sum[n] += (pixel >> shift & 255) as u64 * alpha;
                        }
                    }
                }
                if sum[3] == 0 {
                    continue;
                }
                let count = ((rows.1 - rows.0) * (columns.1 - columns.0)) as u64;
                let colour = sum[..3].iter().fold(0u32, |c, s| c << 8 | (s / sum[3]) as u32);
                let pixel = &mut self.pixels[y as usize * self.width + x as usize];
                *pixel = blend(*pixel, colour, (sum[3] / count) as u32);
            }
        }
    }

    fn frame(&mut self, area: Rect, label: &str) {
        let [left, top, right, bottom] = self.area(area);
        self.rectangle([left, top, right, bottom], 0xF3F4F6);
        for edges in [[left, top, right, top + 1], [left, bottom - 1, right, bottom], [left, top, left + 1, bottom], [right - 1, top, right, bottom]] {
            self.rectangle(edges, 0x9CA3AF);
        }
        let size = ((bottom - top) * 7 / 10).clamp(0, 28) as u32;
        if size >= 6 && !label.is_empty() {
            let size = libfont_client::exact_size(size * 100);
            let y = (top + bottom - libfont_client::line_height(0, size) as i64) / 2;
            libfont_client::draw_string_buf(self.pixels.as_mut_ptr(), self.width as u32, self.height as u32, left as i32 + 4, y as i32, 0xFF4B_5563, 0, size, label);
        }
    }
}

/// Where a pixel of an enlarged picture lies: the source pixel before it, and how far
/// it is on the way to the next one, in 256 parts.
fn between(at: i64, of: i64, size: i64) -> (i64, u32) {
    let place = (((2 * at + 1) * size * 128 / of) - 128).clamp(0, (size - 1) * 256);
    (place / 256, (place % 256) as u32)
}

/// The colour and the alpha between four pixels: left, right, and the two below.
fn mixed(four: [u32; 4], across: u32, down: u32) -> (u32, u32) {
    let parts = [(256 - across) * (256 - down), across * (256 - down), (256 - across) * down, across * down];
    let mut sum = [0u64; 4];
    for (pixel, part) in four.into_iter().zip(parts) {
        let alpha = (pixel >> 24) as u64 * part as u64;
        sum[3] += alpha;
        for (n, shift) in [16, 8, 0].into_iter().enumerate() {
            sum[n] += (pixel >> shift & 255) as u64 * alpha;
        }
    }
    if sum[3] == 0 {
        return (0, 0);
    }
    (sum[..3].iter().fold(0u32, |c, s| c << 8 | (s / sum[3]) as u32), (sum[3] >> 16) as u32)
}

/// The source pixels of a target pixel, never more than 8.
fn span(at: i64, of: i64, size: i64) -> (usize, usize) {
    let start = (at * size / of).min(size - 1);
    let end = ((at + 1) * size / of).clamp(start + 1, size);
    (start as usize, end.min(start + 8) as usize)
}
