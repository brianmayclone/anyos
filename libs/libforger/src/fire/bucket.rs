//! A bucket: filled where water stands, and emptied over flames. Rules only.

use crate::block::{self, *};
use crate::math::*;
use crate::physics::Cell;
use crate::world::World;

/// Blocks around the place it lands on that get wet.
pub const SPLASH: f32 = 2.6;
/// How far an arm with a bucket reaches down to the water.
const ARM: f32 = 5.0;
const SPEED: f32 = 10.5;
const FALLS: f32 = 18.0;
const STEP: f32 = 0.02;

/// What a hand holds afterwards.
pub fn left(hand: block::Id) -> Option<block::Id> {
    match hand {
        BUCKET => Some(BUCKET_FULL),
        BUCKET_FULL => Some(BUCKET),
        _ => None,
    }
}

fn at(world: &World, p: V3) -> block::Id {
    let [x, y, z] = cell(p);
    world.get_block(x, y, z)
}

/// The first water an empty bucket meets.
pub fn scoops(world: &World, eye: V3, look: V3) -> Option<Cell> {
    let points = (1..=(ARM * 10.0) as i32).map(|i| add(eye, scale(look, i as f32 * 0.1)));
    let first = points.map(|p| (p, at(world, p))).find(|(_, id)| matches!(*id, WATER | LAVA) || is_solid(*id))?;
    (first.1 == WATER).then(|| cell(first.0))
}

/// Where water thrown out of a full one lands. It flies in a bow, flames do
/// not hold it up.
pub fn lands(world: &World, eye: V3, look: V3) -> Cell {
    let (mut p, mut v) = (eye, scale(look, SPEED));
    for _ in 0..45 {
        let next = add(p, scale(v, STEP));
        let id = at(world, next);
        if matches!(id, WATER | LAVA) || is_solid(id) {
            return cell(next);
        }
        p = next;
        v[1] -= FALLS * STEP;
    }
    cell(p)
}
