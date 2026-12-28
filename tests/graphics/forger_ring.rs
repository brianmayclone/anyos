//! A Tokamak in the world: its parts, its hunger for power, and what
//! accidents do to it. Without a window.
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
use physics::Cell;
use sim::ring::{self, HEATER as HEATER_POWER};
use sim::Sim;
use tokamak::{Event, Wish};
use world::World;


#[path = "../../apps/forger/src/demo/builder.rs"]
mod builder;
#[path = "../../apps/forger/src/demo/ring_yard.rs"]
mod ring_yard;

const DT: f32 = 1.0 / 20.0;
const Y: i32 = 151;
const HEART_AT: Cell = [0, Y + 2, 0];

fn yard() -> Sim {
    let mut w = World::new(164);
    w.ensure_chunks_around(0, 0, 2);
    for (x, z) in (-14..=14).flat_map(|x| (-14..=14).map(move |z| (x, z))) {
        w.set_block(x, Y - 1, z, BEDROCK);
    }
    ring_yard::build(&mut w, [0, Y, 0]);
    Sim::new(w)
}

fn run(s: &mut Sim, seconds: f32) {
    (0..(seconds / DT) as usize).for_each(|_| {
        s.step(&[], false, DT);
    });
}

fn unit(s: &Sim) -> &ring::Unit {
    &s.rings.units[&HEART_AT]
}

fn ask(s: &mut Sim, field: f32, gas: f32, heating: f32) {
    s.rings.ask(HEART_AT, Wish { field, gas, heating });
}

/// Cold, filled and burning by itself.
fn burning() -> Sim {
    let mut s = yard();
    run(&mut s, 3.0);
    let p = unit(&s).parts;
    assert_eq!((p.vessels, p.coils, p.coolers, p.heaters[0], p.pumps, p.turbines), (16, 8, [4, 4], 4, [8, 8], 13), "{:?}", s.circuit.lines);
    (0..8).for_each(|_| assert_eq!(s.tend(HEART_AT, DROPS), Some(true)));
    assert_eq!(s.tend(HEART_AT, DROPS), None, "the tank is full");
    s.rings.units.get_mut(&HEART_AT).unwrap().ring.cold = 19.0;
    ask(&mut s, 1.0, 0.0, 0.0);
    run(&mut s, 30.0);
    ask(&mut s, 1.0, 0.8, 0.75);
    run(&mut s, 2.0);
    assert_eq!(unit(&s).parts.heaters, [4, 4], "{:?}", s.circuit.lines);
    for _ in 0..60 {
        run(&mut s, 1.0);
        if unit(&s).ring.lit() {
            break;
        }
    }
    ask(&mut s, 1.0, 0.8, 0.0);
    run(&mut s, 20.0);
    let u = unit(&s);
    assert!(u.ring.lit() && u.news == (1, Some(Event::Lights)) && u.out.power > 3000.0, "{u:?}");
    s
}

#[test]
fn it_starts_with_borrowed_power_and_then_feeds_itself() {
    let mut s = burning();
    assert_eq!(s.world.get_block(0, Y + 2, 0), HEART_ON);
    for x in -10..=10 {
        s.world.set_block(x, Y + 1, -10, AIR);
        s.world.set_block(x, Y + 1, -8, AIR);
    }
    run(&mut s, 60.0);
    let u = unit(&s);
    assert!(u.parts.coolers == [4, 4] && u.out.power > 3000.0 && u.ring.wear == 0.0, "{u:?}");
    let [gives, needs] = s.circuit.lines[&[-7, Y + 1, 1]];
    println!("line {gives} {needs}");
    assert!(gives > 3000.0 && needs < 500.0);
}

#[test]
fn heaters_only_draw_what_somebody_asks_for() {
    let mut s = yard();
    run(&mut s, 3.0);
    let needs = |s: &Sim| s.circuit.lines[&[-3, Y + 1, -7]][1];
    let idle = needs(&s);
    ask(&mut s, 0.0, 0.0, 0.5);
    run(&mut s, 3.0);
    assert!((needs(&s) - idle - 4.0 * HEATER_POWER * 0.5).abs() < 1.0);
    // Generators for one and a half thousand: too much is dark for everybody.
    for x in -10..=10 {
        s.world.set_block(x, Y + 1, -10, AIR);
    }
    run(&mut s, 3.0);
    assert_eq!(unit(&s).parts.coolers, [4, 0]);
}

#[test]
fn a_gap_ends_it_and_iron_mends_the_wall() {
    let mut s = burning();
    assert_eq!(s.tend(HEART_AT, IRON), None, "nothing to mend");
    ask(&mut s, 1.0, 1.0, 0.0);
    run(&mut s, 40.0);
    let u = unit(&s);
    assert!(u.news.1 == Some(Event::BreaksOff) && u.ring.wear > 0.1 && u.wish.gas == 0.0, "{u:?}");
    let before = u.ring.wear;
    assert_eq!(s.tend(HEART_AT, IRON), Some(true));
    assert!(unit(&s).ring.wear < before);
    s.world.set_block(3, Y + 2, 1, AIR);
    ask(&mut s, 1.0, 0.8, 1.0);
    run(&mut s, 20.0);
    assert_eq!((unit(&s).parts.vessels, unit(&s).ring.gas), (15, 0.0));
}

#[test]
fn a_worn_wall_loses_one_part_and_nothing_else() {
    let mut s = burning();
    s.rings.units.get_mut(&HEART_AT).unwrap().ring.wear = 0.95;
    ask(&mut s, 1.0, 1.0, 0.0);
    run(&mut s, 40.0);
    assert_eq!(unit(&s).news.1, Some(Event::Cracks));
    assert_eq!(unit(&s).parts.vessels, 15);
    // Its coil may come down with it.
    assert!(unit(&s).parts.coils >= 7);
}

#[test]
fn a_still_drips_and_waits_when_nobody_collects() {
    let mut s = yard();
    run(&mut s, 50.0);
    let lie = |s: &Sim| s.bodies.lying().filter(|l| l.0 == DROPS).count();
    assert_eq!(lie(&s), 1);
    run(&mut s, 400.0);
    assert!((3..=5).contains(&lie(&s)), "{}", lie(&s));
}

#[test]
fn every_part_can_be_made_and_stands() {
    for id in [HEART, VESSEL, COIL, COOLER, HEATER, STILL, CONSOLE] {
        assert!(known(id) && is_collectible(id) && !is_carried(id) && is_furniture(id), "{}", name(id));
        assert!(inventory::MATERIALS.contains(&id) && inventory::RECIPES.iter().any(|r| r.product == id), "{}", name(id));
    }
    assert!(is_carried(DROPS) && inventory::MATERIALS.contains(&DROPS) && item(HEART_ON) == HEART);
}
