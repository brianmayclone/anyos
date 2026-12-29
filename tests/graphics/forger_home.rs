//! Doors, ladders, furniture, generators and masts, without a window.
#![allow(dead_code)]
extern crate alloc;
#[path = "../../libs/libforger/src/tokamak.rs"]
mod tokamak;
#[path = "../../libs/libforger/src/reactor.rs"]
mod reactor;
#[path = "../../libs/libforger/src/research.rs"]
mod research;
#[path = "../../libs/libforger/src/diving.rs"]
mod diving;
#[path = "../../libs/libforger/src/survival.rs"]
mod survival;
#[path = "../../libs/libforger/src/lab.rs"]
mod lab;
#[path = "../../libs/libforger/src/archery.rs"]
mod archery;
#[path = "../../libs/libforger/src/angling.rs"]
mod angling;
#[path = "../../libs/libforger/src/fire.rs"]
mod fire;
#[path = "../../libs/libforger/src/hearth.rs"]
mod hearth;
#[path = "../../libs/libforger/src/block.rs"]
mod block;
#[path = "../../libs/libforger/src/circuit.rs"]
mod circuit;
#[path = "../../libs/libforger/src/inventory.rs"]
mod inventory;
#[path = "../../libs/libforger/src/life.rs"]
mod life;
#[path = "../../libs/libforger/src/land.rs"]
mod land;
#[path = "../../libs/libforger/src/math.rs"]
mod math;
#[path = "../../libs/libforger/src/noise.rs"]
mod noise;
#[path = "../../libs/libforger/src/plants.rs"]
mod plants;
#[path = "../../libs/libforger/src/physics.rs"]
mod physics;
#[path = "../../libs/libforger/src/machines.rs"]
mod machines;
#[path = "../../libs/libforger/src/sim.rs"]
mod sim;
#[path = "../../libs/libforger/src/weather.rs"]
mod weather;
#[path = "../../libs/libforger/src/relief.rs"]
mod relief;
#[path = "../../libs/libforger/src/world.rs"]
mod world;

use block::*;
use physics::bodies::Kind;
use sim::{middle, whole, Sim};
use world::World;

const DT: f32 = 1.0 / 60.0;
const Y: i32 = 151;

fn table() -> Sim {
    let mut w = World::new(164);
    w.ensure_chunks_around(0, 0, 4);
    for x in -40..=40 {
        for z in -14..=14 {
            w.set_block(x, 150, z, BEDROCK);
        }
    }
    Sim::new(w)
}

fn run(s: &mut Sim, seconds: f32) {
    for _ in 0..(seconds / DT) as usize {
        s.step(&[], false, DT);
    }
}

/// Put down by somebody who looks north.
fn put(s: &mut Sim, x: i32, y: i32, z: i32, id: block::Id) -> bool {
    let [a, b, c] = middle([x, y, z]);
    s.put([x, y, z], id, [a, b, c + 2.0])
}

fn dig(s: &mut Sim, x: i32, y: i32, z: i32) {
    s.dig([x, y, z], [x as f32, y as f32, z as f32 + 3.0]);
}

fn at(s: &Sim, x: i32, y: i32, z: i32) -> block::Id {
    s.world.get_block(x, y, z)
}

fn lying(s: &Sim, id: block::Id) -> usize {
    s.bodies.cubes.iter().filter(|c| c.kind == Kind::Item && c.id == id).count()
}

#[test]
fn states_belong_to_things_and_turn_around() {
    for id in 0..=u16::MAX {
        assert!(!known(id) || !name(item(id)).is_empty());
        if let Some(s) = set(id) {
            assert_eq!(set_cell(s), id);
            assert_eq!((0..4).fold(id, |id, _| turned(id, 1)), id);
            assert_ne!(turned(id, 1), id);
        }
    }
    assert!((0..=TANK).all(|n| fuel(fueled(n)) == Some(n) && item(fueled(n)) == GENERATOR));
    // Only the first cell of a thing is worth something.
    assert!(yields(set_cell(Set { item: DOOR, direction: 1, second: false, open: true })));
    assert!(!yields(set_cell(Set { item: DOOR, direction: 1, second: true, open: true })));
}

