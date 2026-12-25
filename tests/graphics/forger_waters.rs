//! The level of the rivers, and snow on roofs that slides when it gets warm.
#![allow(dead_code)]
extern crate alloc;
#[path = "../../apps/forger/src/block.rs"]
mod block;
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
#[path = "../../apps/forger/src/weather.rs"]
mod weather;
#[path = "../../apps/forger/src/world.rs"]
mod world;


use block::{AIR, DIRT, STONE, WATER, WOOD_PLANKS};
use weather::{Kind, Weather};
use world::cover::Cover;
use world::flood::{Sheet, REACH};
use world::{World, SEA_LEVEL};

/// A river along z, level banks on both sides.
fn river() -> World {
    let mut w = World::new(164);
    w.ensure_chunks_around(0, 0, 2);
    for (x, z) in (-24i32..=24).flat_map(|x| (-24..=24).map(move |z| (x, z))) {
        for y in SEA_LEVEL - 4..SEA_LEVEL + 40 {
            let id = if y > SEA_LEVEL { AIR } else if x.abs() <= 2 && y > SEA_LEVEL - 3 { WATER } else { DIRT };
            w.set_block(x, y, z, id);
        }
    }
    w
}

fn at(x: i32, up: f32) -> [f32; 3] {
    [x as f32 + 0.5, (SEA_LEVEL + 1) as f32 + up, 0.5]
}

#[test]
fn high_water_runs_over_the_bank_and_gets_flatter() {
    let mut w = river();
    assert!(w.is_under(at(0, -0.1)) && !w.is_under(at(0, 0.1)) && !w.is_under(at(4, 0.01)));
    w.rise = 0.9;
    assert!(w.is_under(at(0, 0.85)) && w.is_under(at(3, 0.6)));
    assert!(w.is_under(at(6, 0.2)) && !w.is_under(at(6, 0.7)), "flatter with the distance");
    assert!(!w.is_under(at(3 + REACH, 0.02)));
    // Nothing of it is a block.
    assert_eq!(w.get_block(4, SEA_LEVEL + 1, 0), AIR);
    w.rise = -0.35;
    assert!(!w.is_under(at(0, -0.2)) && w.is_under(at(0, -0.5)));
}

#[test]
fn a_dam_keeps_the_water_out() {
    let mut w = river();
    w.rise = 0.9;
    for z in -24..=24 {
        w.set_block(4, SEA_LEVEL + 1, z, STONE);
    }
    assert!(w.is_under(at(3, 0.5)) && !w.is_under(at(5, 0.05)) && !w.is_under(at(6, 0.05)));
    assert!(w.is_under(at(-5, 0.2)), "the other bank has none");
    // A hole in it lets the water through.
    w.set_block(4, SEA_LEVEL + 1, 0, AIR);
    assert!(w.is_under(at(5, 0.2)));
}

#[test]
fn the_surface_has_no_steps() {
    let w = river();
    let sheet = Sheet::new(&w, [-12, -12], [25, 25]);
    for x in -9..9 {
        let (Some(a), Some(b)) = (sheet.corners(x, 0), sheet.corners(x + 1, 0)) else { continue };
        assert_eq!((a[1], a[3]), (b[0], b[2]), "{x}");
    }
    assert_eq!(sheet.corners(0, 0), Some([0.0; 4]));
}

fn run(w: &mut Weather, kind: Kind, seconds: i32) {
    w.kind = kind;
    for _ in 0..seconds * 4 {
        w.step(0.25, true);
    }
}

#[test]
fn rain_and_melting_snow_raise_the_rivers() {
    let mut w = Weather::new(3);
    w.season = 0.5;
    run(&mut w, Kind::Storm, 240);
    assert!(w.stage > 0.9, "{}", w.stage);
    run(&mut w, Kind::Clear, 420);
    assert!(w.stage.abs() < 0.05, "{}", w.stage);
    let mut rain = Weather::new(3);
    rain.season = 0.5;
    run(&mut rain, Kind::Rain, 600);
    assert!((0.5..0.7).contains(&rain.stage), "{}", rain.stage);
    let mut thaw = Weather::new(3);
    (thaw.season, thaw.snow) = (0.3, 1.0);
    run(&mut thaw, Kind::Clear, 60);
    assert!(thaw.stage > 0.2 && thaw.snow < 1.0, "{} {}", thaw.stage, thaw.snow);
    let mut dry = Weather::new(3);
    dry.season = 1.1;
    run(&mut dry, Kind::Clear, 800);
    assert!(dry.stage < -0.6 && dry.rise() > -0.36);
}

/// A house with a roof like stairs, and a flat one beside it.
fn houses() -> World {
    let mut w = river();
    for z in -10..=10 {
        for i in 0..4 {
            for y in SEA_LEVEL + 1..=SEA_LEVEL + 4 + i {
                w.set_block(10 + i, y, z, WOOD_PLANKS);
                w.set_block(17 - i, y, z, WOOD_PLANKS);
            }
        }
        for x in -20..-12 {
            (SEA_LEVEL + 1..=SEA_LEVEL + 4).for_each(|y| w.set_block(x, y, z, STONE));
        }
    }
    w
}

#[test]
fn snow_grows_on_roofs_only() {
    let mut w = houses();
    w.snow_on(Cover::of(1.0, false), &[], 0);
    let y = SEA_LEVEL + 4;
    assert_eq!((w.roof(10, 0), w.roof(-15, 0), w.roof(6, 0), w.roof(0, 0)), (Some(y), Some(y), None, None));
    assert!(w.cap(10, y, 0) > 0.35 && w.cap(-15, y, 0) > 0.35);
    assert_eq!(Cover::of(0.05, false).level, 0);
}

#[test]
fn it_slides_off_slopes_once_and_melts_on_flat_roofs() {
    let mut w = houses();
    w.snow_on(Cover::of(1.0, false), &[[13, 0]], 36);
    let mut seen = std::collections::BTreeMap::new();
    let mut days = std::collections::BTreeSet::new();
    for i in (0..=100).rev() {
        for (at, side) in w.snow_on(Cover::of(i as f32 / 100.0, true), &[[13, 0], [14, 1]], 36) {
            assert!(at[0] >= 10, "the flat roof keeps it");
            assert!(w.roof(at[0] + side[0], at[2] + side[1]).is_none_or(|y| y < at[1]));
            assert_eq!(w.cap(at[0], at[1], at[2]), 0.0);
            *seen.entry(at).or_insert(0) += 1;
            days.insert(i);
        }
    }
    assert_eq!(seen.len(), 8 * 21);
    assert!(seen.values().all(|n| *n == 1), "each part slides once");
    assert!(days.len() >= 3, "not everything at once: {days:?}");
}
