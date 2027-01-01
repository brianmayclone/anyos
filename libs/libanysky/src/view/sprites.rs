//! Corners of flat pictures: smoke, light, rain, signs.

use alloc::vec::Vec;

use super::letters::DOT;
use crate::math::*;

/// To the right and up, as the camera sees it.
pub type Face = (V3, V3);

#[derive(Default)]
pub struct Sprites(pub Vec<f32>);

impl Sprites {
    pub fn count(&self) -> i32 {
        (self.0.len() / 9) as i32
    }
    pub fn card(&mut self, (right, up): Face, p: V3, size: [f32; 2], uv: [f32; 4], c: [f32; 4]) {
        let (r, u) = (scale(right, size[0] / 2.0), scale(up, size[1] / 2.0));
        let q = [(sub(sub(p, r), u), uv[0], uv[3]), (sub(add(p, r), u), uv[2], uv[3]), (add(add(p, r), u), uv[2], uv[1]), (add(sub(p, r), u), uv[0], uv[1])];
        for i in [0, 1, 2, 0, 2, 3] {
            let (p, a, b) = q[i];
            self.0.extend_from_slice(&[p[0], p[1], p[2], a, b, c[0], c[1], c[2], c[3]]);
        }
    }
    pub fn dot(&mut self, face: Face, p: V3, size: f32, c: [f32; 4]) {
        self.card(face, p, [size; 2], DOT, c);
    }
    /// The soft shadow below something small, turned like it.
    pub fn below(&mut self, p: V3, turn: f32, size: [f32; 2], dark: f32) {
        let (c, s) = (cos(turn), sin(turn));
        self.card(([c, 0.0, -s], [-s, 0.0, -c]), [p[0], p[1] + 0.02, p[2]], size, DOT, [0.0, 0.01, 0.01, dark]);
    }
    /// The same below somebody, on whatever they stand.
    pub fn shadow(&mut self, p: V3, size: f32) {
        self.card(([1.0, 0.0, 0.0], [0.0, 0.0, -1.0]), [p[0], p[1] + 0.006, p[2]], [size; 2], DOT, [0.0, 0.01, 0.01, 0.6]);
    }
    /// One of the signs, always the same for the same number.
    pub fn sign(&mut self, face: Face, p: V3, size: f32, which: u32, c: [f32; 4]) {
        let (x, y) = ((which % 16) as f32 / 16.0, (which / 16 % 16) as f32 / 16.0);
        self.card(face, p, [size; 2], [x, y, x + 0.0547, y + 0.0547], c);
    }
    /// One ragged puff, turned by chance.
    pub fn puff(&mut self, (right, up): Face, p: V3, size: f32, h: u32, c: [f32; 4]) {
        let (x, y) = ((h % 2) as f32 * 0.5, (h / 2 % 2) as f32 * 0.5);
        let a = (unit(hash(h)) - 0.5) * 1.3;
        let (co, si) = (cos(a), sin(a));
        let face = (add(scale(right, co), scale(up, si)), sub(scale(up, co), scale(right, si)));
        self.card(face, p, [size; 2], [x + 0.004, y + 0.004, x + 0.496, y + 0.496], c);
    }
    /// A plume that needs no memory: every puff follows from the time.
    pub fn puffs(&mut self, face: Face, from: V3, t: f32, dark: bool, size: f32, light: V3) {
        const COUNT: usize = 11;
        let tone = if dark { 0.42 } else { 1.0 };
        for i in 0..COUNT {
            let run = t * 0.24 + i as f32 / COUNT as f32;
            let age = fract(run);
            let h = hash(floor(run) as i32 as u32 ^ (i as u32) << 20 ^ (from[0] * 8.0) as u32);
            let (a, b) = (unit(h) - 0.5, unit(hash(h)) - 0.5);
            let p = [from[0] + (age * age * 1.7 + a * age * 0.5) * size, from[1] + (age * 2.2 - age * age * 0.7) * size, from[2] + (age * age * 0.7 + b * age * 0.5) * size];
            let fade = (1.0 - age) * smooth(0.0, 0.06, age);
            let c = scale(light, tone);
            self.puff(face, p, (0.20 + 1.35 * age) * size, h, [c[0], c[1], c[2], fade * if dark { 0.72 } else { 0.62 }]);
        }
    }
    /// Banks of cloud that drift past the edge of the island.
    pub fn banks(&mut self, face: Face, eye: V3, mid: f32, t: f32, light: V3) {
        for i in 0..42u32 {
            let h = hash(i * 77 + 5);
            let a = unit(h) * TAU + t * (0.004 + unit(hash(h ^ 3)) * 0.004);
            let r = 21.0 + unit(hash(h ^ 1)) * 17.0;
            let p = [mid + cos(a) * r, -9.0 - unit(hash(h ^ 2)) * 9.0, mid + sin(a) * r];
            // None right before the eye.
            let clear = smooth(16.0, 34.0, length(sub(p, eye)));
            self.puff(face, p, 9.0 + unit(hash(h ^ 4)) * 9.0, h, [light[0], light[1], light[2], 0.5 * clear]);
        }
    }
    /// Stars above and all around, always the same ones.
    pub fn stars(&mut self, face: Face, eye: V3, much: f32) {
        for i in 0..420u32 {
            let h = hash(i * 41 + 3);
            let (up, a) = (unit(h) * 1.25 - 0.25, unit(hash(h ^ 1)) * TAU);
            let flat = sqrt((1.0 - up * up).max(0.0));
            let far = 330.0;
            let p = add(eye, [cos(a) * flat * far, up * far, sin(a) * flat * far]);
            let k = unit(hash(h ^ 2));
            let c = [0.85 + 0.15 * k, 0.92, 1.0 - 0.2 * k];
            self.dot(face, p, 0.7 + k * k * 1.7, [c[0], c[1], c[2], much * (0.35 + 0.65 * k)]);
        }
    }
    /// Seeded drifts of petals, copper leaves or snow, stable across frames.
    pub fn drift(&mut self, face: Face, at: V3, far: f32, t: f32, season: usize, rain: f32) {
        let (count, speed, size, color) = match season {
            0 => (45, 0.10, 0.005, [1.0, 0.77, 0.81, 0.78]),
            2 => (85, 0.13, 0.008, [1.0, 0.50, 0.12, 0.9]),
            3 => (160 + (rain * 300.0) as u32, 0.065, 0.006, [0.91, 0.96, 1.0, 0.85]),
            _ => return,
        };
        for i in 0..count {
            let h = hash(i * 73 + 11);
            let time = t * speed * (0.85 + 0.4 * unit(h)) + unit(hash(h ^ 5));
            let a = hash(h ^ floor(time) as u32);
            let drift = t * 1.4 + unit(a) * 6.28;
            let p = [at[0] + far * (unit(a) - 0.5 + 0.04 * sin(drift)),
                     far * 0.48 * (1.0 - fract(time)),
                     at[2] + far * (unit(hash(a)) - 0.5 + 0.04 * cos(drift))];
            let r = size * far;
            self.card(face, p, [r, if season == 3 { r } else { r * (0.55 + 0.3 * cos(drift)) }], DOT, color);
        }
    }

