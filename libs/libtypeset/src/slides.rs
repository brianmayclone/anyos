// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Slides of `libslides` with the fonts of the system: outlines and pictures for its
//! drawing, and a PDF file with one page for each slide.

use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;

use libdocument::layout::{Face, Measure};
use libdocument::Media;
use libpdfwrite::layout::truetype;
use libpdfwrite::{Command, Path, Picture, Writer};
use libslides::draw::{points, slide, Canvas, Supply};
use libslides::{outline::moved, Deck, RoleKind};

use crate::fonts::{Fonts, LEAN, SLOPED, THICK};
use crate::Bitmap;

/// Pixels of all decoded pictures together.
const MOST: usize = 48 << 20;
/// Letters of all faces that are kept.
const LETTERS: usize = 6000;

pub struct Slides {
    pub fonts: Fonts,
    decode: Box<dyn Fn(&Media) -> Option<Bitmap>>,
    /// By the address of the file, which is held so that it stays the same.
    pictures: BTreeMap<usize, (Rc<Vec<u8>>, Option<Picture>)>,
    letters: BTreeMap<(Face, char), Option<Rc<Path>>>,
    /// Texts for empty placeholders. Nothing is drawn for them without it.
    pub prompts: Option<fn(RoleKind) -> Option<&'static str>>,
    /// Lines without text show their bullet.
    pub edited: bool,
}

impl Slides {
    pub fn new(fonts: Fonts, decode: impl Fn(&Media) -> Option<Bitmap> + 'static) -> Self {
        Self { fonts, decode: Box::new(decode), pictures: BTreeMap::new(), letters: BTreeMap::new(), prompts: None, edited: false }
    }
}

impl Measure for Slides {
    fn face(&mut self, font: &str, bold: bool, italic: bool) -> Face {
        self.fonts.face(font, bold, italic)
    }
    fn height(&mut self, face: Face) -> (i32, i32) {
        self.fonts.height(face)
    }
    fn advance(&mut self, face: Face, letter: char) -> i32 {
        self.fonts.advance(face, letter)
    }
    fn kern(&mut self, face: Face, left: char, right: char) -> i32 {
        self.fonts.kern(face, left, right)
    }
    fn name(&self, label: &str) -> String {
        self.fonts.name(label)
    }
}

impl Supply for Slides {
    fn outline(&mut self, face: Face, letter: char) -> Option<Rc<Path>> {
        if let Some(known) = self.letters.get(&(face, letter)) {
            return known.clone();
        }
        let system = self.fonts.system;
        let fonts = [Fonts::font(face), system.regular, system.symbols, system.mono];
        let found = fonts.into_iter().find_map(|f| libfont_client::outline(f, letter).filter(|o| !o.points.is_empty()));
        let path = found.map(|o| {
            let plain = truetype(&o.points, 1. / o.units_per_em.max(1) as f64);
            let lean = if face & SLOPED != 0 { LEAN } else { 0. };
            let mut path = moved(&plain, [1., 0., lean, 1., 0., 0.]);
            if face & THICK != 0 {
                path.extend(moved(&plain, [1., 0., lean, 1., 1. / 40., 0.]));
            }
            Rc::new(path)
        });
        if self.letters.len() > LETTERS {
            self.letters.clear();
        }
        self.letters.insert((face, letter), path.clone());
        path
    }

    fn picture(&mut self, media: &Media) -> Option<Picture> {
        let key = Rc::as_ptr(&media.data) as usize;
        if let Some((_, known)) = self.pictures.get(&key) {
            return known.clone();
        }
        let sound = |b: &Bitmap| b.width > 0 && b.height > 0 && b.width.checked_mul(b.height) == Some(b.pixels.len());
        let new = (self.decode)(media).filter(sound).map(|b| {
            let pixels: Vec<u8> = b.pixels.iter().flat_map(|p| {
                let [a, r, g, b] = p.to_be_bytes();
                [r, g, b, a]
            }).collect();
            Picture { width: b.width, height: b.height, pixels: pixels.into(), stencil: false }
        });
        let used: usize = self.pictures.values().filter_map(|k| k.1.as_ref()).map(|p| p.width * p.height).sum();
        if used + new.as_ref().map_or(0, |p| p.width * p.height) > MOST {
            self.pictures.clear();
        }
        self.pictures.insert(key, (media.data.clone(), new.clone()));
        new
    }

    fn prompt(&self, role: RoleKind) -> Option<&str> {
        self.prompts.and_then(|find| find(role))
    }
    fn is_edited(&self) -> bool {
        self.edited
    }
}

struct Pdf {
    writer: Writer,
    shapes: BTreeMap<(Face, char), usize>,
}

impl Canvas for Pdf {
    fn put(&mut self, command: Command) {
        self.writer.draw(&command);
    }
    fn letter(&mut self, face: Face, letter: char, path: &Path, matrix: [f64; 6]) {
        // Kept once for the whole file.
        let shape = *self.shapes.entry((face, letter)).or_insert_with(|| self.writer.shape(path, false));
        self.writer.place(shape, matrix);
    }
    fn words(&mut self, face: Face, letters: &[(char, f64)], end: f64, baseline: f64, size: f64) {
        self.writer.words_down(Fonts::font(face), letters, end, baseline, size);
    }
}

/// The slides with these numbers, counted from 0. Nothing without one.
pub fn pdf(title: &str, deck: &Deck, numbers: impl Iterator<Item = usize>, supply: &mut Slides) -> Option<Vec<u8>> {
    let (prompts, edited) = (supply.prompts.take(), core::mem::take(&mut supply.edited));
    let mut out = Pdf { writer: Writer::new(), shapes: BTreeMap::new() };
    let (width, height) = (points(deck.width), points(deck.height));
    for number in numbers.filter(|n| *n < deck.slides.len()) {
        out.writer.begin_page([0., 0., width, height]);
        out.put(Command::Transform([1., 0., 0., -1., 0., height]));
        slide(deck, number, supply, &mut out);
        out.writer.end_page();
    }
    (supply.prompts, supply.edited) = (prompts, edited);
    (out.writer.pages() > 0).then(|| out.writer.finish(title))
}
