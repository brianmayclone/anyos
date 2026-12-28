//! Railway lines between villages far apart, without a window.
//! `FORGER_LINE=1` prints the way of every leg.
#![allow(dead_code)]
extern crate alloc;
#[path = "../../libs/libforger/src/block.rs"]
mod block;
#[path = "../../apps/forger/src/chase.rs"]
mod chase;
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
use math::*;
use physics::rail::{self, Spot};
use physics::train::Rails;
use world::World;

const EAST: V3 = [1.0, 0.0, 0.0];
const DT: f32 = 1.0 / 60.0;

fn new(seed: u32) -> World {
    World::with_land(land::mix(seed), land::NEWEST)
}

/// The rails lead from stop to stop without a gap, though no land is loaded.
#[test]
fn every_line_goes_through() {
    for seed in 0..12 {
        let w = new(seed);
        let home = w.lines.home().expect("a first station");
        let mut spot = Spot::middle(&w, home, EAST).expect("rails at the platform");
        let (mut last, mut up, mut long) = (home, 0, 0);
        while spot.cell[0] < home[0] + 4 * land::line::HOP {
            let height = spot.point()[1];
            spot = spot.go(&w, 1.0).unwrap_or_else(|| panic!("{seed}: the track ends at {:?}", spot.cell));
            assert!((spot.point()[1] - height).abs() < 0.14, "{seed}: a step at {:?}", spot.cell);
            up += (spot.cell[1] != last[1]) as i32;
            last = spot.cell;
            long += 1;
        }
        let ways: Vec<_> = (0..4).map(|k| w.lines.leg(home[0] + k * land::line::HOP, home[2]).unwrap().ways()).collect();
        println!("{seed}: {long} blocks, {up} steps up or down, ground tunnel bridge {ways:?}");
        assert!(long >= 4 * land::line::HOP - 8 && up < long / 9);
    }
}

/// The land as made has the rails where the line says, room above them and
/// something firm below.
#[test]
fn land_and_line_agree() {
    let mut seen = [0; 3];
    for seed in 0..4 {
        let mut w = new(seed);
        let home = w.lines.home().unwrap();
        let mut spot = Spot::middle(&w, home, EAST).unwrap();
        for _ in 0..land::line::HOP / 2 + 400 {
            let [x, y, z] = spot.cell;
            w.ensure_chunks_around(x, z, 0);
            let at = |up: i32| w.get_block(x, y + up, z);
            assert_eq!(block::rail(at(0)), rail::shape(&w, spot.cell), "{seed}: {:?}", spot.cell);
            assert!((1..=3).all(|up| !is_solid(at(up)) && at(up) != WATER), "{seed}: no room at {:?}", spot.cell);
            assert!(is_solid(at(-1)) && is_solid(at(-2)), "{seed}: hollow below {:?}", spot.cell);
            seen[if is_solid(at(5)) || is_solid(at(4)) { 1 } else if !is_solid(at(-5)) || at(-4) == COBBLESTONE { 2 } else { 0 }] += 1;
            spot = spot.go(&w, 1.0).unwrap();
            w.chunks.retain(|k, _| (k.0 - (x >> 4)).abs() < 2);
        }
    }
    println!("open {} tunnel {} bridge {}", seen[0], seen[1], seen[2]);
    assert!(seen.iter().all(|n| *n > 60), "{seen:?}");
}

/// The train that waits at the first station takes about twenty minutes to
/// the fourth one, and has the coal for it.
#[test]
fn a_long_journey() {
    let mut w = new(3);
    let home = w.lines.home().unwrap();
    w.ensure_chunks_around(home[0], home[2], 2);
    let mut r = Rails::default();
    r.trains = Rails::at_the_station(&w);
    assert_eq!(r.trains.len(), 1);
    assert_eq!(r.trains[0].cars.len(), 4);
    r.step(&mut w, |_| true, DT);
    let engine = r.seen.iter().find(|c| c.kind == LOCO).unwrap().id;
    r.handle(1, engine, STONE, 0);
    r.steer(1, [1.0, 0.0]);
    let (mut minutes, mut top, mut rest, mut since) = (Vec::new(), 0.0f32, 0, 0);
    for n in 0..60 * 60 * 40 {
        r.step(&mut w, |_| true, DT);
        let seen = r.seen.iter().find(|c| c.id == engine).unwrap().clone();
        top = top.max(seen.speed.abs());
        let [x, _, z] = seen.pos.map(math::floor);
        if n % 60 == 0 {
            w.ensure_chunks_around(x, z, 1);
            w.chunks.retain(|k, _| (k.0 - (x >> 4)).abs() < 3 && (k.1 - (z >> 4)).abs() < 3);
        }
        // A rest at every tank, as long as it takes to fill up.
        let along = (x - home[0]).rem_euclid(land::line::HOP);
        if minutes.len() > rest && along >= 4 {
            r.steer(1, [if seen.speed.abs() > 0.4 { -1.0 } else { 0.0 }, 0.0]);
            if seen.speed == 0.0 {
                let full = r.trains[0].cars.iter().all(|c| c.kind != LOCO || c.water > 0.97);
                assert!(full || n - since < 60 * 40, "no water at {:?}: {:?}", seen.pos, (-6..=6).flat_map(|dz| (0..6).map(move |dy| (dz, dy))).map(|(dz, dy)| (dz, dy, w.get_block(x, seen.pos[1] as i32 + dy, z + dz))).filter(|b| b.2 != 0).collect::<Vec<_>>());
                if full {
                    rest = minutes.len();
                    r.steer(1, [1.0, 0.0]);
                }
            } else {
                since = n;
            }
            continue;
        }
        if seen.pos[0] as i32 >= home[0] + (minutes.len() as i32 + 1) * land::line::HOP {
            minutes.push(n as f32 / 3600.0);
            if minutes.len() == 4 {
                break;
            }
        }
    }
    println!("minutes to the stops {minutes:.1?}, top speed {:.0} km/h, trains {}", top * 3.6, r.trains.len());
    assert_eq!(minutes.len(), 4);
    assert!((15.0..28.0).contains(&minutes[3]));
    assert_eq!(r.trains.len(), 1);
}