#[test]
fn a_door_opens_as_a_whole_and_drops_once() {
    let mut s = table();
    assert!(put(&mut s, 0, Y, 0, DOOR));
    assert!(s.world.is_solid(0, Y, 0) && s.world.is_solid(0, Y + 1, 0));
    assert!(s.touch([0, Y + 1, 0]));
    assert!(!s.world.is_solid(0, Y, 0) && !s.world.is_solid(0, Y + 1, 0));
    assert!(s.touch([0, Y, 0]));
    assert!(s.world.is_solid(0, Y + 1, 0));
    dig(&mut s, 0, Y + 1, 0);
    assert_eq!((at(&s, 0, Y, 0), at(&s, 0, Y + 1, 0), lying(&s, DOOR)), (AIR, AIR, 1));
    // Not below a low ceiling.
    s.world.set_block(3, Y + 1, 0, STONE);
    assert!(!put(&mut s, 3, Y, 0, DOOR));
    assert_eq!(at(&s, 3, Y, 0), AIR);
}

/// Gates could be put up but never opened.
#[test]
fn a_gate_opens_and_shuts() {
    let mut s = table();
    assert!(put(&mut s, 0, Y, 0, PADDOCK));
    assert!(s.world.is_solid(0, Y, 0));
    assert!(s.touch([0, Y, 0]));
    assert!(!s.world.is_solid(0, Y, 0));
    assert!(s.touch([0, Y, 0]));
    assert!(s.world.is_solid(0, Y, 0));
}

/// The whole game: a helper is called out of a pasture.
#[test]
fn a_helper_comes_out_of_the_pasture_and_leaves_it_shut() {
    let mut s = table();
    for i in -5..=5 {
        for (x, z) in [(i, -5), (i, 5), (-5, i), (5, i)] {
            put(&mut s, x, Y, z, if (x, z) == (2, 5) { PADDOCK } else { FENCE });
        }
    }
    let id = s.life.add(life::Species::Helper, [0.5, Y as f32, 0.5]).id;
    s.life.creatures.iter_mut().find(|c| c.id == id).unwrap().master = 1;
    let who = life::Person { id: 1, pos: [0.5, Y as f32, 11.0], ahead: [0.0, 0.0, -1.0], hand: AIR, mortal: false };
    let mut opened = false;
    for _ in 0..(15.0 / DT) as usize {
        s.step(&[who], false, DT);
        opened |= !s.world.is_solid(2, Y, 5);
    }
    let pos = s.life.creatures.iter().find(|c| c.id == id).unwrap().pos;
    assert!(opened && pos[2] > 6.5, "{pos:?}");
    assert!(s.world.is_solid(2, Y, 5));
}

#[test]
fn a_bed_needs_two_places_and_a_floor() {
    let mut s = table();
    s.world.set_block(0, Y, -1, STONE);
    assert!(!put(&mut s, 0, Y, 0, BED));
    assert!(put(&mut s, 0, Y, 3, BED));
    assert_eq!(whole(&s.world, [0, Y, 2]).len(), 2);
    dig(&mut s, 0, Y, 2);
    assert_eq!((at(&s, 0, Y, 3), lying(&s, BED)), (AIR, 1));
    assert!(!put(&mut s, 5, Y, 0, PICKAXE));
}

#[test]
fn ladders_hang_on_walls_and_on_each_other() {
    let mut s = table();
    assert!(!put(&mut s, 0, Y, 0, LADDER));
    for up in 0..3 {
        s.world.set_block(0, Y + up, -1, STONE);
        assert!(put(&mut s, 0, Y + up, 0, LADDER));
    }
    // One goes on below the wall.
    s.world.set_block(0, 150, 0, AIR);
    s.world.set_block(0, 150, -1, STONE);
    assert!(put(&mut s, 0, 150, 0, LADDER));
    // The rock behind the lowest one goes on below the ground.
    for y in 150..Y + 2 {
        s.world.set_block(0, y, -1, AIR);
    }
    run(&mut s, 0.1);
    assert!((150..Y + 3).all(|y| item(at(&s, 0, y, 0)) == LADDER));
    s.world.set_block(0, Y + 2, -1, AIR);
    run(&mut s, 0.1);
    assert!((150..Y + 3).all(|y| at(&s, 0, y, 0) == AIR));
    assert_eq!(lying(&s, LADDER), 4);
}

