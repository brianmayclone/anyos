//! Game and what it leaves behind: slim deer, bristly boars, and prints in
//! soft ground that tell where they went.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use super::beasts::{Life, Neck};
use super::flesh::Stand;
use super::movers::Movers;
use crate::block;
use crate::life::{Creature, Species};
use crate::math::*;
use crate::textures::{DARK, FUR, HAIR, HUSK, METAL, WOOL};
use crate::world::World;

impl Movers {
    pub(super) fn deer(&mut self, c: &Creature, on: &mut Stand, a: &Life) {
        // It flees in long leaps.
        let leap = if c.farm.alert && a.step > 0.5 { sin_cos(a.phase * 0.5).0.max(0.0) * 0.24 } else { 0.0 };
        on.pos[1] += if a.lies { -0.55 * on.size } else { leap };
        let k = a.breath;
        self.tube(on, &[
            ([0.0, 1.03, 0.6], 0.06, 0.08),
            ([0.0, 1.0, 0.53], 0.15, 0.17),
            ([0.0, 0.99, 0.36], 0.19, 0.21),
            ([0.0, 0.96, 0.08], 0.175 * k, 0.19 * k),
            ([0.0, 0.96, -0.2], 0.185 * k, 0.225 * k),
            ([0.0, 1.0, -0.4], 0.155, 0.21),
            ([0.0, 1.04, -0.53], 0.09, 0.13),
        ], HAIR, 0.0);
        // A pale belly, and the white below the tail that shows in flight.
        self.tube(on, &[([0.0, 0.83, 0.32], 0.07, 0.04), ([0.0, 0.8, 0.05], 0.12 * k, 0.05), ([0.0, 0.775, -0.2], 0.11 * k, 0.05), ([0.0, 0.84, -0.4], 0.06, 0.05)], WOOL, 0.0);
        self.bead(on, [0.0, 1.02, 0.575], [0.11, 0.13, 0.05], block::SNOW);
        let up = if c.farm.alert { 0.13 } else { a.flick * 0.03 };
        self.tube(on, &[([0.0, 1.13, 0.6], 0.03, 0.025), ([0.0, 1.08 + up, 0.68], 0.038, 0.025), ([0.0, 0.99 + up * 2.0, 0.71], 0.012, 0.012)], HAIR, 0.0);
        let neck = Neck { at: [0.0, 1.08, -0.46], angle: -c.nod * 1.75 + a.chew - a.lies as u8 as f32 * 0.2, large: a.large };
        self.tube(on, &neck.rings([
            ([0.0, -0.08, 0.06], 0.11, 0.15),
            ([0.0, 0.07, -0.06], 0.085, 0.11),
            ([0.0, 0.24, -0.14], 0.066, 0.08),
            ([0.0, 0.39, -0.19], 0.06, 0.066),
        ]), HAIR, 0.0);
        // The head is held level, whatever the neck does.
        let head = Neck { at: neck.place([0.0, 0.41, -0.2]), angle: -c.nod * 0.65 + a.chew, large: a.large };
        self.tube(on, &head.rings([
            ([0.0, 0.0, 0.07], 0.045, 0.05),
            ([0.0, 0.015, 0.0], 0.074, 0.08),
            ([0.0, 0.0, -0.09], 0.062, 0.068),
            ([0.0, -0.03, -0.2], 0.04, 0.043),
            ([0.0, -0.042, -0.27], 0.031, 0.031),
        ]), HAIR, 0.0);
        self.bead(on, head.place([0.0, -0.034, -0.283]), [0.022, 0.018, 0.014], DARK);
        self.bead(on, head.place([0.0, -0.064, -0.235]), [0.024, 0.014, 0.04], WOOL);
        for side in [-1.0f32, 1.0] {
            // Ears stand up and turn forward when it listens.
            let turn = if c.farm.alert { -0.035 } else { 0.03 + a.flick * 0.04 * side.max(0.0) };
            self.tube(on, &head.rings([([0.05 * side, 0.06, 0.03], 0.016, 0.014), ([0.105 * side, 0.12, 0.02 + turn], 0.036, 0.013), ([0.155 * side, 0.185, 0.02 + turn * 1.6], 0.006, 0.006)]), FUR, 0.0);
            if !c.farm.genes.female && c.farm.young <= 0.0 {
                self.antler(on, &head, side);
            }
        }
        self.eyes(on, a, &head, [0.064, 0.025, -0.055], 0.018);
        self.walk(on, a, [0.1, -0.34, 0.42], 0.86, [0.075, 0.034, 0.021], [FUR, DARK]);
    }

