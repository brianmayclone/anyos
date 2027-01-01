//! Spiders: a furry body on eight legs, large eyes that shine, and all that
//! shows their mood: legs held up, red eyes, a headband, hearts.

use super::beasts::Life;
use super::flesh::Stand;
use super::movers::Movers;
use crate::block;
use crate::life::Creature;
use crate::math::*;
use crate::textures::{DARK, HAIR, RED, STRAW, WOOL};

/// Where the legs point to, the front ones first.
const FAN: [f32; 4] = [-1.0, -0.36, 0.3, 0.95];
/// A heart in dots, its rows from the top.
const HEART: [u8; 5] = [0b01010, 0b11111, 0b11111, 0b01110, 0b00100];

impl Movers {
    pub(super) fn spider(&mut self, c: &Creature, on: &Stand, a: &Life) {
        let n = &c.nature;
        let still = c.is_down();
        // On its back it draws the legs in.
        let curl = if still { (c.down * 1.4).min(1.0) } else { n.turned };
        let rears = if n.rears && !still { 0.8 + sin_cos(a.clock * 9.0).0 * 0.08 } else { 0.0 };
        let pale = n.soft > 0.0 && !still;
        let (coat, dark, knees) = if pale { (WOOL, block::SANDSTONE, WOOL) } else { (HAIR, DARK, STRAW) };
        let nose = rears * 0.13;
        let k = a.breath;
        self.tube(on, &[
            ([0.0, 0.27, 0.46], 0.05, 0.05),
            ([0.0, 0.29, 0.4], 0.14, 0.13),
            ([0.0, 0.3, 0.26], 0.205 * k, 0.185 * k),
            ([0.0, 0.28, 0.12], 0.165 * k, 0.15 * k),
            ([0.0, 0.24, 0.03], 0.07, 0.07),
        ], coat, 0.05);
        self.tube(on, &[([0.0, 0.47, 0.36], 0.05, 0.02), ([0.0, 0.485, 0.24], 0.09, 0.025), ([0.0, 0.43, 0.12], 0.05, 0.02)], dark, 0.03);
        let head = |y: f32, z: f32| [0.0, y + nose * (0.1 - z) * 2.6, z];
        self.tube(on, &[
            (head(0.23, 0.05), 0.08, 0.07),
            (head(0.24, -0.04), 0.15, 0.115),
            (head(0.245, -0.15), 0.155, 0.12),
            (head(0.235, -0.24), 0.1, 0.09),
        ], coat, 0.035);
        self.face(on, c, |at| add(at, [0.0, nose * (0.1 - at[2]) * 2.6, 0.0]));
        if n.plates == 2 {
            for (y, z, w) in [(0.44, 0.32, 0.12), (0.455, 0.2, 0.13), (0.34, -0.08, 0.11)] {
                self.bead(on, [0.0, y, z], [w, 0.055, 0.075], block::COACH);
            }
        }
        if n.tame {
            let band = |z: f32| (add(head(0.27, z), [0.0, 0.015, 0.0]), 0.166, 0.128);
            self.tube(on, &[band(-0.075), band(-0.125)], RED, 0.0);
            for side in [-1.0f32, 1.0] {
                // The ends of the knot wave behind the head.
                let wave = sin_cos(a.clock * 2.2 + side).0 * 0.012;
                self.tube(on, &[([0.02 * side, 0.41, -0.09], 0.012, 0.016), ([0.05 * side, 0.45 + wave, -0.03], 0.02, 0.009), ([0.085 * side, 0.43 + wave * 2.0, 0.03], 0.024, 0.007)], RED, 0.0);
            }
        }
        for (i, fan) in FAN.into_iter().enumerate() {
            for side in [-1.0f32, 1.0] {
                // Four legs stand while the other four go on.
                let beat = a.phase * 1.4 + ((i + (side > 0.0) as usize) % 2) as f32 * core::f32::consts::PI;
                let (swing, lift) = sin_cos(beat);
                let step = a.step * (1.0 - curl);
                let (s, co) = sin_cos(fan + swing * 0.2 * step);
                let out = |r: f32, y: f32| [side * co * r, y, s * r - 0.05];
                let lift = lift.max(0.0) * 0.1 * step;
                let up = if i == 0 { rears } else { 0.0 };
                let mix = |a: V3, b: V3, t: f32| add(scale(a, 1.0 - t), scale(b, t));
                let hip = out(0.1, 0.22 + up * 0.08);
                let knee = mix(mix(out(0.3, 0.41 + lift * 0.6), out(0.24, 0.52), up), out(0.25, 0.12), curl);
                let shin = mix(mix(out(0.46, 0.2 + lift), out(0.34, 0.72), up), out(0.17, -0.06), curl);
                let foot = mix(mix(out(0.56, 0.0065 + lift), out(0.36, 0.86), up), out(0.05, -0.08), curl);
                let between = mix(hip, knee, 0.8);
                self.tube(on, &[(hip, 0.045, 0.045), (between, 0.043, 0.043), (knee, 0.04, 0.04)], dark, 0.012);
                self.tube(on, &[(between, 0.047, 0.047), (mix(knee, shin, 0.18), 0.042, 0.042)], knees, 0.012);
                self.tube(on, &[(knee, 0.038, 0.038), (shin, 0.031, 0.031), (foot, 0.014, 0.014)], dark, 0.012);
            }
        }
        if n.joy > 0.0 && !still {
            self.hearts(c, a.clock);
        }
    }

