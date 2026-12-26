//! A wall closes around the cable that goes through it.

use super::{devices::cuboid, Vec, World};
use crate::block::{self, *};
use crate::circuit::{joins, AHEAD};
use crate::physics::step;

/// What people build walls of. Rock and soil stay open around a cable.
fn is_wall(id: block::Id) -> bool {
    matches!(id, WOOD_PLANKS | COBBLESTONE | BRICK | CONCRETE | CLAY | WOOD_LOG)
}

/// The stuff of the wall, if this cable goes through one: the same on both
/// sides of its way, and something above.
pub fn wall(world: &World, cell: [i32; 3]) -> Option<block::Id> {
    let at = |c: [i32; 3]| world.get_block(c[0], c[1], c[2]);
    if !world.is_solid(cell[0], cell[1] + 1, cell[2]) {
        return None;
    }
    (0..2).find_map(|d| {
        let (one, other) = (at(step(cell, AHEAD[d])), at(step(cell, AHEAD[d + 2])));
        // The cable has to come out on one of the open sides.
        let through = [d + 1, (d + 3) % 4].iter().any(|k| joins(world, cell, step(cell, AHEAD[*k])));
        (is_wall(one) && is_wall(other) && through).then_some(one)
    })
}

pub fn close(out: &mut Vec<f32>, world: &World, cell: [i32; 3]) {
    if let Some(id) = wall(world, cell) {
        cuboid(out, cell, [0.0, 0.09, 0.0], [1.0, 1.0, 1.0], id, false, 0);
    }
}
