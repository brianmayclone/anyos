//! The helper: a small machine of brass, steel and wood, and the night
//! walker: burnt out stone that holds together around a glow.

use super::flesh::Stand;
use super::movers::Movers;
use crate::block;
use crate::life::Creature;
use crate::math::*;
use crate::textures::{DARK, FLAME, GLOW, HUSK, METAL};

/// An arm of two rods with joints. Returns where the hand is.
fn arm(m: &mut Movers, on: &Stand, shoulder: V3, long: f32, thick: f32, swing: f32, bend: f32, ids: [block::Id; 2]) -> V3 {
    let (s, c) = sin_cos(swing);
    let elbow = add(shoulder, [shoulder[0].signum() * 0.03, -long * c, -long * s]);
    let (s, c) = sin_cos(swing + bend);
    let hand = add(elbow, [0.0, -long * c, -long * s]);
    m.bead(on, shoulder, [thick * 1.5; 3], ids[1]);
    m.tube(on, &[(shoulder, thick, thick), (elbow, thick * 0.8, thick * 0.8)], ids[0], 0.0);
    m.bead(on, elbow, [thick * 1.15; 3], ids[1]);
    m.tube(on, &[(elbow, thick * 0.8, thick * 0.8), (hand, thick * 1.05, thick * 1.05)], ids[0], 0.0);
    hand
}

/// Rings around an upright line: height, half width, half depth.
fn upright(z: f32, rings: &[(f32, f32, f32)]) -> alloc::vec::Vec<(V3, f32, f32)> {
    rings.iter().map(|&(y, wide, deep)| ([0.0, y, z], wide, deep)).collect()
}

impl Movers {
    pub(super) fn helper(&mut self, c: &Creature, share: f32, now: u32) {
        let far = length(sub(c.pos, self.eye));
        let sides = if far < 14.0 { 14 } else if far < 30.0 { 8 } else { 6 };
        let (step, lift) = sin_cos(c.stride * 3.6);
        let (step, lift) = (step * share, lift * share);
        let time = (now % 1_000_000) as f32 * 0.001;
        // It never stands quite still, the works inside go on.
        let hum = sin_cos(time * 2.2 + c.id as f32).0 * 0.006;
        let on = Stand { pos: add(c.pos, [0.0, step.abs() * -0.02 + hum, 0.0]), turn: Turn::facing(c.ahead), size: 1.0, hurt: c.hurt < 0.25, sides };
        // A barrel of wood between two caps of steel.
        self.tube(&on, &upright(0.0, &[(0.5, 0.12, 0.1), (0.55, 0.19, 0.16), (0.62, 0.215, 0.18)]), METAL, 0.0);
        self.tube(&on, &upright(0.0, &[(0.6, 0.205, 0.172), (0.76, 0.235, 0.198), (0.94, 0.215, 0.18)]), block::WOOD_PLANKS, 0.0);
        self.tube(&on, &upright(0.0, &[(0.69, 0.236, 0.199), (0.73, 0.24, 0.203)]), METAL, 0.0);
        self.tube(&on, &upright(0.0, &[(0.92, 0.222, 0.187), (1.0, 0.2, 0.165), (1.05, 0.1, 0.09)]), METAL, 0.0);
        // The round window of the boiler, brighter with every breath.
        self.tube(&on, &[([0.0, 0.83, -0.17], 0.085, 0.085), ([0.0, 0.83, -0.222], 0.08, 0.08)], METAL, 0.0);
        self.bead(&on, [0.0, 0.83, -0.215], [0.058, 0.058, 0.022], GLOW);
        // Head on a thin neck. It looks around when nothing is to do.
        self.tube(&on, &upright(0.0, &[(1.02, 0.04, 0.04), (1.13, 0.035, 0.035)]), DARK, 0.0);
        let idle = (c.still - 1.0).clamp(0.0, 1.0);
        let (s, k) = sin_cos(sin_cos(time * 0.7 + c.id as f32 * 1.7).0 * 0.5 * idle);
        let [right, up, back] = on.turn.0;
        let turn = Turn([add(scale(right, k), scale(back, s)), up, add(scale(back, k), scale(right, -s))]);
        let head = Stand { pos: on.pos, turn, ..on };
        self.tube(&head, &upright(0.0, &[(1.11, 0.13, 0.12), (1.15, 0.175, 0.16), (1.27, 0.185, 0.17), (1.36, 0.15, 0.14), (1.42, 0.07, 0.065)]), METAL, 0.0);
        // Lids come down for a moment.
        let lid = if (time * 0.31 + c.id as f32 * 0.37) % 1.0 > 0.97 { 0.15 } else { 1.0 };
        for side in [-1.0f32, 1.0] {
            self.tube(&head, &[([0.075 * side, 1.25, -0.13], 0.05, 0.05), ([0.075 * side, 1.25, -0.19], 0.047, 0.047)], DARK, 0.0);
            self.bead(&head, [0.075 * side, 1.25, -0.187], [0.034, 0.034 * lid, 0.018], GLOW);
            self.bead(&head, [0.185 * side, 1.24, 0.0], [0.025, 0.045, 0.045], DARK);
        }
        // The rod on top bends behind its steps.
        let sway = [0.0, 0.0, lift * 0.02 + hum];
        self.tube(&head, &[([0.0, 1.4, 0.0], 0.012, 0.012), (add([0.0, 1.5, 0.0], sway), 0.008, 0.008), (add([0.0, 1.57, 0.0], scale(sway, 2.0)), 0.008, 0.008)], DARK, 0.0);
        self.bead(&head, add([0.0, 1.6, 0.0], scale(sway, 2.2)), [0.034; 3], FLAME);
        let carries = c.load.is_some();
        for side in [-1.0f32, 1.0] {
            let (swing, bend) = if carries { (0.35, 1.15) } else { (step * 0.5 * side, 0.3) };
            let hand = arm(self, &on, [0.255 * side, 0.97, 0.0], 0.22, 0.038, swing, bend, [METAL, DARK]);
            // Two fingers and a thumb.
            for (x, z) in [(-0.025, -0.02), (0.025, -0.02), (0.0, 0.03)] {
                self.tube(&on, &[(hand, 0.02, 0.02), (add(hand, [x, -0.05, z - 0.02]), 0.014, 0.014), (add(hand, [x * 0.6, -0.09, z - 0.035]), 0.009, 0.009)], DARK, 0.0);
            }
            let forward = lift * -side * 0.8 * (step.abs() < 0.98) as u8 as f32;
            self.leg(&on, [0.1 * side, 0.54, 0.0], 0.48, [0.05, 0.04, 0.042], -step * side * 0.55, forward, [METAL, DARK]);
        }
        if let Some((id, _)) = c.load {
            // In front, on both hands.
            self.cuboid(add(on.pos, on.turn.apply([0.0, 0.84, -0.42])), &on.turn, [0.15; 3], id, 1.0, 0x3F);
        }
    }

