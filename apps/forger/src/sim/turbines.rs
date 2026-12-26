//! What reactors, boilers and Tokamaks hand to the turbines, for the lines to take.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use crate::physics::Cell;
use crate::world::World;

/// Kilowatts of electricity by turbine.
pub type Given = BTreeMap<Cell, f32>;

/// Share the power of one plant out evenly.
pub fn share(given: &mut Given, turbines: &[Cell], power: f32) {
    for t in turbines {
        *given.entry(*t).or_insert(0.0) += power / turbines.len() as f32;
    }
}

/// Lines look again only when something changes for them.
pub fn feed(world: &mut World, plants: [&Given; 3]) {
    let mut now = Given::new();
    for (cell, power) in plants.into_iter().flatten() {
        *now.entry(*cell).or_insert(0.0) += power;
    }
    for t in now.keys().chain(world.power.keys()).copied().collect::<Vec<_>>() {
        let (old, new) = (world.power.get(&t).copied().unwrap_or(0.0), now.get(&t).copied().unwrap_or(0.0));
        if (old - new).abs() > (old.max(new) * 0.04).max(0.5) {
            world.sparks.push(t);
        } else if let Some(n) = now.get_mut(&t) {
            *n = old;
        }
    }
    world.power = now;
}
