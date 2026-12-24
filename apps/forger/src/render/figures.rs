//! Creatures and players, built from boxes with moving limbs.

use super::movers::Movers;
use crate::block;
use crate::life::{Creature, Species};
use crate::math::*;
use crate::session::Shown;
use crate::textures::{DARK, FLAME, FUR, GLOW, HAIR, HUSK, METAL, RED, SHIRT, SKIN, TROUSERS, WOOL};

/// A box of a figure. It hangs from `at` when it swings, else it is centred.
struct Part {
    at: V3,
    half: V3,
    id: u8,
    /// Swing with the walk, in radians, or the nod of a head.
    swing: f32,
    hangs: bool,
}

const fn fixed(at: V3, half: V3, id: u8) -> Part {
    Part { at, half, id, swing: 0.0, hangs: false }
}

const fn limb(at: V3, half: V3, id: u8, swing: f32) -> Part {
    Part { at, half, id, swing, hangs: true }
}

/// Leaned around the axis from left to right, on top of a direction.
fn lean(base: &Turn, angle: f32) -> Turn {
    let (s, c) = sin_cos(angle);
    Turn([base.0[0], base.apply([0.0, c, s]), base.apply([0.0, -s, c])])
}

impl Movers {
    fn figure(&mut self, pos: V3, ahead: V3, parts: &[Part], hurt: bool) {
        let base = Turn::facing(ahead);
        for p in parts {
            let turn = lean(&base, p.swing);
            let joint = add(pos, base.apply(p.at));
            let middle = if p.hangs { add(joint, turn.apply([0.0, -p.half[1], 0.0])) } else { joint };
            let id = if hurt { RED } else { p.id };
            // Small boxes show a part of the tile, so the grain keeps its size.
            let size = (p.half[0].max(p.half[1]).max(p.half[2]) * 2.0).clamp(0.2, 1.0);
            self.cuboid(middle, &turn, p.half, id, size, 0x3F);
        }
    }

