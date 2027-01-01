//! The pictures of a sheet over its cells.
use crate::{frame::{mix, Box2, Face, Frame}, paint::{Colours, Extras}, view::{Part, View}};
use alloc::{sync::Arc, vec, vec::Vec};
use libsheet::{picture::Picture, Sheet};

/// A picture as pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct Bitmap {
    pub width: usize,
    pub height: usize,
    /// 0xAARRGGBB, not multiplied
    pub pixels: Vec<u32>,
}

/// The mean of some pixels. Clear ones have no say in the colour.
fn mean(pixels: impl Iterator<Item = (u32, u32)>) -> u32 {
    let (mut sum, mut weight) = ([0u64; 4], 0u64);
    for (pixel, part) in pixels {
        let alpha = (pixel >> 24) as u64 * part as u64;
        weight += part as u64;
        sum[0] += alpha;
        for (n, shift) in [16, 8, 0].into_iter().enumerate() {
            sum[n + 1] += (pixel >> shift & 255) as u64 * alpha;
        }
    }
    if sum[0] == 0 {
        return 0;
    }
    let colour = |n: usize| ((sum[n] + sum[0] / 2) / sum[0]) as u32;
    (((sum[0] + weight / 2) / weight) as u32) << 24 | colour(1) << 16 | colour(2) << 8 | colour(3)
}

impl Bitmap {
    /// Smaller by a whole number, so that no side is longer than `most`.
    pub fn reduced(self, most: usize) -> Bitmap {
        let by = self.width.max(self.height).div_ceil(most.max(1));
        if by <= 1 {
            return self;
        }
        let (width, height) = (self.width.div_ceil(by), self.height.div_ceil(by));
        let mut pixels = vec![0; width * height];
        for (n, pixel) in pixels.iter_mut().enumerate() {
            let (x, y) = (n % width * by, n / width * by);
            let rows = (y..(y + by).min(self.height)).map(|y| y * self.width);
            *pixel = mean(rows.flat_map(|row| &self.pixels[row + x..row + (x + by).min(self.width)]).map(|p| (*p, 1)));
        }
        Bitmap { width, height, pixels }
    }
    /// Without what was cut off, by 1/100000 parts of its sides.
    pub fn cut(&self, crop: [u32; 4]) -> Bitmap {
        let part = |side: u32, size: usize| (side as u64 * size as u64 / 100_000) as usize;
        let keep = |first: u32, last: u32, size: usize| {
            let from = part(first, size).min(size.saturating_sub(1));
            from..(size - part(last, size).min(size)).max(from + 1).min(size)
        };
        let (across, down) = (keep(crop[0], crop[2], self.width), keep(crop[1], crop[3], self.height));
        let pixels = down.clone().flat_map(|y| &self.pixels[y * self.width + across.start..y * self.width + across.end]).copied().collect();
        Bitmap { width: across.len(), height: down.len(), pixels }
    }
    /// The colour around a place, from 0 to 1, where a pixel of the window covers `step` pixels.
    /// Only pixels between `from` and `to` count, others were cut off.
    fn at(&self, place: [f64; 2], step: [f64; 2], from: [f64; 2], to: [f64; 2]) -> u32 {
        // Large ones are looked at in a few places, small ones between four pixels
        let fine = [0, 1].map(|n| (step[n] as i32).clamp(1, 4));
        let size = [self.width as f64, self.height as f64];
        let one = |n: usize, k: i32| place[n] * size[n] + ((k as f64 + 0.5) / fine[n] as f64 - 0.5) * step[n] - 0.5;
        let spots = (0..fine[1]).flat_map(|j| (0..fine[0]).map(move |i| (i, j)));
        mean(spots.flat_map(|(i, j)| {
            let (x, y) = (one(0, i).clamp(from[0], to[0]), one(1, j).clamp(from[1], to[1]));
            let (left, top) = (x as usize, y as usize);
            let (a, b) = (((x - left as f64) * 16.0) as u32, ((y - top as f64) * 16.0) as u32);
            let (right, low) = ((left + 1).min(self.width - 1), (top + 1).min(self.height - 1));
            let pixel = |x: usize, y: usize| self.pixels[y * self.width + x];
            [(pixel(left, top), (16 - a) * (16 - b)), (pixel(right, top), a * (16 - b)), (pixel(left, low), (16 - a) * b), (pixel(right, low), a * b)]
        }))
    }
    pub(crate) fn draw(&self, out: &mut [u32], width: i32, whole: [f64; 4], area: Box2, clip: Box2) {
        if self.width == 0 || self.height == 0 || self.pixels.len() < self.width * self.height {
            return;
        }
        let step = [self.width as f64 / whole[2], self.height as f64 / whole[3]];
        let size = [self.width as f64, self.height as f64];
        let edge = |n: usize, place: i32| ((place as f64 - whole[n]) / whole[n + 2] * size[n]).clamp(0.0, size[n]);
        // The first and last pixel that are at least half inside
        let from = [edge(0, area.left), edge(1, area.top)].map(|e| (e + 0.5) as usize as f64);
        let ends = [edge(0, area.right), edge(1, area.bottom)];
        let (from, to) = ([0, 1].map(|n| from[n].min(size[n] - 1.0)), [0, 1].map(|n| ((ends[n] + 0.5) as usize as f64 - 1.0).max(from[n].min(size[n] - 1.0))));
        for y in clip.top..clip.bottom {
            let down = (y as f64 + 0.5 - whole[1]) / whole[3];
            let row = y as usize * width as usize;
            for x in clip.left..clip.right {
                let colour = self.at([(x as f64 + 0.5 - whole[0]) / whole[2], down], step, from, to);
                let pixel = &mut out[row + x as usize];
                *pixel = mix(*pixel, colour, colour >> 24);
            }
        }
    }
}

pub(crate) fn paint(frame: &mut Frame, view: &View, sheet: &Sheet, colours: &Colours, extras: &Extras, part: &Part) {
    for (n, one) in sheet.pictures.iter().enumerate() {
        let chosen = extras.picture.filter(|c| c.0 == n);
        let b = chosen.and_then(|c| c.1).unwrap_or_else(|| view.picture(one, part));
        let clip = b.common(&part.clip);
        if clip.is_empty() {
            continue;
        }
        show(frame, view, one, extras.pictures.get(n).and_then(Option::as_ref), colours, b, part);
        if chosen.is_some() {
            crate::charts::mark(frame, view, b, colours, part);
        }
    }
}

fn show(frame: &mut Frame, view: &View, one: &Picture, bitmap: Option<&Arc<Bitmap>>, colours: &Colours, b: Box2, part: &Part) {
    let clip = b.common(&part.clip);
    if let Some(bitmap) = bitmap {
        return frame.picture(b, clip, one.crop, bitmap);
    }
    // Not yet read, or of a kind that nobody here can read
    frame.fill(clip, mix(colours.paper, colours.ink, 16));
    frame.outline(b, part.clip, view.point(), colours.grid);
    let face = Face { name: "", size: (view.unit() * 1200.0) as u32, bold: false, italic: false };
    let gap = view.gap();
    frame.text((b.left + gap, b.top + gap), clip.common(&b.grown(-gap)), colours.quiet, face, &one.name);
}