    pub(super) fn husk(&mut self, c: &Creature, share: f32, now: u32) {
        let far = length(sub(c.pos, self.eye));
        let sides = if far < 14.0 { 9 } else { 6 };
        let (step, lift) = sin_cos(c.stride * 3.0);
        let (step, lift) = (step * share, lift * share);
        let time = (now % 1_000_000) as f32 * 0.001;
        let breath = sin_cos(time * 1.4 + c.id as f32 * 2.1).0;
        // One that stands still is only a crooked stone.
        let up = (1.0 - (c.still - 0.4).clamp(0.0, 1.0)) * 0.9;
        let on = Stand { pos: add(c.pos, [0.0, step.abs() * -0.03, 0.0]), turn: Turn::facing(c.ahead), size: 1.0, hurt: c.hurt < 0.25, sides };
        // Bent forward, broad above and thin in the middle.
        self.tube(&on, &[([0.0, 0.78, 0.02], 0.15, 0.12), ([0.0, 0.9, 0.01], 0.165, 0.13), ([0.0, 1.02, -0.01], 0.13, 0.11), ([0.0, 1.22, -0.05], 0.235, 0.16), ([0.0, 1.4, -0.1], 0.265, 0.17), ([0.0, 1.52, -0.13], 0.14, 0.12)], HUSK, 0.09);
        // The glow shows through cracks and grows as it breathes.
        let glow = 1.0 + breath * 0.25;
        self.bead(&on, [0.02, 1.27, -0.2], [0.05 * glow, 0.12, 0.03], FLAME);
        self.bead(&on, [-0.09, 1.16, -0.165], [0.025 * glow, 0.06, 0.02], FLAME);
        self.bead(&on, [0.1, 1.38, -0.245], [0.03 * glow, 0.045, 0.018], FLAME);
        // Splinters stand out of the back.
        for (x, y, long) in [(-0.13, 1.44, 0.2), (0.1, 1.5, 0.26), (0.02, 1.3, 0.17), (-0.05, 1.12, 0.12)] {
            self.tube(&on, &[([x, y, 0.02], 0.06, 0.05), ([x * 1.3, y + long * 0.6, 0.08 + long * 0.55], 0.012, 0.01)], HUSK, 0.0);
        }
        // The head hangs between the shoulders.
        self.tube(&on, &[([0.0, 1.5, -0.17], 0.09, 0.1), ([0.0, 1.58, -0.22], 0.125, 0.14), ([0.0, 1.7, -0.22], 0.135, 0.145), ([0.0, 1.79, -0.19], 0.08, 0.1)], DARK, 0.08);
        for side in [-1.0f32, 1.0] {
            self.bead(&on, [0.055 * side, 1.67, -0.352], [0.03, 0.014, 0.016], FLAME);
            // The arms nearly reach the ground and come up to strike.
            let swing = up * (0.95 + breath * 0.08) + step * side * 0.25;
            let hand = arm(self, &on, [0.29 * side, 1.38, -0.1], 0.4, 0.062, swing, 0.25 + up * 0.3, [HUSK, HUSK]);
            for x in [-0.045f32, 0.0, 0.045] {
                self.tube(&on, &[(hand, 0.028, 0.028), (add(hand, [x, -0.1, -0.05 * up - 0.03]), 0.018, 0.018), (add(hand, [x * 1.2, -0.17, -0.11 * up]), 0.004, 0.004)], DARK, 0.0);
            }
            let forward = lift * -side * 0.8 * (step.abs() < 0.98) as u8 as f32;
            self.leg(&on, [0.12 * side, 0.8, 0.02], 0.76, [0.095, 0.07, 0.075], -step * side * 0.5, forward, [HUSK, DARK]);
        }
    }
}
