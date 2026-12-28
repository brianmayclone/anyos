//! Torches in rain and waves, without a window.
#![allow(dead_code)]
extern crate alloc;
#[path = "../../libs/libforger/src/block.rs"]
mod block;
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
#[path = "../../libs/libforger/src/sim/torches.rs"]
mod torches;
#[path = "../../libs/libforger/src/world.rs"]
mod world;

use block::*;
use torches::{Sign, Torches};
use world::{World, SEA_LEVEL};

const DT: f32 = 1.0 / 60.0;
const HIGH: i32 = 100;

fn world() -> World {
    let mut w = World::new(164);
    w.ensure_chunks_around(0, 0, 2);
    w
}

/// Seconds until every torch that goes out has, at most `most`.
fn run(w: &mut World, fall: f32, most: f32, people: &[math::V3]) -> f32 {
    let mut t = Torches::new(7);
    let mut last = 0.0;
    for i in 0..(most / DT) as usize {
        w.sea.follow(1.0 + i as f32 * DT / 2400.0, w.sea.force);
        for sign in t.step(w, fall, || people.to_vec(), DT) {
            last = i as f32 * DT;
            match sign {
                Sign::Out([x, y, z]) => w.set_block(x, y, z, TORCH_OUT),
                Sign::Lit([x, y, z]) => w.set_block(x, y, z, TORCH),
            }
        }
    }
    last
}

#[test]
fn rain_puts_out_what_has_no_roof() {
    let mut w = world();
    for i in 0..10 {
        w.set_block(i, HIGH, 0, TORCH);
        w.set_block(i, HIGH, 5, TORCH);
        // Stone right above, or a roof far up.
        w.set_block(i, HIGH + if i % 2 == 0 { 1 } else { 12 }, 5, STONE);
    }
    run(&mut w, 0.0, 60.0, &[]);
    assert!((0..10).all(|i| w.get_block(i, HIGH, 0) == TORCH), "nothing happens when it is dry");
    let last = run(&mut w, 1.0, 180.0, &[]);
    println!("the last of ten torches goes out after {last:.0} s of hard rain");
    assert!((0..10).all(|i| w.get_block(i, HIGH, 0) == TORCH_OUT) && last > 10.0);
    assert!((0..10).all(|i| w.get_block(i, HIGH, 5) == TORCH), "a roof keeps them");
    assert_eq!(w.snuffed.len(), 10);
}

#[test]
fn neighbours_light_them_when_it_is_dry() {
    let mut w = world();
    w.set_block(0, HIGH, 0, TORCH_OUT);
    w.set_block(24, HIGH, 0, TORCH_OUT);
    let near = [[3.0, HIGH as f32, 2.0]];
    run(&mut w, 0.5, 20.0, &near);
    assert_eq!(w.get_block(0, HIGH, 0), TORCH_OUT, "not in the rain");
    run(&mut w, 0.0, 60.0, &near);
    assert_eq!((w.get_block(0, HIGH, 0), w.get_block(24, HIGH, 0)), (TORCH, TORCH_OUT));
}

#[test]
fn waves_reach_a_low_pier_but_no_high_one() {
    let lights = |force: f32| {
        let mut w = world();
        for (x, z) in (-12..=12).flat_map(|x| (-12..=12).map(move |z| (x, z))) {
            for y in SEA_LEVEL - 8..=SEA_LEVEL + 40 {
                w.set_block(x, y, z, if y <= SEA_LEVEL { WATER } else { AIR });
            }
        }
        for (x, up) in [(-3, 0), (3, 2)] {
            for y in SEA_LEVEL - 8..=SEA_LEVEL + up {
                w.set_block(x, y, 0, COBBLESTONE);
            }
            w.set_block(x, SEA_LEVEL + up + 1, 0, TORCH);
        }
        w.sea.force = force;
        run(&mut w, 0.0, 60.0, &[]);
        [w.get_block(-3, SEA_LEVEL + 1, 0), w.get_block(3, SEA_LEVEL + 3, 0)]
    };
    assert_eq!(lights(0.07), [TORCH; 2]);
    assert_eq!(lights(1.0), [TORCH_OUT, TORCH]);
}

#[test]
fn a_torch_that_is_out_is_a_torch_for_everything_else() {
    assert!(known(TORCH_OUT) && is_breakable(TORCH_OUT) && is_slim(TORCH_OUT) && yields(TORCH_OUT));
    assert_eq!((item(TORCH_OUT), name(TORCH_OUT)), (TORCH, name(TORCH)));
    assert!(!is_light_source(TORCH_OUT) && !is_solid(TORCH_OUT));
}
