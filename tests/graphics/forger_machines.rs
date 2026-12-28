//! Water wheels, belts and lifts, without a window.
#![allow(dead_code)]
extern crate alloc;
#[path = "../../libs/libforger/src/tokamak.rs"]
mod tokamak;
#[path = "../../libs/libforger/src/reactor.rs"]
mod reactor;
#[path = "../../libs/libforger/src/research.rs"]
mod research;
#[path = "../../libs/libforger/src/inventory.rs"]
mod inventory;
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
#[path = "../../libs/libforger/src/life.rs"]
mod life;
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
#[path = "../../libs/libforger/src/land.rs"]
mod land;
#[path = "../../libs/libforger/src/relief.rs"]
mod relief;
#[path = "../../libs/libforger/src/world.rs"]
mod world;

use block::*;
use machines::{belt, wheel};
use math::*;
use physics::bodies::Kind;
use physics::Cell;
use sim::Sim;
use world::{World, SEA_LEVEL};

const DT: f32 = 1.0 / 60.0;
const Y: i32 = 151;

/// Even ground at height 150.
fn table() -> Sim {
    let mut w = World::new(164);
    w.ensure_chunks_around(0, 0, 2);
    for x in -14..=14 {
        for z in -14..=14 {
            w.set_block(x, 150, z, BEDROCK);
        }
    }
    Sim::new(w)
}

fn person(pos: V3) -> life::Person {
    life::Person { id: 1, pos, ahead: [0.0, 0.0, -1.0], hand: AIR, mortal: false }
}

fn run(s: &mut Sim, seconds: f32, people: &[life::Person]) {
    (0..(seconds / DT) as usize).for_each(|_| {
        s.step(people, false, DT);
    });
}

fn faces(way: u8) -> block::Id {
    set_cell(Set { item: BELT, direction: way, second: false, open: false })
}

/// A place in a river that flows mostly along x, deep enough for a wheel.
fn river(seed: u32) -> (World, Cell, V3) {
    let mut w = World::with_land(seed, land::NEWEST);
    let (x0, z0) = w.start;
    for i in 0..200_000i32 {
        let (s, c) = sin_cos(i as f32 * 0.7 % 6.283);
        let (x, z) = (x0 + (s * i as f32 * 0.03) as i32, z0 + (c * i as f32 * 0.03) as i32);
        let flow = w.current(x, z);
        if flow[0].abs() > 1.2 && flow[2].abs() < 0.4 && w.height(x, z) < SEA_LEVEL - 1 && w.site(x, z).is_none() {
            w.ensure_chunks_around(x, z, 1);
            if (-3..=3).all(|d| w.get_block(x + d, SEA_LEVEL, z + d.signum()) == WATER && w.get_block(x - d, SEA_LEVEL, z + d.signum()) == WATER && w.get_block(x + d, SEA_LEVEL, z) == WATER && w.get_block(x + d, SEA_LEVEL + 1, z) == AIR) {
                return (w, [x, SEA_LEVEL + 1, z], flow);
            }
        }
    }
    panic!("no river in {seed}");
}

#[test]
fn rivers_flow_along_their_bed_and_nowhere_else() {
    for seed in [3, 42, 164] {
        let (w, [x, _, z], flow) = river(seed);
        // Downstream there is still a river, it does not run up its banks.
        let mut at = [x as f32, 0.0, z as f32];
        for _ in 0..20 {
            let f = w.current(at[0] as i32, at[2] as i32);
            assert!(length(f) > 0.2, "{seed}: {at:?}");
            at = add(at, scale(f, 1.0));
        }
        assert!(length(flow) < 1.8);
        // Hardly any land lies in a current.
        let wet = |x: i32, z: i32| w.height(x, z) < SEA_LEVEL + 3;
        let all: Vec<(i32, i32)> = (0..90 * 90).map(|i| (x + (i % 90 - 45) * 9, z + (i / 90 - 45) * 9)).filter(|&(a, b)| length(w.current(a, b)) > 0.6).collect();
        let dry = all.iter().filter(|&&(a, b)| !wet(a, b)).count();
        assert!(all.len() > 20 && dry * 20 < all.len(), "{seed}: {dry} of {}", all.len());
    }
    // The first worlds keep their still water.
    assert_eq!(World::new(42).current(10, 10), [0.0; 3]);
}

