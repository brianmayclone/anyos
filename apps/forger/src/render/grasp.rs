//! The own hands and what they hold while a block is dug, in three
//! dimensions before the eye, and the chips that fly.

use alloc::vec::Vec;

use super::cracks::Surface;
use super::flesh::Stand;
use super::limb::{self, Corner, Limb, Reach};
use super::movers::Movers;
use super::skin::there_and_back;
use super::swing::{self, Held, Pose, Swing, LONG};
use crate::block;
use crate::math::*;
use crate::survival::Outfit;
use crate::textures::{self, DARK, HAND, METAL, SHIRT, SKIN};
use crate::world::World;

/// Part of the work after which a block has cracks.
const SOON: f32 = 0.12;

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
    /// Part of the work on the cell that is done, and the cracks it has.
    pub progress: f32,
    cracked: Option<(([i32; 3], block::Id), Option<Surface>)>,
    /// An open hand and a fist, made for the first picture.
    limbs: Vec<Limb>,
    chips: Vec<Chip>,
    met: u32,
    then: u32,
}

impl Grasp {
    /// See `Swing::dig`.
    pub fn dig(&mut self, cell: [i32; 3], id: block::Id, tool: block::ToolKind, seconds: f32, progress: f32) {
        self.id = if block::material_kind(id) == block::MaterialKind::Liquid { block::CAVE_ICE } else { id };
        (self.cell, self.broke, self.progress) = (cell, progress >= 1.0, progress);
        self.swing.dig(cell, id, tool, seconds, progress);
    }

    /// Colours of the sleeves and of the hands. Without a 3D card the sun is
    /// weaker, there the lighter skin of figures looks right.
    fn cloth(&self, card: bool) -> [block::Id; 2] {
        let hand = if card { HAND } else { SKIN };
        match self.gear {
            Outfit::None => [SHIRT + (self.own % 5) as block::Id, hand],
            Outfit::Diving => [DARK, DARK],
            Outfit::Suit => [SHIRT + 2, DARK],
            Outfit::Chitin => [block::COACH, hand],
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

impl Movers {
    /// Everything that is in the own hands.
    pub(super) fn grasp(&mut self, world: &World, now: u32) {
        let mut own = core::mem::take(&mut self.grasp);
        let dt = now.wrapping_sub(core::mem::replace(&mut own.then, now)).min(100) as f32 * 0.001;
        own.swing.step(dt);
        own.fly(dt);
        if own.limbs.is_empty() && own.look.is_some() {
            own.limbs.extend([false, true].map(|closed| Limb::new(closed, libgl_client::get_hw_backend())));
        }
        let struck = own.swing.met != core::mem::replace(&mut own.met, own.swing.met);
        if let Some(look) = own.look.filter(|_| own.swing.shown()) {
            self.mark(super::motion::Whose::Group(7));
            self.grains.wet = self.damp.own;
            let view = super::bowmen::along(look);
            let away = swing::hidden(own.swing.out);
            let (met, near) = if own.swing.held == Held::Hands { self.digging(&own, &view, away, world) } else { self.striking(&own, &view, away, world) };
            if struck {
                own.burst(add(self.eye, view.apply(scale(met, near * 0.97))), look, near, now);
            }
        }
        self.mark(super::motion::Whose::Group(8));
        self.cracks(&mut own, world);
        for c in &own.chips {
            let (s, cos) = sin_cos(c.age * 14.0 + c.vel[0] * 9.0);
            let turn = Turn([[cos, s, 0.0], [-s, cos, 0.0], [0.0, 0.0, 1.0]]);
            self.fragment(c.pos, &turn, 0.02 * c.size * (1.0 - c.age), c.id, (c.vel[0] * 1e4) as i32 as u32);
        }
        self.grasp = own;
    }

    /// Cracks in what is hard, from soon after the first blow on.
    fn cracks(&mut self, own: &mut Grasp, world: &World) {
        let hard = matches!(block::material_kind(own.id), block::MaterialKind::Stone | block::MaterialKind::Metal | block::MaterialKind::Wood) || block::is_glass(own.id);
        if own.progress <= 0.0 || own.cracked.as_ref().is_some_and(|c| c.0 != (own.cell, own.id)) {
            own.cracked = None;
        }
        let Some(look) = own.look.filter(|_| hard && own.progress > SOON) else { return };
        // The mesh of the chunk is made once more, as only the card has it.
        let (_, on) = own.cracked.get_or_insert_with(|| {
            let mesh = crate::mesh::viewed(world, own.cell[0] >> 4, own.cell[2] >> 4, true);
            ((own.cell, own.id), Surface::new(&mesh.vertices, own.cell, self.eye, look))
        });
        let (u0, v0, u1, v1) = textures::block_uv(DARK);
        let uv = [-(u0 + u1) * 0.5, (v0 + v1) * 0.5];
        if let Some(on) = on {
            on.open((own.progress - SOON) / (1.0 - SOON), |t, n| t.iter().for_each(|p| self.vertex(*p, uv, 0.5, n, 0.0)));
        }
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
        let arms = limb::holding(pose.at, pose.turn.0[0], LONG, away);
        self.arms(own, view, near, &arms, true);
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
        let arms = limb::scooping(poses.map(|p| (p.at, p.turn)), away);
        self.arms(own, view, near, &arms, false);
        (tips[(own.swing.lifts[1] < own.swing.lifts[0]) as usize], near)
    }

    /// Both arms with their sleeves.
    fn arms(&mut self, own: &Grasp, view: &Turn, near: f32, arms: &[Reach; 2], closed: bool) {
        let [sleeve, skin] = own.cloth(libgl_client::get_hw_backend());
        let limb = &own.limbs[closed as usize];
        for arm in arms {
            self.limb(view, near, arm, &limb.skin, skin);
            self.limb(view, near, arm, &limb.sleeve, sleeve);
        }
    }

    fn limb(&mut self, view: &Turn, near: f32, arm: &Reach, mesh: &[Corner], id: block::Id) {
        let (u0, v0, u1, v1) = textures::block_uv(id);
        let eye = self.eye;
        self.vertices.reserve(mesh.len() * crate::mesh::FLOATS_PER_VERTEX);
        for t in mesh.chunks_exact(3) {
            // The mirror picture goes around the other way.
            for i in if arm.side > 0.0 { [0, 1, 2] } else { [0, 2, 1] } {
                let (p, out, light) = t[i];
                let (at, n) = arm.place(p, out);
                let uv = [-(u0 + (u1 - u0) * there_and_back(p[2] * 1.6)), v0 + (v1 - v0) * there_and_back((p[0] + p[1]) * 5.0 + 0.5)];
                self.vertex(add(eye, view.apply(scale(at, near))), uv, light, view.apply(n), 0.0);
            }
        }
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