    /// Two large eyes, small ones above them, and fangs below.
    fn face(&mut self, on: &Stand, c: &Creature, place: impl Fn(V3) -> V3) {
        let angry = c.nature.angry && !c.is_down();
        for side in [-1.0f32, 1.0] {
            let at = |x: f32, y: f32, z: f32| place([x * side, y, z]);
            self.bead(on, at(0.07, 0.275, -0.235), [0.064, 0.064, 0.04], if angry { DARK } else { STRAW });
            self.bead(on, at(0.071, 0.276, -0.252), [0.053, 0.053, 0.036], if angry { RED } else { DARK });
            if angry {
                self.bead(on, at(0.066, 0.276, -0.28), [0.014, 0.036, 0.013], DARK);
            }
            if !c.is_down() {
                self.bead(on, at(0.053, 0.296, -0.285), [0.014, 0.014, 0.006], block::SNOW);
            }
            self.bead(on, at(0.135, 0.31, -0.2), [0.022, 0.022, 0.02], if angry { RED } else { DARK });
            self.bead(on, at(0.042, 0.355, -0.19), [0.017, 0.017, 0.016], if angry { RED } else { DARK });
            self.bead(on, at(0.043, 0.18, -0.26), [0.036, 0.055, 0.045], HAIR);
            self.tube(on, &[(at(0.043, 0.15, -0.285), 0.013, 0.013), (at(0.036, 0.095, -0.275), 0.003, 0.003)], DARK, 0.0);
            // Feelers beside the fangs.
            self.tube(on, &[(at(0.11, 0.2, -0.2), 0.024, 0.024), (at(0.135, 0.2, -0.32), 0.023, 0.023), (at(0.115, 0.07, -0.38), 0.014, 0.014)], HAIR, 0.01);
        }
    }

    fn hearts(&mut self, c: &Creature, clock: f32) {
        let to = sub(self.eye, c.pos);
        let turn = Turn::facing(normalize([to[0], 0.0, to[2] + 0.001]));
        let top = c.size().1 + 0.25;
        for i in 0..3 {
            let t = (clock * 0.45 + i as f32 / 3.0) % 1.0;
            // Large in the middle of the way, gone at its end.
            let dot_size = 0.02 * (t * 5.0).min(1.0) * ((1.0 - t) * 3.0).min(1.0);
            let sway = sin_cos(clock * 2.0 + i as f32 * 2.1).0 * 0.05 + (i as f32 - 1.0) * 0.17;
            let middle = add(c.pos, add(scale(turn.0[0], sway), [0.0, top + t * 0.7, 0.0]));
            for (row, bits) in HEART.into_iter().enumerate() {
                for x in (0..5).filter(|x| bits >> x & 1 == 1) {
                    let at = add(scale(turn.0[0], (x as f32 - 2.0) * dot_size * 2.0), [0.0, (2.0 - row as f32) * dot_size * 2.0, 0.0]);
                    self.cuboid(add(middle, at), &turn, [dot_size; 3], RED, 0.1, 0x3F);
                }
            }
        }
    }

    /// Plates of chitin over the clothes of somebody: chest, shoulders and a
    /// cap. `nod` turns the head like in `figures.rs`.
    pub(super) fn armour(&mut self, on: &Stand, nod: f32) {
        let plate = block::COACH;
        let (s, c) = sin_cos(nod);
        let head = |x: f32, y: f32, z: f32| [x, 1.46 + y * c - z * s, y * s + z * c];
        for (y, wide, deep) in [(0.92, 0.2, 0.145), (1.04, 0.208, 0.15), (1.16, 0.218, 0.155), (1.28, 0.222, 0.155)] {
            self.tube(on, &[([0.0, y - 0.055, 0.0], wide + 0.014, deep + 0.014), ([0.0, y + 0.045, 0.0], wide - 0.004, deep - 0.002)], plate, 0.0);
        }
        self.tube(on, &[([0.0, 0.86, 0.0], 0.206, 0.15), ([0.0, 0.89, 0.0], 0.206, 0.15)], STRAW, 0.0);
        for side in [-1.0f32, 1.0] {
            self.bead(on, [0.275 * side, 1.345, 0.0], [0.1, 0.065, 0.12], plate);
            self.bead(on, [0.295 * side, 1.27, 0.0], [0.085, 0.055, 0.105], plate);
        }
        self.tube(on, &[(head(0.0, 0.24, 0.012), 0.165, 0.18), (head(0.0, 0.33, 0.014), 0.14, 0.155), (head(0.0, 0.395, 0.014), 0.05, 0.055)], plate, 0.0);
    }
}
