//! The track wagon: at the end of a train that goes ahead it lays rails from
//! the supplies of the train. It follows the bed of an old line, else the
//! ground, and turns where the driver wants.

use alloc::collections::BTreeSet;

use super::rail::{self, beyond, ends, shape, Spot, AHEAD};
use super::{step, Cell};
use crate::block::{self, AIR};
use crate::math::*;
use crate::world::World;

/// How fast a train goes while it lays rails.
pub const PACE: f32 = 4.0;
/// Rails lie ready so far before the first bogie.
pub const READY: f32 = 2.6;
/// Where the track ends this near, the train slows down.
const SLOW: f32 = 5.0;

/// Why no more rails are laid.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Halt {
    /// No rails left in the train.
    Empty = 0,
    /// Nothing below that carries them.
    NoGround = 1,
    Blocked = 2,
}

impl Halt {
    pub fn from_u8(n: u8) -> Option<Self> {
        [Self::Empty, Self::NoGround, Self::Blocked].get(n as usize).copied()
    }
}

/// The last rail before `end` and the way to its end, if that is near.
pub fn last(world: &World, end: Spot) -> Option<(Spot, f32)> {
    let (mut spot, mut far) = (end, end.left());
    while far < SLOW {
        let Some((cell, from)) = beyond(world, spot.cell, spot.exit()) else { return Some((spot, far)) };
        spot = Spot { cell, shape: shape(world, cell)?, from, way: 0.0 };
        far += spot.left();
    }
    None
}

/// Lay one rail behind `spot`, to the side with `turn` -1 or 1. Rails in
/// `busy` cells stay as they are.
pub fn extend(world: &mut World, spot: Spot, turn: i32, busy: &BTreeSet<Cell>) -> Result<Cell, Halt> {
    let (d, high) = spot.exit();
    let back = (d + 2) % 4;
    let next = step(step(spot.cell, AHEAD[d]), [0, high as i32, 0]);
    let at = |up: i32| step(next, [0, up, 0]);
    let free = |world: &World, c: Cell| world.get_block(c[0], c[1], c[2]) == AIR && !world.is_solid(c[0], c[1] + 1, c[2]);
    let firm = |world: &World, c: Cell| world.is_solid(c[0], c[1] - 1, c[2]);
    // The bed of an old line, level or falling.
    let old = [(0, (back, false)), (-1, (back, true))].into_iter().find(|(up, end)| {
        world.lines.planned(at(*up)).is_some_and(|s| ends(s).contains(end))
    });
    let place = match old.filter(|_| turn == 0) {
        Some((up, _)) => at(up),
        // Level, then a step up or down where nothing is on the last rail.
        None if turn != 0 || (free(world, next) && firm(world, next)) => next,
        None => {
            let up = if world.is_solid(next[0], next[1], next[2]) { 1 } else { -1 };
            if up > 0 && (busy.contains(&spot.cell) || spot.shape > 1) {
                return Err(Halt::Blocked);
            }
            at(up)
        }
    };
    if !free(world, place) {
        return Err(Halt::Blocked);
    }
    if !firm(world, place) {
        return Err(Halt::NoGround);
    }
    let [x, y, z] = place;
    if turn != 0 {
        // Right of somebody who goes north is east.
        let side = (d as i32 + turn).rem_euclid(4) as usize;
        let curve = (2..6).find(|s| ends(*s).iter().all(|e| e.0 == back || e.0 == side)).ok_or(Halt::Blocked)?;
        world.set_block(x, y, z, block::rail_cell(curve));
    } else {
        rail::put(world, place, AHEAD[d].map(|v| v as f32), &|c| busy.contains(&c));
    }
    let Some(now) = shape(world, spot.cell).and_then(|s| beyond(world, spot.cell, *ends(s).iter().find(|e| e.0 == d)?)) else {
        world.set_block(x, y, z, AIR);
        return Err(Halt::Blocked);
    };
    Ok(now.0)
}

/// Middle of a cell on the ground.
pub fn middle([x, y, z]: Cell) -> V3 {
    [x as f32 + 0.5, y as f32 + 0.1, z as f32 + 0.5]
}
