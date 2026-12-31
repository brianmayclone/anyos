//! The own hands and what they hold while a block is dug, in three
//! dimensions before the eye, and the chips that fly.

use alloc::vec::Vec;

use super::flesh::Stand;
use super::movers::Movers;
use super::swing::{self, Held, Pose, Swing, LONG};
use crate::block;
use crate::math::*;
use crate::survival::Outfit;
use crate::textures::{DARK, METAL, SHIRT, SKIN};
use crate::world::World;

struct Chip {
    pos: V3,
    vel: V3,
    age: f32,
    size: f32,
    id: block::Id,
}

#[derive(Default)]
pub struct Grasp {
    pub swing: Swing,
    /// Direction of the eye, if one looks out of it.
    pub look: Option<V3>,
    pub gear: Outfit,
    pub own: u32,
    /// What was dug last, where, and whether it broke. The block itself is
    /// gone by then.
    pub id: block::Id,
    pub cell: [i32; 3],
    pub broke: bool,
    chips: Vec<Chip>,
    met: u32,
    then: u32,
}

impl Grasp {
    /// See `Swing::dig`.
    pub fn dig(&mut self, cell: [i32; 3], id: block::Id, tool: block::ToolKind, seconds: f32, progress: f32) {
        self.id = if block::material_kind(id) == block::MaterialKind::Liquid { block::CAVE_ICE } else { id };
        (self.cell, self.broke) = (cell, progress >= 1.0);
        self.swing.dig(cell, id, tool, seconds, progress);
    }

    /// Colours of the sleeves and of the hands.
    fn cloth(&self) -> [block::Id; 2] {
        match self.gear {
            Outfit::None => [SHIRT + (self.own % 5) as block::Id, SKIN],
            Outfit::Diving => [DARK, DARK],
            Outfit::Suit => [SHIRT + 2, DARK],
            Outfit::Chitin => [block::COACH, SKIN],
        }
    }

    fn fly(&mut self, dt: f32) {
        for c in &mut self.chips {
            c.age += dt;
            c.vel[1] -= 9.8 * c.size * dt;
            c.pos = add(c.pos, scale(c.vel, dt));
        }
        self.chips.retain(|c| c.age < 0.55);
    }

    fn burst(&mut self, at: V3, look: V3, size: f32, now: u32) {
        let mut random = Random(now | 1);
        for _ in 0..8usize.min(40usize.saturating_sub(self.chips.len())) {
            let vel = add(random.vector(0.9), add(scale(look, -0.7), [0.0, 1.1, 0.0]));
            self.chips.push(Chip { pos: at, vel: scale(vel, size), age: random.unit() * 0.15, size, id: self.id });
        }
    }
}

/// Whether a place is in the open.
fn open(world: &World, p: V3) -> bool {
    let [x, y, z] = cell(p);
    !crate::relief::blocks(world, x, y, z) && crate::relief::buried(world, p).is_none()
}

/// A pose before the eye as a place in the world.
fn stand(eye: V3, view: &Turn, near: f32, pose: &Pose) -> Stand {
    Stand { pos: add(eye, view.apply(scale(pose.at, near))), turn: Turn(pose.turn.0.map(|axis| view.apply(axis))), size: near, hurt: false, sides: 12 }
}

/// Right and left elbow with a pickaxe and with an axe, below the picture.
const ELBOWS: [[V3; 2]; 2] = [[[0.5, -0.9, -0.34], [-0.12, -0.95, -0.34]], [[0.85, -0.7, -0.45], [0.1, -0.95, -0.34]]];

impl Movers {
    /// Everything that is in the own hands.
    pub(super) fn grasp(&mut self, world: &World, now: u32) {
        let mut own = core::mem::take(&mut self.grasp);
        let dt = now.wrapping_sub(core::mem::replace(&mut own.then, now)).min(100) as f32 * 0.001;
        own.swing.step(dt);
        own.fly(dt);
        let struck = own.swing.met != core::mem::replace(&mut own.met, own.swing.met);
        if let Some(look) = own.look.filter(|_| own.swing.shown()) {
            self.mark(super::motion::Whose::Group(7));
            let view = super::bowmen::along(look);
            let away = swing::hidden(own.swing.out);
            let (met, near) = if own.swing.held == Held::Hands { self.digging(&own, &view, away, world) } else { self.striking(&own, &view, away, world) };
            if struck {
                own.burst(add(self.eye, view.apply(scale(met, near * 0.97))), look, near, now);
            }
        }
        self.mark(super::motion::Whose::Group(8));
        for c in &own.chips {
            let (s, cos) = sin_cos(c.age * 14.0 + c.vel[0] * 9.0);
            let turn = Turn([[cos, s, 0.0], [-s, cos, 0.0], [0.0, 0.0, 1.0]]);
            let r = 0.014 * c.size * (1.0 - c.age);
            self.cuboid(c.pos, &turn, [r, r * 0.7, r], c.id, 0.2, 0x3F);
        }
        self.grasp = own;
    }

