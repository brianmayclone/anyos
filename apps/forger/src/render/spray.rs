//! Water that is thrown or stirred up: drops fly in a bow, stretch with their
//! speed and break on the ground, a fine mist hangs behind them.

use alloc::vec::Vec;

use super::smoke::{Disc, Smoke};
use crate::block;
use crate::math::*;
use crate::world::World;

const MOST: usize = 500;
/// Drops for one chip of other materials.
const EACH: usize = 7;
/// From this amount on it has met fire.
pub const HISSES: usize = 20;

struct Drop {
    pos: V3,
    vel: V3,
    age: f32,
    size: f32,
    /// Mist hangs in the air.
    mist: bool,
    /// Fell from a stone, and is heard where it lands.
    drips: bool,
}

pub struct Spray {
    drops: Vec<Drop>,
    random: Random,
    /// Where drops from the ceiling of a cave have landed.
    pub landed: Vec<V3>,
}

impl Spray {
    pub fn new(seed: u32) -> Self {
        Self { drops: Vec::new(), random: Random(seed | 1), landed: Vec::new() }
    }

    /// Water breaks up at a place. Where it meets fire, steam rises.
    pub fn burst(&mut self, at: V3, amount: usize, force: f32, smoke: &mut Smoke) {
        for i in 0..amount * EACH {
            if self.drops.len() >= MOST {
                break;
            }
            let mist = i % 5 == 0;
            let mut vel = self.random.vector(force * if mist { 0.4 } else { 1.0 });
            vel[1] = vel[1].abs() * 0.9 + force * 0.25;
            let size = if mist { 0.1 + self.random.unit() * 0.12 } else { 0.012 + self.random.unit() * self.random.unit() * 0.04 };
            self.drops.push(Drop { pos: add(at, self.random.vector(0.3)), vel, age: 0.0, size, mist, drips: false });
        }
        if amount >= HISSES {
            smoke.steam(at, 12);
        }
    }

    /// From zero to one, for all that is decided by the way.
    pub fn chance(&mut self) -> f32 {
        self.random.unit()
    }

    /// One drop lets go.
    pub fn drip(&mut self, at: V3) {
        if self.drops.len() < MOST {
            self.drops.push(Drop { pos: at, vel: [0.0; 3], age: 0.0, size: 0.022, mist: false, drips: true });
        }
    }

    pub fn step(&mut self, world: &World, dt: f32) {
        self.landed.clear();
        let landed = &mut self.landed;
        self.drops.retain_mut(|d| {
            d.age += dt;
            if d.mist {
                d.vel = scale(d.vel, 1.0 - (3.0 * dt).min(1.0));
                d.vel[1] -= 0.6 * dt;
            } else {
                d.vel[1] -= 16.0 * dt;
            }
            d.pos = add(d.pos, scale(d.vel, dt));
            let [x, y, z] = cell(d.pos);
            let id = world.get_block(x, y, z);
            let hits = id == block::WATER || block::is_solid(id);
            if d.drips && hits {
                landed.push(d.pos);
            }
            d.age < if d.mist { 0.8 } else { 1.8 } && (d.mist || !hits)
        });
    }

    pub fn discs(&self) -> Vec<Disc> {
        let of = |d: &Drop| {
            let quick = (d.vel[1].abs() * 0.09).min(1.2);
            let dense = if d.mist { 0.2 * (1.0 - d.age / 0.8) } else { 0.85 };
            Disc { pos: d.pos, wide: d.size, high: d.size * if d.mist { 1.0 } else { 1.2 + quick }, light: if d.mist { 0.95 } else { 1.35 }, dense }
        };
        self.drops.iter().map(of).collect()
    }
}
