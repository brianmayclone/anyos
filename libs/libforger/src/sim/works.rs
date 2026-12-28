//! Machines at work: belts and rivers carry things and animals along, lifts
//! lift them, goods wagons take what falls into them.

use super::*;
use crate::machines::{self, belt, lift::Cab, wheel};
use crate::physics::bodies::Kind;

/// How far away splashes can be seen.
const SEEN: f32 = 30.0;

/// Whether the axle of a wheel in this cell has something to rest on: a
/// block or a mast beside it, or the bank a step lower.
pub fn axle_rests(world: &World, at: Cell) -> bool {
    let beside = if wheel::along_x(world, at) { [[0, 0, 1], [0, 0, -1]] } else { [[1, 0, 0], [-1, 0, 0]] };
    beside.iter().any(|&s| [0, -1].iter().any(|&up| {
        let [x, y, z] = step(at, s);
        world.is_solid(x, y + up, z)
    }))
}

impl Sim {
    pub(super) fn work_machines(&mut self, people: &[Person], dt: f32) {
        if self.machines.look(&mut self.world, dt) {
            // The bank below an axle does not touch the wheel itself.
            let world = &self.world;
            let loose = |c: &&Cell| world.get_block(c[0], c[1], c[2]) == block::WATER_WHEEL && wheel::known(world, **c) && !axle_rests(world, **c);
            let fallen: Vec<Cell> = world.machines.iter().filter(loose).copied().collect();
            fallen.into_iter().for_each(|c| self.take_down(c));
        }
        // From now on the platforms know their heights themselves.
        self.machines.lifts.told.clear();
        let (world, lifts) = (&self.world, &mut self.machines.lifts);
        let feet: Vec<V3> = people.iter().map(|p| p.pos).collect();
        let others: Vec<V3> = self.life.creatures.iter().map(|c| c.pos).collect();
        lifts.step(world, &feet, &others, dt);
        for c in &mut self.life.creatures {
            if let Some(floor) = lifts.floor(c.pos).filter(|f| c.pos[1] < f + 0.2) {
                (c.pos[1], c.vel[1], c.grounded) = (floor, 0.0, true);
            }
            if let Some(push) = (!world.running.is_empty()).then(|| belt::push(world, c.pos)).flatten() {
                let next = add(c.pos, scale(push, dt));
                let [x, y, z] = cell(add(next, [0.0, 0.3, 0.0]));
                if !world.is_solid(x, y, z) {
                    c.pos = next;
                }
            }
        }
        for (id, at) in self.rails.tip(world) {
            let free = |c: &crate::physics::bodies::Cube| c.kind != Kind::Item || length(sub(c.pos, at)) > 0.42;
            if self.bodies.cubes.iter().all(free) {
                self.bodies.drop_item(id, at);
                if let Some(c) = self.bodies.cubes.last_mut() {
                    c.vel = [0.0; 3];
                }
                self.rails.tipped(at);
            }
        }
        let rails = &mut self.rails;
        self.bodies.cubes.retain_mut(|c| {
            if c.kind == Kind::Chip {
                return true;
            }
            let foot = sub(c.pos, [0.0, c.half * 0.94, 0.0]);
            if let Some(push) = belt::push(world, foot) {
                // Ore from a blast becomes a load.
                c.become_item();
                (c.vel[0], c.vel[2]) = (push[0], push[2]);
            }
            if let Some(floor) = lifts.floor(foot).filter(|f| foot[1] < f + 0.1) {
                (c.pos[1], c.vel) = (floor + c.half * 0.94, [0.0; 3]);
            }
            let [x, y, z] = cell(c.pos);
            if c.kind == Kind::Item && world.get_block(x, y, z) == block::WATER {
                let flow = world.current(x, z);
                [0, 2].iter().for_each(|&k| c.vel[k] += (flow[k] * 2.5) * dt);
            }
            !(c.kind == Kind::Item && c.age > 0.3 && rails.catch(c.pos, c.id))
        });
        // Water drips off the paddles.
        for (&at, &speed) in &world.running {
            if world.get_block(at[0], at[1], at[2]) == block::WATER_WHEEL && people.iter().any(|p| length(sub(p.pos, middle(at))) < SEEN) && self.life.random.unit() < dt * 5.0 {
                self.bodies.chips(block::WATER, wheel::splash(world, at, speed), 3, 1.5);
            }
        }
    }

    /// Somebody on a platform looks up or down and uses it. `None` if there
    /// is no platform or no clear direction.
    pub fn ride_lift(&mut self, pos: V3, pitch: f32) -> Option<bool> {
        if pitch.abs() < 0.45 || self.machines.lifts.under(pos).is_none() {
            return None;
        }
        Some(self.machines.lifts.ride(&self.world, pos, pitch < 0.0))
    }

    pub fn lift_at(&self, pos: V3) -> Option<&Cab> {
        self.machines.lifts.under(pos)
    }

    pub fn carries(&self, feet: V3) -> V3 {
        machines::carries(&self.world, feet)
    }
}
