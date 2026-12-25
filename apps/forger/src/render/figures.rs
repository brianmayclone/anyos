//! Creatures and players, built from boxes with moving limbs.

use super::flesh::Stand;
use super::movers::Movers;
use crate::block;
use crate::life::{Creature, Species};
use crate::math::*;
use crate::session::Shown;
use crate::textures::{DARK, FLAME, FUR, GLOW, HAIR, HUSK, METAL, RED, SHIRT, SKIN, STRAW, TROUSERS, WOOL};

/// What somebody does with arms and legs.
#[derive(Clone, Copy)]
enum Pose {
    Walks,
    /// Height of the aim and how far the string is drawn.
    Aims(f32, f32),
    /// The beat of the legs, with fins on them or not.
    Swims(f32, bool),
}

/// How far a swimmer leans forward, in radians.
const LEAN: f32 = 1.2;

/// Where somebody breathes who swims at this place.
pub fn mouth(pos: V3, ahead: V3) -> V3 {
    let (s, c) = sin_cos(LEAN);
    add(pos, add([0.0, 1.25 + 0.55 * c + 0.05, 0.0], scale(ahead, 0.55 * s + 0.2)))
}

/// A box of a figure. It hangs from `at` when it swings, else it is centred.
pub(super) struct Part {
    pub at: V3,
    pub half: V3,
    pub id: u8,
    /// Swing with the walk, in radians, or the nod of a head.
    pub swing: f32,
    pub hangs: bool,
}

pub(super) const fn fixed(at: V3, half: V3, id: u8) -> Part {
    Part { at, half, id, swing: 0.0, hangs: false }
}

pub(super) const fn limb(at: V3, half: V3, id: u8, swing: f32) -> Part {
    Part { at, half, id, swing, hangs: true }
}

/// Leaned around the axis from left to right, on top of a direction.
fn lean(base: &Turn, angle: f32) -> Turn {
    let (s, c) = sin_cos(angle);
    Turn([base.0[0], base.apply([0.0, c, s]), base.apply([0.0, -s, c])])
}

impl Movers {
    pub(super) fn figure(&mut self, pos: V3, ahead: V3, parts: &[Part], hurt: bool, grown: f32) {
        let base = Turn::facing(ahead);
        for p in parts {
            let turn = lean(&base, p.swing);
            let half = scale(p.half, grown);
            let joint = add(pos, base.apply(scale(p.at, grown)));
            let middle = if p.hangs { add(joint, turn.apply([0.0, -half[1], 0.0])) } else { joint };
            let id = if hurt { RED } else { p.id };
            // Small boxes show a part of the tile, so the grain keeps its size.
            let size = (p.half[0].max(p.half[1]).max(p.half[2]) * 2.0).clamp(0.2, 1.0);
            self.cuboid(middle, &turn, half, id, size, 0x3F);
        }
    }

    pub fn creature(&mut self, c: &Creature, now: u32) {
        if c.is_animal() {
            return self.beast(c, now);
        }
        let hurt = c.hurt < 0.25;
        let step = sin_cos(c.stride * 4.2).0;
        let (a, b) = (step * 0.6, -step * 0.6);
        match c.species {
            Species::Husk => {
                // Arms reach forward.
                self.figure(c.pos, c.ahead, &[
                    fixed([0.0, 1.12, 0.0], [0.27, 0.36, 0.16], HUSK),
                    fixed([0.0, 1.15, -0.165], [0.05, 0.16, 0.012], FLAME),
                    fixed([0.0, 1.68, 0.0], [0.21, 0.2, 0.2], DARK),
                    fixed([-0.09, 1.72, -0.205], [0.045, 0.025, 0.012], FLAME),
                    fixed([0.09, 1.72, -0.205], [0.045, 0.025, 0.012], FLAME),
                    limb([-0.36, 1.45, 0.0], [0.09, 0.34, 0.09], HUSK, 1.25 + a * 0.3),
                    limb([0.36, 1.45, 0.0], [0.09, 0.34, 0.09], HUSK, 1.25 + b * 0.3),
                    limb([-0.14, 0.76, 0.0], [0.11, 0.38, 0.11], HUSK, a),
                    limb([0.14, 0.76, 0.0], [0.11, 0.38, 0.11], HUSK, b),
                ], hurt, 1.0);
            }
            Species::Villager => {
                let n = c.master;
                self.human(c.pos, c.ahead, c.stride, 0.0, SHIRT + (n % 5) as u8, Some([WOOL, FUR, HAIR][n as usize % 3]), hurt, Pose::Walks);
            }
            _ => {
                self.figure(c.pos, c.ahead, &[
                    fixed([0.0, 0.8, 0.0], [0.24, 0.28, 0.17], block::WOOD_PLANKS),
                    fixed([0.0, 0.82, -0.175], [0.09, 0.09, 0.012], GLOW),
                    fixed([0.0, 1.28, 0.0], [0.22, 0.17, 0.19], METAL),
                    fixed([-0.09, 1.3, -0.195], [0.045, 0.045, 0.012], GLOW),
                    fixed([0.09, 1.3, -0.195], [0.045, 0.045, 0.012], GLOW),
                    fixed([0.0, 1.52, 0.0], [0.02, 0.08, 0.02], DARK),
                    fixed([0.0, 1.62, 0.0], [0.045, 0.045, 0.045], FLAME),
                    limb([-0.31, 1.05, 0.0], [0.065, 0.25, 0.07], METAL, b),
                    limb([0.31, 1.05, 0.0], [0.065, 0.25, 0.07], METAL, a),
                    limb([-0.12, 0.52, 0.0], [0.08, 0.26, 0.09], DARK, a),
                    limb([0.12, 0.52, 0.0], [0.08, 0.26, 0.09], DARK, b),
                ], hurt, 1.0);
                if let Some((id, _)) = c.load {
                    let back = Turn::facing(c.ahead).apply([0.0, 0.85, 0.32]);
                    self.cuboid(add(c.pos, back), &Turn::facing(c.ahead), [0.15; 3], id, 1.0, 0x3F);
                }
            }
        }
    }

