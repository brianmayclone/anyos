//! Ways on foot through the blocks, by A*.

use alloc::collections::{BTreeMap, BinaryHeap};
use alloc::vec::Vec;
use core::cmp::Reverse;

use super::latch;
use crate::block;
use crate::physics::Cell;
use crate::world::World;

/// Cells looked at before the search gives up.
const EFFORT: usize = 900;

/// Whether somebody of `tall` cells can stand here.
pub fn stands(world: &World, at: Cell, tall: i32) -> bool {
    let [x, y, z] = at;
    on_floor(world, at) && world.get_block(x, y, z) != block::LAVA && (0..tall).all(|h| !world.is_solid(x, y + h, z))
}

fn on_floor(world: &World, [x, y, z]: Cell) -> bool {
    let below = world.get_block(x, y - 1, z);
    !block::is_barrier(below) && (world.is_solid(x, y - 1, z) || below == block::WATER)
}

fn guess(a: Cell, b: Cell) -> u32 {
    let (x, z) = ((a[0] - b[0]).unsigned_abs(), (a[2] - b[2]).unsigned_abs());
    x.max(z) * 10 + x.min(z) * 4 + (a[1] - b[1]).unsigned_abs() * 4
}

/// Cells to go through, without the start. `close` is the distance to the
/// goal that is good enough. If there is no way, the one that comes closest.
pub fn find(world: &World, from: Cell, to: Cell, close: i32, tall: i32) -> Vec<Cell> {
    find_around(world, from, to, close, tall, &|_| 0)
}

/// The same where some cells have a price besides the effort.
pub fn find_around(world: &World, from: Cell, to: Cell, close: i32, tall: i32, extra: &dyn Fn(Cell) -> u32) -> Vec<Cell> {
    find_with(world, from, to, close, tall, extra, false)
}

/// The same for somebody with `hands`, who opens doors and gates.
pub fn find_with(world: &World, from: Cell, to: Cell, close: i32, tall: i32, extra: &dyn Fn(Cell) -> u32, hands: bool) -> Vec<Cell> {
    let opens = |at: Cell| hands && latch::shut(world, at);
    let solid = |x: i32, y: i32, z: i32| world.is_solid(x, y, z) && !opens([x, y, z]);
    let mut open = BinaryHeap::from([Reverse((guess(from, to), from))]);
    let mut came: BTreeMap<Cell, (u32, Cell)> = BTreeMap::from([(from, (0, from))]);
    let mut best = (guess(from, to), from);
    let mut looked = 0;
    while let Some(Reverse((_, at))) = open.pop() {
        let left = guess(at, to);
        if left < best.0 {
            best = (left, at);
        }
        let done = (0..3).all(|i| (at[i] - to[i]).abs() <= close);
        looked += 1;
        if done || looked > EFFORT {
            if done {
                best = (0, at);
            }
            break;
        }
        let cost = came[&at].0;
        for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (1, -1), (-1, 1), (-1, -1)] {
            let slant = dx != 0 && dz != 0;
            // Never cut a corner.
            if slant && !(stands(world, [at[0] + dx, at[1], at[2]], tall) && stands(world, [at[0], at[1], at[2] + dz], tall)) {
                continue;
            }
            // Level, a step up, or down to three.
            for dy in [0, 1, -1, -2, -3] {
                if slant && dy != 0 {
                    break;
                }
                let next = [at[0] + dx, at[1] + dy, at[2] + dz];
                // Through a door they go straight and on its own level.
                let door = !slant && dy == 0 && opens(next) && on_floor(world, next) && (0..tall).all(|h| !solid(next[0], next[1] + h, next[2]));
                if !door && !stands(world, next, tall) {
                    continue;
                }
                let room = match dy {
                    1 => !solid(at[0], at[1] + tall, at[2]),
                    _ => (dy..tall).all(|h| !solid(next[0], at[1] + h, next[2])),
                };
                if !room {
                    break;
                }
                let wet = world.get_block(next[0], next[1] - 1, next[2]) == block::WATER;
                let price = cost + if slant { 14 } else { 10 } + dy.unsigned_abs() * 4 + if wet { 30 } else { 0 } + if door { latch::PRICE } else { 0 } + extra(next);
                if came.get(&next).is_none_or(|&(old, _)| price < old) {
                    came.insert(next, (price, at));
                    open.push(Reverse((price + guess(next, to), next)));
                }
                break;
            }
        }
    }
    let mut way = Vec::new();
    let mut at = best.1;
    while at != from {
        way.push(at);
        at = came[&at].1;
    }
    way.reverse();
    way
}
