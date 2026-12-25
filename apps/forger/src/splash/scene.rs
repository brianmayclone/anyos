//! The still part of the start picture and the way of its sparks. Knows
//! nothing about windows, so tests can look at it.

use alloc::vec::Vec;

use crate::math::{floor, sin_cos};

pub const SPARKS: usize = 46;

/// A number from 0 to 1 that always belongs to the same place.
fn random(a: i32, b: i32) -> f32 {
    let mut h = (a as u32).wrapping_mul(0x9E37_79B1) ^ (b as u32).wrapping_mul(0x85EB_CA6B);
    h = (h ^ h >> 15).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ h >> 12).wrapping_mul(0x297A_2D39);
    ((h ^ h >> 15) & 0xFFFF) as f32 / 65535.0
}

fn mix(a: [f32; 3], b: [f32; 3], k: f32) -> [f32; 3] {
    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * k)
}

/// Smooth noise along a line, from 0 to 1.
fn wave(at: f32, seed: i32) -> f32 {
    let cell = floor(at);
    let k = at - cell as f32;
    let k = k * k * (3.0 - 2.0 * k);
    random(cell, seed) * (1.0 - k) + random(cell + 1, seed) * k
}

/// A mountain chain. All lengths are parts of the height of the picture.
struct Chain {
    /// Lowest and highest line above the lower edge.
    low: f32,
    high: f32,
    /// How wide a mountain is.
    wide: f32,
    /// How much of the glowing haze lies in front of it.
    haze: f32,
    /// Height of its trees.
    trees: f32,
    color: [f32; 3],
}

const CHAINS: [Chain; 4] = [
    Chain { low: 0.24, high: 0.60, wide: 0.42, haze: 0.62, trees: 0.0, color: [74.0, 52.0, 62.0] },
    Chain { low: 0.17, high: 0.42, wide: 0.34, haze: 0.38, trees: 0.0, color: [54.0, 38.0, 48.0] },
    Chain { low: 0.10, high: 0.26, wide: 0.46, haze: 0.16, trees: 0.034, color: [30.0, 24.0, 32.0] },
    Chain { low: 0.00, high: 0.15, wide: 0.62, haze: 0.03, trees: 0.085, color: [12.0, 11.0, 16.0] },
];

impl Chain {
    /// Height of the ground at a place along the picture.
    fn ground(&self, x: f32, seed: i32) -> f32 {
        let at = x / self.wide + 31.0;
        // Folding the noise makes crests instead of round hills.
        let crest = 1.0 - (wave(at, seed) * 2.0 - 1.0).abs();
        let rough = if self.trees > 0.0 { 0.4 } else { 1.0 };
        let fine = (wave(at * 3.7, seed + 1) - 0.5) * 0.36 + (wave(at * 9.1, seed + 2) - 0.5) * 0.15 * rough + (wave(at * 23.0, seed + 3) - 0.5) * 0.06 * rough;
        // The valley in the middle lets the light through.
        let valley = 1.0 - 0.55 / (1.0 + x * x * 14.0);
        self.low + (self.high - self.low) * ((crest + fine) * valley).max(0.0)
    }

    /// Height of the outline: the ground and the firs on it.
    fn outline(&self, x: f32, seed: i32) -> f32 {
        let ground = self.ground(x, seed);
        if self.trees == 0.0 {
            return ground;
        }
        let gap = self.trees * 0.36;
        let here = floor(x / gap);
        (here - 2..=here + 2).fold(ground, |top, i| {
            let middle = (i as f32 + random(i, seed + 5)) * gap;
            let tall = self.trees * (0.35 + 0.65 * random(i, seed + 6));
            if random(i, seed + 7) < 0.25 {
                return top;
            }
            // Branches: a cone whose edge goes in and out on the way up.
            let side = (x - middle).abs() / (tall * 0.23);
            if side > 1.0 {
                return top;
            }
            let up = 1.0 - side;
            let branch = up * 6.0 - floor(up * 6.0) as f32;
            top.max(self.ground(middle, seed) + tall * (up + (branch - 0.5) * 0.10).clamp(0.0, 1.0))
        })
    }
}

