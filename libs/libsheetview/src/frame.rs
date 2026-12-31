//! Pixels to paint on, and what the program knows about its fonts.
use alloc::vec::Vec;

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

pub struct Frame<'a> {
    pub pixels: &'a mut [u32],
    pub width: i32,
    pub height: i32,
    pub letters: &'a dyn Letters,
    small: Vec<u32>,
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
        Frame { pixels, width, height, letters, small: Vec::new() }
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
    /// Text whose left top corner is at a place, cut at a box.
    pub fn text(&mut self, at: (i32, i32), clip: Box2, colour: u32, face: Face, text: &str) {
        let clip = clip.common(&self.all());
        if clip.is_empty() || text.is_empty() {
            return;
        }
        let letters = self.letters;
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
