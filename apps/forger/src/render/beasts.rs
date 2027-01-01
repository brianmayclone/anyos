//! Animals of the wild and of a farm: heads that go down to the grass,
//! bodies that lie down at night, young that grow, and ropes that hang.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use super::flesh::{Ring, Stand};
use super::movers::Movers;
use crate::block;
use crate::life::farm::{hand, post, Tie, ROPE};
use crate::life::{Creature, Species};
use crate::math::*;
use crate::textures::{DARK, FUR, HAIR, RED, SHIRT, SKIN, WOOL};
use crate::world::World;

#[path = "beasts/sun.rs"]
mod sun;

/// Yellow of beaks and legs.
const YELLOW: crate::block::Id = SHIRT + 2;

/// A neck that bends. Rings of a head count from it.
pub(super) struct Neck {
    pub at: V3,
    pub angle: f32,
    /// The young have large heads.
    pub large: f32,
}

impl Neck {
    pub(super) fn place(&self, at: V3) -> V3 {
        let (s, c) = sin_cos(self.angle);
        let [x, y, z] = scale(at, self.large);
        add(self.at, [x, y * c - z * s, y * s + z * c])
    }

    pub(super) fn rings<const N: usize>(&self, rings: [Ring; N]) -> [Ring; N] {
        rings.map(|(at, w, h)| (self.place(at), w * self.large, h * self.large))
    }
}

impl Movers {
    pub fn beast(&mut self, c: &Creature, now: u32) {
        self.beast_pose(c, now, None);
    }

    /// The low animals need the ground below the whole body.
    pub fn beast_on(&mut self, c: &Creature, now: u32, world: &World) {
        self.beast_pose(c, now, Some(world));
    }

    fn beast_pose(&mut self, c: &Creature, now: u32, world: Option<&World>) {
        let far = length(sub(c.pos, self.eye));
        let phase = c.stride * 4.2 / c.growth();
        let clock = (now % 628_318) as f32 * 0.001 + c.id as f32 * 1.7;
        let (pos, turn) = c.frame();
        let mut on = Stand {
            pos,
            turn,
            // Cocks, rams and bulls are larger.
            size: c.growth() * if c.farm.genes.female { 1.0 } else { 1.08 },
            hurt: c.hurt < 0.25,
            sides: super::detail::sides(far),
        };
        let a = Life {
            travel: c.stride / on.size,
            phase,
            step: if c.is_down() {
                0.0
            } else if matches!(c.species, Species::Woolly | Species::Shaggy | Species::Boar | Species::Wolf) {
                self.footing.swing(super::footing::Walker::Creature(c.id), c.stride, now)
            } else {
                1.0 - (c.still * 5.0).min(1.0)
            },
            clock,
            breath: if c.is_down() { 1.0 } else { 1.0 + sin_cos(clock * 1.6).0 * 0.018 },
            // Chewing, and ears and tails that never rest for long.
            chew: if c.nod > 0.8 { sin_cos(clock * 7.0).0 * 0.04 } else { 0.0 },
            flick: if c.is_down() { 0.0 } else { 1.0 } * (sin_cos(clock * 0.9).0 - 0.82).max(0.0) * 3.0 * sin_cos(clock * 19.0).0,
            large: 1.0 + (1.0 - c.growth()) * 0.45,
            lies: c.farm.lying,
            belly: 1.0 + 0.2 * c.expects(),
        };
        match c.species {
            Species::Woolly => self.woolly(c, &mut on, &a),
            Species::Shaggy => self.shaggy(c, &mut on, &a),
            Species::Hen => self.hen(c, &mut on, &a),
            Species::Deer => self.deer(c, &mut on, &a),
            Species::Boar => self.boar(c, &mut on, &a),
            Species::Wolf => self.wolf(c, &mut on, &a),
            Species::Snake | Species::Scorpion => self.bask(c, &on, &a, world),
            Species::Spider => self.spider(c, &on, &a),
            Species::Bat | Species::Olm | Species::Blindfish => self.dweller(c, &on, &a),
            _ => self.hare(c, &mut on, &a),
        }
    }

