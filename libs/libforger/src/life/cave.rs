//! Life in caves: bats that hang from the ceiling by day and hunt at night,
//! and pale things that swim in lakes no light has ever reached.

use super::spider::buried;
use super::{Creature, Life, Person, Species};
use crate::block;
use crate::land::karst::{self, Kind};
use crate::math::*;
use crate::world::{World, SEA_LEVEL};

/// Bats around everybody at once, and swimmers in a lake.
const COLONY: usize = 9;
const SHOAL: usize = 4;
/// Somebody this close wakes a bat, more slowly the quieter it is.
const WAKES: f32 = 4.5;
/// Seconds one flies until it looks for a ceiling again.
const FLIES: f32 = 9.0;

impl Species {
    /// Neither walks nor grazes.
    pub fn is_adrift(self) -> bool {
        matches!(self, Self::Bat | Self::Olm | Self::Blindfish)
    }
}

/// Whether a bat can hang below this cell.
fn roost(world: &World, [x, y, z]: [i32; 3]) -> bool {
    let id = world.get_block(x, y + 1, z);
    world.get_block(x, y, z) == block::AIR && world.get_block(x, y - 1, z) == block::AIR && block::is_solid(id) && !block::is_shaped(id)
}

impl Creature {
    /// A bat that sleeps. Everybody sees it, for it does not move.
    pub fn roosts(&self) -> bool {
        self.species == Species::Bat && self.still > 0.3 && !self.is_down()
    }

    /// The tips of the folded wings just touch the ceiling.
    fn perch(&mut self, ceiling: i32) {
        let scale = if self.farm.genes.female { 1.0 } else { 1.08 };
        self.pos[1] = ceiling as f32 - self.size().1 * scale;
    }

    /// Fly or swim on, and turn where there is no way.
    pub(super) fn drift(&mut self, world: &World, people: &[Person], dark: bool, random: &mut Random, dt: f32) {
        self.hurt += dt;
        self.mind.age += dt;
        self.grounded = false;
        let bat = self.species == Species::Bat;
        let here = cell(add(self.pos, [0.0, 0.1, 0.0]));
        let below = buried(world, self.pos);
        if bat && self.vel == [0.0; 3] {
            let near = people.iter().any(|p| length(sub(p.pos, self.pos)) < WAKES) && random.unit() < dt * 1.5;
            if self.hurt > 1.0 && roost(world, here) && !near && !(dark && random.unit() < dt * 0.05) {
                return;
            }
            self.mind.age = 0.0;
        }
        if bat && self.mind.age > FLIES && !dark && roost(world, here) {
            // Feet to the ceiling.
            self.perch(here[1] + 1);
            self.vel = [0.0; 3];
            return;
        }
        let free = |p: V3| {
            let [x, y, z] = cell(p);
            let id = world.get_block(x, y, z);
            if bat { !block::is_solid(id) && !matches!(id, block::WATER | block::LAVA) && world.is_loaded(x, z) } else { id == block::WATER }
        };
        let speed = self.species.speed() * if self.hurt < 3.0 { 1.8 } else { 1.0 };
        // Never quite straight on.
        let turn = random.around(1.0) * if bat { 9.0 } else { 3.0 } * dt;
        let (s, k) = sin_cos(turn);
        let [ax, _, az] = self.ahead;
        self.ahead = normalize([ax * k - az * s, 0.0, ax * s + az * k]);
        let clock = self.mind.age + self.id as f32 * 1.7;
        let rise = match () {
            _ if !bat => sin_cos(clock * 0.6).0 * 0.12,
            // Out at night, up to the ceiling when it is tired.
            _ if !below && self.pos[1] < world.top(here[0], here[2]).max(SEA_LEVEL) as f32 + 5.0 => 0.7,
            _ if !below && self.pos[1] > world.top(here[0], here[2]).max(SEA_LEVEL) as f32 + 14.0 => -0.5,
            _ if below && self.mind.age > FLIES => 0.6,
            _ => sin_cos(clock * 2.3).0 * 0.4,
        };
        let want = scale([self.ahead[0], rise, self.ahead[2]], speed);
        self.vel = add(self.vel, scale(sub(want, self.vel), (dt * 5.0).min(1.0)));
        let reach = self.size().0 + 0.15;
        for axis in [1, 0, 2] {
            let mut next = self.pos;
            next[axis] += self.vel[axis] * dt;
            let mut feels = add(next, [0.0, self.size().1 * 0.5, 0.0]);
            feels[axis] += if self.vel[axis] < 0.0 { -reach } else { reach };
            if free(feels) || !free(add(self.pos, [0.0, self.size().1 * 0.5, 0.0])) && bat {
                self.pos = next;
            } else {
                self.vel[axis] = 0.0;
                if axis != 1 {
                    // Somewhere else, not back and forth.
                    self.ahead = normalize([random.around(1.0), 0.0, random.around(1.0) + 0.001]);
                }
            }
        }
        self.stride += length(self.vel) * dt;
    }
}