    /// Streaks around the place the camera looks at.
    pub fn rain(&mut self, (right, _): Face, eye: V3, at: V3, far: f32, t: f32, much: f32) {
        let wide = far * 0.75;
        for i in 0..(620.0 * much) as u32 {
            let h = hash(i * 31 + 9);
            let fall = fract(unit(h) + t * (0.85 + unit(hash(h ^ 1)) * 0.35));
            let turn = hash(h ^ floor(unit(h) + t) as i32 as u32);
            let p = [at[0] + (unit(turn) * 2.0 - 1.0) * wide, (1.0 - fall) * wide * 0.8, at[2] + (unit(hash(turn)) * 2.0 - 1.0) * wide];
            if length(sub(p, eye)) < far * 0.45 {
                continue;
            }
            self.card((right, [0.10, 1.0, 0.04]), p, [far * 0.0016, far * 0.055], DOT, [0.62, 0.74, 0.72, 0.30]);
        }
    }
    /// Signs that fall with the rain, in columns, brightest below.
    pub fn runes(&mut self, face: Face, eye: V3, at: V3, far: f32, t: f32, much: f32) {
        let (wide, size) = (far * 0.8, far * 0.0095);
        for i in 0..(46.0 * much) as u32 {
            let h = hash(i * 53 + 11);
            let run = unit(h) + t * (0.06 + unit(hash(h ^ 1)) * 0.06);
            let turn = hash(h ^ floor(run) as i32 as u32);
            let y = (1.0 - fract(run)) * wide * 0.9 - 2.0;
            let (x, z) = (at[0] + (unit(turn) * 2.0 - 1.0) * wide, at[2] + (unit(hash(turn)) * 2.0 - 1.0) * wide);
            if length(sub([x, y, z], eye)) < far * 0.7 {
                continue;
            }
            for k in 0..14u32 {
                let p = [x, y + k as f32 * size * 1.2, z];
                self.sign(face, p, size, turn ^ (k * 19), [0.20, 0.95, 0.45, 0.42 * (1.0 - k as f32 / 14.0) * much]);
            }
        }
    }
}
