//! Shadows, painted by the processor into one picture for the whole island as
//! the sun sees it. So they look the same on every graphics card and cost
//! nothing while nobody builds. Where somebody does, only that part is painted
//! again.

use alloc::vec;
use alloc::vec::Vec;

use super::shape::FLOATS;
use crate::math::V3;
use crate::rules::island::SIDE;

/// Heights up to this are kept.
const HIGHEST: f32 = 16.0;

/// A part of the picture, `hi` does not belong to it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Area {
    pub lo: [usize; 2],
    pub hi: [usize; 2],
}

impl Area {
    pub fn with(self, other: Area) -> Area {
        Area { lo: [0, 1].map(|k| self.lo[k].min(other.lo[k])), hi: [0, 1].map(|k| self.hi[k].max(other.hi[k])) }
    }
    pub fn meets(self, other: Area) -> bool {
        (0..2).all(|k| self.lo[k] < other.hi[k] && other.lo[k] < self.hi[k])
    }
    pub fn size(self) -> [usize; 2] {
        [0, 1].map(|k| self.hi[k] - self.lo[k])
    }
}

/// Where something stands and how its corners are turned.
#[derive(Clone, Copy)]
pub struct Stand {
    pub at: [f32; 2],
    pub turn: [f32; 2],
}

pub struct Shade {
    pub side: usize,
    per: f32,
    simple: bool,
    sun: [f32; 2],
    /// For each spot of the ground, seen along the light: height of the highest thing.
    tall: Vec<f32>,
    near: Vec<u8>,
}

impl Shade {
    /// `simple` keeps only light and shadow of the ground itself.
    pub fn new(simple: bool, sun: V3) -> Self {
        let side = if simple { 1024 } else { 2048 };
        Shade { side, per: side as f32 / SIDE as f32, simple, sun: [sun[0] / sun[1], sun[2] / sun[1]], tall: vec![0.0; side * side], near: vec![255; side * side] }
    }
    pub fn whole(&self) -> Area {
        Area { lo: [0; 2], hi: [self.side; 2] }
    }
    /// All spots whose picture depends on this part.
    pub fn around(&self, a: Area) -> Area {
        let r = self.soft();
        Area { lo: a.lo.map(|v| v.saturating_sub(r)), hi: a.hi.map(|v| (v + r).min(self.side)) }
    }
    fn soft(&self) -> usize {
        self.side / 170
    }

    /// The triangles that throw shadows, as the sun sees them.
    fn flat<'a>(&self, shape: &'a [f32], Stand { at, turn: [c, s] }: Stand) -> impl Iterator<Item = [V3; 3]> + 'a {
        let ([kx, kz], per) = (self.sun, self.per);
        let flat = move |v: &[f32]| {
            let (x, z) = (v[0] * c - v[2] * s + at[0], v[0] * s + v[2] * c + at[1]);
            [(x - v[1] * kx) * per, (z - v[1] * kz) * per, v[1]]
        };
        shape.chunks_exact(3 * FLOATS).filter(|t| t[9] < 3.0 && t[1].max(t[FLOATS + 1]).max(t[2 * FLOATS + 1]) > 0.03)
            .map(move |t| [flat(&t[..3]), flat(&t[2 * FLOATS..]), flat(&t[FLOATS..])])
    }

    /// The part of the picture a shape can change.
    pub fn reach(&self, shape: &[f32], stand: Stand) -> Option<Area> {
        self.flat(shape, stand).map(|p| spots(&p, self.side)).reduce(Area::with)
    }
    /// The same for the ground below a building.
    pub fn below(&self, [x, y]: [i32; 2], [w, h]: [i32; 2]) -> Area {
        let spot = |v: i32| (v * self.per as i32).clamp(0, self.side as i32) as usize;
        Area { lo: [spot(x), spot(y)], hi: [spot(x + w), spot(y + h)] }
    }

    /// Forget all shadows of this part.
    pub fn clear(&mut self, a: Area) {
        for y in a.lo[1]..a.hi[1] {
            let row = y * self.side;
            self.tall[row + a.lo[0]..row + a.hi[0]].fill(0.0);
            self.near[row + a.lo[0]..row + a.hi[0]].fill(255);
        }
    }

    /// The shadow of a shape, as far as it falls into this part.
    pub fn cast(&mut self, shape: &[f32], stand: Stand, part: Area) {
        let side = self.side;
        for p in self.flat(shape, stand) {
            fill(&mut self.tall, side, p, part);
        }
    }

    /// The ground below and close to a building gets less light of the sky.
    pub fn stand(&mut self, below: Area, part: Area) {
        if !below.meets(part) {
            return;
        }
        let (lo, hi) = ([0, 1].map(|k| below.lo[k].max(part.lo[k])), [0, 1].map(|k| below.hi[k].min(part.hi[k])));
        for y in lo[1]..hi[1] {
            let row = y * self.side;
            self.near[row + lo[0]..row + hi[0]].fill(95);
        }
    }

    /// Light and shadow of the ground in one grey, for `SWIFT_FS`. Its first
    /// corner lies in the sky and is white.
    pub fn grey(&self, a: Area) -> Vec<u8> {
        let cast = blur(self.side, 1, a, |i| if self.tall[i] > 0.0 { 105 } else { 255 });
        let near = blur(self.side, self.soft(), a, |i| self.near[i]);
        cast.iter().zip(&near).flat_map(|(a, b)| { let v = (u16::from(*a) * u16::from(*b) / 255) as u8; [v, v, v, 255] }).collect()
    }

    /// As a texture. Red and green hold the height, blue the light of the sky.
    /// The simple one holds light of the sun in red, of the sky in green.
    pub fn picture(&self, a: Area) -> Vec<u8> {
        let near = blur(self.side, self.soft(), a, |i| self.near[i]);
        let mut out = Vec::with_capacity(near.len() * 4);
        if self.simple {
            let cast = blur(self.side, 1, a, |i| if self.tall[i] > 0.0 { 40 } else { 255 });
            for (a, b) in cast.iter().zip(&near) {
                out.extend_from_slice(&[*a, *b, 255, 255]);
            }
            return out;
        }
        for (y, row) in (a.lo[1]..a.hi[1]).zip(near.chunks_exact(a.size()[0])) {
            for (h, b) in self.tall[y * self.side + a.lo[0]..].iter().zip(row) {
                let v = h.clamp(0.0, HIGHEST - 0.1) / HIGHEST * 255.0;
                out.extend_from_slice(&[v as u8, ((v - v as u8 as f32) * 255.0) as u8, *b, 255]);
            }
        }
        out
    }
}