    fn reach(&self, view: &Turn, world: &World, points: &[V3]) -> f32 {
        swing::nearness(points, |p| open(world, add(self.eye, view.apply(p))))
    }

    /// Both hands on a pickaxe or an axe. Returns what it strikes with.
    fn striking(&mut self, own: &Grasp, view: &Turn, away: V3, world: &World) -> (V3, f32) {
        let mut pose = swing::tool(own.swing.held, own.swing.lifts[0]);
        pose.at = add(pose.at, away);
        let axe = own.swing.held == Held::Axe;
        let tip = if axe { swing::AXE_TIP } else { swing::PICK_TIP };
        let other = if axe { [LONG, 0.0, 0.05] } else { [LONG - 0.06, 0.0, 0.2] };
        let met = pose.point(tip);
        let near = self.reach(view, world, &[met, pose.point(other), pose.point([LONG + 0.03, 0.0, 0.0]), pose.point([LONG * 0.5, 0.0, 0.0])]);
        let on = stand(self.eye, view, near, &pose);
        if axe { self.axe(&on) } else { self.pickaxe(&on) }
        let cloth = own.cloth();
        for (i, along) in [LONG * 0.55, LONG * 0.16].into_iter().enumerate() {
            let side = 1.0 - 2.0 * i as f32;
            let [x, y, z] = pose.turn.0;
            let fist = Pose { at: pose.point([along, 0.0, 0.0]), turn: Turn([x, scale(y, -side), scale(z, -side)]) };
            self.fist(&stand(self.eye, view, near, &fist), side, cloth[1]);
            let wrist = fist.point([-0.012, 0.034, -0.062 * side]);
            self.forearm(view, near, fist.point([-0.004, 0.03, -0.03 * side]), wrist, add(ELBOWS[axe as usize][i], away), cloth);
        }
        (met, near)
    }

    /// Two open hands that dig one after the other.
    fn digging(&mut self, own: &Grasp, view: &Turn, away: V3, world: &World) -> (V3, f32) {
        let poses = [1.0f32, -1.0].map(|side| {
            let pose = swing::hand(side, own.swing.lifts[(side < 0.0) as usize]);
            Pose { at: add(pose.at, away), ..pose }
        });
        let tips = poses.map(|p| p.point(swing::FINGERS));
        let near = self.reach(view, world, &[tips[0], tips[1], poses[0].at, poses[1].at]);
        let cloth = own.cloth();
        for (i, pose) in poses.iter().enumerate() {
            let side = 1.0 - 2.0 * i as f32;
            self.open_hand(&stand(self.eye, view, near, pose), side, 0.55 + 0.5 * own.swing.lifts[i], cloth[1]);
            let elbow = add([0.42 * side, -0.9, -0.3], away);
            self.forearm(view, near, pose.point([0.0, 0.0, -0.01]), pose.point([0.0, 0.0, 0.035]), elbow, cloth);
        }
        (tips[(own.swing.lifts[1] < own.swing.lifts[0]) as usize], near)
    }

    /// From a hand over the wrist to an elbow out of sight.
    fn forearm(&mut self, view: &Turn, near: f32, hand: V3, wrist: V3, elbow: V3, [sleeve, skin]: [block::Id; 2]) {
        let on = stand(self.eye, view, near, &Pose { at: [0.0; 3], turn: Turn::NONE });
        let along = |k: f32| add(scale(wrist, 1.0 - k), scale(elbow, k));
        self.tube(&on, &[(hand, 0.026, 0.024), (wrist, 0.027, 0.025), (along(0.12), 0.03, 0.028), (along(0.4), 0.038, 0.037)], skin, 0.0);
        self.tube(&on, &[(along(0.2), 0.04, 0.038), (along(0.215), 0.045, 0.043), (along(0.25), 0.045, 0.043), (along(0.6), 0.052, 0.052), (along(1.0), 0.056, 0.056)], sleeve, 0.0);
    }

    /// Closed around a handle along x, y is the back of the hand.
    fn fist(&mut self, on: &Stand, side: f32, skin: block::Id) {
        self.tube(on, &[
            ([-0.05, 0.026, -0.012 * side], 0.018, 0.01),
            ([-0.036, 0.03, -0.008 * side], 0.034, 0.018),
            ([0.0, 0.032, -0.004 * side], 0.038, 0.02),
            ([0.034, 0.031, 0.0], 0.034, 0.018),
            ([0.05, 0.027, 0.002 * side], 0.018, 0.01),
        ], skin, 0.0);
        let on = Stand { sides: 8, ..*on };
        for (i, r) in [0.0098f32, 0.0112, 0.0118, 0.0112].into_iter().enumerate() {
            let x = i as f32 * 0.0225 - 0.034;
            let joint = |y: f32, z: f32, k: f32| ([x, y, z * side], r * k, r * k);
            self.tube(&on, &[joint(0.034, 0.018, 0.9), joint(0.025, 0.036, 1.12), joint(0.002, 0.041, 1.0), joint(-0.021, 0.031, 1.04), joint(-0.03, 0.01, 0.95), joint(-0.024, -0.004, 0.6)], skin, 0.0);
        }
        // The thumb goes around the other side and lies on the fingers.
        let joint = |x: f32, y: f32, z: f32, r: f32| ([x, y, z * side], r, r);
        self.tube(&on, &[joint(0.012, 0.03, -0.026, 0.014), joint(0.032, 0.006, -0.032, 0.0135), joint(0.044, -0.018, -0.022, 0.012), joint(0.046, -0.032, -0.002, 0.011), joint(0.045, -0.034, 0.012, 0.006)], skin, 0.0);
    }