    /// Four legs in the order of a walk: every one a quarter later.
    pub(super) fn walk(&mut self, on: &Stand, a: &Life, [x, front, back]: [f32; 3], hip: f32, thick: [f32; 3], ids: [block::Id; 2]) {
        for (sx, z, late) in [(-x, front, 0.0), (x, back, 0.25), (x, front, 0.5), (-x, back, 0.75)] {
            let at = [sx, hip, z];
            if a.lies {
                self.folded(on, at, hip, thick, ids);
                continue;
            }
            let period = 1.5 * hip;
            let travel = a.travel;
            let foot = super::flesh::contact(travel / period + late, a.step, period);
            self.planted(on, at, thick, foot, 0., ids);
        }
    }

    pub(super) fn eyes(&mut self, on: &Stand, a: &Life, neck: &Neck, [x, y, z]: V3, r: f32) {
        // They blink, and sleep with closed eyes.
        let shut = a.lies || a.breath == 1.0 || sin_cos(a.clock * 1.3).0 > 0.992;
        let high = if shut { r * 0.18 } else { r };
        for side in [-1.0f32, 1.0] {
            self.bead(on, neck.place([x * side, y, z]), [r * 0.5, high, r * 1.05], DARK);
        }
    }

    fn woolly(&mut self, c: &Creature, on: &mut Stand, a: &Life) {
        if a.lies {
            on.pos[1] -= 0.4 * on.size;
        }
        let fleece = [WOOL, FUR, HAIR][c.farm.genes.look()];
        // Shorn, only a thin coat is left.
        let (coat, rough) = if c.ready() { (1.0, 0.055) } else { (0.76, 0.0) };
        let k = coat * a.breath;
        let y = 0.78 + (1.0 - coat) * 0.1;
        self.tube(on, &[
            ([0.0, y + 0.02, 0.62 * coat + 0.02], 0.12 * k, 0.14 * k),
            ([0.0, y, 0.54 * coat + 0.02], 0.27 * k, 0.28 * k),
            ([0.0, y, 0.34], 0.37 * k * a.belly, 0.36 * k),
            ([0.0, y - 0.01, 0.08], 0.4 * k * a.belly, 0.38 * k * a.belly),
            ([0.0, y + 0.02, -0.18], 0.37 * k, 0.37 * k),
            ([0.0, y + 0.09, -0.4], 0.27 * k, 0.31 * k),
            ([0.0, y + 0.18, -0.54], 0.14 * k, 0.18 * k),
        ], fleece, rough);
        self.bead(on, [0.0, y + 0.02, 0.62 * coat + 0.05], [0.07, 0.11, 0.06], fleece);
        let neck = Neck { at: [0.0, 0.98, -0.42], angle: -c.nod * 1.2 + a.chew - a.lies as u8 as f32 * 0.3, large: a.large };
        self.tube(on, &neck.rings([([0.0, -0.06, 0.06], 0.17 * coat, 0.2 * coat), ([0.0, 0.0, -0.08], 0.15 * coat, 0.18 * coat), ([0.0, 0.05, -0.2], 0.13 * coat, 0.15 * coat)]), fleece, rough);
        self.tube(on, &neck.rings([
            ([0.0, 0.07, -0.08], 0.1, 0.11),
            ([0.0, 0.07, -0.2], 0.125, 0.135),
            ([0.0, 0.03, -0.33], 0.1, 0.11),
            ([0.0, -0.02, -0.45], 0.072, 0.08),
            ([0.0, -0.045, -0.51], 0.045, 0.05),
        ]), HAIR, 0.0);
        if coat > 0.9 {
            self.tube(on, &neck.rings([([0.0, 0.13, -0.06], 0.11, 0.09), ([0.0, 0.19, -0.15], 0.115, 0.075), ([0.0, 0.17, -0.25], 0.07, 0.045)]), fleece, rough);
        }
        for side in [-1.0f32, 1.0] {
            let lift = a.flick * 0.05 * side.max(0.0);
            self.tube(on, &neck.rings([([0.1 * side, 0.12, -0.13], 0.025, 0.035), ([0.19 * side, 0.1 + lift, -0.12], 0.022, 0.05), ([0.28 * side, 0.05 + lift, -0.11], 0.01, 0.022)]), HAIR, 0.0);
        }
        if !c.farm.genes.female && c.growth() > 0.85 {
            // Horns of a ram wind around the ears.
            for side in [-1.0f32, 1.0] {
                let turn = |i: usize| {
                    let (s, co) = sin_cos(i as f32 * 0.72 - 0.4);
                    let r = 0.125 - i as f32 * 0.006;
                    let thick = 0.046 - i as f32 * 0.0055;
                    ([(0.1 + i as f32 * 0.021) * side, 0.1 + co * r, -0.12 + s * r], thick, thick)
                };
                self.tube(on, &neck.rings([0, 1, 2, 3, 4, 5, 6, 7].map(turn)), block::SANDSTONE, 0.0);
            }
        }
        self.eyes(on, a, &neck, [0.108, 0.09, -0.255], 0.024);
        self.walk(on, a, [0.18, -0.3, 0.34], 0.52, [0.085, 0.046, 0.036], [HAIR, DARK]);
    }

