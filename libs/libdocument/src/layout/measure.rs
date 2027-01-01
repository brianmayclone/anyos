// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! What the layout asks about fonts, and where it draws. Both are given by the program.

use alloc::string::String;

use crate::format::{Border, Look};
use crate::length::Length;

/// A font that `Measure` has chosen.
pub type Face = u32;
/// Widths and heights of letters are in this many parts of the size.
pub const EM: i32 = 10_000;

pub trait Measure {
    /// The font that comes closest to the name.
    fn face(&mut self, font: &str, bold: bool, italic: bool) -> Face;
    /// Above and below the baseline, both positive, with the usual gap between lines.
    fn height(&mut self, face: Face) -> (i32, i32);
    fn advance(&mut self, face: Face, letter: char) -> i32;
    /// Added between two letters, mostly negative.
    fn kern(&mut self, _face: Face, _left: char, _right: char) -> i32 {
        0
    }
    /// The name of something that is only shown as a frame, in the language of the user.
    fn name(&self, label: &str) -> String {
        label.into()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub x: Length,
    pub y: Length,
    pub w: Length,
    pub h: Length,
}

impl Rect {
    pub fn right(&self) -> Length {
        self.x + self.w
    }
    pub fn bottom(&self) -> Length {
        self.y + self.h
    }
    pub fn has(&self, x: Length, y: Length) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }
}

/// Letters of one look on one baseline.
pub struct Run<'a> {
    pub face: Face,
    pub look: &'a Look,
    /// The size to draw at, which small capitals change.
    pub em: Length,
    /// Of the first letter.
    pub x: Length,
    pub baseline: Length,
    pub width: Length,
    pub text: &'a str,
    /// The place of each letter from `x`.
    pub places: &'a [Length],
    pub link: bool,
}

/// Takes what is on a page, from the back to the front.
pub trait Paper {
    /// Letters with their lines below and through them.
    fn letters(&mut self, run: &Run);
    fn fill(&mut self, area: Rect, colour: u32);
    /// A line of a border. The area is as thick as the line.
    fn rule(&mut self, area: Rect, border: &Border);
    /// `crop` as in `Picture`.
    fn picture(&mut self, area: Rect, media: usize, crop: [i32; 4]);
    /// Something that is there but not shown, with its name.
    fn frame(&mut self, area: Rect, label: &str);
}
