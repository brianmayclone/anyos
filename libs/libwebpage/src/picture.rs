//! Which part of a page looks different than before.
use alloc::{vec, vec::Vec};
use libwebwire::{Memory, Rect};

/// One for the other side to read while the next one is drawn.
const COUNT: usize = 2;

/// Shared memory. The other side may change it at any time, so this only
/// writes.
pub trait Canvas {
    /// Pixels as 0xAARRGGBB, from this place on.
    fn write(&mut self, at: usize, pixels: &[u32]);
}

/// Bytes of the shared memory.
pub fn bytes(memory: &Memory) -> usize {
    memory.stride as usize * memory.height as usize * memory.count as usize
}

/// How the pictures lie in the shared memory.
pub fn layout(number: u32, width: u32, height: u32) -> Memory {
    // Rows begin at places that vector instructions like.
    Memory { memory: number, width, height, stride: width.next_multiple_of(16) * 4, count: COUNT as u32 }
}

/// The page as it is now, and what the other side has seen of it.
pub struct Picture {
    pub width: usize,
    pub pixels: Vec<u32>,
    /// Rows that each picture in the shared memory still lacks.
    stale: [(usize, usize); COUNT],
}

fn join(a: (usize, usize), b: (usize, usize)) -> (usize, usize) {
    if a.0 >= a.1 {
        b
    } else if b.0 >= b.1 {
        a
    } else {
        (a.0.min(b.0), a.1.max(b.1))
    }
}

impl Picture {
    pub fn new(width: usize, height: usize) -> Self {
        Self { width, pixels: vec![0; width * height], stale: [(0, height); COUNT] }
    }

    /// Take over what was drawn. Returns the changed rows.
    pub fn update(&mut self, drawn: &[u32]) -> Option<(usize, usize)> {
        let rows = || self.pixels.chunks_exact(self.width).zip(drawn.chunks_exact(self.width));
        let first = rows().position(|(old, new)| old != new)?;
        let last = rows().rposition(|(old, new)| old != new)? + 1;
        let part = first * self.width..last * self.width;
        self.pixels[part.clone()].copy_from_slice(&drawn[part]);
        for stale in &mut self.stale {
            *stale = join(*stale, (first, last));
        }
        Some((first, last))
    }

    /// Bring one picture in the shared memory up to date.
    pub fn deliver(&mut self, number: usize, stride: usize, canvas: &mut dyn Canvas) {
        let start = number * stride * (self.pixels.len() / self.width);
        for row in self.stale[number].0..self.stale[number].1 {
            canvas.write(start + row * stride, &self.pixels[row * self.width..][..self.width]);
        }
        self.stale[number] = (0, 0);
    }

    pub fn rows(&self, (first, last): (usize, usize)) -> Rect {
        Rect { x: 0, y: first as u32, width: self.width as u32, height: (last - first) as u32 }
    }
}

pub fn join_rows(a: Option<(usize, usize)>, b: Option<(usize, usize)>) -> Option<(usize, usize)> {
    a.zip(b).map(|(a, b)| join(a, b)).or(a).or(b)
}
