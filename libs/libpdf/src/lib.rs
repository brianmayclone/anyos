//! Reader for PDF files that yields their pages as drawing commands.
//!
//! Meant for icons, drawings and previews: outlines, colours, gradients, forms
//! and pictures. Text, tiled patterns, soft masks of the graphics state and
//! files with a password are left out.
//!
//! Input is untrusted. The crate has no unsafe code, and nesting, sizes and
//! steps have limits. It draws nothing itself, see [`Command`].
#![cfg_attr(not(any(test, feature = "host")), no_std)]
#![forbid(unsafe_code)]
extern crate alloc;

mod colour;
mod draw;
mod filter;
mod object;
mod write;

pub use draw::{Command, Path, Picture, Segment};
pub use write::Writer;

use alloc::vec::Vec;
use object::{File, Value, DEEP};

/// Left, bottom, right and top in points; y grows upwards.
pub type Rect = [f64; 4];
const PAGES: usize = 100_000;

pub struct Page {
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
        let mut document = Document { file: File::open(data), pages: Vec::new(), version };
        if !document.file.locked {
            let mut pages = Vec::new();
            let root = document.file.entry(&document.file.root, "Pages");
            collect(&document.file, root, [&Value::Null; 4], 0, &mut { PAGES }, &mut pages);
            document.pages = pages;
        }
        Some(document)
    }
    pub fn is_locked(&self) -> bool {
        self.file.locked
    }
    pub fn pages(&self) -> &[Page] {
        &self.pages
    }
    /// The commands that draw a page, counted from 0, in its own coordinates.
    pub fn draw(&self, page: usize) -> Vec<Command> {
        self.pages.get(page).map_or(Vec::new(), |p| draw::page(&self.file, p))
    }
}

fn rect(file: &File, value: &Value) -> Option<Rect> {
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
