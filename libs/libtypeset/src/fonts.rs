// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Chooses fonts by their name and measures letters. A face is a font of the
//! system with what this font lacks: a second stroke for bold, a slope for italic.

use alloc::collections::BTreeMap;

use libdocument::layout::{Face, Measure, EM};

/// Letters are measured this large, so that widths are exact.
const LARGE: u16 = 1000;
/// Added to the number of a font.
pub(crate) const THICK: Face = 1 << 16;
pub(crate) const SLOPED: Face = 1 << 17;
/// How far a slope leans, in parts of the height.
pub(crate) const LEAN: f64 = 0.2;

/// Numbers of the fonts in `libfont`.
#[derive(Clone, Copy)]
pub struct System {
    pub regular: u32,
    pub bold: u32,
    pub italic: u32,
    pub mono: u32,
    pub symbols: u32,
    pub serif: u32,
    /// Chinese and Japanese.
    pub east: u32,
}

impl Default for System {
    fn default() -> Self {
        Self { regular: 0, bold: 1, italic: 3, mono: 4, symbols: 6, serif: 7, east: 8 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    Sans,
    Serif,
    Mono,
}

impl Family {
    /// The one that comes closest to a font with this name.
    pub fn of(name: &str) -> Self {
        let name = name.to_ascii_lowercase();
        let has = |parts: &[&str]| parts.iter().any(|p| name.contains(p));
        if has(&["mono", "courier", "consol", "menlo", "monaco", "typewriter", "terminal", "fixedsys", "code"]) {
            Family::Mono
        } else if has(&["sans"]) {
            Family::Sans
        } else if has(&["garamond", "times", "serif", "georgia", "cambria", "roman", "palatino", "bookman", "century", "didot",
            "baskerville", "minion", "constantia", "charter", "book antiqua", "tinos", "caladea"]) {
            Family::Serif
        } else {
            Family::Sans
        }
    }
}

pub struct Fonts {
    pub(crate) system: System,
    widths: BTreeMap<(Face, char), i32>,
    pairs: BTreeMap<(Face, char, char), i32>,
    heights: BTreeMap<Face, (i32, i32)>,
    /// Translates the names of things that are only shown as a frame.
    pub translate: fn(&str) -> &str,
}

impl Fonts {
    /// Nothing if the font library is missing.
    pub fn new() -> Option<Self> {
        libfont_client::init().then(|| Self::with(System::default()))
    }

    pub fn with(system: System) -> Self {
        Self { system, widths: BTreeMap::new(), pairs: BTreeMap::new(), heights: BTreeMap::new(), translate: |name| name }
    }

    pub(crate) fn font(face: Face) -> u32 {
        face & 0xFFFF
    }

    fn width(face: Face, text: &str) -> i32 {
        let size = libfont_client::exact_size(LARGE as u32 * 100 / 4);
        // A quarter of the size, as larger ones are measured in whole pixels.
        (libfont_client::measure_fine(Self::font(face), size, text).0 as i64 * EM as i64 / (LARGE as i64 / 4) / 256) as i32
    }
}

impl Measure for Fonts {
    fn name(&self, label: &str) -> alloc::string::String {
        (self.translate)(label).into()
    }

    fn face(&mut self, font: &str, bold: bool, italic: bool) -> Face {
        let system = &self.system;
        match Family::of(font) {
            Family::Sans if italic => system.italic | if bold { THICK } else { 0 },
            Family::Sans => if bold { system.bold } else { system.regular },
            other => {
                let font = if other == Family::Mono { system.mono } else { system.serif };
                font | if bold { THICK } else { 0 } | if italic { SLOPED } else { 0 }
            }
        }
    }

    fn height(&mut self, face: Face) -> (i32, i32) {
        *self.heights.entry(face).or_insert_with(|| {
            let font = Self::font(face);
            let above = libfont_client::ascent(font, LARGE).unwrap_or(LARGE as u32 * 97 / 100) as i32;
            let all = libfont_client::line_height(font, LARGE) as i32;
            (above * EM / LARGE as i32, (all - above).max(0) * EM / LARGE as i32)
        })
    }

    fn advance(&mut self, face: Face, letter: char) -> i32 {
        *self.widths.entry((face, letter)).or_insert_with(|| {
            let mut bytes = [0; 4];
            Self::width(face, letter.encode_utf8(&mut bytes))
        })
    }

    fn kern(&mut self, face: Face, left: char, right: char) -> i32 {
        if left == ' ' || right == ' ' {
            return 0;
        }
        if let Some(known) = self.pairs.get(&(face, left, right)) {
            return *known;
        }
        let both = alloc::string::String::from_iter([left, right]);
        let kern = Self::width(face, &both) - self.advance(face, left) - self.advance(face, right);
        // More than that is a joined letter or another rounding.
        let kern = if (-3000..=3000).contains(&kern) { kern } else { 0 };
        if self.pairs.len() > 60_000 {
            self.pairs.clear();
        }
        self.pairs.insert((face, left, right), kern);
        kern
    }
}