#[test]
fn a_wheel_turns_with_the_river_and_lights_a_lamp() {
    let (w, at, flow) = river(42);
    let [x, y, z] = at;
    let mut s = Sim::new(w);
    let by = [x as f32, y as f32 + 1.0, z as f32 - 2.0];
    // It needs something for its axle.
    assert!(!s.put(at, WATER_WHEEL, by));
    s.world.set_block(x, y - 1, z + 1, WOOD_PLANKS);
    assert!(s.put(at, WATER_WHEEL, by));
    s.world.set_block(x, y - 1, z + 2, WOOD_PLANKS);
    s.world.set_block(x, y, z + 1, CABLE);
    s.world.set_block(x, y, z + 2, LAMP);
    run(&mut s, 1.0, &[]);
    let wheel::State::Turns(speed) = wheel::state(&s.world, at) else { panic!("{:?}", wheel::state(&s.world, at)) };
    assert_eq!(speed > 0.0, flow[0] > 0.0);
    assert_eq!(s.world.get_block(x, y, z + 2), LAMP_ON);
    // Something in the way stops it, and the light goes out.
    s.world.set_block(x + 1, y, z, STONE);
    run(&mut s, 1.0, &[]);
    assert_eq!(wheel::state(&s.world, at), wheel::State::Blocked);
    assert_eq!(s.world.get_block(x, y, z + 2), LAMP);
    s.world.set_block(x + 1, y, z, AIR);
    run(&mut s, 1.0, &[]);
    assert_eq!(s.world.get_block(x, y, z + 2), LAMP_ON);
    // Without the jetty it comes off.
    s.world.set_block(x, y, z + 1, AIR);
    s.dig([x, y - 1, z + 1], by);
    run(&mut s, 1.0, &[]);
    assert_ne!(s.world.get_block(x, y, z), WATER_WHEEL);
    assert_eq!(s.world.get_block(x, y, z + 2), LAMP);
}

#[test]
fn a_wheel_stands_still_in_a_lake() {
    let mut s = table();
    s.world.set_block(0, Y, 1, STONE);
    s.world.set_block(0, Y + 1, 0, WATER_WHEEL);
    assert_eq!(wheel::state(&s.world, [0, Y + 1, 0]), wheel::State::Dry);
    (-1..=1).for_each(|x| s.world.set_block(x, Y, 0, WATER));
    assert_eq!(wheel::state(&s.world, [0, Y + 1, 0]), wheel::State::Still);
    (-1..=1).filter(|x| *x != 0).for_each(|x| s.world.set_block(x, Y + 1, 0, WATER));
    assert_eq!(wheel::state(&s.world, [0, Y + 1, 0]), wheel::State::Deep);
}

/// Five belts to the east, then five to the south, and a cell at their start.
fn line() -> Sim {
    let mut s = table();
    (0..5).for_each(|x| s.world.set_block(x, Y, 0, faces(1)));
    (0..5).for_each(|z| s.world.set_block(5, Y, z, faces(2)));
    s
}

#[test]
fn a_belt_takes_things_around_a_corner() {
    let mut s = line();
    s.bodies.drop_item(IRON_ORE, [0.5, Y as f32 + 1.3, 0.5]);
    run(&mut s, 2.0, &[]);
    assert!(s.world.running.is_empty() && s.bodies.lying().next().unwrap().1[0] < 2.5);
    s.world.set_block(-1, Y, 0, BATTERY);
    run(&mut s, 7.5, &[]);
    assert_eq!(s.world.running.len(), 10);
    let (id, pos) = s.bodies.lying().next().unwrap();
    assert!(id == IRON_ORE && (pos[0] - 5.5).abs() < 0.8 && pos[2] > 4.8, "{pos:?}");
    // It fell off the end.
    assert!(pos[1] < Y as f32 + 0.6, "{pos:?}");
}

#[test]
fn a_belt_carries_animals_and_turns_rubble_into_a_load() {
    let mut s = line();
    s.world.set_block(-1, Y, 0, BATTERY);
    s.bodies.throw(COAL_ORE, [1.5, Y as f32 + 1.6, 0.5], [0.0; 3]);
    let near = [person([2.0, Y as f32, 6.0])];
    let id = s.life.add(life::Species::Woolly, [0.5, Y as f32 + 1.0, 0.5]).id;
    run(&mut s, 0.6, &near);
    let hen = s.life.creatures.iter().find(|c| c.id == id).unwrap();
    assert!(hen.pos[0] > 1.0, "{:?}", hen.pos);
    run(&mut s, 5.0, &near);
    assert!(s.bodies.cubes.iter().any(|c| c.kind == Kind::Item && c.id == COAL_ORE));
    assert!((0..6).all(|x| s.world.get_block(x, Y + 1, 0) == AIR));
}

