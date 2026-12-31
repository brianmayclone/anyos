//! Shadows, painted by the processor into one picture for the whole island as
//! the sun sees it. So they look the same on every graphics card and cost
//! nothing while nobody builds. `shading` decides when.

use alloc::rc::Rc;
use alloc::vec;
use alloc::vec::Vec;
use core::ops::Range;

use super::shape::{Shape, FLOATS};
use crate::math::V3;
use crate::rules::island::SIDE;
use crate::rules::land::{high, RISE};
use crate::rules::World;

/// Heights up to this are kept.
const HIGHEST: f32 = 16.0;
/// How far the lowest ground lies below the valley. Everything is counted from there.
pub const DEEP: f32 = 1.6;
/// The highest ground in the last part of the picture.
const GROUND: f32 = 8.0;

/// Each pass over the whole picture is done in so many pieces.
const PARTS: usize = 3;

/// Spots along each side.
fn spots(simple: bool) -> usize {
    if simple { 1024 } else { 2048 }
}

/// How high the ground is at every spot, 255 for `GROUND`. Only fields whose
/// corners are no longer the ones in `laid` are painted.
pub fn ground(world: &World, simple: bool, out: &mut Vec<u8>, laid: &mut Vec<[u8; 4]>) {
    let side = spots(simple);
    let per = side / SIDE as usize;
    let fresh = laid.is_empty();
    if fresh {
        *out = vec![0; side * side];
        *laid = vec![[0; 4]; (SIDE * SIDE) as usize];
    }
    for y in 0..SIDE {
        for x in 0..SIDE {
            let corners = world.corners(x, y);
            let old = &mut laid[(y * SIDE + x) as usize];
            if *old == corners && !fresh {
                continue;
            }
            *old = corners;
            let [a, b, c, d] = corners.map(|l| (high(l) + DEEP) / GROUND * 255.0);
            for j in 0..per {
                let row = (y as usize * per + j) * side + x as usize * per;
                let v = (j as f32 + 0.5) / per as f32;
                if a == b && b == c && c == d {
                    out[row..row + per].fill(a as u8);
                    continue;
                }
                for (i, o) in out[row..row + per].iter_mut().enumerate() {
                    let u = (i as f32 + 0.5) / per as f32;
                    *o = (if u + v <= 1.0 { a + u * (b - a) + v * (d - a) } else { c + (1.0 - u) * (d - c) + (1.0 - v) * (b - c) } + 0.5) as u8;
                }
            }
        }
    }
}

pub struct Shade {
    pub side: usize,
    per: f32,
    simple: bool,
    /// For each spot of the ground, seen along the light: height of the highest thing.
    tall: Vec<f32>,
    near: Vec<u8>,
    /// See `ground`.
    base: Rc<Vec<u8>>,
    /// How far the shadow of something one field high reaches.
    lean: [f32; 2],
    /// How far `finish` has come, and what it made.
    part: usize,
    pub page: Vec<u8>,
    pub grey: Vec<u8>,
}

impl Shade {
    /// `simple` keeps only light and shadow of the ground itself.
    pub fn new(simple: bool, base: Rc<Vec<u8>>, sun: V3) -> Self {
        let side = spots(simple);
        Shade { base, lean: [sun[0] / sun[1], sun[2] / sun[1]], side, per: side as f32 / SIDE as f32, simple, tall: vec![0.0; side * side], near: vec![255; side * side], part: 0, page: Vec::new(), grey: Vec::new() }
    }

    /// The shadow of a shape at this place with these turns of its corners.
    pub fn cast(&mut self, shape: &Shape, at: V3, [c, s]: [f32; 2]) {
        let [kx, kz] = self.lean;
        let flat = |v: &[f32]| {
            let (x, z) = (v[0] * c - v[2] * s + at[0], v[0] * s + v[2] * c + at[2]);
            let y = v[1] + at[1];
            [(x - y * kx) * self.per, (z - y * kz) * self.per, y + DEEP]
        };
        for t in shape.v.chunks_exact(3 * FLOATS).filter(|t| t[9] < 3.0 && t[1].max(t[FLOATS + 1]).max(t[2 * FLOATS + 1]) + at[1] > -DEEP) {
            let p = [flat(&t[..3]), flat(&t[FLOATS..]), flat(&t[2 * FLOATS..])];
            fill(&mut self.tall, self.side, [p[0], p[2], p[1]]);
        }
    }

    /// The ground below and close to a building gets less light of the sky.
    pub fn stand(&mut self, [x, y]: [i32; 2], [w, h]: [i32; 2]) {
        let per = self.per as i32;
        for y in (y * per).max(0)..((y + h) * per).min(self.side as i32) {
            let row = y as usize * self.side;
            self.near[row + (x * per).max(0) as usize..row + ((x + w) * per).min(self.side as i32) as usize].fill(95);
        }
    }