/// An engine alone from the third stop to the first, with a rest for water:
/// the record of the story can be beaten, but not by dawdling.
#[test]
fn the_record_can_be_beaten() {
    let mut w = new(3);
    let home = w.lines.home().unwrap();
    let mut r = Rails::default();
    let from = Spot::middle(&w, home, EAST).unwrap();
    let mut start = from;
    while start.cell[0] < home[0] + land::line::HOP * 3 - 40 {
        start = start.go(&w, 8.0).unwrap();
    }
    w.ensure_chunks_around(start.cell[0], start.cell[2], 2);
    r.place(&w, 1, LOCO, start.cell, [-1.0, 0.0, 0.0]).unwrap();
    r.trains[0].cars[0].coal = 60;
    r.step(&mut w, |_| true, DT);
    r.handle(1, 1, STONE, 0);
    r.steer(1, [1.0, 0.0]);
    let mut n = 0;
    while r.seen[0].pos[0] > home[0] as f32 + 40.0 && n < 60 * 60 * 30 {
        r.step(&mut w, |_| true, DT);
        n += 1;
        if n % 60 == 0 {
            let [x, _, z] = r.seen[0].pos.map(math::floor);
            w.ensure_chunks_around(x, z, 1);
            w.chunks.retain(|k, _| (k.0 - (x >> 4)).abs() < 3 && (k.1 - (z >> 4)).abs() < 3);
        }
    }
    println!("{} s for {} blocks, water left {:.2}, coal {}", n / 60, start.cell[0] - home[0], r.seen[0].water, r.seen[0].coal);
    assert!((500..930).contains(&(n / 60)));
}

/// The camera behind the train in every tunnel of a line, at full speed.
#[test]
fn the_view_from_behind_stays_calm_in_tunnels() {
    let (mut inside, mut hops, mut was) = (0, 0, 0);
    for (seed, turn) in [(0, 0.0f32), (1, 0.4), (2, 0.75), (3, -0.3)] {
        let mut w = new(seed);
        let home = w.lines.home().unwrap();
        let mut spot = Spot::middle(&w, home, EAST).unwrap();
        let mut camera = chase::Chase::default();
        let mut last: Option<[V3; 2]> = None;
        let mut near = i32::MIN;
        for i in 0..60 * 120 {
            let [x, y, z] = spot.cell;
            if (x >> 4) != near {
                near = x >> 4;
                w.ensure_chunks_around(x, z, 1);
                w.chunks.retain(|k, _| (k.0 - near).abs() < 3);
            }
            let eye = add(spot.point(), [0.0, 1.66, 0.0]);
            let look = spot.ahead();
            let (s, c) = turn.sin_cos();
            // As the player looks who has not moved the mouse: 0.16 down.
            let back = normalize([-(look[0] * c - look[2] * s), 0.16, -(look[2] * c + look[0] * s)]);
            let solid = |x, y, z| w.is_solid(x, y, z);
            let at = camera.follow(solid, eye, back, 8.0, f32::MAX, i * 1000 / 60);
            assert!(!solid(floor(at[0]), floor(at[1]), floor(at[2])), "{seed}: in the rock at {at:?}");
            let from = add(eye, [0.0, 0.9, 0.0]);
            let old = (1..=32).map(|i| add(from, scale(back, i as f32 * 0.25))).take_while(|p| !solid(floor(p[0]), floor(p[1]), floor(p[2])) && !solid(floor(p[0]), floor(p[1] - 0.3), floor(p[2]))).last().unwrap_or(from);
            let now = [sub(at, eye), sub(old, eye)];
            if let Some(before) = last.replace(now).filter(|_| w.lines.way([x, y, z]) == 1) {
                inside += 1;
                hops += (length(sub(now[0], before[0])) > 0.2) as i32;
                was += (length(sub(now[1], before[1])) > 0.2) as i32;
            }
            spot = spot.go(&w, 12.0 / 60.0).unwrap();
        }
    }
    println!("{inside} pictures in tunnels, {hops} hops, {was} with the steps of before");
    assert!(inside > 500 && hops * 20 < was);
}
