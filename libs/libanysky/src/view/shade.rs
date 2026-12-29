//! Shadows on the ground, painted by the processor into one picture for the
//! whole island. So they look the same on every graphics card and cost
//! nothing while nobody builds.

use alloc::vec;
use alloc::vec::Vec;

use super::shape::{Shape, FLOATS};
use crate::math::V3;
use crate::rules::island::SIDE;

pub const PIXELS: usize = 1024;
const PER: f32 = PIXELS as f32 / SIDE as f32;

pub struct Shade {
    cast: Vec<u8>,
    near: Vec<u8>,
}

impl Shade {
    pub fn new() -> Self {
        Shade { cast: vec![255; PIXELS * PIXELS], near: vec![255; PIXELS * PIXELS] }
    }

    /// The shadow of a shape at this place with these turns of its corners.
    pub fn cast(&mut self, shape: &Shape, at: [f32; 2], [c, s]: [f32; 2], sun: V3) {
        let (kx, kz) = (sun[0] / sun[1], sun[2] / sun[1]);
        let flat = |v: &[f32]| {
            let (x, z) = (v[0] * c - v[2] * s + at[0], v[0] * s + v[2] * c + at[1]);
            [(x - v[1] * kx) * PER, (z - v[1] * kz) * PER]
        };
        for t in shape.v.chunks_exact(3 * FLOATS) {
            self.fill([flat(&t[..3]), flat(&t[FLOATS..]), flat(&t[2 * FLOATS..])]);
        }
    }

    fn fill(&mut self, p: [[f32; 2]; 3]) {
        let edge = |a: [f32; 2], b: [f32; 2], q: [f32; 2]| (b[0] - a[0]) * (q[1] - a[1]) - (b[1] - a[1]) * (q[0] - a[0]);
        let area = edge(p[0], p[1], p[2]);
        // Both sides throw a shadow, one is enough.
        if area <= 0.02 {
            return;
        }
        let limit = |v: f32| (v.max(0.0) as usize).min(PIXELS - 1);
        let lo = |k: usize| p[0][k].min(p[1][k]).min(p[2][k]);
        let hi = |k: usize| p[0][k].max(p[1][k]).max(p[2][k]);
        for y in limit(lo(1))..=limit(hi(1)) {
            for x in limit(lo(0))..=limit(hi(0)) {
                let q = [x as f32 + 0.5, y as f32 + 0.5];
                if (0..3).all(|i| edge(p[i], p[(i + 1) % 3], q) >= -0.5) {
                    self.cast[y * PIXELS + x] = 40;
                }
            }
        }
    }

    /// The ground below and close to a building gets less light of the sky.
    pub fn stand(&mut self, [x, y]: [i32; 2], [w, h]: [i32; 2]) {
        let per = PER as i32;
        for y in (y * per).max(0)..((y + h) * per).min(PIXELS as i32) {
            let row = y as usize * PIXELS;
            self.near[row + (x * per).max(0) as usize..row + ((x + w) * per).min(PIXELS as i32) as usize].fill(95);
        }
    }

    /// Soft edges, then as a texture.
    pub fn finish(mut self) -> Vec<u8> {
        blur(&mut self.cast, 1);
        blur(&mut self.near, 6);
        let mut out = Vec::with_capacity(PIXELS * PIXELS * 4);
        for (a, b) in self.cast.iter().zip(&self.near) {
            out.extend_from_slice(&[*a, *b, 255, 255]);
        }
        out
    }
}

impl Default for Shade {
    fn default() -> Self {
        Self::new()
    }
}

fn blur(p: &mut [u8], r: usize) {
    let mut line = vec![0u8; PIXELS];
    for turn in 0..2 {
        for i in 0..PIXELS {
            let at = |k: usize| if turn == 0 { i * PIXELS + k } else { k * PIXELS + i };
            for (k, v) in line.iter_mut().enumerate() {
                *v = p[at(k)];
            }
            let mut sum: u32 = line[..r].iter().map(|v| u32::from(*v)).sum::<u32>() + u32::from(line[0]) * (r as u32 + 1);
            for k in 0..PIXELS {
                sum += u32::from(line[(k + r).min(PIXELS - 1)]);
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
