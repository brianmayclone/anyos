//! Which rooms are homes, without a window.
#![allow(dead_code)]
extern crate alloc;
#[path = "../../apps/forger/src/block.rs"]
mod block;
#[path = "../../apps/forger/src/life/homes.rs"]
mod homes;
#[path = "../../apps/forger/src/land.rs"]
mod land;
#[path = "../../apps/forger/src/math.rs"]
mod math;
#[path = "../../apps/forger/src/noise.rs"]
mod noise;
#[path = "../../apps/forger/src/physics.rs"]
mod physics;
#[path = "../../apps/forger/src/relief.rs"]
mod relief;
#[path = "../../apps/forger/src/world.rs"]
mod world;

use block::*;
use homes::{around, room, Lack, Room};
use world::World;

const Y: i32 = 151;

fn put(w: &mut World, item: Id, [x, y, z]: [i32; 3], direction: u8, second: bool) {
    w.set_block(x, y, z, set_cell(Set { item, direction, second, open: false }));
}

/// A hut of 7 by 7 with its middle at `x`, 0. The door looks south.
fn hut(w: &mut World, x: i32) {
    for (dx, dz) in (-3..=3).flat_map(|a| (-3..=3).map(move |b| (a, b))) {
        w.set_block(x + dx, Y - 1, dz, WOOD_PLANKS);
        w.set_block(x + dx, Y + 3, dz, WOOD_PLANKS);
        for y in Y..Y + 3 {
            w.set_block(x + dx, y, dz, if dx.abs() == 3 || dz.abs() == 3 { BRICK } else { AIR });
        }
    }
    w.set_block(x, Y - 1, 4, STONE);
    put(w, DOOR, [x, Y, 3], 0, false);
    put(w, DOOR, [x, Y + 1, 3], 0, true);
    put(w, BED, [x - 2, Y, 0], 0, false);
    put(w, BED, [x - 2, Y, -1], 0, true);
    w.set_block(x + 2, Y, -2, TORCH);
}

fn land() -> World {
    let mut w = World::new(164);
    w.ensure_chunks_around(0, 0, 3);
    w
}

#[test]
fn a_room_with_door_bed_and_light_is_a_home() {
    let mut w = land();
    hut(&mut w, 0);
    let bed = [-2, Y, 0];
    let Room { door, step, floor } = room(&w, bed).unwrap();
    assert_eq!((door, step), ([0, Y, 3], [0, Y, 4]));
    assert!(floor[1] == Y && floor[2] <= 0, "{floor:?}");
    // An open door does not make it a ruin.
    w.set_block(0, Y, 3, set_cell(Set { item: DOOR, direction: 0, second: false, open: true }));
    assert!(room(&w, bed).is_ok());
}

#[test]
fn it_tells_what_is_missing() {
    let bed = [-2, Y, 0];
    let mut w = land();
    hut(&mut w, 0);
    w.set_block(2, Y, -2, AIR);
    assert_eq!(room(&w, bed), Err(Lack::Light));
    w.set_block(2, Y + 2, -2, LAMP);
    assert!(room(&w, bed).is_ok(), "a lamp counts before there is power");
    w.set_block(1, Y + 3, 1, AIR);
    assert_eq!(room(&w, bed), Err(Lack::Walls));
    w.set_block(1, Y + 3, 1, GLASS);
    assert!(room(&w, bed).is_ok());
    w.set_block(0, Y, 3, BRICK);
    w.set_block(0, Y + 1, 3, BRICK);
    assert_eq!(room(&w, bed), Err(Lack::Door));
}

#[test]
fn every_door_counts_once_and_the_own_bed_not() {
    let mut w = land();
    hut(&mut w, -8);
    hut(&mut w, 8);
    // A second bed in the same room is no second home.
    put(&mut w, BED, [9, Y, 0], 0, false);
    put(&mut w, BED, [9, Y, -1], 0, true);
    let (homes, lacks) = around(&w, [0, Y, 0], 30, None);
    assert_eq!((homes.len(), lacks.len()), (2, 0));
    assert_eq!(around(&w, [0, Y, 0], 30, Some([-10, Y, 0])).0.len(), 1);
    assert_eq!(around(&w, [60, Y, 0], 30, None).0.len(), 0);
}
