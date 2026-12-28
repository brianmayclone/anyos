//! Ice on a lake: where it grows, whom it carries, and holes in it.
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
#[path = "../../libs/libforger/src/weather.rs"]
mod weather;
#[path = "../../libs/libforger/src/world.rs"]
mod world;

use block::{AIR, DIRT, WATER};
use weather::Weather;
use world::ice::{cutting, CARRIES, SAFE};
use world::{World, SEA_LEVEL};

const STEP: f32 = 1.0 / 60.0;

/// A lake that gets deeper by a block with every step to the east.
fn lake(cm: f32) -> World {
    let mut w = World::new(164);
    w.ensure_chunks_around(0, 0, 2);
    for (x, z) in (-24i32..=24).flat_map(|x| (-24..=24).map(move |z| (x, z))) {
        for y in SEA_LEVEL - 12..SEA_LEVEL + 40 {
            let id = if y > SEA_LEVEL { AIR } else if y > SEA_LEVEL - x.clamp(0, 11) { WATER } else { DIRT };
            w.set_block(x, y, z, id);
        }
    }
    w.ice.grown = cm;
    w
}

fn feet(w: &World, x: f32) -> [f32; 3] {
    [x, w.level(), 0.5]
}

/// Seconds until the ice breaks below somebody who walks `speed` to the south.
fn holds(w: &mut World, x: f32, speed: f32, most: f32) -> Option<f32> {
    let mut t = 0.0;
    while t < most {
        let mut ice = core::mem::take(&mut w.ice);
        let z = 0.5 + (t * speed) % 12.0;
        ice.bear(w, &[(1, [x, w.level(), z])], STEP);
        w.ice = ice;
        if !w.ice.holes.is_empty() {
            return Some(t);
        }
        t += STEP;
    }
    None
}

#[test]
fn it_comes_and_goes_with_the_winter() {
    let cm = |season: f32| {
        let mut w = Weather::new(1);
        w.set(season, weather::Kind::Clear, 0.0, 0.0);
        w.frost()
    };
    assert!([0.4, 1.0, 2.0, 2.85].iter().all(|s| cm(*s) == 0.0));
    assert!(cm(2.95) > 0.0 && cm(3.2) > cm(3.0) && cm(3.6) >= cm(3.5));
    // No jump at the turn of the year.
    assert!((cm(3.999) - cm(0.0)).abs() < 0.5 && cm(0.1) < cm(0.0));
}

#[test]
fn shallows_freeze_first_and_without_steps() {
    let w = lake(12.0);
    assert!(w.frozen(1.5, 0.5) > w.frozen(4.5, 0.5) && w.frozen(4.5, 0.5) > 0.0);
    assert_eq!((w.frozen(9.5, 0.5), w.frozen(-3.5, 0.5)), (0.0, 0.0), "deep water is open, land has none");
    let line: Vec<f32> = (10..100).map(|i| w.frozen(i as f32 * 0.1, 0.5)).collect();
    assert!(line.windows(2).all(|p| (p[0] - p[1]).abs() < 0.6), "{line:?}");
    assert_eq!(lake(0.0).frozen(1.5, 0.5), 0.0);
}

#[test]
fn thin_ice_breaks_thick_ice_carries_and_haste_helps() {
    // Eleven blocks deep everywhere below: 17.6 cm behind the shallows.
    let at = 10.5;
    let deep = |cm: f32| lake(cm + 17.6);
    assert!(holds(&mut deep(CARRIES - 1.0), at, 0.0, 5.0).unwrap() < 0.3);
    let between = holds(&mut deep(6.0), at, 0.0, 20.0).unwrap();
    assert!((1.5..8.0).contains(&between), "a warning first: {between}");
    assert_eq!(holds(&mut deep(6.0), at, 4.0, 20.0), None, "who keeps moving gets away");
    assert_eq!(holds(&mut deep(SAFE + 0.5), at, 0.0, 60.0), None);
}

#[test]
fn somebody_falls_in_and_gets_out_again() {
    let mut w = lake(17.6 + 6.0);
    assert_eq!(w.ice_floor(feet(&w, 10.5)), Some(w.level()));
    w.ice.open([10.5, 0.5], 1.25);
    assert_eq!(w.ice_floor(feet(&w, 10.5)), None);
    assert_eq!(w.ice_lid([10.5, w.level() - 2.0, 0.5]), None, "the hole is the way out");
    let lid = w.ice_lid([10.5, w.level() - 2.0, 4.5]).unwrap();
    assert!(lid < w.level() && lid > w.level() - 0.2);
    // From the hole back on its edge.
    assert_eq!(w.ice_floor([10.5, w.level() - 0.6, 2.2]), Some(w.level()));
    assert!(w.is_under([10.5, w.level() - 0.3, 0.5]) && !w.is_under([10.5, w.level() + 0.3, 0.5]));
}

#[test]
fn a_hole_is_cut_from_above_and_below_and_freezes_over() {
    let mut w = lake(30.0);
    let eye = [6.5, w.level() + 1.6, 0.5];
    assert_eq!(w.ice_ahead(eye, [0.0, -1.0, 0.0], 5.0), Some([6, SEA_LEVEL, 0]));
    assert_eq!(w.ice_ahead(eye, [0.0, -1.0, 0.0], 1.0), None, "something is in front of it");
    assert_eq!(w.ice_ahead([6.5, w.level() - 1.0, 0.5], [0.0, 1.0, 0.0], 5.0), Some([6, SEA_LEVEL, 0]));
    assert_eq!(w.ice_ahead(eye, [0.0, 1.0, 0.0], 5.0), None);
    let cell = [6, SEA_LEVEL, 0];
    assert!(w.ice_time(cell, true).unwrap() < w.ice_time(cell, false).unwrap());
    assert!(cutting(20.0, false) > cutting(5.0, false));
    w.ice.open([6.5, 0.5], 0.8);
    assert_eq!((w.ice_time(cell, true), w.frozen(6.5, 0.5)), (None, 0.0));
    for _ in 0..200 {
        w.ice.follow(30.0, 1.0, 0.5);
    }
    let new = w.frozen(6.5, 0.5);
    assert!(new > CARRIES && new < w.frozen(6.5, 3.5), "new ice is thinner: {new}");
    for _ in 0..2000 {
        w.ice.follow(30.0, 1.0, 0.5);
    }
    assert!(w.ice.holes.is_empty());
    w.ice.open([6.5, 0.5], 0.8);
    w.ice.follow(0.0, 0.0, 0.5);
    assert!(w.ice.holes.is_empty(), "nothing is left of it in summer");
}

#[test]
fn holes_never_take_all_memory() {
    let mut w = lake(30.0);
    for i in 0..5000 {
        w.ice.open([i as f32 * 2.0, 0.0], 1.0);
    }
    assert!(w.ice.holes.len() < 200);
    assert_eq!(w.ice.breaks, 5000);
}
