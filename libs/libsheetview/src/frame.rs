//! Pixels to paint on, and what the program knows about its fonts.
use crate::Bitmap;
use alloc::{string::String, sync::Arc, vec::Vec};

/// Left, top, right and bottom in pixels. Right and bottom do not belong to it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Box2 {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Box2 {
    pub const fn new(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Box2 { left, top, right, bottom }
    }
    pub fn width(&self) -> i32 {
        self.right - self.left
    }
    pub fn height(&self) -> i32 {
        self.bottom - self.top
    }
    pub fn is_empty(&self) -> bool {
        self.left >= self.right || self.top >= self.bottom
    }
    pub fn common(&self, other: &Box2) -> Box2 {
        Box2::new(self.left.max(other.left), self.top.max(other.top), self.right.min(other.right), self.bottom.min(other.bottom))
    }
    pub fn contains(&self, x: i32, y: i32) -> bool {
        (self.left..self.right).contains(&x) && (self.top..self.bottom).contains(&y)
    }
    pub fn grown(&self, by: i32) -> Box2 {
        Box2::new(self.left - by, self.top - by, self.right + by, self.bottom + by)
    }
}

/// A font as a cell asks for it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Face<'a> {
    /// Empty for the font of the program
    pub name: &'a str,
    /// In 1/100 pixels
    pub size: u32,
    pub bold: bool,
    pub italic: bool,
}

pub trait Letters {
    fn width(&self, face: Face, text: &str) -> i32;
    fn height(&self, face: Face) -> i32;
    /// From the top of the line to the foot of the letters.
    fn ascent(&self, face: Face) -> i32;
    /// `at` is the left top corner. Must not paint outside of the picture.
    fn draw(&self, pixels: &mut [u32], size: (u32, u32), at: (i32, i32), colour: u32, face: Face, text: &str);
}

/// What was painted, for paper. Colours are 0xRRGGBB, the parts lie inside of the clip.
#[derive(Clone, Debug, PartialEq)]
pub enum Op {
    Fill { area: Box2, colour: u32, alpha: u8 },
    Polygon { points: Vec<[f64; 2]>, clip: Box2, colour: u32, alpha: u8 },
    /// `at` is the left end of the foot line. `size` in pixels.
    Text { at: [f64; 2], clip: Box2, colour: u32, name: String, size: f64, bold: bool, italic: bool, width: i32, text: String },
    /// `whole` is left, top, width and height of the picture.
    Picture { whole: [f64; 4], clip: Box2, bitmap: Arc<Bitmap> },
}

pub struct Frame<'a> {
    pub pixels: &'a mut [u32],
    pub width: i32,
    pub height: i32,
    pub letters: &'a dyn Letters,
    small: Vec<u32>,
    /// Instead of pixels
    record: Option<Vec<Op>>,
}

pub fn mix(below: u32, colour: u32, alpha: u32) -> u32 {
    let part = |shift: u32| (((colour >> shift & 255) * alpha + (below >> shift & 255) * (255 - alpha) + 127) / 255) << shift;
    0xff00_0000 | part(16) | part(8) | part(0)
}

/// How bright a colour is, from 0 to 255.
pub fn brightness(colour: u32) -> u32 {
    ((colour >> 16 & 255) * 299 + (colour >> 8 & 255) * 587 + (colour & 255) * 114) / 1000
}

