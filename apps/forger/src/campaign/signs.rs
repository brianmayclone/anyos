//! What runs close by: wheels, belts, lifts, lamps and the power of a line.

use crate::block::{self, Id};
use crate::physics::Cell;
use crate::state::GameState;

/// Blocks around the player that belong to one plant.
const PLANT: i32 = 32;
/// Switches and other small parts are looked for this close.
const ROOM: i32 = 6;

fn near(c: &Cell, at: Cell) -> bool {
    (0..3).all(|i| (c[i] - at[i]).abs() <= PLANT)
}

/// How many of these work around a place.
pub fn works(s: &GameState, id: Id, at: Cell) -> u16 {
    let world = &s.sim.world;
    let is = |c: &Cell| block::item(crate::circuit::at(world, *c)) == id;
    let n = match id {
        block::LAMP => world.lamps.iter().filter(|c| near(c, at)).count(),
        block::GENERATOR => world.engines.iter().filter(|c| near(c, at) && block::fuel(crate::circuit::at(world, **c)).is_some_and(|n| n > 0)).count(),
        block::BOILER => s.sim.boilers.units.iter().filter(|(c, u)| near(c, at) && u.power > 1.0).count(),
        block::LIFT => s.sim.machines.lifts.cabs.iter().filter(|c| c.powered && near(&c.cells[0], at)).count(),
        block::SUBSTATION => world.feeders.iter().filter(|c| near(c, at) && world.get_block(c[0], c[1], c[2]) == block::SUBSTATION_ON).count(),
        block::SWITCH => {
            let cells = (-ROOM..=ROOM).flat_map(|x| (-ROOM..=ROOM).flat_map(move |y| (-ROOM..=ROOM).map(move |z| [x, y, z])));
            cells.filter(|d| world.get_block(at[0] + d[0], at[1] + d[1], at[2] + d[2]) == block::SWITCH_LIVE).count()
        }
        _ => world.running.keys().filter(|c| near(c, at) && is(c)).count(),
    };
    n.min(u16::MAX as usize) as u16
}

/// Kilowatts the strongest line close by is given.
pub fn power(s: &GameState, at: Cell) -> f32 {
    s.sim.circuit.lines.iter().filter(|(c, _)| near(c, at)).map(|(_, l)| l[0]).fold(0.0, f32::max)
}
