//! Concrete: poured wet, it needs a form below it and time to set. Once it is
//! hard it carries further than any stone.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use crate::physics::Cell;
use crate::world::World;

/// Seconds until it carries, in mild weather.
pub const SETS: f32 = 45.0;

/// How long each wet cell has had already.
#[derive(Default)]
pub struct Casts {
    ages: BTreeMap<Cell, f32>,
}

impl Casts {
    /// Cells that are hard now. Water does not matter, but in the cold it
    /// takes much longer. `cold` goes from 0 to 1.
    pub fn step(&mut self, world: &World, cold: f32, dt: f32) -> Vec<Cell> {
        // What was broken or slid away begins anew elsewhere.
        self.ages.retain(|at, _| world.casts.contains(at));
        let mut hard = Vec::new();
        for at in world.casts.iter().filter(|c| world.is_loaded(c[0], c[2])) {
            let age = self.ages.entry(*at).or_insert(0.0);
            *age += dt * (1.0 - 0.7 * cold.clamp(0.0, 1.0));
            if *age >= SETS {
                hard.push(*at);
            }
        }
        hard
    }
}
