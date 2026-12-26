//! The guard of fast trains: it knows the track ahead and brakes in time for
//! curves, the end of the rails and other trains.

use alloc::collections::BTreeSet;

use super::rail::{self, beyond, Spot};
use super::Cell;
use crate::math::*;
use crate::world::World;

/// How hard the guard counts on braking, and how hard it does.
const COUNTS: f32 = 4.5;
pub const BRAKES: f32 = 7.0;
/// Speed up to another train or to the last rail, and room before them.
const CREEP: f32 = 1.5;
const ROOM: f32 = 3.0;

/// The highest speed at which everything ahead can still be passed. `curve`
/// is what a curve allows.
pub fn limit(world: &World, end: Spot, speed: f32, curve: f32, busy: &BTreeSet<Cell>) -> f32 {
    let far = speed * speed / (2.0 * COUNTS) + 12.0;
    let before = |way: f32, there: f32| sqrt(there * there + 2.0 * COUNTS * way.max(0.0));
    let (mut spot, mut way) = (end, end.left());
    let mut most = f32::MAX;
    if (2..6).contains(&end.shape) {
        most = curve;
    }
    while way < far {
        let Some((cell, from)) = beyond(world, spot.cell, spot.exit()) else { return most.min(before(way - ROOM, CREEP)) };
        if busy.contains(&cell) {
            return most.min(before(way - ROOM, CREEP));
        }
        let Some(shape) = rail::shape(world, cell) else { return most };
        if (2..6).contains(&shape) {
            most = most.min(before(way - 1.0, curve));
        }
        spot = Spot { cell, shape, from, way: 0.0 };
        way += spot.left();
    }
    most
}