    /// Two tines and a tip, bent back and out.
    fn antler(&mut self, on: &Stand, head: &Neck, side: f32) {
        self.tube(on, &head.rings([
            ([0.035 * side, 0.07, -0.005], 0.016, 0.016),
            ([0.06 * side, 0.17, 0.05], 0.012, 0.012),
            ([0.12 * side, 0.29, 0.06], 0.01, 0.01),
            ([0.14 * side, 0.4, 0.0], 0.003, 0.003),
        ]), FUR, 0.0);
        self.tube(on, &head.rings([([0.055 * side, 0.15, 0.04], 0.009, 0.009), ([0.075 * side, 0.21, -0.045], 0.003, 0.003)]), FUR, 0.0);
        self.tube(on, &head.rings([([0.11 * side, 0.27, 0.06], 0.009, 0.009), ([0.15 * side, 0.34, 0.12], 0.003, 0.003)]), FUR, 0.0);
    }

    pub(super) fn boar(&mut self, c: &Creature, on: &mut Stand, a: &Life) {
        if a.lies {
            on.pos[1] -= 0.28 * on.size;
        }
        let k = a.breath;
        // High in the shoulders and narrow behind.
        self.tube(on, &[
            ([0.0, 0.6, 0.58], 0.07, 0.09),
            ([0.0, 0.59, 0.5], 0.17, 0.2),
            ([0.0, 0.58, 0.3], 0.225, 0.25),
            ([0.0, 0.58, 0.04], 0.25 * k, 0.28 * k),
            ([0.0, 0.62, -0.22], 0.255 * k, 0.32 * k),
            ([0.0, 0.62, -0.42], 0.2, 0.27),
            ([0.0, 0.59, -0.54], 0.13, 0.19),
        ], HAIR, 0.05);
        // The bristles of the back stand up in anger.
        let angry = if c.farm.alert { 0.07 } else { 0.0 };
        self.tube(on, &[([0.0, 0.83, 0.32], 0.02, 0.03), ([0.0, 0.88 + angry * 0.5, 0.05], 0.035, 0.05 + angry * 0.5), ([0.0, 0.94 + angry, -0.22], 0.04, 0.06 + angry), ([0.0, 0.88 + angry * 0.6, -0.45], 0.03, 0.05)], DARK, 0.12);
        let sway = a.flick * 0.05;
        self.tube(on, &[([0.0, 0.7, 0.6], 0.014, 0.014), ([sway, 0.58, 0.66], 0.01, 0.01), ([sway * 1.6, 0.44, 0.65], 0.022, 0.03)], DARK, 0.0);
        let neck = Neck { at: [0.0, 0.62, -0.48], angle: -0.12 - c.nod * 0.42 + a.chew, large: a.large };
        self.tube(on, &neck.rings([
            ([0.0, 0.02, 0.05], 0.14, 0.19),
            ([0.0, 0.03, -0.08], 0.135, 0.165),
            ([0.0, 0.0, -0.2], 0.1, 0.115),
            ([0.0, -0.045, -0.35], 0.06, 0.066),
            ([0.0, -0.07, -0.47], 0.048, 0.05),
        ]), HAIR, 0.03);
        self.tube(on, &neck.rings([([0.0, -0.07, -0.465], 0.054, 0.056), ([0.0, -0.073, -0.49], 0.052, 0.054)]), DARK, 0.0);
        for side in [-1.0f32, 1.0] {
            self.bead(on, neck.place([0.02 * side, -0.07, -0.493]), [0.009, 0.013, 0.006], HUSK);
            // Tusks curve up beside the snout.
            self.tube(on, &neck.rings([([0.05 * side, -0.09, -0.36], 0.013, 0.013), ([0.082 * side, -0.07, -0.385], 0.011, 0.011), ([0.09 * side, -0.01, -0.39], 0.003, 0.003)]), block::SNOW, 0.0);
            let turn = a.flick * 0.03 * side.max(0.0);
            self.tube(on, &neck.rings([([0.08 * side, 0.13, -0.06], 0.02, 0.025), ([0.12 * side, 0.21 + turn, -0.07], 0.042, 0.018), ([0.145 * side, 0.28 + turn, -0.09], 0.006, 0.006)]), HAIR, 0.0);
        }
        self.eyes(on, a, &neck, [0.092, 0.045, -0.2], 0.014);
        self.walk(on, a, [0.13, -0.3, 0.36], 0.42, [0.085, 0.045, 0.034], [DARK, DARK]);
    }

