//! Turning wheels, running belts, the platforms of lifts, and foam that
//! shows where a river flows.

use super::movers::Movers;
use crate::block;
use crate::circuit::AHEAD;
use crate::land::dice;
use crate::machines::{belt, lift::Lifts, wheel};
use crate::math::*;
use crate::mesh::machines as shapes;
use crate::physics::{step, Cell};
use crate::sim::middle;
use crate::world::{World, SEA_LEVEL};

/// How far things are drawn.
const WHEELS: f32 = 140.0;
const BELTS: f32 = 44.0;
/// Foam lies in a field of this many places on each side, so far apart.
const FOAM: i32 = 9;
const APART: i32 = 3;

impl Movers {
    pub(super) fn machines(&mut self, world: &World, lifts: &Lifts, now: u32) {
        let seconds = now as f64 / 1000.0;
        if self.wheel.is_empty() && !world.machines.is_empty() {
            self.wheel = shapes::wheel();
        }
        for &at in &world.machines {
            let far = length(sub(middle(at), self.eye));
            let id = world.get_block(at[0], at[1], at[2]);
            let speed = world.running.get(&at).copied().unwrap_or(0.0);
            match block::item(id) {
                block::WATER_WHEEL if far < WHEELS => {
                    let angle = (seconds * speed as f64 % core::f64::consts::TAU) as f32;
                    let (s, c) = sin_cos(angle);
                    // Around the axle, then the axle across the river.
                    let turn = if wheel::along_x(world, at) {
                        Turn([[c, s, 0.0], [-s, c, 0.0], [0.0, 0.0, 1.0]])
                    } else {
                        Turn([[0.0, s, c], [0.0, c, -s], [-1.0, 0.0, 0.0]])
                    };
                    let mesh = core::mem::take(&mut self.wheel);
                    self.shape(&mesh, middle(at), &turn, 1.0);
                    self.wheel = mesh;
                }
                block::BELT if far < BELTS && speed > 0.0 => {
                    let part = (seconds * belt::SPEED as f64 * 4.0 % 1.0) as f32;
                    shapes::slats(&mut self.vertices, at, block::set(id).map_or(0, |s| s.direction), part);
                }
                block::TAP if far < BELTS && speed > 0.0 => shapes::splash(&mut self.vertices, at, (seconds % 1.0) as f32),
                _ => {}
            }
        }
        for cab in &lifts.cabs {
            for &c in cab.cells.iter().filter(|c| length(sub([c[0] as f32, self.eye[1], c[2] as f32], self.eye)) < WHEELS) {
                shapes::platform(&mut self.vertices, c, cab.height, AHEAD.map(|s| !cab.cells.contains(&step(c, s))));
            }
        }
        self.foam(world, seconds);
    }

    /// Flecks of foam drift down the river and dissolve.
    fn foam(&mut self, world: &World, seconds: f64) {
        let [x0, _, z0] = cell(self.eye).map(|v| v.div_euclid(APART));
        for i in 0..(FOAM * 2 + 1).pow(2) {
            let (gx, gz) = (x0 + i % (FOAM * 2 + 1) - FOAM, z0 + i / (FOAM * 2 + 1) - FOAM);
            let luck = dice(world.seed, gx, gz, 77);
            let (x, z) = (gx * APART + (luck % APART as u32) as i32, gz * APART + (luck / 8 % APART as u32) as i32);
            if world.get_block(x, SEA_LEVEL, z) != block::WATER || world.get_block(x, SEA_LEVEL + 1, z) != block::AIR {
                continue;
            }
            let flow = world.current(x, z);
            if length(flow) < 0.3 {
                continue;
            }
            // Three seconds each, all at another time.
            let t = ((seconds / 3.0 + (luck >> 8 & 255) as f64 / 256.0) % 1.0) as f32;
            let size = (t * (1.0 - t) * 4.0) * (0.05 + (luck >> 16 & 7) as f32 * 0.012);
            for (k, small) in [(0.0, 1.0), (0.21, 0.6), (-0.16, 0.45)] {
                let along = (t - 0.5) * 3.0 + k;
                let p = [x as f32 + 0.5 + flow[0] * along - flow[2] * k * 0.5, 0.0, z as f32 + 0.5 + flow[2] * along + flow[0] * k * 0.5];
                let here: Cell = cell([p[0], SEA_LEVEL as f32 + 0.5, p[2]]);
                if world.get_block(here[0], here[1], here[2]) == block::WATER {
                    self.cuboid([p[0], crate::mesh::SURFACE + world.rise, p[2]], &Turn::facing(flow), [size * small * 0.7, 0.006, size * small * 1.5], block::SNOW, 0.2, 1);
                }
            }
        }
    }
}