    fn shaggy(&mut self, c: &Creature, on: &mut Stand, a: &Life) {
        if a.lies {
            on.pos[1] -= 0.52 * on.size;
        }
        let [fur, hair] = [[FUR, HAIR], [HAIR, DARK], [WOOL, WOOL]][c.farm.genes.look()];
        let k = a.breath;
        let sway = sin_cos(a.phase).0 * 0.02 * (!a.lies) as u8 as f32;
        self.tube(on, &[
            ([0.0, 1.13, 0.84], 0.1, 0.12),
            ([0.0, 1.1, 0.77], 0.25, 0.26),
            ([0.0, 1.07, 0.56], 0.35 * k, 0.35 * k),
            ([0.0, 1.03 - (a.belly - 1.0) * 0.2, 0.2], 0.4 * k * a.belly, 0.4 * k * a.belly),
            ([0.0, 1.05, -0.14], 0.39 * k, 0.4 * k),
            ([0.0, 1.12, -0.42], 0.34, 0.39),
            ([0.0, 1.16, -0.62], 0.24, 0.31),
            ([0.0, 1.17, -0.74], 0.14, 0.2),
        ], fur, 0.03);
        // Long hair hangs from flanks and breast, it sways with the walk.
        self.tube(on, &[([sway, 0.86, 0.7], 0.2, 0.1), ([sway, 0.8, 0.4], 0.35, 0.22), ([sway, 0.77, 0.0], 0.385 * a.belly, 0.25), ([sway, 0.8, -0.4], 0.32, 0.25), ([sway, 0.92, -0.72], 0.15, 0.2)], hair, 0.07);
        let tail = a.flick * 0.12 + sway;
        self.tube(on, &[([0.0, 1.27, 0.8], 0.035, 0.035), ([tail * 0.3, 1.1, 0.89], 0.026, 0.026), ([tail, 0.78, 0.9], 0.022, 0.022), ([tail * 1.3, 0.66, 0.9], 0.055, 0.06), ([tail * 1.5, 0.48, 0.9], 0.02, 0.02)], hair, 0.0);
        let neck = Neck { at: [0.0, 1.2, -0.62], angle: -c.nod * 1.15 + a.chew - a.lies as u8 as f32 * 0.25, large: a.large };
        self.tube(on, &neck.rings([
            ([0.0, -0.04, 0.12], 0.23, 0.27),
            ([0.0, 0.03, -0.08], 0.19, 0.23),
            ([0.0, 0.06, -0.24], 0.175, 0.185),
            ([0.0, 0.0, -0.42], 0.135, 0.145),
            ([0.0, -0.06, -0.55], 0.12, 0.115),
        ]), fur, 0.02);
        self.tube(on, &neck.rings([([0.0, -0.055, -0.52], 0.122, 0.118), ([0.0, -0.075, -0.61], 0.125, 0.105), ([0.0, -0.085, -0.665], 0.08, 0.066)]), SKIN, 0.0);
        for side in [-1.0f32, 1.0] {
            self.bead(on, neck.place([0.055 * side, -0.055, -0.655]), [0.022, 0.018, 0.022], DARK);
            let lift = a.flick * 0.05 * side.max(0.0);
            self.tube(on, &neck.rings([([0.15 * side, 0.13, -0.16], 0.03, 0.045), ([0.27 * side, 0.09 + lift, -0.15], 0.03, 0.075), ([0.38 * side, 0.01 + lift, -0.14], 0.012, 0.03)]), hair, 0.0);
            // Horns sweep out, forward and up. Calves have none.
            if c.growth() > 0.85 {
                self.tube(on, &neck.rings([
                    ([0.09 * side, 0.21, -0.2], 0.048, 0.048),
                    ([0.24 * side, 0.225, -0.2], 0.044, 0.044),
                    ([0.38 * side, 0.225, -0.25], 0.037, 0.037),
                    ([0.47 * side, 0.29, -0.32], 0.029, 0.029),
                    ([0.51 * side, 0.4, -0.36], 0.019, 0.019),
                ]), block::SNOW, 0.0);
                self.tube(on, &neck.rings([([0.508 * side, 0.39, -0.357], 0.02, 0.02), ([0.52 * side, 0.46, -0.37], 0.012, 0.012), ([0.522 * side, 0.51, -0.37], 0.003, 0.003)]), DARK, 0.0);
            }
        }
        self.eyes(on, a, &neck, [0.158, 0.085, -0.31], 0.027);
        // A fringe over the forehead, in strands.
        for (x, long) in [(-0.1, 0.13), (-0.035, 0.19), (0.04, 0.17), (0.105, 0.12)] {
            let x = x + sway * 0.6;
            self.tube(on, &neck.rings([([x * 0.7, 0.27, -0.13], 0.055, 0.04), ([x, 0.25, -0.29], 0.05, 0.035), ([x * 1.1, 0.25 - long * 0.6, -0.395], 0.036, 0.024), ([x * 1.15, 0.25 - long * 1.15, -0.43], 0.01, 0.01)]), hair, 0.0);
        }
        self.walk(on, a, [0.21, -0.42, 0.56], 0.76, [0.135, 0.078, 0.06], [fur, DARK]);
    }