    /// Lean and long-legged, the head low, the tail hanging.
    pub(super) fn wolf(&mut self, c: &Creature, on: &mut Stand, a: &Life) {
        let runs = c.farm.alert || c.wary.flees > 0.0 || length(c.vel) > 3.5;
        on.pos[1] += if a.lies { -0.42 * on.size } else if runs && a.step > 0.5 { sin_cos(a.phase * 0.5).0.max(0.0) * 0.12 } else { 0.0 };
        let k = a.breath;
        let coat = [METAL, HAIR, METAL][c.farm.genes.look()];
        self.tube(on, &[
            ([0.0, 0.7, 0.5], 0.05, 0.07),
            ([0.0, 0.69, 0.44], 0.12, 0.14),
            ([0.0, 0.68, 0.26], 0.135, 0.15),
            ([0.0, 0.67, 0.04], 0.13 * k, 0.15 * k),
            ([0.0, 0.67, -0.2], 0.155 * k, 0.205 * k),
            ([0.0, 0.7, -0.38], 0.14, 0.2),
            ([0.0, 0.73, -0.48], 0.09, 0.13),
        ], coat, 0.045);
        // A dark saddle, and pale fur below.
        self.tube(on, &[([0.0, 0.8, 0.4], 0.05, 0.03), ([0.0, 0.81, 0.1], 0.085, 0.045), ([0.0, 0.86, -0.22], 0.1, 0.055), ([0.0, 0.88, -0.42], 0.06, 0.04)], DARK, 0.06);
        self.tube(on, &[([0.0, 0.57, 0.2], 0.05, 0.03), ([0.0, 0.52, -0.05], 0.09 * k, 0.04), ([0.0, 0.5, -0.28], 0.1, 0.05), ([0.0, 0.57, -0.44], 0.07, 0.06)], WOOL, 0.03);
        let sway = sin_cos(a.phase * 0.5).0 * 0.05 * a.step + a.flick * 0.03;
        let out = if runs { 0.22 } else { 0.0 };
        self.tube(on, &[
            ([0.0, 0.74, 0.48], 0.035, 0.035),
            ([sway, 0.62 + out * 0.5, 0.6], 0.065, 0.07),
            ([sway * 1.8, 0.46 + out, 0.68 + out * 0.4], 0.07, 0.075),
            ([sway * 2.4, 0.3 + out * 1.7, 0.7 + out], 0.02, 0.025),
        ], coat, 0.05);
        let neck = Neck { at: [0.0, 0.77, -0.44], angle: 0.1 - c.nod * 0.9 + a.chew - runs as u8 as f32 * 0.14, large: a.large };
        self.tube(on, &neck.rings([
            ([0.0, -0.03, 0.04], 0.125, 0.165),
            ([0.0, 0.05, -0.1], 0.125, 0.15),
            ([0.0, 0.11, -0.2], 0.1, 0.11),
        ]), coat, 0.06);
        let head = Neck { at: neck.place([0.0, 0.14, -0.26]), angle: -c.nod * 0.4 + a.chew, large: a.large };
        self.tube(on, &head.rings([
            ([0.0, 0.0, 0.08], 0.07, 0.075),
            ([0.0, 0.015, 0.0], 0.1, 0.095),
            ([0.0, 0.0, -0.09], 0.082, 0.078),
            ([0.0, -0.028, -0.16], 0.046, 0.05),
            ([0.0, -0.04, -0.27], 0.034, 0.036),
        ]), coat, 0.02);
        // Pale cheeks and jaw, a black nose.
        self.tube(on, &head.rings([([0.0, -0.055, -0.02], 0.075, 0.04), ([0.0, -0.062, -0.12], 0.05, 0.03), ([0.0, -0.066, -0.25], 0.026, 0.018)]), WOOL, 0.02);
        self.bead(on, head.place([0.0, -0.03, -0.285]), [0.02, 0.017, 0.016], DARK);
        for side in [-1.0f32, 1.0] {
            // The ears lie back when it runs.
            let back = if runs { 0.05 } else { a.flick * 0.02 * side.max(0.0) };
            self.tube(on, &head.rings([([0.055 * side, 0.075, 0.02], 0.034, 0.016), ([0.066 * side, 0.135, 0.025 + back * 0.5], 0.024, 0.012), ([0.07 * side, 0.195 - back * 0.7, 0.03 + back], 0.004, 0.004)]), coat, 0.0);
        }
        self.eyes(on, a, &head, [0.058, 0.032, -0.11], 0.013);
        self.walk(on, a, [0.085, -0.32, 0.36], 0.6, [0.07, 0.034, 0.028], [coat, WOOL]);
    }