#[test]
fn a_generator_lights_a_lamp_far_away_until_its_coal_is_gone() {
    let mut s = table();
    for x in [-30, -10, 10, 30] {
        assert!(put(&mut s, x, Y, 0, POLE));
    }
    assert!(put(&mut s, -31, Y, 0, GENERATOR));
    assert!(put(&mut s, 31, Y, 0, LAMP));
    run(&mut s, 0.5);
    assert_eq!(at(&s, 31, Y, 0), LAMP);
    assert_eq!(s.stoke([-31, Y, 0], 1), 1);
    run(&mut s, 0.5);
    assert_eq!((at(&s, 31, Y, 0), at(&s, 10, Y + 3, 0)), (LAMP_ON, POLE_ON));
    // Without a mast between them the line is cut, and joined again.
    dig(&mut s, 10, Y + 1, 0);
    assert_eq!(((0..4).all(|up| at(&s, 10, Y + up, 0) == AIR), lying(&s, POLE)), (true, 1));
    run(&mut s, 0.5);
    assert_eq!(at(&s, 31, Y, 0), LAMP);
    assert!(put(&mut s, 10, Y, 0, POLE));
    run(&mut s, 0.5);
    assert_eq!(at(&s, 31, Y, 0), LAMP_ON);
    run(&mut s, circuit::BURN);
    assert_eq!((at(&s, 31, Y, 0), at(&s, -31, Y, 0)), (LAMP, GENERATOR));
    // It takes what fits.
    assert_eq!(s.stoke([-31, Y, 0], 20), TANK as u16);
}

#[test]
fn a_battery_is_too_weak_for_a_long_line() {
    let mut s = table();
    s.world.set_block(-39, Y, 5, BATTERY);
    for x in -38..=38 {
        s.world.set_block(x, Y, 5, CABLE);
    }
    s.world.set_block(-39, Y, -5, BATTERY);
    for x in -38..=0 {
        s.world.set_block(x, Y, -5, CABLE);
    }
    run(&mut s, 0.5);
    assert_eq!((at(&s, 0, Y, 5), at(&s, 0, Y, -5)), (CABLE, CABLE_ON));
    s.world.set_block(39, Y, 5, BATTERY);
    run(&mut s, 0.5);
    assert_eq!(at(&s, 0, Y, 5), CABLE_ON);
}

#[test]
fn lines_are_known_again_after_loading() {
    let mut s = table();
    put(&mut s, 0, Y, 0, POLE);
    put(&mut s, 20, Y, 0, POLE);
    let mut w = World::new(164);
    w.modifications = s.world.modifications.clone();
    w.ensure_chunks_around(0, 0, 2);
    let again = Sim::new(w);
    assert_eq!(circuit::lines(&again.world, [0, Y + 3, 0]), [[20, Y + 3, 0]]);
}

#[test]
fn a_pickaxe_breaks_rock_quicker() {
    let mut supplies = inventory::Inventory::new();
    let slow = break_time_seconds(STONE, supplies.tool()).unwrap();
    supplies.add_block(PICKAXE);
    let quick = break_time_seconds(STONE, supplies.tool()).unwrap();
    assert!(quick * 2.5 < slow, "{quick} {slow}");
}

#[test]
fn digging_under_sand_keeps_the_miners_head_and_feet_clear() {
    let mut w = World::new(164);
    w.bare_chunk(0, 0);
    // Two narrow shafts. Only one has somebody standing under the sand.
    for x in [4, 8] {
        w.set_block(x, Y - 1, 4, BEDROCK);
        for &[dx, _, dz] in &physics::SIDES[2..] {
            for y in Y..=Y + 4 {
                w.set_block(x + dx, y, 4 + dz, BEDROCK);
            }
        }
        w.set_block(x, Y + 2, 4, DIRT);
        w.set_block(x, Y + 3, 4, SAND);
        w.set_block(x, Y + 4, 4, GRAVEL);
    }
    let mut s = Sim::new(w);
    let miner = life::Person { id: 1, pos: [4.5, Y as f32, 4.5], ahead: [0.0, 1.0, 0.0], hand: AIR, mortal: true };
    for x in [4, 8] {
        s.dig([x, Y + 2, 4], miner.pos);
    }
    let mut impacts = 0;
    for _ in 0..60 {
        impacts += s.step(&[miner], false, DT).iter().filter(|e| matches!(e, sim::Effect::Impact(_))).count();
    }
    assert_eq!(impacts, 2);
    assert_eq!([Y, Y + 1].map(|y| at(&s, 8, y, 4)), [SAND, GRAVEL]);
    assert_eq!([Y, Y + 1].map(|y| at(&s, 4, y, 4)), [AIR, AIR]);
    assert_eq!([SAND, GRAVEL].map(|id| lying(&s, id)), [1, 1]);
}