/// The whole picture as opaque ARGB.
pub fn paint(w: usize, h: usize) -> Vec<u32> {
    let (wide, high) = (w.max(1) as f32, h.max(1) as f32);
    let mut out = Vec::with_capacity(w * h);
    let outlines: [Vec<f32>; CHAINS.len()] =
        core::array::from_fn(|i| (0..w).map(|x| CHAINS[i].outline((x as f32 + 0.5 - wide / 2.0) / high, i as i32 * 16)).collect());
    for y in 0..h {
        let v = y as f32 / high;
        let up = 1.0 - (y as f32 + 0.5) / high;
        for x in 0..w {
            let u = (x as f32 + 0.5) / wide - 0.5;
            // The light of the forge comes out of the valley.
            let away = u * u * 3.4 + (v - 0.80) * (v - 0.80) * 6.0;
            let glow = 1.0 / (1.0 + away * 7.0);
            let warm = mix([196.0, 72.0, 34.0], [255.0, 176.0, 82.0], glow * glow);
            let mut color = mix(mix([15.0, 19.0, 34.0], [70.0, 42.0, 50.0], v * 1.1), warm, glow * glow * 0.96);
            let star = random(x as i32 / 2, y as i32 / 2);
            if v < 0.5 && star > 0.9992 {
                color = mix(color, [214.0, 220.0, 236.0], 0.75 * (1.0 - v * 2.0));
            }
            for (chain, outline) in CHAINS.iter().zip(&outlines) {
                let depth = (outline[x] - up) * high;
                if depth <= 0.0 {
                    continue;
                }
                // Haze gathers at the foot of every chain.
                let foot = (depth / high * 3.2).min(1.0);
                let mut rock = mix(chain.color, warm, (chain.haze * (0.45 + 0.75 * foot) * (0.25 + glow)).min(1.0));
                // The outline catches the light from behind.
                let rim = (1.0 - depth / (high * 0.010)).max(0.0);
                rock = mix(rock, [255.0, 186.0, 104.0], rim * glow * (0.55 - chain.trees * 3.0));
                color = mix(color, rock, depth.min(1.0));
            }
            // Darker towards the corners, and a little noise against bands.
            let shade = 1.0 - (u * u + (v - 0.5) * (v - 0.5)) * 0.85;
            let noise = random(x as i32, y as i32 + 5000) * 1.6 - 0.3;
            let byte = |c: f32| (c * shade + noise).clamp(0.0, 255.0) as u32;
            out.push(0xFF00_0000 | byte(color[0]) << 16 | byte(color[1]) << 8 | byte(color[2]));
        }
    }
    out
}

pub struct Spark {
    /// Place as parts of the picture.
    pub x: f32,
    pub y: f32,
    pub size: i32,
    pub color: u32,
    /// From 0 to 1, sparks cool down on their way up.
    pub light: f32,
}

pub fn spark(i: usize, seconds: f32) -> Spark {
    let r = |k: i32| random(i as i32 + 1, k);
    let life = 2.6 + r(1) * 3.4;
    let age = seconds / life + r(2);
    let turn = floor(age);
    let age = age - turn as f32;
    // Every turn starts somewhere else.
    let start = random(i as i32 + 1, 40 + turn);
    let (sway, _) = sin_cos(age * (4.0 + r(3) * 5.0) + r(4) * 6.28);
    let hot = [255.0, 214.0, 120.0];
    let c = mix(hot, [226.0, 74.0, 24.0], age).map(|c| c as u32);
    Spark {
        x: 0.5 + (start - 0.5) * 0.9 + sway * 0.018 + (start - 0.5) * age * 0.25,
        y: 0.98 - age * (0.45 + r(5) * 0.45),
        size: 2 + (r(6) * 2.6) as i32,
        color: c[0] << 16 | c[1] << 8 | c[2],
        light: (age * 8.0).min(1.0) * (1.0 - age) * (0.55 + 0.45 * r(7)),
    }
}