    /// Prints around the eye, two halves of a hoof each.
    pub(super) fn prints(&mut self, prints: &[Print]) {
        for p in prints {
            let far = length(sub(p.at, self.eye));
            if far > 24.0 {
                continue;
            }
            // The last seconds let them fade by getting smaller.
            let size = p.size * ((LASTS - p.age) / 20.0).clamp(0.0, 1.0);
            let (u0, v0, u1, v1) = crate::textures::block_uv(p.id);
            let uv = [-(u0 + u1) * 0.5, (v0 + v1) * 0.5];
            let base = add(p.at, [0.0, 0.006 + far * 0.0012, 0.0]);
            if p.paw {
                // A pad and four toes with claws.
                for ([x, z], w, l) in [([0.0, 0.45], 0.55, 0.42), ([-0.58, -0.2], 0.2, 0.3), ([0.58, -0.2], 0.2, 0.3), ([-0.22, -0.65], 0.2, 0.34), ([0.22, -0.65], 0.2, 0.34)] {
                    let points = [[-0.7, 0.8], [0.7, 0.8], [1.0, 0.1], [0.0, -1.0], [-1.0, 0.1]].map(|[u, v]: [f32; 2]| add(base, p.turn.apply([(x + u * w) * size, 0.0, (z + v * l) * size])));
                    for i in 1..4 {
                        for corner in [points[0], points[i], points[i + 1]] {
                            self.vertex(corner, uv, 0.45, [0.0, 1.0, 0.0], 0.0);
                        }
                    }
                }
                continue;
            }
            for side in [-1.0f32, 1.0] {
                // Pointed ahead, round behind.
                let shape = [[0.12, -1.0], [0.62, -0.35], [0.7, 0.45], [0.4, 0.9], [0.1, 0.8], [0.08, -0.3]];
                let points = shape.map(|[x, z]: [f32; 2]| add(base, p.turn.apply([x * side * size, 0.0, z * size])));
                for i in 1..5 {
                    let (b, c) = if side > 0.0 { (points[i + 1], points[i]) } else { (points[i], points[i + 1]) };
                    for corner in [points[0], b, c] {
                        self.vertex(corner, uv, 0.45, [0.0, 1.0, 0.0], 0.0);
                    }
                }
            }
        }
    }
}