    fn hen(&mut self, c: &Creature, on: &mut Stand, a: &Life) {
        if a.lies {
            on.pos[1] -= 0.13 * on.size;
        }
        let (body, cock) = ([FUR, HAIR, WOOL][c.farm.genes.look()], !c.farm.genes.female && c.growth() > 0.75);
        let k = a.breath;
        self.tube(on, &[
            ([0.0, 0.31, -0.18], 0.045, 0.06),
            ([0.0, 0.28, -0.13], 0.095, 0.105),
            ([0.0, 0.26, -0.02], 0.125 * k, 0.125 * k),
            ([0.0, 0.285, 0.1], 0.105 * k, 0.105 * k),
            ([0.0, 0.35, 0.19], 0.06, 0.075),
            ([0.0, 0.43, 0.25], 0.035, 0.06),
        ], body, 0.02);
        // Three dark feathers bend back over the tail.
        for x in [-0.03f32, 0.0, 0.03] {
            let high = 0.56 - x.abs() * 1.6;
            if cock {
                // Long sickles in an arch.
                self.tube(on, &[([x * 0.5, 0.37, 0.18], 0.022, 0.04), ([x * 1.2, high + 0.08, 0.25], 0.017, 0.045), ([x * 1.8, high + 0.13, 0.36], 0.013, 0.04), ([x * 2.2, high + 0.04, 0.47], 0.009, 0.028), ([x * 2.4, high - 0.12, 0.53], 0.003, 0.008)], DARK, 0.0);
                continue;
            }
            self.tube(on, &[([x * 0.5, 0.37, 0.18], 0.02, 0.035), ([x, high, 0.24], 0.014, 0.035), ([x * 1.4, high + 0.01, 0.31], 0.009, 0.025), ([x * 1.6, high - 0.07, 0.36], 0.003, 0.008)], DARK, 0.0);
        }
        let flap = if c.grounded { a.flick.abs() * 0.25 } else { sin_cos(a.clock * 38.0).0.abs() };
        for side in [-1.0f32, 1.0] {
            let out = 0.112 + flap * 0.12;
            self.tube(on, &[([0.1 * side, 0.33, -0.08], 0.018, 0.04), ([out * side, 0.3 + flap * 0.1, 0.0], 0.022, 0.075), ([out * side, 0.29 + flap * 0.12, 0.1], 0.018, 0.06), ([0.09 * side, 0.32 + flap * 0.05, 0.2], 0.006, 0.015)], HAIR, 0.0);
        }
        // Hens nod with every step and pick quickly.
        let pick = if c.nod > 0.5 && !a.lies { sin_cos(a.clock * 9.0).0.max(0.0) * 0.9 } else { 0.0 };
        let neck = Neck { at: [0.0, 0.33, -0.13], angle: -c.nod * 0.6 - pick + sin_cos(a.phase * 2.0).0 * 0.1, large: a.large };
        self.tube(on, &neck.rings([([0.0, -0.03, 0.03], 0.075, 0.08), ([0.0, 0.07, -0.015], 0.052, 0.056), ([0.0, 0.15, -0.03], 0.042, 0.044)]), body, 0.0);
        self.bead(on, neck.place([0.0, 0.195, -0.045]), [0.046 * a.large, 0.047 * a.large, 0.058 * a.large], body);
        self.tube(on, &neck.rings([([0.0, 0.195, -0.09], 0.02, 0.018), ([0.0, 0.185, -0.125], 0.013, 0.011), ([0.0, 0.175, -0.15], 0.003, 0.003)]), YELLOW, 0.0);
        if c.growth() > 0.75 {
            let tall = if cock { 1.7 } else { 1.0 };
            for (z, high) in [(-0.075, 0.022), (-0.045, 0.032), (-0.012, 0.024)].map(|(z, h)| (z, h * tall)) {
                self.bead(on, neck.place([0.0, 0.245 + high * 0.5, z]), [0.01, high, 0.017], RED);
            }
            self.bead(on, neck.place([0.0, 0.145, -0.1]), [0.013, 0.026 * tall, 0.011], RED);
        }
        self.eyes(on, a, &neck, [0.04, 0.205, -0.068], 0.011);
        if a.lies {
            return;
        }
        for (x, late) in [(-0.052, 0.0), (0.052, core::f32::consts::PI)] {
            let (s, co) = sin_cos(a.phase * 1.4 + late);
            let (foot, up) = (-s * 0.07, (co * 0.05).max(0.0) * a.step);
            self.tube(on, &[([x, 0.19, 0.02], 0.026, 0.03), ([x, 0.12, 0.035], 0.012, 0.012), ([x, 0.02 + up, foot], 0.01, 0.01)], YELLOW, 0.0);
            for toe in [-0.035, 0.0, 0.035] {
                self.tube(on, &[([x, 0.014 + up, foot + 0.012], 0.009, 0.009), ([x + toe, 0.008 + up, foot - 0.055], 0.005, 0.005)], YELLOW, 0.0);
            }
        }
    }

