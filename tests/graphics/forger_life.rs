//! Animals, night walkers and helpers, without a window.
#![allow(dead_code)]
extern crate alloc;
#[path = "../../apps/forger/src/block.rs"]
mod block;
#[path = "../../apps/forger/src/life.rs"]
mod life;
#[path = "../../apps/forger/src/math.rs"]
mod math;
#[path = "../../apps/forger/src/noise.rs"]
mod noise;
#[path = "../../apps/forger/src/physics.rs"]
mod physics;
#[path = "../../apps/forger/src/land.rs"]
mod land;
#[path = "../../apps/forger/src/world.rs"]
mod world;

use life::{mind, path, Deed, Life, Order, Person, Species};
use physics::bodies::Bodies;
use physics::flow::Flow;
use world::World;

const DT: f32 = 1.0 / 60.0;

/// A level field high above the land.
fn field() -> World {
    let mut w = World::new(164);
    w.ensure_chunks_around(0, 0, 3);
    for x in -40..=40 {
        for z in -40..=40 {
            w.set_block(x, 150, z, block::BEDROCK);
        }
    }
    w
}

fn person(x: f32, z: f32) -> Person {
    Person { id: 1, pos: [x, 151.0, z], ahead: [0.0, 0.0, -1.0], mortal: true }
}

/// Run for some seconds, carry out what creatures ask for.
fn run(w: &mut World, life: &mut Life, who: Person, dark: bool, seconds: f32) -> Vec<Deed> {
    let mut all = Vec::new();
    let mut bodies = Bodies::new(1);
    let mut flow = Flow::default();
    for _ in 0..(seconds / DT) as usize {
        for deed in life.step(w, &[who], dark, DT) {
            match deed {
                Deed::Break([x, y, z]) => {
                    w.set_block(x, y, z, block::AIR);
                    bodies.collapse(w, &mut flow, &[[x, y, z]], [1.0, 0.0, 0.0]);
                }
                Deed::Place([x, y, z], id) => {
                    assert!(w.can_place(x, y, z));
                    w.set_block(x, y, z, id);
                }
                _ => {}
            }
            all.push(deed);
        }
        bodies.step(w, &mut flow, DT);
    }
    all
}

#[test]
fn ways_lead_around_walls_and_up_steps() {
    let mut w = field();
    for z in -6..=6 {
        for y in 151..=153 {
            w.set_block(3, y, z, block::STONE);
        }
    }
    let way = path::find(&w, [0, 151, 0], [6, 151, 0], 0, 2);
    assert_eq!(way.last(), Some(&[6, 151, 0]));
    assert!(way.iter().all(|&c| path::stands(&w, c, 2)));
    assert!(way.iter().any(|c| c[2].abs() == 7));
    w.set_block(10, 151, 10, block::STONE);
    w.set_block(11, 152, 10, block::STONE);
    let up = path::find(&w, [9, 151, 10], [11, 153, 10], 0, 2);
    assert_eq!(up, [[10, 152, 10], [11, 153, 10]]);
    // Without a way it still ends, at the place next to the goal.
    for (x, z) in [(20, 21), (22, 21), (21, 20), (21, 22), (20, 20), (22, 22), (20, 22), (22, 20)] {
        for y in 151..=154 {
            w.set_block(x, y, z, block::STONE);
        }
    }
    let shut = path::find(&w, [15, 151, 21], [21, 151, 21], 0, 2);
    assert!(shut.last() != Some(&[21, 151, 21]));
}

#[test]
fn a_night_walker_finds_and_strikes_and_dies_by_day() {
    let mut w = field();
    let mut life = Life::new(3);
    life.add(Species::Husk, [12.5, 151.0, 0.5]);
    for z in -3..=3 {
        w.set_block(6, 151, z, block::STONE);
        w.set_block(6, 152, z, block::STONE);
    }
    let deeds = run(&mut w, &mut life, person(0.5, 0.5), true, 9.0);
    let strikes = deeds.iter().filter(|d| matches!(d, Deed::Strike { person: 1, .. })).count();
    assert!((2..=12).contains(&strikes), "{strikes} strikes");
    let day = run(&mut w, &mut life, person(0.5, 0.5), false, 2.0);
    assert!(day.iter().any(|d| matches!(d, Deed::Gone { species: Species::Husk, .. })));
}

#[test]
fn a_helper_follows_builds_a_hut_and_guards() {
    let mut w = field();
    let mut life = Life::new(3);
    let who = person(0.5, 0.5);
    let helper = life.add(Species::Helper, [20.5, 151.0, 0.5]);
    helper.master = 1;
    run(&mut w, &mut life, who, false, 8.0);
    let at = |life: &Life| life.creatures.iter().find(|c| c.species == Species::Helper).unwrap().clone();
    assert!(math::length(math::sub(at(&life).pos, who.pos)) < 4.0);
    life.creatures.iter_mut().find(|c| c.species == Species::Helper).unwrap().order = Order::Build;
    let deeds = run(&mut w, &mut life, who, false, 60.0);
    let placed = deeds.iter().filter(|d| matches!(d, Deed::Place(..))).count();
    assert_eq!(placed, mind::plan().len());
    assert_eq!(at(&life).order, Order::Follow);
    // The hut stands by itself.
    let cells: Vec<_> = deeds.iter().filter_map(|d| if let Deed::Place(c, _) = d { Some(*c) } else { None }).collect();
    assert!(physics::structure::falling(&w, &cells).is_empty());
    life.creatures.iter_mut().find(|c| c.species == Species::Helper).unwrap().order = Order::Guard;
    life.add(Species::Husk, [0.5, 151.0, 9.5]);
    let deeds = run(&mut w, &mut life, who, true, 12.0);
    assert!(deeds.iter().any(|d| matches!(d, Deed::Gone { species: Species::Husk, .. })));
}

#[test]
fn a_helper_fells_trees_in_the_real_land() {
    let mut w = World::new(164);
    w.ensure_chunks_around(0, 0, 4);
    let (x, y, z) = w.spawn();
    let who = Person { id: 1, pos: [x, y, z], ahead: [0.0, 0.0, -1.0], mortal: true };
    let mut life = Life::new(3);
    let helper = life.add(Species::Helper, [x, y, z]);
    helper.master = 1;
    helper.order = Order::Gather;
    let deeds = run(&mut w, &mut life, who, false, 45.0);
    let felled = deeds.iter().filter(|d| matches!(d, Deed::Break(..))).count();
    assert!(felled >= 2, "{felled} trees");
}

#[test]
fn herds_stay_small_dry_and_out_of_blocks() {
    let mut w = World::new(164);
    w.ensure_chunks_around(0, 0, 4);
    let (x, y, z) = w.spawn();
    let who = Person { id: 1, pos: [x, y, z], ahead: [0.0, 0.0, -1.0], mortal: true };
    let mut life = Life::new(9);
    let start = std::time::Instant::now();
    run(&mut w, &mut life, who, false, 60.0);
    println!("a minute of life: {:?}, {} animals", start.elapsed(), life.creatures.len());
    assert!((4..=14).contains(&life.creatures.len()));
    for c in &life.creatures {
        let [x, y, z] = math::cell(math::add(c.pos, [0.0, 0.3, 0.0]));
        assert!(!w.is_solid(x, y, z), "{:?} stuck", c.species);
    }
    run(&mut w, &mut life, who, true, 30.0);
    let husks = life.creatures.iter().filter(|c| c.species == Species::Husk).count();
    assert!((1..=7).contains(&husks), "{husks} at night");
}