/// The spots a triangle may cover.
fn spots(p: &[V3; 3], side: usize) -> Area {
    let limit = |v: f32| (v.max(0.0) as usize).min(side - 1);
    Area { lo: [0, 1].map(|k| limit(p[0][k].min(p[1][k]).min(p[2][k]))), hi: [0, 1].map(|k| limit(p[0][k].max(p[1][k]).max(p[2][k])) + 1) }
}

fn fill(tall: &mut [f32], side: usize, p: [V3; 3], part: Area) {
    let edge = |a: V3, b: V3, q: [f32; 2]| (b[0] - a[0]) * (q[1] - a[1]) - (b[1] - a[1]) * (q[0] - a[0]);
    let area = edge(p[0], p[1], [p[2][0], p[2][1]]);
    // What looks to the sun is higher than its back.
    if area <= 0.002 {
        return;
    }
    let all = spots(&p, side);
    let (low, high) = (p[0][2].min(p[1][2]).min(p[2][2]), p[0][2].max(p[1][2]).max(p[2][2]));
    for y in all.lo[1].max(part.lo[1])..all.hi[1].min(part.hi[1]) {
        for x in all.lo[0].max(part.lo[0])..all.hi[0].min(part.hi[0]) {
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

/// This part of a picture, each spot mixed with those up to `r` away. First
/// along the rows, then whole rows are added up: that is much faster than
/// going down every column.
fn blur(side: usize, r: usize, a: Area, at: impl Fn(usize) -> u8) -> Vec<u8> {
    let [wide, high] = a.size();
    let all = 2 * r as u32 + 1;
    let (top, end) = (a.lo[1].saturating_sub(r), (a.hi[1] + r).min(side));
    let mut rows = Vec::with_capacity((end - top) * wide);
    for y in top..end {
        let spot = |x: usize| u32::from(at(y * side + x.min(side - 1)));
        let left = |x: usize| spot(x.saturating_sub(r));
        let mut sum: u32 = (0..=2 * r).map(|k| spot((a.lo[0] + k).saturating_sub(r))).sum();
        for x in a.lo[0]..a.hi[0] {
            rows.push((sum / all) as u8);
            sum = sum + spot(x + 1 + r) - left(x);
        }
    }
    let row = |y: usize| &rows[(y.min(side - 1) - top) * wide..][..wide];
    let mut sums = vec![0u32; wide];
    for k in 0..=2 * r {
        sums.iter_mut().zip(row((a.lo[1] + k).saturating_sub(r))).for_each(|(s, v)| *s += u32::from(*v));
    }
    let mut out = Vec::with_capacity(wide * high);
    for y in a.lo[1]..a.hi[1] {
        out.extend(sums.iter().map(|s| (s / all) as u8));
        if y + 1 < a.hi[1] {
            let (new, old) = (row(y + 1 + r), row(y.saturating_sub(r)));
            sums.iter_mut().zip(new.iter().zip(old)).for_each(|(s, (n, o))| *s = *s + u32::from(*n) - u32::from(*o));
        }
    }
    out
}