#[test]
fn loose_sand_at_head_height_can_be_picked_up_even_at_the_item_limit() {
    let mut w = World::new(164);
    w.bare_chunk(0, 0);
    // The miner stands one step lower and leans into the next column.
    for x in 3..=5 {
        for z in 3..=5 {
            w.set_block(x, Y - 1 - i32::from(x == 3), z, BEDROCK);
        }
    }
    // The torch keeps sand from sliding down the step.
    w.set_block(3, Y - 1, 4, TORCH);
    let mut s = Sim::new(w);
    let miner = life::Person { id: 1, pos: [3.9, (Y - 1) as f32, 4.5], ahead: [1.0, 0.0, 0.0], hand: AIR, mortal: true };
    for _ in 0..256 {
        s.bodies.drop_item(DIRT, middle([5, Y, 5]));
    }
    s.bodies.throw(SAND, middle([4, Y + 1, 4]), [0.0; 3]);
    for _ in 0..60 {
        s.step(&[miner], false, DT);
    }
    assert!(!s.bodies.moving());
    assert_eq!(at(&s, 4, Y, 4), AIR);
    assert_eq!([SAND, DIRT].map(|id| lying(&s, id)), [1, 255]);
}

/// A room of `wide` by `wide` cells, dug far below into whole rock.
fn room(s: &mut Sim, wide: i32, prop: bool) {
    for (x, z) in (-9..=9).flat_map(|x| (-9..=9).map(move |z| (x, z))) {
        for y in 28..42 {
            s.world.chunks.get_mut(&(x >> 4, z >> 4)).unwrap().set((x & 15) as usize, y, (z & 15) as usize, STONE);
        }
    }
    let half = wide / 2;
    if prop {
        s.world.set_block(0, 30, 0, WOOD_LOG);
    }
    for (x, z) in (-half..=half).flat_map(|x| (-half..=half).map(move |z| (x, z))) {
        if !prop || (x, z) != (0, 0) {
            dig(s, x, 30, z);
        }
    }
}

#[test]
fn a_wide_roof_comes_down_and_a_prop_holds_it() {
    // Tunnels and small rooms are safe.
    let mut s = table();
    room(&mut s, 3, false);
    run(&mut s, 6.0);
    assert_eq!(at(&s, 0, 31, 0), STONE);
    // Without a prop it crumbles first.
    let mut s = table();
    room(&mut s, 7, false);
    run(&mut s, 0.5);
    assert_eq!(at(&s, 0, 31, 0), STONE);
    assert!(!s.roofs.crumbs.is_empty());
    run(&mut s, 12.0);
    assert_eq!((at(&s, 0, 31, 0), at(&s, 3, 31, 0)), (AIR, STONE));
    assert!((29..42).any(|y| at(&s, 0, y, 0) == STONE) && at(&s, 0, 36, 0) == STONE, "it stops");
    // With one it holds.
    let mut s = table();
    room(&mut s, 5, true);
    run(&mut s, 6.0);
    assert_eq!(at(&s, 1, 31, 0), STONE);
}

#[test]
fn a_prop_that_slips_no_longer_holds() {
    let mut s = table();
    room(&mut s, 3, false);
    // Three high, seven wide, with a prop of three logs.
    for (x, z, y) in (-3..=3).flat_map(|x| (-3..=3).flat_map(move |z| (30..33).map(move |y| (x, z, y)))) {
        s.world.set_block(x, y, z, if (x, z) == (0, 0) { WOOD_LOG } else { AIR });
    }
    run(&mut s, 5.0);
    assert_eq!(at(&s, 1, 33, 0), STONE);
    dig(&mut s, 0, 30, 0);
    run(&mut s, 8.0);
    assert_eq!(at(&s, 0, 33, 0), AIR);
}

#[test]
fn a_helper_walks_around_a_train_and_not_through_it() {
    let mut s = table();
    let mut lay = |x: i32, id: block::Id| {
        let [a, b, c] = middle([x, Y, 0]);
        s.put([x, Y, 0], id, [a - 2.0, b, c])
    };
    assert!((-14..=14).all(|x| lay(x, RAIL)));
    assert!([0, 3, -3].into_iter().all(|x| lay(x, COACH)));
    run(&mut s, 0.1);
    assert_eq!(s.rails.seen.len(), 3);
    let id = s.life.add(life::Species::Helper, [0.5, Y as f32, -3.5]).id;
    s.life.creatures.iter_mut().find(|c| c.id == id).unwrap().master = 1;
    let who = life::Person { id: 1, pos: [0.5, Y as f32, 7.0], ahead: [0.0, 0.0, -1.0], hand: AIR, mortal: false };
    let pos = |s: &Sim| s.life.creatures.iter().find(|c| c.id == id).unwrap().pos;
    for _ in 0..(25.0 / DT) as usize {
        s.step(&[who], false, DT);
        let p = pos(&s);
        let inside = s.rails.seen.iter().any(|c| (p[0] - c.pos[0]).abs() < 1.1 && (p[2] - c.pos[2]).abs() < 0.6);
        assert!(!inside, "{p:?}");
    }
    assert!(pos(&s)[2] > 2.0, "{:?}", pos(&s));
}
