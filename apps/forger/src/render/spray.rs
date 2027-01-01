//! Water that is thrown or stirred up: drops fly in a bow, stretch with their
//! speed and break on the ground, a fine mist hangs behind them. Snow from a
//! tree falls in lumps that burst on boughs and on the ground.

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
    kind: Kind,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Drop,
    /// Hangs in the air.
    Mist,
    /// Fell from a stone or a bough, and is heard where it lands.
    Drip,
    /// A lump of snow. The first of each slide is heard.
    Lump(bool),
    /// Fine snow, goes with the wind.
    Powder,
}

impl Kind {
    /// Seconds in sight at most.
    fn life(self) -> f32 {
        match self {
            Self::Mist => 0.8,
            Self::Drop | Self::Drip => 1.8,
            Self::Lump(_) => 5.0,
            Self::Powder => 2.2,
        }
    }
}

/// A bit of dust in the colour of what broke.
struct Dust {
    pos: V3,
    vel: V3,
    age: f32,
    size: f32,
    id: block::Id,
}

/// Seconds until dust has settled, and the most of it in the air.
const SETTLES: f32 = 1.6;
const HAZE: usize = 160;

pub struct Spray {
    drops: Vec<Drop>,
    dust: Vec<Dust>,
    random: Random,
    /// Where drops from the ceiling of a cave have landed.
    pub landed: Vec<V3>,
    /// Where snow from a tree has come down.
    pub thumps: Vec<V3>,
    /// The wind takes powder along.
    pub wind: [f32; 2],
}

impl Spray {
    pub fn new(seed: u32) -> Self {
        Self { drops: Vec::new(), dust: Vec::new(), random: Random(seed | 1), landed: Vec::new(), thumps: Vec::new(), wind: [0.0; 2] }
    }

    /// Dust of something that went to pieces.
    pub fn cloud(&mut self, id: block::Id, at: V3, amount: usize) {
        let many = (super::debris::dust(id) * amount as f32 * 0.9) as usize;
        for _ in 0..many.min(18).min(HAZE.saturating_sub(self.dust.len())) {
            let (pos, mut vel) = (add(at, self.random.vector(0.38)), self.random.vector(0.9));
            vel[1] = vel[1].abs() * 0.5 + 0.1;
            let size = 0.13 + 0.17 * self.random.unit();
            self.dust.push(Dust { pos, vel, age: self.random.unit() * 0.25, size, id });
        }
    }