    pub fn creature(&mut self, c: &Creature) {
        let hurt = c.hurt < 0.25;
        let step = sin_cos(c.stride * 4.2).0;
        let (a, b) = (step * 0.6, -step * 0.6);
        match c.species {
            Species::Woolly => {
                self.figure(c.pos, c.ahead, &[
                    fixed([0.0, 0.78, 0.06], [0.36, 0.32, 0.5], WOOL),
                    fixed([0.0, 1.06, 0.0], [0.27, 0.08, 0.38], WOOL),
                    fixed([0.0, 1.0, -0.6], [0.19, 0.2, 0.2], SKIN),
                    fixed([0.0, 1.2, -0.55], [0.2, 0.07, 0.17], WOOL),
                    fixed([-0.25, 1.05, -0.52], [0.07, 0.04, 0.06], HAIR),
                    fixed([0.25, 1.05, -0.52], [0.07, 0.04, 0.06], HAIR),
                    fixed([-0.1, 1.05, -0.8], [0.03, 0.035, 0.012], DARK),
                    fixed([0.1, 1.05, -0.8], [0.03, 0.035, 0.012], DARK),
                    limb([-0.2, 0.5, -0.28], [0.08, 0.25, 0.08], HAIR, a),
                    limb([0.2, 0.5, -0.28], [0.08, 0.25, 0.08], HAIR, b),
                    limb([-0.2, 0.5, 0.38], [0.08, 0.25, 0.08], HAIR, b),
                    limb([0.2, 0.5, 0.38], [0.08, 0.25, 0.08], HAIR, a),
                ], hurt);
            }
            Species::Hopper => {
                let hop = [c.pos[0], c.pos[1] + step.abs() * 0.12, c.pos[2]];
                self.figure(hop, c.ahead, &[
                    fixed([0.0, 0.2, 0.05], [0.13, 0.13, 0.19], FUR),
                    fixed([0.0, 0.36, -0.17], [0.1, 0.1, 0.1], FUR),
                    fixed([-0.05, 0.56, -0.14], [0.025, 0.13, 0.02], SKIN),
                    fixed([0.05, 0.56, -0.14], [0.025, 0.13, 0.02], SKIN),
                    fixed([0.0, 0.22, 0.27], [0.06, 0.06, 0.05], WOOL),
                    fixed([-0.055, 0.38, -0.272], [0.018, 0.022, 0.008], DARK),
                    fixed([0.055, 0.38, -0.272], [0.018, 0.022, 0.008], DARK),
                    limb([-0.09, 0.11, 0.1], [0.04, 0.055, 0.09], SKIN, a),
                    limb([0.09, 0.11, 0.1], [0.04, 0.055, 0.09], SKIN, a),
                ], hurt);
            }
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
                ], hurt);
            }
            Species::Villager => {
                let n = c.master;
                self.human(c.pos, c.ahead, c.stride, 0.0, SHIRT + (n % 5) as u8, Some([WOOL, FUR, HAIR][n as usize % 3]), hurt);
            }
            Species::Helper => {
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
                ], hurt);
                if let Some((id, _)) = c.load {
                    let back = Turn::facing(c.ahead).apply([0.0, 0.85, 0.32]);
                    self.cuboid(add(c.pos, back), &Turn::facing(c.ahead), [0.15; 3], id, 1.0, 0x3F);
                }
            }
        }
    }

    pub fn person(&mut self, p: &Shown) {
        // Everybody wears another shirt.
        self.human(p.pos, crate::net::server::turned(p.yaw), p.stride, -p.pitch * 0.7, SHIRT + (p.id % 5) as u8, None, false);
    }

    /// With an apron of this material and a straw hat, somebody of a village.
    #[allow(clippy::too_many_arguments)]
    fn human(&mut self, pos: V3, ahead: V3, stride: f32, nod: f32, shirt: u8, apron: Option<u8>, hurt: bool) {
        let step = sin_cos(stride * 3.0).0 * 0.7;
        let (s, c) = sin_cos(nod);
        // The face moves with the head.
        let face = |x: f32, y: f32, z: f32| [x, 1.6 + y * c - z * s, y * s + z * c];
        let on_head = |at: V3, half: V3, id: u8| Part { at, half, id, swing: nod, hangs: false };
        self.figure(pos, ahead, &[
            fixed([0.0, 1.08, 0.0], [0.24, 0.33, 0.14], shirt),
            fixed([0.0, 0.74, 0.0], [0.245, 0.04, 0.145], DARK),
            on_head(face(0.0, 0.0, 0.0), [0.19, 0.19, 0.19], SKIN),
            on_head(face(0.0, 0.15, 0.02), [0.205, 0.07, 0.2], HAIR),
            on_head(face(-0.08, 0.02, -0.195), [0.03, 0.03, 0.01], DARK),
            on_head(face(0.08, 0.02, -0.195), [0.03, 0.03, 0.01], DARK),
            limb([-0.32, 1.38, 0.0], [0.075, 0.33, 0.085], shirt, -step),
            limb([0.32, 1.38, 0.0], [0.075, 0.33, 0.085], shirt, step),
            limb([-0.12, 0.72, 0.0], [0.1, 0.36, 0.11], TROUSERS, step),
            limb([0.12, 0.72, 0.0], [0.1, 0.36, 0.11], TROUSERS, -step),
        ], hurt);
        if let Some(apron) = apron {
            self.figure(pos, ahead, &[
                fixed([0.0, 0.92, -0.15], [0.19, 0.36, 0.015], apron),
                on_head(face(0.0, 0.205, 0.0), [0.33, 0.018, 0.33], block::SANDSTONE),
                on_head(face(0.0, 0.27, 0.0), [0.18, 0.06, 0.18], block::SANDSTONE),
            ], hurt);
        }
    }
}
