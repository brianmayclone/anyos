//! Those who live in caves: bats with their leather wings, a white olm and
//! fish without eyes.

use super::beasts::Life;
use super::flesh::Stand;
use super::movers::Movers;
use crate::block;
use crate::life::{Creature, Species};
use crate::math::*;
use crate::textures::{DARK, FUR, HAIR, RED, SKIN, WOOL};

impl Movers {
    pub(super) fn dweller(&mut self, c: &Creature, on: &Stand, a: &Life) {
        match c.species {
            Species::Bat if c.roosts() => self.roosting(on, a),
            Species::Bat => self.bat(c, on, a),
            Species::Olm => self.olm(on, a),
            _ => self.blindfish(on, a),
        }
    }

    /// Head down, wrapped in its wings.
    fn roosting(&mut self, on: &Stand, a: &Life) {
        let sway = sin_cos(a.clock * 0.7).0 * 0.008;
        self.tube(on, &[([0.0, 0.3, 0.0], 0.012, 0.012), ([0.0, 0.26, 0.0], 0.034, 0.034), ([sway * 0.5, 0.18, 0.0], 0.055 * a.breath, 0.05 * a.breath), ([sway, 0.1, 0.0], 0.045, 0.042), ([sway, 0.06, 0.0], 0.02, 0.02)], DARK, 0.0);
        self.bead(on, [sway, 0.045, -0.012], [0.032, 0.03, 0.036], HAIR);
        for side in [-1.0f32, 1.0] {
            self.bead(on, [sway + 0.024 * side, 0.01, 0.0], [0.011, 0.024, 0.008], SKIN);
        }
    }

    fn bat(&mut self, c: &Creature, on: &Stand, a: &Life) {
        let y = 0.16;
        self.tube(on, &[([0.0, y, 0.12], 0.015, 0.015), ([0.0, y, 0.07], 0.04, 0.04), ([0.0, y + 0.005, 0.0], 0.05, 0.048), ([0.0, y + 0.01, -0.06], 0.036, 0.034)], HAIR, 0.02);
        self.bead(on, [0.0, y + 0.025, -0.1], [0.034, 0.034, 0.04], HAIR);
        self.bead(on, [0.0, y + 0.015, -0.14], [0.014, 0.012, 0.016], SKIN);
        for side in [-1.0f32, 1.0] {
            self.bead(on, [0.023 * side, y + 0.066, -0.09], [0.012, 0.028, 0.009], SKIN);
            // The wing beats, and its outer half follows a little later.
            let beat = if c.is_down() { 1.0 } else { a.clock * 26.0 };
            // Never steeper than what a tube can follow sideways.
            let (first, second) = (sin_cos(beat).0 * 0.52 + 0.05, sin_cos(beat - 0.9).0 * 0.6);
            let (s1, c1) = sin_cos(first);
            let (s2, c2) = sin_cos(second);
            let elbow = [side * (0.03 + 0.15 * c1), y + 0.02 + 0.15 * s1, 0.01];
            let on_way = |t: f32| [elbow[0] + side * 0.2 * c2 * t, elbow[1] + 0.2 * s2 * t, 0.01 + 0.03 * t];
            // Skin between the bones.
            self.tube(on, &[([side * 0.02, y + 0.02, 0.0], 0.06, 0.007), (elbow, 0.09, 0.006), (on_way(0.55), 0.066, 0.005), (on_way(1.0), 0.012, 0.004)], DARK, 0.0);
            self.bead(on, elbow, [0.01, 0.01, 0.02], HAIR);
        }
    }

    fn olm(&mut self, on: &Stand, a: &Life) {
        let wave = |z: f32| sin_cos(a.clock * 3.0 - z * 9.0).0 * 0.05 * (z + 0.24).max(0.0) * 2.0;
        let ring = |z: f32, w: f32, h: f32| ([wave(z), 0.08, z], w, h);
        self.tube(on, &[ring(-0.24, 0.01, 0.008), ring(-0.21, 0.028, 0.018), ring(-0.14, 0.034, 0.025), ring(-0.09, 0.026, 0.024), ring(0.05, 0.03, 0.028), ring(0.16, 0.025, 0.026), ring(0.27, 0.014, 0.032), ring(0.36, 0.004, 0.012)], SKIN, 0.0);
        for side in [-1.0f32, 1.0] {
            // Red gills, and legs that hardly carry it.
            for k in 0..3 {
                self.bead(on, [side * 0.044, 0.095 + k as f32 * 0.008, -0.1 + k as f32 * 0.012], [0.018, 0.007, 0.006], RED);
            }
            for z in [-0.05, 0.13] {
                let step = sin_cos(a.clock * 3.0 + z * 20.0 + side).0 * 0.012;
                self.tube(on, &[([side * 0.02 + wave(z), 0.07, z], 0.008, 0.008), ([side * 0.055 + wave(z), 0.045, z + step], 0.006, 0.006), ([side * 0.06 + wave(z), 0.02, z + step - 0.02], 0.007, 0.004)], SKIN, 0.0);
            }
        }
    }

    fn blindfish(&mut self, on: &Stand, a: &Life) {
        let wave = |z: f32| sin_cos(a.clock * 7.0 - z * 11.0).0 * 0.045 * (z + 0.12).max(0.0) * 2.4;
        let ring = |z: f32, w: f32, h: f32| ([wave(z), 0.1, z], w, h);
        self.tube(on, &[ring(-0.16, 0.012, 0.012), ring(-0.12, 0.03, 0.036), ring(-0.04, 0.037, 0.055), ring(0.05, 0.026, 0.042), ring(0.12, 0.01, 0.017), ring(0.14, 0.005, 0.017), ring(0.2, 0.003, 0.055)], WOOL, 0.0);
        self.tube(on, &[([wave(-0.05), 0.15, -0.05], 0.003, 0.01), ([wave(0.0), 0.165, 0.0], 0.004, 0.022), ([wave(0.05), 0.145, 0.06], 0.003, 0.008)], FUR, 0.0);
        for side in [-1.0f32, 1.0] {
            let beat = sin_cos(a.clock * 5.0 + side).0 * 0.012;
            self.tube(on, &[([side * 0.034, 0.085, -0.07], 0.006, 0.004), ([side * 0.06, 0.07 + beat, -0.045], 0.02, 0.003), ([side * 0.075, 0.062 + beat, -0.02], 0.008, 0.003)], block::SANDSTONE, 0.0);
        }
    }
}
