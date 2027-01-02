// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! One slide turns into the next: every step as pixels, without a graphics card.

use crate::{Effect, Way};

/// The end of a change. Steps go from 0 to this.
pub const WHOLE: u32 = 1024;

/// The step after `passed` of `time` milliseconds. It starts and ends gently.
pub fn step(passed: u32, time: u32) -> u32 {
    if passed >= time {
        return WHOLE;
    }
    let t = passed as u64 * WHOLE as u64 / time as u64;
    let whole = WHOLE as u64;
    (t * t * (3 * whole - 2 * t) / (whole * whole)) as u32
}

/// `part` of 256 of the second colour, the rest of the first. Always opaque.
fn between(a: u32, b: u32, part: u32) -> u32 {
    let rest = 256 - part;
    let outer = ((a & 0xFF_00FF) * rest + (b & 0xFF_00FF) * part) >> 8 & 0xFF_00FF;
    let green = ((a & 0xFF00) * rest + (b & 0xFF00) * part) >> 8 & 0xFF00;
    0xFF00_0000 | outer | green
}

fn blend(old: &[u32], new: &[u32], out: &mut [u32], part: u32) {
    for ((o, a), b) in out.iter_mut().zip(old).zip(new) {
        *o = between(*a, *b, part);
    }
}

/// Draws one step between two pictures of `width` pixels in each line. All three have
/// the same size, otherwise only the new one is seen.
pub fn mix(effect: Effect, step: u32, old: &[u32], new: &[u32], out: &mut [u32], width: usize) {
    if width == 0 || new.is_empty() || old.len() != new.len() || out.len() != new.len() || new.len() % width != 0 || step >= WHOLE || effect == Effect::None {
        let same = out.len().min(new.len());
        out[..same].copy_from_slice(&new[..same]);
        return;
    }
    match effect {
        Effect::None => {}
        Effect::Fade { black: false } => blend(old, new, out, step / 4),
        Effect::Fade { black: true } => {
            let (picture, light) = if step < WHOLE / 2 { (old, WHOLE / 2 - step) } else { (new, step - WHOLE / 2) };
            for (o, p) in out.iter_mut().zip(picture) {
                *o = between(0, *p, light / 2);
            }
        }
        Effect::Push(way) => shift(way, step, (old, true), (new, true), out, width),
        Effect::Wipe(way) => shift(way, step, (old, false), (new, false), out, width),
        Effect::Cover(way) | Effect::Fly(way) => shift(way, step, (old, false), (new, true), out, width),
        Effect::Uncover(way) => shift(way, step, (old, true), (new, false), out, width),
        Effect::Zoom => zoom(step, old, new, out, width),
    }
}

/// An edge runs over the display in the direction of `way`, with the new picture behind
/// it. Each picture either moves along or stays.
fn shift(way: Way, step: u32, old: (&[u32], bool), new: (&[u32], bool), out: &mut [u32], width: usize) {
    // Up and down move whole lines, so the picture is one long line for them.
    let upright = matches!(way, Way::Up | Way::Down);
    let line = if upright { out.len() } else { width };
    let unit = if upright { width } else { 1 };
    let gone = line / unit * step as usize / WHOLE as usize * unit;
    let rest = line - gone;
    for (n, out) in out.chunks_exact_mut(line).enumerate() {
        let (o, w) = (&old.0[n * line..][..line], &new.0[n * line..][..line]);
        if matches!(way, Way::Left | Way::Up) {
            out[..rest].copy_from_slice(if old.1 { &o[gone..] } else { &o[..rest] });
            out[rest..].copy_from_slice(if new.1 { &w[..gone] } else { &w[rest..] });
        } else {
            out[..gone].copy_from_slice(if new.1 { &w[rest..] } else { &w[..gone] });
            out[gone..].copy_from_slice(if old.1 { &o[..rest] } else { &o[gone..] });
        }
    }
}

/// The new picture grows from half its size and appears meanwhile.
fn zoom(step: u32, old: &[u32], new: &[u32], out: &mut [u32], width: usize) {
    let height = new.len() / width;
    let size = |whole: usize| (whole * (WHOLE + step) as usize / (2 * WHOLE as usize)).max(1);
    let (w, h) = (size(width), size(height));
    let (left, top) = ((width - w) / 2, (height - h) / 2);
    out.copy_from_slice(old);
    for y in 0..h {
        let from = &new[y * height / h * width..][..width];
        let to = &mut out[(top + y) * width + left..][..w];
        // 16 bits behind the point are enough for every display.
        let (mut x, by) = (0usize, (width << 16) / w);
        for o in to {
            *o = between(*o, from[(x >> 16).min(width - 1)], step / 4);
            x += by;
        }
    }
}

impl Effect {
    /// The direction, if there is one.
    pub fn way(self) -> Option<Way> {
        match self {
            Effect::Push(way) | Effect::Wipe(way) | Effect::Cover(way) | Effect::Uncover(way) | Effect::Fly(way) => Some(way),
            _ => None,
        }
    }

    /// The same effect in another direction.
    pub fn towards(self, way: Way) -> Self {
        match self {
            Effect::Push(_) => Effect::Push(way),
            Effect::Wipe(_) => Effect::Wipe(way),
            Effect::Cover(_) => Effect::Cover(way),
            Effect::Uncover(_) => Effect::Uncover(way),
            Effect::Fly(_) => Effect::Fly(way),
            other => other,
        }
    }
}
