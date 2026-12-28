//! Turning wheels, running belts and the platforms of lifts.

use super::movers::Movers;
use crate::block;
use crate::circuit::AHEAD;
use crate::machines::{belt, lift::Lifts, wheel};
use crate::math::*;
use crate::mesh::machines as shapes;
use crate::physics::step;
use crate::sim::middle;
use crate::world::World;

/// How far things are drawn.
const WHEELS: f32 = 140.0;
const BELTS: f32 = 44.0;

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
        self.froth(world, seconds);
    }
}