    pub fn person(&mut self, p: &Shown, pull: f32, swims: bool, now: u32) {
        // Everybody wears another shirt.
        self.human(p.pos, crate::net::server::turned(p.yaw), p.stride, -p.pitch * 0.7, if p.gear { DARK } else { SHIRT + (p.id % 5) as u8 }, None, false, if swims { Pose::Swims((now % 1_000_000) as f32 * 0.0021 + p.id as f32, p.gear) } else if pull > 0.0 { Pose::Aims(-p.pitch, pull) } else { Pose::Walks });
        if p.gear {
            let (nod, sides) = (-p.pitch * 0.7, if length(sub(p.pos, self.eye)) < 14.0 { 14 } else { 7 });
            let on = Stand { pos: p.pos, turn: Turn::facing(crate::net::server::turned(p.yaw)), size: 1.0, hurt: false, sides };
            let (on, nod) = if swims { (lying(on), nod + LEAN * 0.8) } else { (on, nod) };
            self.diving_gear(&on, nod);
        }
    }

    /// With an apron of this material and a straw hat, somebody of a village.
    #[allow(clippy::too_many_arguments)]
    fn human(&mut self, pos: V3, ahead: V3, stride: f32, nod: f32, shirt: u8, apron: Option<u8>, hurt: bool, pose: Pose) {
        let far = length(sub(pos, self.eye));
        let on = Stand { pos, turn: Turn::facing(ahead), size: 1.0, hurt, sides: if far < 14.0 { 12 } else if far < 30.0 { 8 } else { 6 } };
        let (on, nod, stride) = if let Pose::Swims(beat, _) = pose { (lying(on), nod + LEAN * 0.8, beat) } else { (on, nod, stride) };
        // Whoever wears diving gear is in black rubber from head to foot.
        let (hair, arms, trousers) = if shirt == DARK { (DARK, DARK, DARK) } else { (HAIR, SKIN, TROUSERS) };
        let swims = matches!(pose, Pose::Swims(..));
        let phase = stride * 3.0;
        let (step, lift) = sin_cos(phase);
        // The body goes up and down with the steps and turns a little.
        let up = step.abs() * -0.025;
        let on = Stand { pos: add(on.pos, [0.0, up, 0.0]), ..on };
        self.tube(&on, &[
            ([0.0, 0.84, 0.0], 0.15, 0.11),
            ([0.0, 0.93, 0.0], 0.185, 0.13),
            ([0.0, 1.1, 0.0], 0.175, 0.12),
            ([0.0, 1.28, -0.01], 0.215, 0.14),
            ([0.0, 1.4, 0.0], 0.2, 0.12),
            ([0.0, 1.47, 0.0], 0.095, 0.085),
        ], shirt, 0.0);
        self.tube(&on, &[([0.0, 0.91, 0.0], 0.19, 0.137), ([0.0, 0.96, 0.0], 0.187, 0.135)], DARK, 0.0);
        // A head on a neck. It nods around the neck.
        let (s, c) = sin_cos(nod);
        let head = |x: f32, y: f32, z: f32| [x, 1.46 + y * c - z * s, y * s + z * c];
        self.tube(&on, &[([0.0, 1.42, 0.0], 0.065, 0.065), (head(0.0, 0.08, 0.0), 0.06, 0.06)], SKIN, 0.0);
        self.tube(&on, &[
            (head(0.0, 0.045, -0.02), 0.05, 0.055),
            (head(0.0, 0.085, -0.012), 0.092, 0.105),
            (head(0.0, 0.17, 0.0), 0.12, 0.132),
            (head(0.0, 0.25, 0.005), 0.115, 0.13),
            (head(0.0, 0.31, 0.01), 0.07, 0.085),
        ], SKIN, 0.0);
        self.tube(&on, &[
            (head(0.0, 0.13, 0.055), 0.105, 0.09),
            (head(0.0, 0.22, 0.032), 0.129, 0.118),
            (head(0.0, 0.29, 0.012), 0.117, 0.132),
            (head(0.0, 0.345, 0.012), 0.05, 0.06),
        ], hair, 0.03);
        self.bead(&on, head(0.0, 0.16, -0.138), [0.017, 0.026, 0.022], SKIN);
        for side in [-1.0f32, 1.0] {
            self.bead(&on, head(0.045 * side, 0.195, -0.121), [0.019, 0.014, 0.012], block::SNOW);
            self.bead(&on, head(0.045 * side, 0.195, -0.13), [0.009, 0.012, 0.008], DARK);
            self.tube(&on, &[(head(0.022 * side, 0.228, -0.128), 0.006, 0.006), (head(0.07 * side, 0.226, -0.112), 0.005, 0.005)], HAIR, 0.0);
            self.bead(&on, head(0.122 * side, 0.18, 0.01), [0.014, 0.032, 0.022], SKIN);
            // Arms swing against the legs, with a bend in the elbow.
            let mut swing = step * 0.55 * side;
            let mut bend = 0.22 + swing.max(0.0) * 0.5;
            let mut inward = 0.0;
            if swims {
                // Along the body, only a little to steer with.
                (swing, bend, inward) = (step * 0.08 * side - 0.12, 0.1, 0.0);
            }
            if let Pose::Aims(up, pull) = pose {
                // One arm holds the bow, the other draws the string.
                (swing, bend, inward) = if side < 0.0 { (1.5 + up, 0.04, 0.17) } else { (1.25 + up - pull * 0.9, 0.3 + pull * 1.9, 0.06) };
            }
            let (s, c) = sin_cos(swing);
            let shoulder = [0.225 * side, 1.37, 0.0];
            let elbow = add(shoulder, [(0.035 - inward) * side, -0.27 * c, -0.27 * s]);
            let (s, c) = sin_cos(swing + bend);
            let below = |k: f32| add(elbow, [-inward * k * side, -0.25 * k * c, -0.25 * k * s]);
            self.tube(&on, &[(add(shoulder, [-0.03 * side, 0.035, 0.0]), 0.05, 0.055), (shoulder, 0.066, 0.074), (elbow, 0.05, 0.052), (below(0.25), 0.052, 0.054)], shirt, 0.0);
            self.tube(&on, &[(below(0.15), 0.04, 0.042), (below(0.9), 0.031, 0.033), (below(1.08), 0.034, 0.045), (below(1.32), 0.018, 0.028)], arms, 0.0);
            // Legs in trousers and boots.
            let swing = -step * side * if swims { 0.3 } else { 0.55 };
            let forward = lift * -side * 0.9 * (step.abs() < 0.98) as u8 as f32;
            self.leg(&on, [0.095 * side, 0.86, 0.0], 0.8, [0.092, 0.068, 0.056], swing, if stride > 0.0 && !swims { forward } else { 0.0 }, [trousers, DARK]);
            if let Pose::Swims(_, true) = pose {
                // A fin lags behind the beat of its leg.
                let (s, c) = sin_cos(swing);
                let foot = add([0.095 * side, 0.86, 0.0], [0.0, -0.8 * c, -0.8 * s]);
                let (s, c) = sin_cos(swing - lift * side * 0.45);
                let along = |k: f32| add(foot, [0.02 * side * k, -0.44 * k * c, -0.44 * k * s]);
                self.tube(&on, &[(along(-0.1), 0.06, 0.05), (along(0.1), 0.075, 0.035), (along(0.6), 0.1, 0.014), (along(1.0), 0.115, 0.007)], SHIRT + 2, 0.0);
            }
        }
        if let Some(apron) = apron {
            self.tube(&on, &[([0.0, 0.62, -0.035], 0.17, 0.115), ([0.0, 0.9, -0.02], 0.178, 0.132), ([0.0, 1.12, -0.02], 0.15, 0.115), ([0.0, 1.27, -0.035], 0.12, 0.122)], apron, 0.0);
            // The hat has a wide brim that hangs a little.
            self.tube(&on, &[(head(0.0, 0.265, 0.0), 0.29, 0.31), (head(0.0, 0.285, 0.0), 0.27, 0.29), (head(0.0, 0.3, 0.0), 0.135, 0.15), (head(0.0, 0.37, 0.0), 0.125, 0.14), (head(0.0, 0.415, 0.0), 0.07, 0.08)], STRAW, 0.0);
        }
    }
}

/// Turned from upright to a swimmer, around the middle of the body.
fn lying(on: Stand) -> Stand {
    let [x, up, back] = on.turn.0;
    let (s, c) = sin_cos(LEAN);
    let turn = Turn([x, add(scale(up, c), scale(back, -s)), add(scale(back, c), scale(up, s))]);
    let pos = sub(add(on.pos, [0.0, 1.25, 0.0]), turn.apply([0.0, 1.0, 0.0]));
    Stand { pos, turn, ..on }
}