const LASTS: f32 = 150.0;
const MOST: usize = 260;

pub(super) struct Print {
    at: V3,
    turn: Turn,
    size: f32,
    id: block::Id,
    age: f32,
    paw: bool,
}

/// Prints of hooves in soft ground.
#[derive(Default)]
pub struct Tracks {
    pub(super) prints: Vec<Print>,
    /// Steps of every animal until now.
    steps: BTreeMap<u32, i32>,
    then: u32,
}

impl Tracks {
    pub fn step(&mut self, world: &World, creatures: &[Creature], now: u32) {
        let dt = now.wrapping_sub(self.then).min(250) as f32 * 0.001;
        self.then = now;
        self.prints.iter_mut().for_each(|p| p.age += dt);
        self.prints.retain(|p| p.age < LASTS && soft(world, p.at).is_some());
        self.steps.retain(|id, _| creatures.iter().any(|c| c.id == *id));
        for c in creatures {
            let (size, stride, wide) = match c.species {
                Species::Deer => (0.075, 0.42, 0.09),
                Species::Boar => (0.07, 0.3, 0.12),
                Species::Shaggy => (0.1, 0.5, 0.17),
                Species::Woolly => (0.055, 0.34, 0.14),
                Species::Wolf => (0.062, 0.36, 0.07),
                _ => continue,
            };
            let count = floor(c.stride / stride);
            if self.steps.insert(c.id, count).unwrap_or(count) == count {
                continue;
            }
            let turn = Turn::facing(c.ahead);
            let side = if count % 2 == 0 { wide } else { -wide };
            let at = add(c.pos, turn.apply([side, 0.0, 0.0]));
            let Some(id) = soft(world, at) else { continue };
            let level = crate::relief::height(world, at[0], at[2]).unwrap_or(cell(add(at, [0.0, -0.1, 0.0]))[1] as f32 + 1.0);
            if (at[1] - level).abs() > 0.1 {
                continue;
            }
            if self.prints.len() >= MOST {
                self.prints.remove(0);
            }
            self.prints.push(Print { at: [at[0], level, at[2]], turn, size: size * c.growth(), id, age: 0.0, paw: c.species == Species::Wolf });
        }
    }
}

/// Prints of a pack that has gone by, along a line of steps close to the eye.
pub(super) fn trail(world: &World, steps: &[(V3, V3)]) -> Vec<Print> {
    let mut out = Vec::new();
    for (i, (at, ahead)) in steps.iter().enumerate() {
        let turn = Turn::facing(*ahead);
        // Three went beside each other, never quite in step.
        for lane in 0..3 {
            let side = (lane as f32 - 1.0) * 0.55 + if i % 2 == 0 { 0.08 } else { -0.08 };
            let at = add(*at, turn.apply([side, 0.0, lane as f32 * 0.21]));
            let Some(id) = soft(world, at) else { continue };
            let level = crate::relief::height(world, at[0], at[2]).unwrap_or(cell(add(at, [0.0, -0.1, 0.0]))[1] as f32 + 1.0);
            out.push(Print { at: [at[0], level, at[2]], turn, size: 0.075, id, age: 0.0, paw: true });
        }
    }
    out
}

/// Ground that keeps a print, and what is seen in it.
fn soft(world: &World, at: V3) -> Option<block::Id> {
    let [x, y, z] = cell(add(at, [0.0, -0.1, 0.0]));
    if world.is_solid(x, y + 1, z) {
        return None;
    }
    match world.get_block(x, y, z) {
        block::GRASS | block::SAND => Some(block::DIRT),
        block::DIRT => Some(HAIR),
        block::SNOW => Some(block::STONE),
        _ => None,
    }
}
