//! Prints of feet in soft ground. They tell who went where. Grass gets up
//! again, snow keeps them until new snow falls.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use crate::block;
use crate::life::{Creature, Species};
use crate::math::*;
use crate::relief;
use crate::world::World;

/// Seconds a print is seen, and how many there are at most.
pub const LASTS: f32 = 150.0;
const MOST: usize = 420;
/// How far somebody on two legs gets with a step.
const STEP: f32 = 0.72;
/// More than this is no step.
const LEAP: f32 = 3.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    Hoof,
    Paw,
    Boot,
}

pub struct Print {
    pub at: V3,
    /// Lies on the ground, also on a slope.
    pub turn: Turn,
    pub size: f32,
    /// The ground it is in.
    pub ground: block::Id,
    pub age: f32,
    pub shape: Shape,
}

/// What the weather does to them.
#[derive(Clone, Copy, Default)]
pub struct Sky {
    /// Snow lies, or falls, or it rains.
    pub white: bool,
    pub falls: bool,
}

/// Somebody on two legs: a number, the place of the feet, the direction.
pub type Walker = (u32, V3, V3);

#[derive(Default)]
pub struct Tracks {
    pub prints: Vec<Print>,
    /// Steps of every animal until now.
    steps: BTreeMap<u32, i32>,
    /// Where people and creatures on two legs left the last print, and
    /// whether it was the right foot.
    feet: BTreeMap<(bool, u32), (V3, bool)>,
}

impl Tracks {
    pub fn step(&mut self, world: &World, creatures: &[Creature], people: &[Walker], sky: Sky, dt: f32) {
        self.prints.iter_mut().for_each(|p| p.age += dt * fades(p, sky));
        self.prints.retain(|p| p.age < LASTS && soft(world, p.at).is_some());
        self.steps.retain(|id, _| creatures.iter().any(|c| c.id == *id));
        for c in creatures {
            let (size, stride, wide) = match c.species {
                Species::Deer => (0.075, 0.42, 0.09),
                Species::Boar => (0.07, 0.3, 0.12),
                Species::Shaggy => (0.1, 0.5, 0.17),
                Species::Woolly => (0.055, 0.34, 0.14),
                Species::Wolf => (0.062, 0.36, 0.07),
                _ => continue,
            };
            let count = floor(c.stride / stride);
            if self.steps.insert(c.id, count).unwrap_or(count) == count {
                continue;
            }
            let shape = if c.species == Species::Wolf { Shape::Paw } else { Shape::Hoof };
            let side = if count % 2 == 0 { wide } else { -wide };
            self.leave(world, c.pos, c.ahead, side, size * c.growth(), shape);
        }
        let on_two = |c: &&Creature| matches!(c.species, Species::Villager | Species::Helper | Species::Husk);
        let walkers: Vec<_> = people.iter().map(|w| ((true, w.0), w.1, w.2)).chain(creatures.iter().filter(on_two).map(|c| ((false, c.id), c.pos, c.ahead))).collect();
        self.feet.retain(|who, _| walkers.iter().any(|w| w.0 == *who));
        for (who, pos, ahead) in walkers {
            let (last, right) = *self.feet.entry(who).or_insert((pos, false));
            let far = length([pos[0] - last[0], 0.0, pos[2] - last[2]]);
            if far < STEP {
                continue;
            }
            self.feet.insert(who, (pos, !right));
            if far < LEAP {
                self.leave(world, pos, ahead, if right { -0.1 } else { 0.1 }, 0.15, Shape::Boot);
            }
        }
    }

    fn leave(&mut self, world: &World, pos: V3, ahead: V3, side: f32, size: f32, shape: Shape) {
        let at = add(pos, Turn::facing(ahead).apply([side, 0.0, 0.0]));
        let Some(print) = press(world, at, ahead, size, shape) else { return };
        // Nobody leaves prints in the air or in deep water.
        if (at[1] - print.at[1]).abs() > 0.15 {
            return;
        }
        if self.prints.len() >= MOST {
            self.prints.remove(0);
        }
        self.prints.push(print);
    }
}

/// How fast a print goes, 1 for `LASTS` seconds.
fn fades(p: &Print, sky: Sky) -> f32 {
    let snow = p.ground == block::SNOW || sky.white;
    let own = match p.shape {
        _ if snow => 0.2,
        Shape::Boot if p.ground == block::GRASS => 5.0,
        _ => 1.0,
    };
    own * if sky.falls { 4.0 } else { 1.0 }
}

/// A print at a place, if the ground is soft.
fn press(world: &World, at: V3, ahead: V3, size: f32, shape: Shape) -> Option<Print> {
    let ground = soft(world, at)?;
    let top = cell(add(at, [0.0, -0.1, 0.0]))[1] as f32 + 1.0;
    // Not the land below a bridge or a roof somebody walks on.
    let slope = relief::height(world, at[0], at[2]).filter(|h| (h - top).abs() < 1.2);
    let level = slope.unwrap_or(top);
    let up = slope.and_then(|_| relief::normal(world, at[0], at[2])).map_or([0.0, 1.0, 0.0], normalize);
    let right = normalize(cross(up, Turn::facing(ahead).0[2]));
    let turn = Turn([right, up, cross(right, up)]);
    Some(Print { at: [at[0], level, at[2]], turn, size, ground, age: 0.0, shape })
}

/// Prints of a pack that has gone by, along a line of steps close to the eye.
pub fn trail(world: &World, steps: &[(V3, V3)]) -> Vec<Print> {
    let mut out = Vec::new();
    for (i, (at, ahead)) in steps.iter().enumerate() {
        // Three went beside each other, never quite in step.
        for lane in 0..3 {
            let side = (lane as f32 - 1.0) * 0.55 + if i % 2 == 0 { 0.08 } else { -0.08 };
            let at = add(*at, Turn::facing(*ahead).apply([side, 0.0, lane as f32 * 0.21]));
            out.extend(press(world, at, *ahead, 0.075, Shape::Paw));
        }
    }
    out
}

/// Ground that keeps a print.
fn soft(world: &World, at: V3) -> Option<block::Id> {
    let [x, y, z] = cell(add(at, [0.0, -0.1, 0.0]));
    let ground = world.get_block(x, y, z);
    (!world.is_solid(x, y + 1, z) && matches!(ground, block::GRASS | block::SAND | block::DIRT | block::SNOW)).then_some(ground)
}
