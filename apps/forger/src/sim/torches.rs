//! Torches in the weather. Rain and waves put them out, whatever keeps the
//! water away keeps them burning. People of the villages light theirs again.

use alloc::vec::Vec;
use core::ops::Bound::{Excluded, Unbounded};

use crate::block;
use crate::math::{length, sub, Random, V3};
use crate::physics::{centre, Cell};
use crate::world::{World, SEA_LEVEL};

/// Part of the torches in the open that go out in a second of the hardest rain.
const RATE: f32 = 0.06;
/// How far somebody of a village walks to a torch.
const NEAR: f32 = 10.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Sign {
    Out(Cell),
    Lit(Cell),
}

pub struct Torches {
    random: Random,
    /// The chunk that was looked at last. One is looked at in every step.
    last: (i32, i32),
    wait: f32,
}

/// Whether rain comes down on a cell.
pub fn exposed(world: &World, [x, y, z]: Cell) -> bool {
    world.top(x, z) <= y
}

/// Whether the water around stands higher than the flame, at the crest of a wave.
fn washed(world: &World, [x, y, z]: Cell) -> bool {
    if !(SEA_LEVEL - 1..=SEA_LEVEL + 3).contains(&y) || world.seen(x, y, z) != world.get_block(x, y, z) {
        // A ship at anchor rises with the waves.
        return false;
    }
    let flame = y as f32 + 0.35;
    let sides = [(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1)];
    sides.iter().any(|&(dx, dz)| {
        let (x, z) = (x + dx, z + dz);
        let level = || (SEA_LEVEL + 1) as f32 + world.rise + world.swell(x as f32 + 0.5, z as f32 + 0.5);
        world.get_block(x, SEA_LEVEL, z) == block::WATER && level() > flame
    })
}

impl Torches {
    pub fn new(seed: u32) -> Self {
        Self { random: Random(seed ^ 0x70C4), last: (i32::MIN, 0), wait: 0.0 }
    }

    /// `fall` is the strength of the rain, `people` those who look after lights.
    pub fn step(&mut self, world: &World, fall: f32, people: impl Fn() -> Vec<V3>, dt: f32) -> Vec<Sign> {
        let mut signs = Vec::new();
        let waves = world.sea.force > 0.2 || world.rise > 0.05;
        if fall > 0.05 || waves {
            self.look(world, fall, dt, &mut signs);
        }
        self.wait -= dt;
        if self.wait > 0.0 || fall > 0.02 || world.snuffed.is_empty() {
            return signs;
        }
        self.wait = 2.0;
        let people = people();
        for &cell in &world.snuffed {
            let close = people.iter().any(|p| length(sub(*p, centre(cell))) < NEAR);
            if close && !washed(world, cell) && self.random.unit() < 0.3 {
                signs.push(Sign::Lit(cell));
            }
        }
        signs
    }

    fn look(&mut self, world: &World, fall: f32, dt: f32, signs: &mut Vec<Sign>) {
        let next = world.chunks.range((Excluded(self.last), Unbounded)).next().or(world.chunks.iter().next());
        let Some((&key, chunk)) = next else { return };
        self.last = key;
        // Its turn comes once a round.
        let chance = RATE * fall * dt * world.chunks.len() as f32;
        for (x, z) in (0..256).map(|i| (key.0 * 16 + i % 16, key.1 * 16 + i / 16)) {
            let top = world.top(x, z).min(chunk.max_y as i32);
            if world.get_block(x, top, z) == block::TORCH && self.random.unit() < chance {
                signs.push(Sign::Out([x, top, z]));
                continue;
            }
            for y in SEA_LEVEL..=SEA_LEVEL + 2 {
                if world.get_block(x, y, z) == block::TORCH && washed(world, [x, y, z]) {
                    signs.push(Sign::Out([x, y, z]));
                }
            }
        }
    }

    /// Whether rain puts out one more torch in the open during this step.
    pub fn drowns(&mut self, fall: f32, dt: f32) -> bool {
        fall > 0.05 && self.random.unit() < RATE * fall * dt
    }
}