    /// Fingers together and bent by `curl`, as if to scoop.
    fn open_hand(&mut self, on: &Stand, side: f32, curl: f32, skin: block::Id) {
        self.tube(on, &[
            ([0.0, 0.0, 0.03], 0.026, 0.024),
            ([0.0, 0.0, -0.005], 0.032, 0.022),
            ([0.0, 0.002, -0.045], 0.043, 0.019),
            ([0.0, 0.001, -0.08], 0.043, 0.016),
            ([0.0, -0.001, -0.094], 0.038, 0.01),
        ], skin, 0.0);
        let on = Stand { sides: 8, ..*on };
        // From the first finger, beside the thumb, to the little one.
        for (i, (long, r)) in [(0.074f32, 0.0108f32), (0.083, 0.0112), (0.077, 0.0106), (0.06, 0.0094)].into_iter().enumerate() {
            let x = (i as f32 - 1.5) * 0.0215 * side;
            let mut at = [x, 0.0, -0.084];
            let mut rings = [(at, r * 1.05, r * 1.05); 5];
            for (n, (part, bend)) in [(0.42f32, 0.35f32), (0.32, 0.85), (0.2, 1.3), (0.08, 1.45)].into_iter().enumerate() {
                let (s, c) = sin_cos(bend * curl);
                at = add(at, [0.0, -s * long * part, -c * long * part]);
                let r = r * [1.0, 0.96, 0.86, 0.5][n];
                rings[n + 1] = (at, r, r);
            }
            self.tube(&on, &rings, skin, 0.0);
        }
        let joint = |x: f32, y: f32, z: f32, r: f32| ([x * -side, y, z], r, r);
        self.tube(&on, &[joint(0.02, -0.006, -0.012, 0.016), joint(0.043, -0.012, -0.036, 0.0145), joint(0.053, -0.02, -0.064, 0.012), joint(0.051, -0.028, -0.086, 0.0105), joint(0.049, -0.031, -0.094, 0.005)], skin, 0.0);
    }

    fn handle(&mut self, on: &Stand) {
        let ring = |x: f32, r: f32| ([x, 0.0, 0.0], r * 1.2, r);
        self.tube(on, &[ring(-0.05, 0.016), ring(-0.035, 0.021), ring(0.0, 0.018), ring(LONG * 0.4, 0.0155), ring(LONG * 0.8, 0.0165), ring(LONG + 0.03, 0.018)], block::WOOD_PLANKS, 0.0);
    }

    fn pickaxe(&mut self, on: &Stand) {
        self.handle(on);
        // Pointed ahead, a narrow blade behind, both bent down to the hands.
        let ring = |z: f32, along: f32, across: f32| ([LONG - z * z * 1.6, 0.0, z], along, across);
        self.tube(on, &[ring(-0.25, 0.003, 0.003), ring(-0.225, 0.009, 0.008), ring(-0.15, 0.017, 0.014), ring(-0.06, 0.024, 0.02), ring(0.0, 0.027, 0.026), ring(0.06, 0.024, 0.02), ring(0.14, 0.015, 0.02), ring(0.2, 0.007, 0.024), ring(0.215, 0.003, 0.024)], METAL, 0.0);
        let eye = |x: f32, r: f32| ([LONG + x, 0.0, 0.0], r, r);
        self.tube(on, &[eye(-0.045, 0.021), eye(-0.035, 0.027), eye(0.028, 0.029), eye(0.034, 0.022)], METAL, 0.0);
    }

    fn axe(&mut self, on: &Stand) {
        self.handle(on);
        let ring = |z: f32, x: f32, along: f32, across: f32| ([LONG - 0.012 + x, 0.0, z], along, across);
        self.tube(on, &[ring(0.052, 0.0, 0.026, 0.018), ring(0.044, 0.0, 0.031, 0.024), ring(0.0, 0.0, 0.032, 0.026), ring(-0.045, -0.002, 0.034, 0.017), ring(-0.085, -0.008, 0.046, 0.0105), ring(-0.112, -0.014, 0.061, 0.0062), ring(-0.13, -0.018, 0.068, 0.002)], METAL, 0.0);
    }
}