    fn hare(&mut self, c: &Creature, on: &mut Stand, a: &Life) {
        let (s, co) = sin_cos(a.phase);
        on.pos[1] += if a.lies { -0.03 } else { s.max(0.0) * 0.13 } * on.size;
        let k = a.breath;
        // The back stretches in a leap.
        let leap = if a.lies { 0.0 } else { s.max(0.0) * 0.06 };
        self.tube(on, &[
            ([0.0, 0.18, 0.26 + leap], 0.05, 0.06),
            ([0.0, 0.2, 0.2 + leap], 0.115, 0.125),
            ([0.0, 0.215, 0.08], 0.135 * k, 0.14 * k),
            ([0.0, 0.215, -0.06], 0.105 * k, 0.115 * k),
            ([0.0, 0.25, -0.16], 0.07, 0.085),
        ], FUR, 0.02);
        self.bead(on, [0.0, 0.25, 0.28 + leap], [0.045, 0.05, 0.04], block::SNOW);
        let neck = Neck { at: [0.0, 0.3, -0.13], angle: -c.nod * 0.5 + a.chew, large: a.large };
        self.tube(on, &neck.rings([([0.0, -0.01, 0.04], 0.06, 0.065), ([0.0, 0.05, -0.03], 0.077, 0.078), ([0.0, 0.035, -0.11], 0.058, 0.056), ([0.0, 0.018, -0.165], 0.026, 0.026)]), FUR, 0.0);
        self.bead(on, neck.place([0.0, 0.025, -0.166]), [0.014, 0.01, 0.01], SKIN);
        let back = if a.lies { 0.17 } else { 0.03 + leap * 1.5 };
        for side in [-1.0f32, 1.0] {
            let turn = a.flick * 0.03 * side.max(0.0);
            self.tube(on, &neck.rings([([0.03 * side, 0.11, -0.01], 0.018, 0.014), ([0.05 * side + turn, 0.21 - back * 0.2, back * 0.5], 0.03, 0.013), ([0.06 * side + turn, 0.31 - back * 0.6, back], 0.024, 0.011), ([0.062 * side + turn, 0.37 - back, back * 1.3], 0.005, 0.005)]), HAIR, 0.0);
            // Strong hind legs, small ones in front.
            self.bead(on, [0.1 * side, 0.15, 0.13 + leap], [0.05, 0.095, 0.1], FUR);
            let kick = if a.lies { 0.0 } else { co * 0.09 };
            self.tube(on, &[([0.1 * side, 0.06, 0.18 + leap + kick], 0.026, 0.028), ([0.1 * side, 0.022, 0.09 + kick], 0.028, 0.022), ([0.1 * side, 0.018, -0.01 + kick], 0.018, 0.016)], FUR, 0.0);
            self.tube(on, &[([0.055 * side, 0.17, -0.09], 0.034, 0.036), ([0.055 * side, 0.07, -0.1 - kick * 0.6], 0.02, 0.02), ([0.055 * side, 0.014, -0.125 - kick], 0.02, 0.018)], FUR, 0.0);
        }
        self.eyes(on, a, &neck, [0.07, 0.065, -0.07], 0.016);
    }
}

