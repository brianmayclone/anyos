//! Froth that drifts down a river and shows how it flows: small groups of
//! bubbles that come up, spread and burst.

use super::movers::Movers;
use crate::block;
use crate::land::dice;
use crate::math::*;
use crate::textures::{self, Face};
use crate::world::{World, SEA_LEVEL};

/// Places for it on each side of the eye, so far apart.
const FIELD: i32 = 9;
const APART: i32 = 3;
/// Bubbles in a group, and seconds until all have burst.
const BUBBLES: u32 = 11;
const LASTS: f64 = 3.0;

/// A bubble of a group at a time from 0 to 1: along the river, across it, and
/// its radius.
fn bubble(luck: u32, i: u32, t: f32) -> [f32; 3] {
    let own = dice(luck, i as i32, 0, 78);
    let part = |shift: u32| (own >> shift & 255) as f32 / 255.0;
    let (s, c) = sin_cos(part(0) * core::f32::consts::TAU);
    // Most are close together, the river pulls the group apart.
    let far = part(8) * part(8) * (0.13 + 0.2 * t) + 0.025 * (i % 3) as f32;
    // Each has its own time to burst.
    let ends = 0.55 + 0.45 * part(16);
    let size = (t * 6.0).min(1.0) * ((ends - t) * 9.0).clamp(0.0, 1.0);
    [c * far * (1.4 + 1.6 * t), s * far, (0.017 + 0.036 * part(24) * part(24)) * size]
}

impl Movers {
    pub(super) fn froth(&mut self, world: &World, seconds: f64) {
        let [x0, _, z0] = cell(self.eye).map(|v| v.div_euclid(APART));
        let (u0, v0, u1, v1) = textures::block_uv(textures::face_block_id(block::SNOW, Face::Top));
        let uv = [-(u0 + u1) * 0.5, (v0 + v1) * 0.5];
        for i in 0..(FIELD * 2 + 1).pow(2) {
            let (gx, gz) = (x0 + i % (FIELD * 2 + 1) - FIELD, z0 + i / (FIELD * 2 + 1) - FIELD);
            let luck = dice(world.seed, gx, gz, 77);
            let (x, z) = (gx * APART + (luck % APART as u32) as i32, gz * APART + (luck / 8 % APART as u32) as i32);
            if world.get_block(x, SEA_LEVEL, z) != block::WATER || world.get_block(x, SEA_LEVEL + 1, z) != block::AIR {
                continue;
            }
            let flow = world.current(x, z);
            if length(flow) < 0.3 {
                continue;
            }
            // All at another time.
            let t = ((seconds / LASTS + (luck >> 8 & 255) as f64 / 256.0) % 1.0) as f32;
            for k in 0..BUBBLES {
                let [along, aside, radius] = bubble(luck, k, t);
                if radius < 0.002 {
                    continue;
                }
                let along = (t - 0.5) * 3.0 + along;
                let p = [x as f32 + 0.5 + flow[0] * along - flow[2] * aside, crate::mesh::SURFACE + world.rise + 0.004, z as f32 + 0.5 + flow[2] * along + flow[0] * aside];
                let here = cell([p[0], SEA_LEVEL as f32 + 0.5, p[2]]);
                if world.get_block(here[0], here[1], here[2]) != block::WATER {
                    continue;
                }
                let rim = |n: i32| {
                    let (s, c) = sin_cos(n as f32 * core::f32::consts::TAU / 6.0);
                    add(p, [c * radius, 0.0, -s * radius])
                };
                for n in 1..5 {
                    for corner in [rim(0), rim(n), rim(n + 1)] {
                        self.vertex(corner, uv, 0.95, [0.0, 1.0, 0.0], 0.0);
                    }
                }
            }
        }
    }
}