impl Life {
    /// Bats and swimmers come to where somebody is.
    pub(super) fn haunt(&mut self, world: &World, people: &[Person], dark: bool) {
        if world.land < karst::SINCE || people.is_empty() {
            return;
        }
        let who = people[self.random.next() as usize % people.len()];
        let deep = buried(world, who.pos);
        let bats = self.creatures.iter().filter(|c| c.species == Species::Bat).count();
        if bats < COLONY && deep {
            for _ in 0..6 {
                let [x, y, z] = self.around(who.pos, 7.0, 26.0);
                let Some(up) = (y - 3..y + 16).find(|&up| roost(world, [x, up, z])).filter(|&up| buried(world, [x as f32, up as f32, z as f32])) else { continue };
                // They hang close together.
                for (dx, dz) in [(0, 0), (1, 0), (0, 1)] {
                    if roost(world, [x + dx, up, z + dz]) {
                        let bat = self.add(Species::Bat, [(x + dx) as f32 + 0.5, up as f32, (z + dz) as f32 + 0.5]);
                        bat.perch(up + 1);
                        bat.still = 1.0;
                    }
                }
                break;
            }
        } else if bats < COLONY / 2 && dark && !self.winter && self.random.next() % 6 == 0 {
            let [x, _, z] = self.around(who.pos, 18.0, 40.0);
            if world.is_loaded(x, z) {
                let y = world.top(x, z).max(SEA_LEVEL) as f32 + 8.0;
                self.add(Species::Bat, [x as f32 + 0.5, y, z as f32 + 0.5]).vel = [1.0, 0.0, 0.0];
            }
        }
        let [x, _, z] = cell(who.pos);
        let Some(lake) = world.lines.find(x, z).filter(|f| matches!(f.kind, Kind::Lake | Kind::Siphon)) else { return };
        let middle = lake.at.map(|v| v as f32 + 0.5);
        let near = |c: &&Creature| matches!(c.species, Species::Olm | Species::Blindfish) && length(sub(c.pos, middle)) < 24.0;
        if length(sub(middle, who.pos)) > 44.0 || self.creatures.iter().filter(near).count() >= SHOAL {
            return;
        }
        let at = self.around(middle, 0.0, 6.0);
        let Some(y) = (lake.at[1] - 2..=lake.at[1]).find(|&y| world.get_block(at[0], y, at[2]) == block::WATER) else { return };
        let species = if self.random.next() % 3 == 0 { Species::Olm } else { Species::Blindfish };
        self.add(species, [at[0] as f32 + 0.5, y as f32 + 0.3, at[2] as f32 + 0.5]);
    }

    fn around(&mut self, pos: V3, near: f32, far: f32) -> [i32; 3] {
        let side = normalize([self.random.around(1.0), 0.0, self.random.around(1.0) + 0.001]);
        cell(add(pos, scale(side, near + self.random.unit() * (far - near))))
    }
}
