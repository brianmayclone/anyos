//! Fire: it needs something to burn and air, climbs faster than it creeps,
//! runs with the wind and dies in water, rain and closed rooms. Rules only.

#[path = "fire/bucket.rs"]
pub mod bucket;

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use crate::block::{self, *};
use crate::math::*;
use crate::physics::{step, Cell, SIDES};
use crate::world::World;

/// Cells that burn at the same time, a forest does not stop the game.
pub const MOST: usize = 220;
/// Seconds between two looks at the neighbours.
const BEAT: f32 = 0.25;
/// Seconds until a flame has its full size.
const GROWS: f32 = 2.5;

/// How easily something catches fire, how long it burns and what is left.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Fuel {
    pub eager: f32,
    pub lasts: f32,
    pub leaves: block::Id,
}

pub fn fuel(id: block::Id) -> Option<Fuel> {
    let of = |eager, lasts, leaves| Some(Fuel { eager, lasts, leaves });
    match block::item(id) {
        LEAVES => of(0.50, 6.0, AIR),
        // Resin.
        NEEDLES => of(0.70, 5.0, AIR),
        HAY => of(0.80, 12.0, AIR),
        WHEAT => of(0.75, 4.0, AIR),
        SAPLING | PINE_SAPLING => of(0.40, 5.0, AIR),
        WOOL => of(0.45, 9.0, AIR),
        id if is_flower(id) => of(0.65, 3.0, AIR),
        id if dyed(id).is_some() => of(0.45, 9.0, AIR),
        HIVE | NEST => of(0.30, 14.0, AIR),
        SHED..=SHED_HUGE => of(0.70, 5.0, AIR),
        // Only the blades burn, the earth stays.
        GRASS => of(0.45, 6.0, DIRT),
        WOOD_PLANKS | WORKBENCH | DOOR | BED | TABLE | CHAIR | SHELF | LADDER | FENCE | PADDOCK | STAKE => of(0.28, 22.0, AIR),
        WOOD_LOG => of(0.14, 45.0, AIR),
        _ => None,
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Flame {
    /// What stood here when it caught fire.
    id: block::Id,
    pub age: f32,
    left: f32,
}

impl Flame {
    /// One a server tells about.
    pub fn shown(size: f32) -> Self {
        Self { id: AIR, age: GROWS * size, left: 9.0 }
    }

    /// How far it has turned to coal, 0 to 1.
    pub fn charred(&self) -> f32 {
        self.age / (self.age + self.left).max(0.1)
    }

    /// From a first tongue to the full fire and down to embers.
    pub fn size(&self) -> f32 {
        (self.age / GROWS).min(1.0) * (self.left / 3.0).clamp(0.15, 1.0)
    }
}

/// The air around a fire.
#[derive(Clone, Copy, Debug)]
pub struct Air {
    /// Level, a strong wind is 1 long.
    pub wind: [f32; 2],
    /// How wet everything is, and how hard it rains or snows now.
    pub wet: f32,
    pub fall: f32,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Sign {
    /// It has burnt down and becomes this.
    Burnt(Cell, block::Id),
    /// Water or rain put it out.
    Out(Cell),
    /// Fire has reached a charge.
    Charge(Cell),
}

pub struct Fire {
    pub flames: BTreeMap<Cell, Flame>,
    random: Random,
    wait: f32,
    /// Until what has burnt down is cleared away, together for the picture.
    clear: f32,
}

fn at(world: &World, [x, y, z]: Cell) -> block::Id {
    world.get_block(x, y, z)
}

/// Fire breathes through what is not a full block.
fn breathes(world: &World, cell: Cell) -> bool {
    SIDES.iter().any(|s| {
        let id = at(world, step(cell, *s));
        id != WATER && !block::is_solid(id)
    })
}

fn drowned(world: &World, cell: Cell) -> bool {
    SIDES.iter().any(|s| s[1] >= 0 && at(world, step(cell, *s)) == WATER)
}

/// Nothing but air up to the sky.
fn open(world: &World, [x, y, z]: Cell) -> bool {
    world.top(x, z) <= y
}

impl Fire {
    pub fn new(seed: u32) -> Self {
        Self { flames: BTreeMap::new(), random: Random(seed ^ 0xF1AE), wait: 0.0, clear: 0.0 }
    }

    /// Set fire to a cell. False if it does not burn there.
    pub fn light(&mut self, world: &World, cell: Cell) -> bool {
        let id = at(world, cell);
        let Some(fuel) = fuel(id) else { return false };
        if self.flames.len() >= MOST || self.flames.contains_key(&cell) || world.keeps(cell) || !breathes(world, cell) || drowned(world, cell) {
            return false;
        }
        let left = fuel.lasts * (0.8 + self.random.unit() * 0.5);
        self.flames.insert(cell, Flame { id, age: 0.0, left });
        true
    }

    /// Water on a place. Returns how many flames it took.
    pub fn douse(&mut self, middle: V3, reach: f32) -> usize {
        let before = self.flames.len();
        self.flames.retain(|c, _| length(sub(c.map(|v| v as f32 + 0.5), middle)) > reach);
        before - self.flames.len()
    }

    /// What somebody standing here gets of it, about 1 inside a full fire.
    pub fn heat(&self, pos: V3) -> f32 {
        let [x, y, z] = cell(pos);
        let near = self.flames.range([x - 2, i32::MIN, i32::MIN]..=[x + 2, i32::MAX, i32::MAX]);
        let near = near.filter(|(c, _)| (c[1] - y).abs() <= 3 && (c[2] - z).abs() <= 2);
        near.map(|(c, f)| {
            // Heat rises.
            let way = sub(add(pos, [0.0, 0.8, 0.0]), c.map(|v| v as f32 + 0.5));
            let up = if way[1] > 0.0 { way[1] * 0.6 } else { way[1] * 1.4 };
            let far = sqrt(way[0] * way[0] + up * up + way[2] * way[2]);
            f.size() * (1.9 - far).clamp(0.0, 1.0)
        })
        .fold(0.0, f32::max)
    }

    pub fn step(&mut self, world: &World, air: Air, dt: f32) -> Vec<Sign> {
        let mut signs = Vec::new();
        let random = &mut self.random;
        self.clear -= dt;
        let clears = self.clear <= 0.0;
        if clears {
            self.clear = 0.8;
        }
        self.flames.retain(|&c, f| {
            f.age += dt;
            f.left -= dt;
            let now = at(world, c);
            if block::item(now) != block::item(f.id) {
                // Somebody took it away.
                return false;
            }
            // Rain needs a while for wood, and does not come through a roof.
            let rain = air.fall > 0.05 && open(world, c) && random.unit() < air.fall * dt * 0.35;
            if rain || drowned(world, c) {
                signs.push(Sign::Out(c));
                return false;
            }
            if !breathes(world, c) {
                return false;
            }
            if f.left <= 0.0 && clears {
                signs.push(Sign::Burnt(c, fuel(now).map_or(now, |fuel| fuel.leaves)));
                return false;
            }
            true
        });
        self.wait -= dt;
        if self.wait > 0.0 {
            return signs;
        }
        self.wait = BEAT;
        let burning: Vec<(Cell, f32)> = self.flames.iter().map(|(c, f)| (*c, f.size())).collect();
        let dry = 1.0 - 0.85 * air.wet.clamp(0.0, 1.0);
        for (from, size) in burning {
            if size < 0.5 {
                continue;
            }
            // Two neighbours in every beat, sparks fly a bit further up.
            for _ in 0..2 {
                let mut near = |n: u32| (self.random.next() % n) as i32;
                let way = [near(3) - 1, near(4) - 1, near(3) - 1];
                let to = step(from, way);
                let id = at(world, to);
                if block::item(id) == CHARGE {
                    signs.push(Sign::Charge(to));
                    continue;
                }
                let Some(fuel) = fuel(id) else { continue };
                let along = way[0] as f32 * air.wind[0] + way[2] as f32 * air.wind[1];
                let lifts = [0.35, 1.0, 1.9, 1.3][(way[1] + 1) as usize];
                let chance = fuel.eager * size * dry * lifts * (1.0 + along * 1.4).clamp(0.15, 2.6) * 0.8;
                if self.random.unit() < chance {
                    self.light(world, to);
                }
            }
        }
        signs
    }
}