    /// Whether something stands between each spot of the ground and the sun.
    fn dark(&self) -> impl Iterator<Item = bool> + '_ {
        let side = self.side as i32;
        self.base.iter().enumerate().map(move |(i, b)| {
            let h = f32::from(*b) / 255.0 * GROUND;
            let (x, y) = (i as i32 % side - ((h - DEEP) * self.lean[0] * self.per) as i32, i as i32 / side - ((h - DEEP) * self.lean[1] * self.per) as i32);
            // Slopes lean less than this from one spot to the next.
            (0..side).contains(&x) && (0..side).contains(&y) && self.tall[(y * side + x) as usize] > h + 0.4 * RISE
        })
    }

    /// Light and shadow of the ground in one grey, for `SWIFT_FS`. Its first
    /// corner lies in the sky and is white.
    fn grey(&self) -> Vec<u8> {
        let mut cast = self.dark().map(|d| if d { 105 } else { 255 }).collect::<Vec<u8>>();
        blur(&mut cast, self.side, 1);
        cast.iter().zip(&self.near).flat_map(|(a, b)| { let v = (u16::from(*a) * u16::from(*b) / 255) as u8; [v, v, v, 255] }).collect()
    }

    /// The next part of the work that turns all of it into textures, true
    /// after the last one.
    ///
    /// Red and green hold the height, blue the light of the sky, the last part
    /// the height of the ground. The simple one holds light of the sun in red,
    /// of the sky in green.
    pub fn finish(&mut self) -> bool {
        let (part, side) = (self.part, self.side);
        self.part += 1;
        let some = |k: usize| side * k / PARTS..side * (k + 1) / PARTS;
        if part < 2 * PARTS {
            blur_lines(&mut self.near, side, side / 170, part >= PARTS, some(part % PARTS));
            return false;
        }
        if self.simple {
            if part == 2 * PARTS {
                self.grey = self.grey();
                return false;
            }
            let mut cast: Vec<u8> = self.dark().map(|d| if d { 40 } else { 255 }).collect();
            blur(&mut cast, side, 1);
            self.page = cast.iter().zip(&self.near).flat_map(|(a, b)| [*a, *b, 255, 255]).collect();
            return true;
        }
        if part == 2 * PARTS {
            self.page.reserve_exact(side * side * 4);
        }
        let rows = some(part - 2 * PARTS);
        let spots = rows.start * side..rows.end * side;
        for ((h, b), g) in self.tall[spots.clone()].iter().zip(&self.near[spots.clone()]).zip(&self.base[spots]) {
            let v = h.clamp(0.0, HIGHEST - 0.1) / HIGHEST * 255.0;
            self.page.extend_from_slice(&[v as u8, ((v - v as u8 as f32) * 255.0) as u8, *b, *g]);
        }
        part + 1 == 3 * PARTS
    }
}

fn fill(tall: &mut [f32], side: usize, p: [V3; 3]) {
    let edge = |a: V3, b: V3, q: [f32; 2]| (b[0] - a[0]) * (q[1] - a[1]) - (b[1] - a[1]) * (q[0] - a[0]);
    let area = edge(p[0], p[1], [p[2][0], p[2][1]]);
    // What looks to the sun is higher than its back.
    if area <= 0.002 {
        return;
    }
    let limit = |v: f32| (v.max(0.0) as usize).min(side - 1);
    let lo = |k: usize| p[0][k].min(p[1][k]).min(p[2][k]);
    let hi = |k: usize| p[0][k].max(p[1][k]).max(p[2][k]);
    let (low, high) = (lo(2), hi(2));
    for y in limit(lo(1))..=limit(hi(1)) {
        for x in limit(lo(0))..=limit(hi(0)) {
            let q = [x as f32 + 0.5, y as f32 + 0.5];
            let w = [edge(p[1], p[2], q), edge(p[2], p[0], q), edge(p[0], p[1], q)];
            if w.iter().all(|w| *w >= -0.4) {
                let h = ((w[0] * p[0][2] + w[1] * p[1][2] + w[2] * p[2][2]) / area).clamp(low, high);
                let spot = &mut tall[y * side + x];
                *spot = spot.max(h);
            }
        }
    }
}

fn blur(p: &mut [u8], side: usize, r: usize) {
    blur_lines(p, side, r, false, 0..side);
    blur_lines(p, side, r, true, 0..side);
}

/// These rows, or columns if it goes `down`.
fn blur_lines(p: &mut [u8], side: usize, r: usize, down: bool, lines: Range<usize>) {
    let mut line = vec![0u8; side];
    for i in lines {
        let at = |k: usize| if down { k * side + i } else { i * side + k };
        for (k, v) in line.iter_mut().enumerate() {
            *v = p[at(k)];
        }
        let mut sum: u32 = line[..r].iter().map(|v| u32::from(*v)).sum::<u32>() + u32::from(line[0]) * (r as u32 + 1);
        for k in 0..side {
            sum += u32::from(line[(k + r).min(side - 1)]);
            if k > 0 {
                sum -= u32::from(line[k.saturating_sub(r + 1)]);
            } else {
                sum -= u32::from(line[0]);
            }
            p[at(k)] = (sum / (2 * r as u32 + 1)) as u8;
        }
    }
}
