// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! Draws one symbol of `ico.pak` at any size.
//!
//! `tools/symbols.py` describes the format. All curves are cubic and all
//! coordinates absolute, so nothing has to be parsed here. Lines have round
//! ends and corners: a pixel is covered as far as it is near enough to the
//! line. Areas follow the non-zero rule.

use alloc::vec;
use alloc::vec::Vec;

/// Units of the grid that a drawing is made on.
const GRID: f32 = 24.0;
/// Rows of samples in one pixel of an area. The way across is exact.
const ROWS: usize = 16;
const FAR: f32 = 1e9;

#[derive(Clone, Copy)]
struct Segment { ax: f32, ay: f32, bx: f32, by: f32 }

/// `alpha` gets `size` x `size` values. False if the drawing is damaged.
pub fn draw(mut data: &[u8], size: usize, alpha: &mut [u8]) -> bool {
    let pixels = size * size;
    if size == 0 || size > 512 || alpha.len() < pixels { return false; }
    alpha[..pixels].fill(0);
    let scale = size as f32 / GRID;
    let mut cover = vec![0f32; pixels];
    let mut segments = Vec::new();
    while !data.is_empty() {
        let Some((half, opacity, rest)) = path(data, scale, &mut segments) else { return false };
        data = rest;
        if half > 0.0 { stroke(&segments, half * scale, size, &mut cover); } else { fill(&segments, size, &mut cover); }
        for (a, &c) in alpha.iter_mut().zip(&cover) {
            if c <= 0.0 { continue; }
            let c = (c.min(1.0) * opacity as f32 + 0.5) as u32;
            *a = (*a as u32 + (255 - *a as u32) * c / 255) as u8;
        }
    }
    true
}

/// Reads one path: half the line width in units, its opacity and what follows.
fn path<'a>(data: &'a [u8], scale: f32, out: &mut Vec<Segment>) -> Option<(f32, u8, &'a [u8])> {
    let (&[half, opacity, low, high], rest) = data.split_first_chunk::<4>()?;
    let count = u16::from_le_bytes([low, high]) as usize;
    if rest.len() < count { return None; }
    let (ops, mut rest) = rest.split_at(count);
    out.clear();
    let (mut x, mut y, mut first) = (0.0, 0.0, (0.0, 0.0));
    let mut open = false;
    let area = half == 0;
    for &op in ops {
        let mut v = [0f32; 6];
        let n = match op { 0 | 1 => 2, 2 => 6, 3 => 0, _ => return None };
        for v in &mut v[..n] {
            let (&two, after) = rest.split_first_chunk::<2>()?;
            *v = i16::from_le_bytes(two) as f32 / 1024.0 * scale;
            rest = after;
        }
        let line = |ax, ay, bx, by, out: &mut Vec<Segment>| out.push(Segment { ax, ay, bx, by });
        match op {
            0 => {
                // An area is closed even if its path is not.
                if area && open { line(x, y, first.0, first.1, out); }
                (x, y) = (v[0], v[1]);
                first = (x, y);
                open = false;
            }
            1 => { line(x, y, v[0], v[1], out); (x, y) = (v[0], v[1]); open = true; }
            2 => { curve((x, y), &v, out); (x, y) = (v[4], v[5]); open = true; }
            _ => { line(x, y, first.0, first.1, out); (x, y) = first; open = false; }
        }
    }
    if area && open { out.push(Segment { ax: x, ay: y, bx: first.0, by: first.1 }); }
    Some((half as f32 / 64.0, opacity, rest))
}

/// As many lines as the curve needs to look round.
fn curve((x, y): (f32, f32), v: &[f32; 6], out: &mut Vec<Segment>) {
    // The second differences of the control points bound the distance to a line.
    let bend = |a: f32, b: f32, c: f32| (a - 2.0 * b + c).abs();
    let bend = (bend(x, v[0], v[2]) + bend(y, v[1], v[3])).max(bend(v[0], v[2], v[4]) + bend(v[1], v[3], v[5]));
    let mut steps = 1;
    while steps < 64 && 0.75 * bend > 0.05 * (steps * steps) as f32 { steps += 1; }
    let (mut ax, mut ay) = (x, y);
    for i in 1..=steps {
        let t = i as f32 / steps as f32;
        let u = 1.0 - t;
        let (a, b, c, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
        let (bx, by) = (a * x + b * v[0] + c * v[2] + d * v[4], a * y + b * v[1] + c * v[3] + d * v[5]);
        out.push(Segment { ax, ay, bx, by });
        (ax, ay) = (bx, by);
    }
}

fn stroke(segments: &[Segment], half: f32, size: usize, cover: &mut [f32]) {
    cover.fill(FAR);
    let reach = half + 0.5;
    let limit = |v: f32| (v.max(0.0) as usize).min(size);
    for &Segment { ax, ay, bx, by } in segments {
        let (dx, dy) = (bx - ax, by - ay);
        let long = dx * dx + dy * dy;
        let columns = limit(ax.min(bx) - reach)..limit(ax.max(bx) + reach + 1.0);
        for row in limit(ay.min(by) - reach)..limit(ay.max(by) + reach + 1.0) {
            let py = row as f32 + 0.5 - ay;
            for column in columns.clone() {
                let px = column as f32 + 0.5 - ax;
                let t = if long > 0.0 { ((px * dx + py * dy) / long).clamp(0.0, 1.0) } else { 0.0 };
                let (ex, ey) = (px - t * dx, py - t * dy);
                let near = &mut cover[row * size + column];
                *near = near.min(ex * ex + ey * ey);
            }
        }
    }
    for c in cover {
        // A line thinner than a pixel never covers the whole pixel.
        *c = if *c < reach * reach { (reach - root(*c)).min(2.0 * half) } else { 0.0 };
    }
}

fn fill(segments: &[Segment], size: usize, cover: &mut [f32]) {
    cover.fill(0.0);
    let mut cuts: Vec<(f32, i32)> = Vec::new();
    for row in 0..size * ROWS {
        let y = (row as f32 + 0.5) / ROWS as f32;
        cuts.clear();
        for s in segments {
            if (s.ay <= y) != (s.by <= y) {
                cuts.push((s.ax + (y - s.ay) * (s.bx - s.ax) / (s.by - s.ay), if s.by > s.ay { 1 } else { -1 }));
            }
        }
        cuts.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        let line = &mut cover[row / ROWS * size..][..size];
        let mut wind = 0;
        for pair in cuts.windows(2) {
            wind += pair[0].1;
            let (from, to) = (pair[0].0.max(0.0), pair[1].0.min(size as f32));
            if wind == 0 || to <= from { continue; }
            for column in from as usize..(to as usize + 1).min(size) {
                let left = column as f32;
                line[column] += ((left + 1.0).min(to) - left.max(from)).max(0.0) / ROWS as f32;
            }
        }
    }
}

/// `core` has no square root. Three steps are exact enough for a colour.
fn root(v: f32) -> f32 {
    if v < 1e-6 { return 0.0; }
    let mut r = f32::from_bits((v.to_bits() >> 1) + 0x1fbd_1df5);
    for _ in 0..3 { r = 0.5 * (r + v / r); }
    r
}