impl<'a> Frame<'a> {
    pub fn new(pixels: &'a mut [u32], width: i32, height: i32, letters: &'a dyn Letters) -> Self {
        assert!(width >= 0 && height >= 0 && pixels.len() >= width as usize * height as usize);
        Frame { pixels, width, height, letters, small: Vec::new(), record: None }
    }
    /// Writes down what is painted instead of making pixels.
    pub fn recorder(width: i32, height: i32, letters: &'a dyn Letters) -> Self {
        Frame { pixels: &mut [], width, height, letters, small: Vec::new(), record: Some(Vec::new()) }
    }
    pub fn recorded(self) -> Vec<Op> {
        self.record.unwrap_or_default()
    }
    /// Whether a pixel has just this colour. Nobody knows that without pixels.
    pub(crate) fn shows(&self, x: i32, y: i32, colour: u32) -> bool {
        self.record.is_some() || self.pixels.get((y * self.width + x) as usize) == Some(&(colour | 0xff00_0000))
    }
    pub fn all(&self) -> Box2 {
        Box2::new(0, 0, self.width, self.height)
    }
    pub fn fill(&mut self, area: Box2, colour: u32) {
        self.tint(area, colour, 255);
    }
    pub fn tint(&mut self, area: Box2, colour: u32, alpha: u32) {
        let area = area.common(&self.all());
        if area.is_empty() || alpha == 0 {
            return;
        }
        if let Some(record) = &mut self.record {
            return record.push(Op::Fill { area, colour: colour & 0xff_ffff, alpha: alpha.min(255) as u8 });
        }
        for y in area.top..area.bottom {
            let row = y as usize * self.width as usize;
            let row = &mut self.pixels[row + area.left as usize..row + area.right as usize];
            if alpha >= 255 {
                row.fill(colour | 0xff00_0000);
            } else {
                row.iter_mut().for_each(|p| *p = mix(*p, colour, alpha));
            }
        }
    }
    /// A line around the inside of a box.
    pub fn outline(&mut self, area: Box2, clip: Box2, thick: i32, colour: u32) {
        let Box2 { left, top, right, bottom } = area;
        for side in [
            Box2::new(left, top, right, top + thick),
            Box2::new(left, bottom - thick, right, bottom),
            Box2::new(left, top + thick, left + thick, bottom - thick),
            Box2::new(right - thick, top + thick, right, bottom - thick),
        ] {
            self.fill(side.common(&clip), colour);
        }
    }
    /// The same with gaps, for cells that were copied.
    pub fn dashes(&mut self, area: Box2, clip: Box2, thick: i32, colour: u32) {
        let step = thick.max(1) * 4;
        // Only what is seen, an area can have a million rows
        let from = |start: i32, seen: i32| if seen > start { start + (seen - start) / (step * 2) * (step * 2) } else { start };
        let mut x = from(area.left, clip.left);
        while x < area.right.min(clip.right) {
            let end = (x + step).min(area.right);
            self.fill(Box2::new(x, area.top, end, area.top + thick).common(&clip), colour);
            self.fill(Box2::new(x, area.bottom - thick, end, area.bottom).common(&clip), colour);
            x += step * 2;
        }
        let mut y = from(area.top, clip.top);
        while y < area.bottom.min(clip.bottom) {
            let end = (y + step).min(area.bottom);
            self.fill(Box2::new(area.left, y, area.left + thick, end).common(&clip), colour);
            self.fill(Box2::new(area.right - thick, y, area.right, end).common(&clip), colour);
            y += step * 2;
        }
    }
    /// A closed outline with smooth edges.
    pub fn polygon(&mut self, points: &[[f64; 2]], clip: Box2, colour: u32, alpha: u8) {
        /// Lines that are looked at in each row of pixels
        const FINE: i32 = 4;
        let clip = clip.common(&self.all());
        let ends = |n: usize| points.iter().fold((f64::MAX, f64::MIN), |e, p| (e.0.min(p[n]), e.1.max(p[n])));
        let ((left, right), (top, bottom)) = (ends(0), ends(1));
        // The casts keep far places inside of the numbers
        let area = Box2::new((left as i32).saturating_sub(1), (top as i32).saturating_sub(1), (right as i32).saturating_add(2), (bottom as i32).saturating_add(2)).common(&clip);
        if area.is_empty() || points.len() < 3 || points.iter().flatten().any(|v| !v.is_finite()) {
            return;
        }
        if let Some(record) = &mut self.record {
            return record.push(Op::Polygon { points: points.into(), clip, colour: colour & 0xff_ffff, alpha });
        }
        let mut cover = alloc::vec![0f32; area.width() as usize];
        let mut cuts: Vec<f64> = Vec::new();
        for y in area.top..area.bottom {
            cover.fill(0.0);
            for fine in 0..FINE {
                let line = y as f64 + (fine as f64 + 0.5) / FINE as f64;
                cuts.clear();
                for (n, a) in points.iter().enumerate() {
                    let b = points[(n + 1) % points.len()];
                    if (a[1] <= line) != (b[1] <= line) {
                        cuts.push(a[0] + (line - a[1]) / (b[1] - a[1]) * (b[0] - a[0]));
                    }
                }
                cuts.sort_unstable_by(f64::total_cmp);
                for pair in cuts.chunks_exact(2) {
                    let from = (pair[0] - area.left as f64).clamp(0.0, cover.len() as f64);
                    let to = (pair[1] - area.left as f64).clamp(0.0, cover.len() as f64);
                    for x in from as usize..(to as usize + 1).min(cover.len()) {
                        cover[x] += ((to.min(x as f64 + 1.0) - from.max(x as f64)).max(0.0) / FINE as f64) as f32;
                    }
                }
            }
            let row = y as usize * self.width as usize + area.left as usize;
            for (pixel, part) in self.pixels[row..].iter_mut().zip(&cover) {
                let alpha = (part.min(1.0) * alpha as f32 + 0.5) as u32;
                if alpha > 0 {
                    *pixel = mix(*pixel, colour, alpha);
                }
            }
        }
    }
    /// A picture that fills `area` after its sides were cut by 1/100000 parts of it.
    pub fn picture(&mut self, area: Box2, clip: Box2, crop: [u32; 4], bitmap: &Arc<Bitmap>) {
        let clip = clip.common(&area).common(&self.all());
        let parts = crop;
        let crop = crop.map(|side| side as f64 / 100_000.0);
        let (across, down) = (1.0 - crop[0] - crop[2], 1.0 - crop[1] - crop[3]);
        if clip.is_empty() || across <= 0.0 || down <= 0.0 {
            return;
        }
        let (width, height) = (area.width() as f64 / across, area.height() as f64 / down);
        let whole = [area.left as f64 - crop[0] * width, area.top as f64 - crop[1] * height, width, height];
        match &mut self.record {
            // The part that was cut off does not belong into a file for others
            Some(record) if crop != [0.0; 4] => {
                let whole = [area.left, area.top, area.width(), area.height()].map(f64::from);
                record.push(Op::Picture { whole, clip, bitmap: Arc::new(bitmap.cut(parts)) });
            }
            Some(record) => record.push(Op::Picture { whole, clip, bitmap: bitmap.clone() }),
            None => bitmap.draw(self.pixels, self.width, whole, area, clip),
        }
    }
    /// Text whose left top corner is at a place, cut at a box.
    pub fn text(&mut self, at: (i32, i32), clip: Box2, colour: u32, face: Face, text: &str) {
        let clip = clip.common(&self.all());
        if clip.is_empty() || text.is_empty() {
            return;
        }
        let letters = self.letters;
        if let Some(record) = &mut self.record {
            let foot = at.1 + letters.ascent(face);
            let op = Op::Text { at: [at.0 as f64, foot as f64], clip, colour: colour & 0xff_ffff, name: face.name.into(), size: face.size as f64 / 100.0, bold: face.bold, italic: face.italic, width: letters.width(face, text), text: text.into() };
            return record.push(op);
        }
        let colour = colour | 0xff00_0000;
        // Slanted letters lean over their width
        let room = if face.italic { letters.height(face) / 3 } else { 2 };
        let own = Box2::new(at.0 - room, at.1, at.0 + letters.width(face, text) + room, at.1 + letters.height(face));
        if own.common(&clip) == own {
            return letters.draw(self.pixels, (self.width as u32, self.height as u32), at, colour, face, text);
        }
        let part = own.common(&clip);
        if part.is_empty() {
            return;
        }
        let mut small = core::mem::take(&mut self.small);
        small.clear();
        for y in part.top..part.bottom {
            let row = y as usize * self.width as usize;
            small.extend_from_slice(&self.pixels[row + part.left as usize..row + part.right as usize]);
        }
        letters.draw(&mut small, (part.width() as u32, part.height() as u32), (at.0 - part.left, at.1 - part.top), colour, face, text);
        for (line, y) in small.chunks_exact(part.width() as usize).zip(part.top..) {
            let row = y as usize * self.width as usize;
            self.pixels[row + part.left as usize..row + part.right as usize].copy_from_slice(line);
        }
        self.small = small;
    }
}
