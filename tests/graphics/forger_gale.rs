//! What a storm tears off and what it leaves alone.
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

use block::{BRICK, CONCRETE, GLASS, STONE, WOOD_LOG, WOOD_PLANKS};
use physics::gale::{force, weak, Gale, Sign};
use world::World;

const GUSTS: [[f32; 2]; 4] = [[1.12, 0.0], [-1.12, 0.0], [0.0, 1.12], [0.0, -1.12]];
const Y: i32 = 150;

/// Even ground high above everything else.
fn table() -> World {
    let mut w = World::new(164);
    w.ensure_chunks_around(0, 0, 2);
    for (x, z) in (-14..=14).flat_map(|x| (-14..=14).map(move |z| (x, z))) {
        w.set_block(x, Y, z, block::BEDROCK);
    }
    w
}

fn fill(w: &mut World, x: std::ops::RangeInclusive<i32>, y: std::ops::RangeInclusive<i32>, z: std::ops::RangeInclusive<i32>, id: block::Id) {
    for (x, y, z) in x.flat_map(|x| y.clone().flat_map({ let z = z.clone(); move |y| z.clone().map(move |z| (x, y, z)) })) {
        w.set_block(x, Y + y, z, id);
    }
}

#[test]
fn a_house_with_corners_stands_every_gust() {
    for id in [WOOD_PLANKS, STONE, BRICK, CONCRETE] {
        let mut w = table();
        fill(&mut w, -4..=4, 1..=4, -3..=3, id);
        fill(&mut w, -3..=3, 1..=4, -2..=2, block::AIR);
        fill(&mut w, -5..=5, 5..=5, -4..=4, id);
        for wind in GUSTS {
            assert!(weak(&w, [-4, Y + 1, 0], wind).is_empty(), "{id} {wind:?}");
        }
    }
}

#[test]
fn far_overhangs_tear_only_in_the_wind() {
    let mut w = table();
    fill(&mut w, 0..=0, 1..=5, 0..=0, WOOD_LOG);
    fill(&mut w, 1..=7, 5..=5, 0..=0, WOOD_PLANKS);
    // It holds without wind, so the statics leave it.
    assert!(physics::structure::falling(&w, &[[7, Y + 5, 0]]).is_empty());
    assert!(weak(&w, [0, Y + 1, 0], [0.7, 0.0]).is_empty());
    let torn = weak(&w, [0, Y + 1, 0], GUSTS[2]);
    assert!(torn.contains(&[7, Y + 5, 0]) && !torn.contains(&[2, Y + 5, 0]) && !torn.contains(&[0, Y + 5, 0]), "{torn:?}");
    // A post below the end holds it.
    fill(&mut w, 7..=7, 1..=4, 0..=0, WOOD_LOG);
    assert!(weak(&w, [0, Y + 1, 0], GUSTS[2]).is_empty());
}

#[test]
fn high_thin_walls_need_a_wall_across() {
    let wall = |high: i32, id| {
        let mut w = table();
        fill(&mut w, 0..=0, 1..=high, -6..=6, id);
        w
    };
    assert!(weak(&wall(4, WOOD_PLANKS), [0, Y + 1, 0], GUSTS[0]).is_empty());
    assert!(!weak(&wall(9, WOOD_PLANKS), [0, Y + 1, 0], GUSTS[0]).is_empty());
    assert!(weak(&wall(6, STONE), [0, Y + 1, 0], GUSTS[0]).is_empty(), "stone is heavy");
    assert!(weak(&wall(9, WOOD_PLANKS), [0, Y + 1, 0], GUSTS[2]).is_empty(), "along the wall");
    let mut braced = wall(9, WOOD_PLANKS);
    for z in [-6, 0, 6] {
        fill(&mut braced, 1..=1, 1..=9, z..=z, WOOD_PLANKS);
    }
    assert!(weak(&braced, [0, Y + 1, 0], GUSTS[0]).is_empty());
    let mut sheltered = wall(9, WOOD_PLANKS);
    fill(&mut sheltered, -3..=-3, 1..=10, -6..=6, CONCRETE);
    assert!(weak(&sheltered, [0, Y + 1, 0], GUSTS[0]).is_empty());
}

fn rage(w: &World, gale: &mut Gale, seconds: f32, mut each: impl FnMut(f32, Sign)) {
    let dt = 1.0 / 30.0;
    for i in 0..(seconds / dt) as i32 {
        for sign in gale.step(w, GUSTS[0], &[[0.5, Y as f32 + 1.0, 8.5]], dt) {
            each(i as f32 * dt, sign);
        }
    }
}

#[test]
fn it_creaks_for_seconds_before_it_tears() {
    let mut w = table();
    fill(&mut w, 0..=0, 1..=10, -8..=8, GLASS);
    let (mut creak, mut tear) = (None, None);
    rage(&w, &mut Gale::new(7), 600.0, |t, sign| match sign {
        Sign::Creaks(_) => creak = creak.or(Some(t)),
        Sign::Tears(cells, speed) => {
            assert!(!cells.is_empty() && cells.len() <= 10 && speed[0] > 0.0);
            tear = tear.or(Some(t));
        }
        Sign::Topples(..) => {}
    });
    assert!(tear.unwrap() - creak.unwrap() > 3.5);
}

#[test]
fn only_a_storm_has_the_force() {
    let mut sky = weather::Weather::new(3);
    for kind in weather::Kind::ALL {
        let mut most = 0.0f32;
        for i in 0..4000 {
            sky.set(i as f32 * 0.001, kind, 0.0, 0.0);
            sky.settle();
            most = most.max(force(sky.wind()));
        }
        match kind {
            weather::Kind::Storm => assert!(most > 0.9, "{most}"),
            weather::Kind::Clear | weather::Kind::Cloudy => assert_eq!(most, 0.0),
            weather::Kind::Rain => {}
        }
    }
}