/// What moves an animal in this picture.
pub(super) struct Life {
    pub phase: f32,
    pub travel: f32,
    /// 1 while it walks, 0 on straight legs.
    pub step: f32,
    pub clock: f32,
    pub breath: f32,
    pub chew: f32,
    pub flick: f32,
    pub large: f32,
    /// Wider before a birth.
    pub belly: f32,
    pub lies: bool,
}

const KNOTS: usize = 11;

/// Ropes between animals and whoever or whatever holds them. They hang,
/// swing and lie on the ground by their own weight.
#[derive(Default)]
pub struct Ropes {
    /// Knots of every rope, now and a step before, by number of the animal.
    lines: BTreeMap<u32, [(V3, V3); KNOTS]>,
    then: u32,
}

impl Ropes {
    /// `people` are the places and directions of everybody.
    pub fn step(&mut self, world: &World, creatures: &[Creature], people: &[(u32, V3, V3)], now: u32) {
        let steps = (now.wrapping_sub(self.then) / 16).min(4);
        if steps > 0 {
            self.then = now;
        }
        self.lines.retain(|id, _| creatures.iter().any(|c| c.id == *id && c.farm.tie != Tie::Free));
        for c in creatures {
            let held = match c.farm.tie {
                Tie::Free => continue,
                Tie::Hand(id) => people.iter().find(|p| p.0 == id).map(|p| hand(p.1, p.2)),
                Tie::Post(at) => Some(post(at)),
            };
            let Some(held) = held else {
                self.lines.remove(&c.id);
                continue;
            };
            let neck = c.neck();
            let knots = self.lines.entry(c.id).or_insert_with(|| {
                core::array::from_fn(|i| {
                    let p = add(neck, scale(sub(held, neck), i as f32 / (KNOTS - 1) as f32));
                    (p, p)
                })
            });
            for _ in 0..steps {
                swing(world, knots, neck, held);
            }
            knots[0].0 = neck;
            knots[KNOTS - 1].0 = held;
        }
    }

    pub fn draw(&self, out: &mut Vec<f32>) {
        for (id, knots) in &self.lines {
            for w in knots.windows(2) {
                crate::mesh::rope(out, w[0].0, w[1].0);
            }
            // The knot at the end.
            let _ = id;
            let [x, y, z] = knots[KNOTS - 1].0;
            crate::mesh::rope(out, [x - 0.04, y - 0.03, z], [x + 0.04, y - 0.03, z]);
        }
    }
}

fn swing(world: &World, knots: &mut [(V3, V3); KNOTS], neck: V3, held: V3) {
    const DT: f32 = 0.016;
    for (p, old) in knots.iter_mut() {
        let way = scale(sub(*p, *old), 0.985);
        *old = *p;
        *p = add(add(*p, way), [0.0, -9.8 * DT * DT, 0.0]);
    }
    let link = ROPE / (KNOTS - 1) as f32;
    for _ in 0..12 {
        knots[0].0 = neck;
        knots[KNOTS - 1].0 = held;
        for i in 0..KNOTS - 1 {
            let gap = sub(knots[i + 1].0, knots[i].0);
            let far = length(gap);
            // A rope only pulls.
            if far > link {
                let half = scale(gap, (far - link) * 0.5 / far);
                knots[i].0 = add(knots[i].0, half);
                knots[i + 1].0 = sub(knots[i + 1].0, half);
            }
        }
    }
    for (p, old) in &mut knots[1..KNOTS - 1] {
        let [x, y, z] = cell(*p);
        if world.is_solid(x, y, z) && !world.is_solid(x, y + 1, z) {
            // On the ground, where it rubs.
            p[1] = y as f32 + 1.02;
            *old = add(*old, scale(sub(*p, *old), 0.4));
            old[1] = p[1];
        }
    }
}
