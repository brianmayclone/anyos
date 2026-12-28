//! Coal power stations: chimney, water, turbines, belts and wagons. Without
//! a window.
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

#[path = "../../apps/forger/src/demo/coal_yard.rs"]
mod coal_yard;

use block::*;
use coal_yard::{BELT_FROM, BOILERS};
use physics::Cell;
use sim::firebox::{Around, Firebox, FULL, PLUG, TURNED};
use sim::{steam, Sim};
use world::World;

const DT: f32 = 1.0 / 20.0;
const Y: i32 = 151;

fn yard() -> Sim {
    let mut w = World::new(164);
    w.land = 0;
    w.ensure_chunks_around(0, 0, 2);
    coal_yard::build(&mut w, [0, Y, 0]);
    let mut s = Sim::new(w);
    run(&mut s, 3.0);
    s
}

fn at(c: Cell) -> Cell {
    [c[0], Y + c[1], c[2]]
}

fn run(s: &mut Sim, seconds: f32) {
    (0..(seconds / DT) as usize).for_each(|_| {
        s.step(&[], false, DT);
    });
}

fn unit(s: &Sim, n: usize) -> steam::Unit {
    s.boilers.units[&at(BOILERS[n])]
}

fn burn(around: Around, seconds: f32) -> (Firebox, f32, bool) {
    let mut f = Firebox { coal: 64.0, ..Firebox::default() };
    assert!(f.light());
    let (mut power, mut plug) = (0.0, false);
    for _ in 0..(seconds / DT) as usize {
        let (p, melts) = f.step(&around, DT);
        (power, plug) = (p, plug | melts);
    }
    (f, power, plug)
}

#[test]
fn the_chimney_decides_how_well_it_burns() {
    let power = |draught| burn(Around { draught, water: true, turbines: 1600.0 }, 200.0).1;
    let (none, half, full) = (power(0.0), power(0.5), power(1.0));
    assert!(none < 30.0 && half > 100.0 && half < full * 0.6 && full > FULL * TURNED * 0.85 && full < FULL * TURNED, "{none} {half} {full}");
}

#[test]
fn a_dry_boiler_puts_its_fire_out_and_a_full_one_calms_down() {
    let (dry, _, plug) = burn(Around { draught: 1.0, water: false, turbines: 1600.0 }, 240.0);
    assert!(plug && dry.fire == 0.0 && dry.coal > 50.0, "{dry:?}");
    // Nobody takes the steam: the damper closes, nothing breaks.
    let (calm, power, plug) = burn(Around { draught: 1.0, water: true, turbines: 0.0 }, 900.0);
    assert!(!plug && power == 0.0 && calm.fire < 0.25 && calm.heat < PLUG * 0.8, "{calm:?}");
    let mut empty = Firebox::default();
    assert!(!empty.light());
}

#[test]
fn a_station_gives_power_and_smoke() {
    let mut s = yard();
    assert_eq!(unit(&s, 0).flue, steam::Flue { high: coal_yard::HIGH as u8, shut: false });
    assert!(!s.boilers.light(at(BOILERS[0])), "nothing to burn");
    for b in BOILERS {
        assert_eq!((s.stoke(at(b), 100), s.stoke(at(b), 5)), (64, 0));
        assert_eq!(s.tend(at(b), LIGHTER), Some(false));
        assert_eq!(s.tend(at(b), TORCH), None, "it burns already");
    }
    run(&mut s, 150.0);
    let (a, b) = (unit(&s, 0), unit(&s, 1));
    assert!(a.around.water && a.around.draught >= 1.0 && a.power > 280.0 && b.power > 280.0, "{a:?} {b:?}");
    let given: f32 = s.world.power.values().sum();
    assert!((given - a.power - b.power).abs() < 40.0, "{given}");
    let [x, y, z] = at(BOILERS[0]);
    assert_eq!(s.world.get_block(x, y, z), BOILER_ON);
    assert!(s.circuit.lines[&at([1, 1, 3])][0] > 560.0);
    // A lid on the chimney, and the fire is almost gone.
    s.world.set_block(x, y + coal_yard::HIGH + 1, z, STONE);
    run(&mut s, 100.0);
    assert!(unit(&s, 0).flue.shut && unit(&s, 0).power < 40.0 && unit(&s, 1).power > 280.0, "{:?}", unit(&s, 0));
}

#[test]
fn a_chimney_needs_all_its_walls() {
    let mut s = yard();
    let [x, y, z] = at(BOILERS[0]);
    s.world.set_block(x + 1, y + 5, z, AIR);
    assert_eq!(steam::flue(&s.world, [x, y, z]), steam::Flue { high: 4, shut: false });
    s.world.set_block(x + 1, y + 5, z, LEAVES);
    assert_eq!(steam::flue(&s.world, [x, y, z]).high, 4, "leaves are no wall");
}

#[test]
fn a_belt_feeds_both_boilers() {
    let mut s = yard();
    assert!(s.world.running.contains_key(&at(BELT_FROM)));
    for i in 0..90 {
        let [x, y, z] = at(BELT_FROM);
        s.bodies.drop_item(if i % 9 == 8 { STONE } else { COAL_ORE }, [x as f32 + 0.5, y as f32 + 1.2, z as f32 + 0.5]);
        s.bodies.cubes.last_mut().unwrap().vel = [0.0; 3];
        run(&mut s, 1.0);
    }
    run(&mut s, 12.0);
    let (a, b) = (unit(&s, 0).fire.coal, unit(&s, 1).fire.coal);
    assert_eq!((a, b), (64.0, 16.0), "the first takes it until it is full");
    assert_eq!(s.boilers.fed, 80);
    assert!(s.bodies.cubes.iter().filter(|c| c.kind == physics::bodies::Kind::Item).all(|c| c.id == STONE));
}

#[test]
fn a_wagon_tips_its_coal_onto_the_belt() {
    let mut s = yard();
    let [x, y, z] = at(BELT_FROM);
    for i in 0..=7 {
        s.world.set_block(x + i, y + 1, z + 1, rail_cell(1));
    }
    let id = s.bodies.number();
    s.rails.place(&s.world, id, HOPPER, [x + 2, y + 1, z + 1], [1.0, 0.0, 0.0]).unwrap();
    run(&mut s, 0.5);
    let car = s.rails.seen[0].id;
    let before = s.boilers.units.values().map(|u| u.fire.coal).sum::<f32>();
    s.rails.handle(0, car, COAL_ORE, 32);
    run(&mut s, 45.0);
    let now = s.boilers.units.values().map(|u| u.fire.coal).sum::<f32>();
    assert_eq!((now - before, s.rails.seen[0].load.1), (32.0, 0));
}

#[test]
fn a_broken_boiler_gives_its_coal_back() {
    let mut s = yard();
    let [x, y, z] = at(BOILERS[1]);
    s.stoke([x, y, z], 20);
    s.world.set_block(x, y, z, AIR);
    run(&mut s, 0.2);
    assert!(s.boilers.units.len() == 1 && s.bodies.cubes.iter().filter(|c| c.id == COAL_ORE).count() == 20);
}
