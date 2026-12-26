//! What makes a station out of a platform: a waiting room, a store and a shed
//! above the rails. Rules only.

use alloc::collections::BTreeSet;

use super::homes::explore;
use crate::block::{self, CHAIR, RAIL, SHELF};
use crate::physics::Cell;
use crate::world::World;

pub const HALL: u16 = 1;
pub const STORE: u16 = 2;
pub const SHED: u16 = 4;
pub const PARTS: u32 = 3;

/// Free cells such a room has at least, and at most.
const ROOMY: usize = 40;
const HUGE: usize = 700;
const CHAIRS: usize = 4;
const SHELVES: usize = 6;
/// Rails below one roof, how high it may be and how far its walls stand.
const LONG: usize = 14;
const ROOF: core::ops::RangeInclusive<i32> = 4..=9;
const ASIDE: core::ops::RangeInclusive<i32> = 1..=5;

/// What of a station stands around a place, one bit for each part.
pub fn parts(world: &World, [mx, mz]: [i32; 2], reach: i32) -> u16 {
    let near = world.modifications.range((mx - reach, 0, i32::MIN)..=(mx + reach, i32::MAX, i32::MAX));
    let near = near.filter(|(c, _)| (c.2 - mz).abs() <= reach).map(|(&(x, y, z), &id)| ([x, y, z], id));
    let (mut found, mut known, mut rails) = (0, BTreeSet::<Cell>::new(), BTreeSet::new());
    for (at, id) in near {
        match block::item(id) {
            RAIL => {
                rails.insert(at);
            }
            CHAIR | SHELF if known.insert(at) => {
                let Ok(room) = explore(world, at, HUGE) else { continue };
                if room.doors.is_empty() || !room.light || room.free.len() < ROOMY {
                    continue;
                }
                let count = |id: block::Id| room.free.iter().chain(&room.rim).filter(|c| block::item(world.get_block(c[0], c[1], c[2])) == id).count();
                found |= if count(CHAIR) >= CHAIRS { HALL } else { 0 } | if count(SHELF) >= SHELVES { STORE } else { 0 };
                known.extend(room.free.iter().chain(&room.rim));
            }
            _ => {}
        }
    }
    if (0..2).any(|along| shed(world, &rails, along)) { found | SHED } else { found }
}

/// Whether a straight track runs below a roof, between two walls. `along` is
/// 0 for a track that goes east.
fn shed(world: &World, rails: &BTreeSet<Cell>, along: usize) -> bool {
    let solid = |x: i32, y: i32, z: i32| block::is_solid(world.get_block(x, y, z));
    let go = |[x, y, z]: Cell, on: i32, by: i32| if along == 0 { [x + on, y, z + by] } else { [x + by, y, z + on] };
    let covered = |c: &Cell| ROOF.into_iter().any(|up| solid(c[0], c[1] + up, c[2]));
    let walled = |c: &Cell, side: i32| {
        ASIDE.into_iter().any(|by| {
            let [x, y, z] = go(*c, 0, by * side);
            solid(x, y + 1, z) && solid(x, y + 2, z)
        })
    };
    rails.iter().filter(|c| !rails.contains(&go(**c, -1, 0)) || !covered(&go(**c, -1, 0))).any(|&start| {
        let run = (0..256).map(|i| go(start, i, 0)).take_while(|c| rails.contains(c) && covered(c));
        let run: alloc::vec::Vec<Cell> = run.collect();
        // Gates and windows may be in the walls.
        run.len() >= LONG && [-1, 1].into_iter().all(|side| run.iter().filter(|c| walled(c, side)).count() * 4 >= run.len() * 3)
    })
}
