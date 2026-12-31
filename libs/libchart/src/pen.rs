//! Lines, bars and circles as outlines.
use crate::{Colours, Measure, Shape};
use alloc::{string::String, vec::Vec};
use core::f64::consts::{PI, TAU};

pub struct Pen<'a> {
    pub out: Vec<Shape>,
    /// Units for 1/96 inch
    pub one: f64,
    pub colours: &'a Colours,
    pub measure: &'a dyn Measure,
}

/// A rectangle.
#[derive(Clone, Copy, Debug)]
pub struct Room {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

impl Room {
    pub fn width(&self) -> f64 {
        self.right - self.left
    }
    pub fn height(&self) -> f64 {
        self.bottom - self.top
    }
}

/// Which part of a text stands at its place.
#[derive(Clone, Copy, PartialEq)]
pub enum Hold {
    Left,
    Middle,
    Right,
}

impl Pen<'_> {
    pub fn fill(&mut self, points: Vec<[f64; 2]>, colour: u32, alpha: u8) {
        if points.len() > 2 && points.iter().flatten().all(|v| v.is_finite()) {
            self.out.push(Shape::Fill { points, colour, alpha });
        }
    }
    pub fn rect(&mut self, r: Room, colour: u32) {
        self.fill(Vec::from([[r.left, r.top], [r.right, r.top], [r.right, r.bottom], [r.left, r.bottom]]), colour, 255);
    }
    /// A bar with a soft end at one side: 0 top, 1 right, 2 bottom, 3 left.
    pub fn bar(&mut self, r: Room, end: usize, colour: u32) {
        let (length, thick) = if end % 2 == 0 { (r.height(), r.width()) } else { (r.width(), r.height()) };
        let soft = (3.0 * self.one).min(length).min(thick / 2.0);
        if soft < self.one {
            return self.rect(r, colour);
        }
        let corners = [[r.left, r.top], [r.right, r.top], [r.right, r.bottom], [r.left, r.bottom]];
        let mut points = Vec::new();
        for (n, c) in corners.into_iter().enumerate() {
            if n == end || n == (end + 1) % 4 {
                let middle = [if n == 0 || n == 3 { c[0] + soft } else { c[0] - soft }, if n < 2 { c[1] + soft } else { c[1] - soft }];
                points.extend((0..=4).map(|k| {
                    let angle = PI + PI / 2.0 * (n as f64 + k as f64 / 4.0);
                    [middle[0] + soft * libm::cos(angle), middle[1] + soft * libm::sin(angle)]
                }));
            } else {
                points.push(c);
            }
        }
        self.fill(points, colour, 255);
    }
    pub fn circle(&mut self, at: [f64; 2], radius: f64, colour: u32) {
        let points = (0..20).map(|n| turn(at, radius, n as f64 / 20.0)).collect();
        self.fill(points, colour, 255);
    }
    pub fn line(&mut self, points: &[[f64; 2]], width: f64, colour: u32) {
        let half = width / 2.0;
        for pair in points.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let (x, y) = (b[0] - a[0], b[1] - a[1]);
            let length = libm::sqrt(x * x + y * y);
            if length > 0.0 {
                let (x, y) = (x / length * half, y / length * half);
                self.fill(Vec::from([[a[0] - y, a[1] + x], [a[0] + y, a[1] - x], [b[0] + y, b[1] - x], [b[0] - y, b[1] + x]]), colour, 255);
            }
        }
        // Round corners
        if width > 1.5 && points.len() < 2000 {
            for point in points.iter().take(points.len().saturating_sub(1)).skip(1) {
                self.fill((0..8).map(|n| turn(*point, half, n as f64 / 8.0)).collect(), colour, 255);
            }
        }
    }
    /// A part of a pie or ring. Parts of the full turn, from the top to the right.
    pub fn wedge(&mut self, at: [f64; 2], radius: f64, hole: f64, from: f64, to: f64, colour: u32) {
        let steps = libm::ceil((to - from) * 96.0).max(1.0) as usize;
        let place = |n: usize| from + (to - from) * n as f64 / steps as f64;
        let mut points: Vec<[f64; 2]> = (0..=steps).map(|n| turn(at, radius, place(n))).collect();
        if hole > 0.0 {
            points.extend((0..=steps).rev().map(|n| turn(at, hole, place(n))));
        } else {
            points.push(at);
        }
        self.fill(points, colour, 255);
    }
    pub fn width(&self, text: &str, size: f64) -> f64 {
        self.measure.width(text, size * self.one, false)
    }
    /// `at` is the middle of the height of the text.
    pub fn text(&mut self, text: &str, at: [f64; 2], hold: Hold, size: f64, colour: u32) {
        self.styled(text, at, hold, size, colour, false);
    }
    pub fn styled(&mut self, text: &str, at: [f64; 2], hold: Hold, size: f64, colour: u32, bold: bool) {
        if text.is_empty() {
            return;
        }
        let size = size * self.one;
        let width = self.measure.width(text, size, bold);
        let left = at[0] - match hold { Hold::Left => 0.0, Hold::Middle => width / 2.0, Hold::Right => width };
        // Figures are about 0.72 of the font high
        self.out.push(Shape::Text { at: [left, at[1] + size * 0.36], size, bold, colour, text: text.into() });
    }
    /// The text, or as much as has room, with three dots.
    pub fn short(&self, text: &str, room: f64, size: f64, bold: bool) -> String {
        let text = text.replace(['\n', '\r'], " ");
        let width = |t: &str| self.measure.width(t, size * self.one, bold);
        if width(&text) <= room {
            return text;
        }
        let ends: Vec<usize> = text.char_indices().map(|c| c.0).take(200).collect();
        let fits = ends.partition_point(|&e| width(&(String::from(&text[..e]) + "…")) <= room);
        match fits.checked_sub(1).map(|n| ends[n]) {
            Some(end) if end > 0 => String::from(text[..end].trim_end()) + "…",
            _ => String::new(),
        }
    }
}

/// A place on a circle, `part` of the full turn from the top to the right.
pub fn turn(at: [f64; 2], radius: f64, part: f64) -> [f64; 2] {
    [at[0] + radius * libm::sin(part * TAU), at[1] - radius * libm::cos(part * TAU)]
}