/// A lift of two blocks in a shaft with openings at 4 and 9.
fn shaft() -> Sim {
    let mut s = table();
    for y in 0..14 {
        for (x, z) in [(-1, 0), (0, -1), (1, -1), (0, 1), (1, 1), (2, 0)] {
            let gap = x == -1 && (matches!(y, 5 | 6 | 10 | 11) || y < 2);
            if !gap {
                s.world.set_block(x, Y + y, z, BRICK);
            }
        }
    }
    s.world.set_block(0, Y, 0, LIFT);
    s.world.set_block(1, Y, 0, LIFT);
    s
}

#[test]
fn a_lift_stops_at_every_floor_and_carries_somebody() {
    let mut s = shaft();
    let base = Y as f32 + 1.0;
    let mut me = person([1.0, base, 0.5]);
    run(&mut s, 0.5, &[me]);
    assert_eq!(s.machines.lifts.cabs.len(), 1);
    // The wall of the shaft can be stepped on as well, at 13.
    // It needs power.
    assert_eq!(s.ride_lift(me.pos, -0.8), Some(false));
    s.world.set_block(3, Y, 0, BATTERY);
    s.world.set_block(2, Y, 0, SWITCH_ON);
    run(&mut s, 0.5, &[me]);
    assert_eq!(s.machines.lifts.cabs[0].stops(&s.world), [0, 4, 9, 13]);
    assert_eq!(s.ride_lift(me.pos, 0.0), None);
    for (pitch, goal) in [(-0.8, 4.0), (-0.8, 9.0), (0.8, 4.0), (0.8, 0.0)] {
        assert_eq!(s.ride_lift(me.pos, pitch), Some(true));
        for _ in 0..(5.0 / DT) as usize {
            s.step(&[me], false, DT);
            // The feet stay on the platform.
            me.pos[1] = s.lift_at(me.pos).expect("on the platform").floor();
        }
        assert_eq!(s.machines.lifts.heights(), [([0, Y, 0], goal)]);
    }
    assert_eq!(s.ride_lift(me.pos, 0.8), Some(false));
}

#[test]
fn a_lift_comes_to_who_waits_and_crushes_nobody() {
    let mut s = shaft();
    s.world.set_block(3, Y, 0, BATTERY);
    s.world.set_block(2, Y, 0, SWITCH_ON);
    let above = [person([-0.6, Y as f32 + 5.0, 0.5])];
    run(&mut s, 5.0, &above);
    assert_eq!(s.machines.lifts.cabs[0].height, 4.0);
    // Somebody in the shaft below holds it up.
    let below = [person([0.5, Y as f32 + 1.0, 0.5])];
    assert!(s.machines.lifts.call([0, Y, 0]));
    run(&mut s, 5.0, &below);
    assert!(s.machines.lifts.cabs[0].floor() > below[0].pos[1] + 1.8);
    run(&mut s, 5.0, &[]);
    assert_eq!(s.machines.lifts.cabs[0].height, 0.0);
    // Without power it stays where it is.
    run(&mut s, 2.0, &above);
    s.world.set_block(3, Y, 0, AIR);
    run(&mut s, 1.0, &[]);
    let height = s.machines.lifts.cabs[0].height;
    assert!(height > 0.0);
    run(&mut s, 2.0, &above);
    assert_eq!(s.machines.lifts.cabs[0].height, height);
}

#[test]
fn a_lift_takes_things_along() {
    let mut s = shaft();
    s.world.set_block(3, Y, 0, BATTERY);
    s.world.set_block(2, Y, 0, SWITCH_ON);
    s.bodies.drop_item(GOLD_ORE, [1.0, Y as f32 + 1.4, 0.5]);
    run(&mut s, 2.0, &[]);
    assert!(s.ride_lift([1.0, Y as f32 + 1.0, 0.5], -0.8) == Some(true));
    run(&mut s, 4.0, &[]);
    let (_, pos) = s.bodies.lying().next().unwrap();
    assert!((pos[1] - (Y as f32 + 5.0)).abs() < 0.3, "{pos:?}");
}

