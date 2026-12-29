//! Shadows, painted by the processor into one picture for the whole island as
//! the sun sees it. So they look the same on every graphics card and cost
//! nothing while nobody builds.

use alloc::vec;
use alloc::vec::Vec;

use super::shape::{Shape, FLOATS};
use crate::math::V3;
use crate::rules::island::SIDE;

/// Heights up to this are kept.
const HIGHEST: f32 = 16.0;

pub struct Shade {
    pub side: usize,
    per: f32,
    simple: bool,
    /// For each spot of the ground, seen along the light: height of the highest thing.
    tall: Vec<f32>,
    near: Vec<u8>,
}

impl Shade {
    /// `simple` keeps only light and shadow of the ground itself.
    pub fn new(simple: bool) -> Self {
        let side = if simple { 1024 } else { 2048 };
        Shade { side, per: side as f32 / SIDE as f32, simple, tall: vec![0.0; side * side], near: vec![255; side * side] }
    }

    /// The shadow of a shape at this place with these turns of its corners.
    pub fn cast(&mut self, shape: &Shape, at: [f32; 2], [c, s]: [f32; 2], sun: V3) {
        let (kx, kz) = (sun[0] / sun[1], sun[2] / sun[1]);
        let flat = |v: &[f32]| {
            let (x, z) = (v[0] * c - v[2] * s + at[0], v[0] * s + v[2] * c + at[1]);
            [(x - v[1] * kx) * self.per, (z - v[1] * kz) * self.per, v[1]]
        };
        for t in shape.v.chunks_exact(3 * FLOATS).filter(|t| t[9] < 3.0 && t[1].max(t[FLOATS + 1]).max(t[2 * FLOATS + 1]) > 0.03) {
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

    /// Light and shadow of the ground in one grey, for `SWIFT_FS`. Its first
    /// corner lies in the sky and is white.
    pub fn grey(&self) -> Vec<u8> {
        let (mut cast, mut near) = (self.tall.iter().map(|h| if *h > 0.0 { 105 } else { 255 }).collect::<Vec<u8>>(), self.near.clone());
        blur(&mut cast, self.side, 1);
        blur(&mut near, self.side, self.side / 170);
        cast.iter().zip(&near).flat_map(|(a, b)| { let v = (u16::from(*a) * u16::from(*b) / 255) as u8; [v, v, v, 255] }).collect()
    }

    /// As a texture. Red and green hold the height, blue the light of the sky.
    /// The simple one holds light of the sun in red, of the sky in green.
    pub fn finish(mut self) -> Vec<u8> {
        blur(&mut self.near, self.side, self.side / 170);
        let mut out = Vec::with_capacity(self.side * self.side * 4);
        if self.simple {
            let mut cast: Vec<u8> = self.tall.iter().map(|h| if *h > 0.0 { 40 } else { 255 }).collect();
            blur(&mut cast, self.side, 1);
            for (a, b) in cast.iter().zip(&self.near) {
                out.extend_from_slice(&[*a, *b, 255, 255]);
            }
            return out;
        }
        for (h, b) in self.tall.iter().zip(&self.near) {
            let v = h.clamp(0.0, HIGHEST - 0.1) / HIGHEST * 255.0;
            out.extend_from_slice(&[v as u8, ((v - v as u8 as f32) * 255.0) as u8, *b, 255]);
        }
        out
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
    let mut line = vec![0u8; side];
    for turn in 0..2 {
        for i in 0..side {
            let at = |k: usize| if turn == 0 { i * side + k } else { k * side + i };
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
}
