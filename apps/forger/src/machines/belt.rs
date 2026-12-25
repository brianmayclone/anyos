//! Belts carry what lies or stands on them.

use alloc::collections::{BTreeMap, BTreeSet, VecDeque};

use crate::block;
use crate::circuit::{live, AHEAD};
use crate::math::*;
use crate::physics::{step, Cell, SIDES};
use crate::world::World;

/// Blocks a second.
pub const SPEED: f32 = 1.8;
/// Belts one drive can move in a row.
const ROW: usize = 96;

/// All belts that a cable or a wheel moves, also through their neighbours.
pub fn driven(world: &World, belts: BTreeSet<Cell>) -> BTreeSet<Cell> {
    let first = belts.iter().copied().filter(|&c| SIDES.iter().any(|s| live(world, step(c, *s), c)));
    let mut far: BTreeMap<Cell, usize> = first.map(|c| (c, 0)).collect();
    let mut open: VecDeque<Cell> = far.keys().copied().collect();
    while let Some(cell) = open.pop_front() {
        let n = far[&cell] + 1;
        for side in AHEAD {
            let next = step(cell, side);
            if n < ROW && belts.contains(&next) && !far.contains_key(&next) {
                far.insert(next, n);
                open.push_back(next);
            }
        }
    }
    far.into_keys().collect()
}

/// Speed of something whose lowest point is `foot`, if a running belt is
/// right below it. It is drawn to the middle, so it gets around corners.
pub fn push(world: &World, foot: V3) -> Option<V3> {
    let at = cell(sub(foot, [0.0, 0.12, 0.0]));
    if foot[1] - (at[1] + 1) as f32 > 0.12 || !world.running.contains_key(&at) {
        return None;
    }
    let set = block::set(world.get_block(at[0], at[1], at[2])).filter(|s| s.item == block::BELT)?;
    let ahead = AHEAD[set.direction as usize & 3];
    let mut out = ahead.map(|v| v as f32 * SPEED);
    for k in [0, 2] {
        if ahead[k] == 0 {
            out[k] = (at[k] as f32 + 0.5 - foot[k]) * 3.0;
        }
    }
    Some(out)
}