#[test]
fn every_state_of_a_machine_has_its_material() {
    for id in 0..=u16::MAX {
        if is_machine(id) {
            assert!(known(id) && is_breakable(id) && !name(id).is_empty() && (is_electric(id) || matches!(id, RAM | TAP)));
            assert!(is_collectible(item(id)) && (item(id) as usize) < KINDS);
        }
    }
    assert!((0..4).all(|d| set(faces(d)).is_some_and(|s| s.direction == d && s.item == BELT)));
    assert_eq!(belt::SPEED, 1.8);
}

#[test]
fn a_belt_loads_a_goods_wagon() {
    let mut w = World::new(164);
    w.ensure_chunks_around(0, 0, 2);
    for (x, z) in (-10..=10).flat_map(|x| (-10..=10).map(move |z| (x, z))) {
        w.set_block(x, 150, z, BEDROCK);
        (151..158).for_each(|y| w.set_block(x, y, z, AIR));
    }
    for z in (-6..=6).rev() {
        crate::physics::rail::put(&mut w, [0, 151, z], [0.0, 0.0, -1.0], &|_| false);
    }
    // A belt one block above the track that ends beside it.
    (1..=4).for_each(|x| w.set_block(x, 152, 0, faces(3)));
    w.set_block(4, 152, 1, BATTERY);
    let mut s = Sim::new(w);
    s.rails.place(&s.world, 1, HOPPER, [0, 151, 0], [0.0, 0.0, -1.0]).unwrap();
    run(&mut s, 1.0, &[]);
    let wagon = s.rails.seen[0].pos;
    assert!(wagon[2].abs() < 1.5, "{wagon:?}");
    for _ in 0..5 {
        s.bodies.drop_item(COAL_ORE, [4.5, 153.3, 0.5]);
        run(&mut s, 0.8, &[]);
    }
    run(&mut s, 6.0, &[]);
    assert_eq!(s.rails.seen[0].load, (COAL_ORE, 5), "{:?}", s.bodies.cubes.iter().map(|c| c.pos).collect::<Vec<_>>());
    // Another material does not mix with it.
    s.bodies.drop_item(STONE, [4.5, 153.3, 0.5]);
    run(&mut s, 6.0, &[]);
    assert_eq!(s.rails.seen[0].load, (COAL_ORE, 5));
}

#[test]
fn a_ram_lifts_river_water_through_pipes_to_a_fountain() {
    use machines::pipes::{ram, State, Tap, LIFT};
    let (mut w, [x, y, z], _) = river(42);
    for up in 0..60 {
        w.set_block(x, y + up, z, AIR);
        w.set_block(x + 1, y + up, z, AIR);
    }
    w.set_block(x, y - 1, z, WATER);
    w.set_block(x, y, z, RAM);
    assert_eq!(ram(&w, [x, y, z]), State::Works);
    let high = y + LIFT + 5;
    (y + 1..high).for_each(|y| w.set_block(x, y, z, PIPE));
    w.set_block(x, high, z, TAP);
    let mut s = Sim::new(w);
    let person = [person([x as f32 + 3.0, y as f32 + 40.0, z as f32])];
    let tap = |s: &Sim| s.machines.pipes.taps[&[x, high, z]];
    run(&mut s, 2.0, &person);
    assert_eq!(tap(&s), Tap::TooHigh(5));
    // A second one on the same pipes.
    s.world.set_block(x + 1, y - 1, z, WATER);
    s.world.set_block(x + 1, y, z, RAM);
    s.world.set_block(x + 1, y + 1, z, PIPE);
    run(&mut s, 2.0, &person);
    assert_eq!(tap(&s), Tap::Flows);
    assert!(s.world.running.contains_key(&[x, high, z]));
    // A gap, and the fountain is dry.
    s.world.set_block(x, y + 9, z, AIR);
    run(&mut s, 2.0, &person);
    assert_eq!(tap(&s), Tap::Alone);
}

#[test]
fn a_ram_away_from_the_river_does_nothing() {
    use machines::pipes::{ram, State};
    let mut s = table();
    s.world.set_block(0, Y, 0, RAM);
    assert_eq!(ram(&s.world, [0, Y, 0]), State::Dry);
}