    /// The dust in the air, for each colour apart.
    pub fn clouds(&self) -> Vec<(V3, Vec<Disc>)> {
        let mut all: Vec<(block::Id, Vec<Disc>)> = Vec::new();
        for d in &self.dust {
            let gone = (d.age / SETTLES).clamp(0.0, 1.0);
            let wide = d.size * (1.0 + gone * 1.5);
            let disc = Disc { pos: d.pos, wide, high: wide, light: 1.0, dense: 0.30 * (1.0 - gone) * (d.age * 12.0).min(1.0) };
            match all.iter_mut().find(|(id, _)| *id == d.id) {
                Some((_, discs)) => discs.push(disc),
                None => all.push((d.id, alloc::vec![disc])),
            }
        }
        all.into_iter().map(|(id, discs)| {
            let (r, g, b) = block::block_color(id, false, false);
            // Fine dust is paler than the stuff it comes from.
            ([r, g, b].map(|c| 0.25 + c * 0.9), discs)
        }).collect()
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
            self.drops.push(Drop { pos: add(at, self.random.vector(0.3)), vel, age: 0.0, size, kind: if mist { Kind::Mist } else { Kind::Drop } });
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
            self.drops.push(Drop { pos: at, vel: [0.0; 3], age: 0.0, size: 0.022, kind: Kind::Drip });
        }
    }

    /// Snow slides off a bough: `lumps` of it, and powder around them.
    pub fn slide(&mut self, at: V3, lumps: usize, powder: usize) {
        for i in 0..lumps.min(MOST.saturating_sub(self.drops.len())) {
            let size = 0.04 + 0.12 * self.random.unit() * self.random.unit();
            let pos = add(at, scale(self.random.vector(1.0), 0.38));
            let vel = add(self.random.vector(0.35), [0.0, -0.2, 0.0]);
            self.drops.push(Drop { pos, vel, age: 0.0, size, kind: Kind::Lump(i == 0) });
        }
        (0..powder).for_each(|_| self.powder(at, 0.5, 0.5));
    }

    fn powder(&mut self, at: V3, wide: f32, force: f32) {
        if self.drops.len() < MOST {
            let pos = add(at, self.random.vector(wide));
            let vel = self.random.vector(force);
            let size = 0.12 + 0.28 * self.random.unit();
            self.drops.push(Drop { pos, vel, age: 0.0, size, kind: Kind::Powder });
        }
    }

    pub fn step(&mut self, world: &World, dt: f32) {
        self.landed.clear();
        self.thumps.clear();
        for d in &mut self.dust {
            d.age += dt;
            let slow = 1.0 - (3.0 * dt).min(1.0);
            d.vel = [d.vel[0] * slow + self.wind[0] * 0.4 * dt, d.vel[1] * slow - 0.12 * dt, d.vel[2] * slow + self.wind[1] * 0.4 * dt];
            d.pos = add(d.pos, scale(d.vel, dt));
        }
        self.dust.retain(|d| d.age < SETTLES);
        let (landed, thumps, random, wind) = (&mut self.landed, &mut self.thumps, &mut self.random, self.wind);
        let mut dust = Vec::new();
        self.drops.retain_mut(|d| {
            d.age += dt;
            match d.kind {
                Kind::Mist => {
                    d.vel = scale(d.vel, 1.0 - (3.0 * dt).min(1.0));
                    d.vel[1] -= 0.6 * dt;
                }
                Kind::Powder => {
                    // Sinks slowly and soon moves like the air.
                    let air = [wind[0] * 1.6, -0.55, wind[1] * 1.6];
                    d.vel = add(d.vel, scale(sub(air, d.vel), (1.8 * dt).min(1.0)));
                }
                // The air holds loose snow back more than water.
                Kind::Lump(_) => d.vel = add(d.vel, scale([-d.vel[0], -11.0 - d.vel[1] * 1.5, -d.vel[2]], dt.min(0.1))),
                Kind::Drop | Kind::Drip => d.vel[1] -= 16.0 * dt,
            }
            let before = d.pos;
            d.pos = add(d.pos, scale(d.vel, dt));
            let [x, y, z] = cell(d.pos);
            let id = world.get_block(x, y, z);
            let boughs = block::is_leaves(id);
            let hits = id == block::WATER || block::is_solid(id) && !(boughs && matches!(d.kind, Kind::Lump(_) | Kind::Drip | Kind::Powder));
            match d.kind {
                Kind::Drip if hits => landed.push(d.pos),
                Kind::Lump(first) if hits => {
                    // In front of what it hit, or the dust would be inside.
                    dust.push((before, 0.0, 0.9));
                    if first {
                        thumps.push(d.pos);
                    }
                }
                // Boughs on its way break pieces off and dust.
                Kind::Lump(_) if boughs && random.unit() < dt * 5.0 => {
                    d.size *= 0.8;
                    d.vel = add(scale(d.vel, 0.45), random.vector(0.7));
                    dust.push((d.pos, 0.2, 0.4));
                }
                _ => {}
            }
            d.age < d.kind.life() && (matches!(d.kind, Kind::Mist) || !hits)
        });
        dust.into_iter().for_each(|(at, wide, force)| self.powder(at, wide, force));
    }

    /// How much powder is in the air.
    #[cfg(test)]
    pub fn dust(&self) -> usize {
        self.drops.iter().filter(|d| d.kind == Kind::Powder).count()
    }

    pub fn discs(&self) -> Vec<Disc> {
        let of = |d: &Drop| {
            let quick = (d.vel[1].abs() * 0.09).min(1.2);
            let gone = d.age / d.kind.life();
            let (wide, high, light, dense) = match d.kind {
                Kind::Mist => (1.0, 1.0, 0.95, 0.2 * (1.0 - gone)),
                Kind::Powder => (1.0 + gone, 1.0 + gone, 1.3, 0.42 * (1.0 - gone)),
                Kind::Lump(_) => (1.0, 1.1, 1.45, 0.95),
                Kind::Drop | Kind::Drip => (1.0, 1.2 + quick, 1.35, 0.85),
            };
            Disc { pos: d.pos, wide: d.size * wide, high: d.size * high, light, dense }
        };
        self.drops.iter().map(of).collect()
    }
}
