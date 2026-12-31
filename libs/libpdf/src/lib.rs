//! Reader for PDF files that yields their pages as drawing commands.
//!
//! Outlines, colours, gradients, patterns, forms, pictures and text with its
//! characters and places. What cannot be shown is named in [`Drawing::lacks`].
//! Files with a password are left out.
//!
//! Input is untrusted. The crate has no unsafe code, and nesting, sizes and
//! steps have limits. It draws nothing itself, see [`Command`].
#![cfg_attr(not(any(test, feature = "host")), no_std)]
#![forbid(unsafe_code)]
extern crate alloc;

mod colour;
pub mod draw;
mod filter;
pub mod font;
mod maths;
pub mod object;
mod pattern;
mod tables;
mod text;

pub use font::Substitutes;
pub use maths::{root, turn};
pub use text::{Drawing, Lack, Letter, Run};
pub use libpdfwrite::{layout, Command, Mask, Path, Picture, Rect, Segment, Writer};

use alloc::vec::Vec;
use object::{File, Value, DEEP};

const PAGES: usize = 100_000;

pub struct Page {
    /// Number of its object. 0 if it has none.
    pub object: usize,
    pub media: Rect,
    /// What is shown of the page.
    pub crop: Rect,
    pub bleed: Rect,
    pub trim: Rect,
    pub art: Rect,
    /// 0, 90, 180 or 270 degrees clockwise.
    pub rotation: u32,
    resources: Value,
    contents: Value,
}

pub struct Document {
    file: File,
    fonts: draw::Fonts,
    /// For text whose fonts are not in the file. Set it before drawing.
    pub substitutes: Substitutes,
    pages: Vec<Page>,
    /// As in `%PDF-1.7`.
    pub version: (u8, u8),
}
impl Document {
    /// Nothing if this is no PDF file. One with a password has no pages.
    pub fn open(data: Vec<u8>) -> Option<Self> {
        let head = object::find(&data[..data.len().min(1024)], b"%PDF-")? + 5;
        let digit = |at: usize| data.get(at).map_or(0, |c| c.wrapping_sub(b'0')).min(9);
        let version = (digit(head), digit(head + 2));
        let mut document = Document { file: File::open(data), fonts: Default::default(), substitutes: Substitutes::default(), pages: Vec::new(), version };
        document.collect();
        Some(document)
    }
    /// Finds the pages again after an object has changed.
    pub fn collect(&mut self) {
        self.fonts.borrow_mut().clear();
        if self.file.locked {
            return;
        }
        let mut pages = Vec::new();
        let root = self.file.raw(&self.file.root, "Pages");
        collect(&self.file, root, [&Value::Null; 4], 0, &mut { PAGES }, &mut pages);
        self.pages = pages;
    }
    /// Fonts, pictures and more that the commands of a page name.
    pub fn resources(&self, page: usize) -> &Value {
        self.pages.get(page).map_or(&Value::Null, |p| &p.resources)
    }
    pub fn file(&self) -> &File {
        &self.file
    }
    /// For changes. Call [`Document::collect`] when they are done.
    pub fn file_mut(&mut self) -> &mut File {
        self.fonts.borrow_mut().clear();
        &mut self.file
    }
    pub fn is_locked(&self) -> bool {
        self.file.locked
    }
    pub fn pages(&self) -> &[Page] {
        &self.pages
    }
    /// The commands that draw a page, counted from 0, in its own coordinates.
    pub fn draw(&self, page: usize) -> Vec<Command> {
        self.show(page).commands
    }
    /// The same with the text and what is missing.
    pub fn show(&self, page: usize) -> Drawing {
        self.pages.get(page).map_or(Drawing::default(), |p| draw::page(&self.file, p, &self.fonts, &self.substitutes))
    }
    /// The commands of a page as they are written.
    pub fn code(&self, page: usize) -> Vec<u8> {
        self.file.start_drawing();
        self.pages.get(page).map_or(Vec::new(), |p| draw::code(&self.file, p))
    }
    /// Notes, marks and form fields of a page, which lie above it.
    pub fn annotations(&self, page: usize) -> Vec<usize> {
        let Some(page) = self.pages.get(page).and_then(|p| self.file.object(p.object)) else { return Vec::new() };
        self.file.entry(page, "Annots").array().iter().filter_map(|v| if let Value::Reference(n) = v { Some(*n) } else { None }).collect()
    }
    /// How a note looks. Nothing for one that is hidden.
    pub fn show_annotation(&self, number: usize) -> Drawing {
        let Some(note) = self.file.object(number) else { return Drawing::default() };
        let flags = self.file.entry(note, "F").number().unwrap_or(0.) as u32;
        if flags & (2 | 32) != 0 || self.file.entry(note, "Subtype").is("Popup") {
            return Drawing::default();
        }
        draw::annotation(&self.file, note, &self.fonts, &self.substitutes)
    }
    /// Somebody has signed the file, and a change would show in that.
    pub fn is_signed(&self) -> bool {
        (0..self.file.count()).filter_map(|n| self.file.object(n)).any(|o| {
            *self.file.raw(o, "ByteRange") != Value::Null && *self.file.raw(o, "Contents") != Value::Null
        })
    }
}

pub fn rect(file: &File, value: &Value) -> Option<Rect> {
    let v = file.numbers(value, 4);
    let [a, b, c, d] = v[..] else { return None };
    let r = [a.min(c), b.min(d), a.max(c), b.max(d)];
    (r[0] < r[2] && r[1] < r[3]).then_some(r)
}
fn within(a: Rect, b: Rect) -> Option<Rect> {
    let r = [a[0].max(b[0]), a[1].max(b[1]), a[2].min(b[2]), a[3].min(b[3])];
    (r[0] < r[2] && r[1] < r[3]).then_some(r)
}

/// `passed`: resources, boxes and rotation, which pages take over from the nodes above.
fn collect<'a>(file: &'a File, node: &'a Value, mut passed: [&'a Value; 4], deep: usize, left: &mut usize, pages: &mut Vec<Page>) {
    let object = if let Value::Reference(n) = node { *n } else { 0 };
    let node = file.follow(node);
    if !matches!(node, Value::Dictionary(..)) || deep > DEEP || *left == 0 {
        return;
    }
    *left -= 1;
    for (key, slot) in ["Resources", "MediaBox", "CropBox", "Rotate"].into_iter().zip(&mut passed) {
        let own = file.entry(node, key);
        if *own != Value::Null {
            *slot = own;
        }
    }
    if let Value::Array(kids) = file.entry(node, "Kids") {
        for kid in kids {
            collect(file, kid, passed, deep + 1, left, pages);
        }
        return;
    }
    let media = rect(file, passed[1]).unwrap_or([0., 0., 612., 792.]);
    let crop = rect(file, passed[2]).and_then(|r| within(r, media)).unwrap_or(media);
    let own = |key| rect(file, file.entry(node, key)).and_then(|r| within(r, media)).unwrap_or(crop);
    let turns = passed[3].number().unwrap_or(0.).clamp(-3600., 3600.) as i32 / 90;
    pages.push(Page {
        object,
        media,
        crop,
        bleed: own("BleedBox"),
        trim: own("TrimBox"),
        art: own("ArtBox"),
        rotation: turns.rem_euclid(4) as u32 * 90,
        resources: passed[0].clone(),
        contents: file.entry(node, "Contents").clone(),
    });
}
