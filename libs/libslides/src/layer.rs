// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! A single shape as pixels, put over a slide at any step of its build.

use alloc::vec::Vec;

use crate::change::WHOLE;
use crate::{Effect, Part, Way};

/// The part of a picture that a shape covers.
#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
    x: usize,
    y: usize,
    w: usize,
    h: usize,
    /// Colours are already weighed with the opacity, which is the highest byte.
    pixels: Vec<u32>,
}

/// Every byte times `part` of 256.
fn weighed(colour: u32, part: u32) -> u32 {
    let low = (colour & 0xFF_00FF) * part >> 8 & 0xFF_00FF;
    let high = (colour >> 8 & 0xFF_00FF) * part & 0xFF00_FF00;
    low | high
}

fn over(ground: u32, colour: u32) -> u32 {
    let opacity = colour >> 24;
    // 255 has to leave nothing of the ground, and 0 everything.
    let rest = 256 - opacity - (opacity >> 7);
    0xFF00_0000 | (weighed(ground & 0xFF_FFFF, rest) + (colour & 0xFF_FFFF))
}

impl Layer {
    /// From the same shape on black and on white: what differs shines through.
    /// `None` if nothing is seen of it.
    pub fn cut(black: &[u32], white: &[u32], width: usize) -> Option<Self> {
        if width == 0 || black.len() != white.len() {
            return None;
        }
        let clear = |n: usize| (white[n] >> 8 & 255).saturating_sub(black[n] >> 8 & 255);
        let (mut l, mut t, mut r, mut b) = (width, usize::MAX, 0, 0);
        for n in (0..black.len() / width * width).filter(|n| clear(*n) < 255) {
            let (x, y) = (n % width, n / width);
            (l, t, r, b) = (l.min(x), t.min(y), r.max(x + 1), b.max(y + 1));
        }
        if r <= l {
            return None;
        }
        let pixels = (t..b).flat_map(|y| (l..r).map(move |x| y * width + x)).map(|n| {
            let opacity = 255 - clear(n);
            // Rounding must not make a colour lighter than its opacity allows.
            let part = |shift: u32| (black[n] >> shift & 255).min(opacity) << shift;
            opacity << 24 | part(16) | part(8) | part(0)
        });
        Some(Self { x: l, y: t, w: r - l, h: b - t, pixels: pixels.collect() })
    }

    /// Puts it over `out`, whose lines have `width` pixels.
    pub fn put(&self, effect: Effect, part: Part, step: u32, out: &mut [u32], width: usize) {
        let step = step.min(WHOLE);
        // What is missing until it is there, or what is gone already.
        let gone = match part {
            Part::In => WHOLE - step,
            Part::Out => step,
            Part::Stress => return self.stress(step, out, width),
        };
        if gone == WHOLE {
            return;
        }
        let all = [0, 0, self.w, self.h];
        let light = 256 - gone / 4;
        match effect {
            Effect::None => self.draw(out, width, (0, 0), all, 256),
            Effect::Fade { .. } => self.draw(out, width, (0, 0), all, light),
            Effect::Zoom => self.scaled(out, width, WHOLE - gone / 2, light),
            Effect::Wipe(way) => {
                let share = |whole: usize| whole * (WHOLE - gone) as usize / WHOLE as usize;
                let (w, h) = (share(self.w), share(self.h));
                // The edge runs in the direction: it uncovers the shape or wipes it away.
                let first = match way {
                    Way::Right | Way::Down => part == Part::In,
                    Way::Left | Way::Up => part == Part::Out,
                };
                let area = match (way, first) {
                    (Way::Left | Way::Right, true) => [0, 0, w, self.h],
                    (Way::Left | Way::Right, false) => [self.w - w, 0, self.w, self.h],
                    (_, true) => [0, 0, self.w, h],
                    (_, false) => [0, self.h - h, self.w, self.h],
                };
                self.draw(out, width, (0, 0), area, 256);
            }
            Effect::Fly(way) | Effect::Push(way) | Effect::Cover(way) | Effect::Uncover(way) => {
                let height = out.len() / width.max(1);
                // It comes from the edge behind it and leaves over the one before it.
                let (back, far) = match (way, part == Part::In) {
                    (Way::Right, true) | (Way::Left, false) => (-1, self.x + self.w),
                    (Way::Left, true) | (Way::Right, false) => (1, width.saturating_sub(self.x)),
                    (Way::Down, true) | (Way::Up, false) => (-1, self.y + self.h),
                    (Way::Up, true) | (Way::Down, false) => (1, height.saturating_sub(self.y)),
                };
                let by = back * (far as u64 * gone as u64 / WHOLE as u64) as i32;
                let by = if matches!(way, Way::Left | Way::Right) { (by, 0) } else { (0, by) };
                self.draw(out, width, by, all, 256);
            }
        }
    }

    /// Grows a little and returns.
    fn stress(&self, step: u32, out: &mut [u32], width: usize) {
        let up = if step < WHOLE / 2 { step } else { WHOLE - step };
        self.scaled(out, width, WHOLE + up / 3, 256);
    }

    /// Draws the part `[left, top, right, bottom]` of it, moved by some pixels.
    fn draw(&self, out: &mut [u32], width: usize, by: (i32, i32), [l, t, r, b]: [usize; 4], light: u32) {
        let (left, top) = (self.x as i32 + by.0, self.y as i32 + by.1);
        let l = l.max((-left).max(0) as usize);
        let r = r.min((width as i32 - left).max(0) as usize);
        if r <= l {
            return;
        }
        for y in t..b {
            let Ok(line) = usize::try_from(top + y as i32) else { continue };
            let Some(to) = out.get_mut(line * width..(line + 1) * width) else { break };
            let to = &mut to[(left + l as i32) as usize..][..r - l];
            for (o, p) in to.iter_mut().zip(&self.pixels[y * self.w + l..][..r - l]) {
                *o = over(*o, if light == 256 { *p } else { weighed(*p, light) });
            }
        }
    }

    /// Draws it larger or smaller around its middle, `size` of [`WHOLE`].
    fn scaled(&self, out: &mut [u32], width: usize, size: u32, light: u32) {
        let long = |whole: usize| (whole * size as usize / WHOLE as usize).max(1);
        let (w, h) = (long(self.w), long(self.h));
        let left = self.x as i32 + (self.w as i32 - w as i32) / 2;
        let top = self.y as i32 + (self.h as i32 - h as i32) / 2;
        for y in 0..h {
            let Ok(line) = usize::try_from(top + y as i32) else { continue };
            let Some(to) = out.get_mut(line * width..(line + 1) * width) else { break };
            let from = &self.pixels[y * self.h / h * self.w..][..self.w];
            for x in (-left).max(0)..(w as i32).min(width as i32 - left) {
                let o = &mut to[(left + x) as usize];
                *o = over(*o, weighed(from[x as usize * self.w / w], light));
            }
        }
    }
}
