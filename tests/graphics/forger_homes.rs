//! Which rooms are homes, without a window.
#![allow(dead_code)]
extern crate alloc;
#[path = "../../libs/libforger/src/block.rs"]
mod block;
#[path = "../../libs/libforger/src/life/depot.rs"]
mod depot;
#[path = "../../libs/libforger/src/life/homes.rs"]
mod homes;
#[path = "../../libs/libforger/src/land.rs"]
mod land;
#[path = "../../libs/libforger/src/math.rs"]
mod math;
#[path = "../../libs/libforger/src/noise.rs"]
mod noise;
#[path = "../../libs/libforger/src/physics.rs"]
mod physics;
#[path = "../../libs/libforger/src/relief.rs"]
mod relief;
#[path = "../../libs/libforger/src/world.rs"]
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
    let (homes, lacks) = around(&w, [0, Y, 0], 30, &[]);
    assert_eq!((homes.len(), lacks.len()), (2, 0));
    assert_eq!(around(&w, [0, Y, 0], 30, &[[-10, Y, 0]]).0.len(), 1);
    assert_eq!(around(&w, [60, Y, 0], 30, &[]).0.len(), 0);
}

/// A hall of 9 by 9 with a door and light.
fn hall(w: &mut World, x: i32) {
    for (dx, dz) in (-5..=5).flat_map(|a| (-5..=5).map(move |b| (a, b))) {
        w.set_block(x + dx, Y - 1, dz, WOOD_PLANKS);
        w.set_block(x + dx, Y + 3, dz, WOOD_PLANKS);
        (Y..Y + 3).for_each(|y| w.set_block(x + dx, y, dz, if dx.abs() == 5 || dz.abs() == 5 { BRICK } else { AIR }));
    }
    put(w, DOOR, [x, Y, 5], 0, false);
    put(w, DOOR, [x, Y + 1, 5], 0, true);
    w.set_block(x, Y, -4, TORCH);
}

#[test]
fn a_station_needs_a_waiting_room_a_store_and_a_shed() {
    let mut w = land();
    let parts = |w: &World| depot::parts(w, [0, 0], 40);
    hall(&mut w, -8);
    hall(&mut w, 8);
    assert_eq!(parts(&w), 0);
    (0..3).for_each(|i| put(&mut w, CHAIR, [-11 + i * 2, Y, 0], 0, false));
    assert_eq!(parts(&w), 0, "three chairs are too few");
    put(&mut w, CHAIR, [-5, Y, 0], 0, false);
    assert_eq!(parts(&w), depot::HALL);
    (0..6).for_each(|i| put(&mut w, SHELF, [5 + i, Y, -2], 0, false));
    assert_eq!(parts(&w), depot::HALL | depot::STORE);
    // Rails alone, with a roof, and with walls.
    (0..16).for_each(|i| w.set_block(i - 8, Y, 20, RAIL));
    assert_eq!(parts(&w) & depot::SHED, 0);
    for (x, z) in (-9..=8).flat_map(|x| (17..=23).map(move |z| (x, z))) {
        w.set_block(x, Y + 5, z, WOOD_PLANKS);
    }
    assert_eq!(parts(&w) & depot::SHED, 0, "a roof on nothing");
    for (x, y) in (-9..=8).flat_map(|x| (Y..Y + 5).map(move |y| (x, y))) {
        [17, 23].into_iter().for_each(|z| w.set_block(x, y, z, BRICK));
    }
    assert_eq!(parts(&w), 7);
    w.set_block(0, Y, 20, AIR);
    assert_eq!(parts(&w), 3, "a gap in the track");
    w.set_block(0, Y, 20, RAIL);
    // Without its light a room does not count.
    w.set_block(-8, Y, -4, AIR);
    assert_eq!(parts(&w), 6);
    assert_eq!(depot::parts(&w, [300, 0], 40), 0);
}
