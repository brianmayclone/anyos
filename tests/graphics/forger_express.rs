//! Electric trains: wires over the track, power from the lines of the land,
//! and a guard that brakes in time. Without a window.
#![allow(dead_code)]
extern crate alloc;
#[path = "../../libs/libforger/src/block.rs"]
mod block;
#[path = "../../libs/libforger/src/circuit.rs"]
mod circuit;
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
#[path = "../../libs/libforger/src/sim/traction.rs"]
mod traction;
#[path = "../../libs/libforger/src/world.rs"]
mod world;

use block::*;
use circuit::Circuit;
use math::*;
use physics::overhead::{self, HIGH, MAST};
use physics::train::{Rails, Use, EXPRESS_SPEED, RATED};
use physics::Cell;
use traction::Traction;
use world::World;

const DT: f32 = 1.0 / 60.0;
const ME: u32 = 1;
const Y: i32 = 100;
const EAST: V3 = [1.0, 0.0, 0.0];

struct Line {
    w: World,
    r: Rails,
    c: Circuit,
    t: Traction,
}

impl Line {
    /// A straight track to the east with a mast every 20 blocks.
    fn new(long: i32, masts: bool) -> Self {
        let mut w = World::new(164);
        for x in 0..long {
            w.set_block(x, Y - 1, 0, STONE);
            w.set_block(x, Y, 0, rail_cell(1));
        }
        if masts {
            for x in (10..long).step_by(20) {
                mast(&mut w, x);
            }
        }
        Self { w, r: Rails::default(), c: Circuit::default(), t: Traction::default() }
    }

    /// A substation at the first mast with turbines that give so much.
    fn feed(&mut self, power: f32) {
        self.put([10, Y, -4], SUBSTATION);
        self.put([11, Y, -4], CABLE);
        self.put([12, Y, -4], TURBINE);
        self.w.power.insert([12, Y, -4], power);
    }

    fn put(&mut self, [x, y, z]: Cell, id: Id) {
        self.w.set_block(x, y, z, id);
        self.w.sparks.push([x, y, z]);
    }

    fn train(&mut self, kinds: &[Id]) -> u32 {
        for (i, kind) in kinds.iter().enumerate() {
            let x = 14 + 4 * (kinds.len() - 1 - i) as i32;
            self.r.place(&self.w, 1 + i as u32, *kind, [x, Y, 0], EAST).expect("no rails");
        }
        assert_eq!(self.r.trains.len(), 1, "not coupled");
        assert_eq!(self.r.handle(ME, 1, AIR, 0), Use::Boarded);
        self.r.steer(ME, [1.0, 0.0]);
        1
    }

    fn step(&mut self) {
        self.r.step(&mut self.w, |p| p == ME, DT);
        self.c.step(&mut self.w, DT);
        self.t.step(&mut self.w, &mut self.r.wire, &self.c, DT);
    }

    fn run(&mut self, seconds: f32) {
        (0..(seconds / DT) as usize).for_each(|_| self.step());
    }

    fn speed(&self) -> f32 {
        self.r.trains[0].speed
    }
}

fn mast(w: &mut World, x: i32) {
    for ([x, y, z], id) in overhead::mast([x, Y, -1], 2) {
        w.set_block(x, y, z, id);
    }
}

#[test]
fn the_wire_goes_from_mast_to_mast() {
    let mut l = Line::new(100, true);
    assert_eq!(l.w.gantries.len(), 5);
    let heads: Vec<Cell> = l.w.gantries.keys().copied().collect();
    let to = overhead::links(&l.w, heads[2]);
    let mut sides: Vec<i32> = to.iter().map(|t| t.0[0]).collect();
    sides.sort();
    assert_eq!(sides, [30, 70], "one to each side");
    assert_eq!(overhead::hanger(&l.w, heads[1]).unwrap(), [30.5, Y as f32 + HIGH, 0.5]);
    l.r.wire.renew(&l.w);
    let over = |l: &Line, x: f32, z: f32| l.r.wire.over([x, Y as f32 + 0.16, z]);
    assert_eq!(l.r.wire.posts.len(), 1);
    assert_eq!(over(&l, 41.0, 0.5), Some(0));
    assert_eq!(over(&l, 41.0, 3.0), None, "not beside the track");
    assert_eq!(over(&l, 5.0, 0.5), None, "not before the first mast");
    // One mast less tears the line in two.
    for up in 0..MAST {
        l.w.set_block(50, Y + up, -1, AIR);
    }
    l.r.wire.renew(&l.w);
    assert_eq!((over(&l, 41.0, 0.5), l.r.wire.posts.len()), (None, 2));
}

#[test]
fn it_goes_only_with_power_and_very_fast() {
    let mut l = Line::new(3000, true);
    l.train(&[EXPRESS, SALOON, SALOON, EXPRESS]);
    l.run(5.0);
    assert_eq!(l.speed(), 0.0, "no power yet");
    l.feed(2.0 * RATED + 20.0);
    l.run(45.0);
    let fast = l.speed();
    println!("after 45 s {:.1} m/s at x {:.0}", fast, l.r.seen[0].pos[0]);
    assert!(fast > EXPRESS_SPEED * 0.75, "{fast}");
    assert!(l.w.traction.values().sum::<f32>() > RATED, "{:?}", l.w.traction);
    // Without power it rolls out.
    l.w.power.clear();
    l.w.sparks.push([12, Y, -4]);
    l.run(8.0);
    assert!(l.speed() < fast * 0.95, "{}", l.speed());
    assert!(l.r.seen[0].steam < 0.05);
}

#[test]
fn it_brakes_before_the_end_and_before_curves() {
    let mut l = Line::new(1100, true);
    l.feed(600.0);
    l.train(&[EXPRESS, SALOON]);
    let mut most = 0.0f32;
    for _ in 0..90 * 60 {
        l.step();
        most = most.max(l.speed());
        assert!(l.r.bumps.is_empty(), "it hit the end at {:?}", l.r.seen[0].pos);
        let left = 1100.0 - l.r.seen[0].pos[0];
        assert!(left > 1.0);
    }
    println!("fastest {most:.1}, stands {:.1} before the end", 1100.0 - l.r.seen[0].pos[0]);
    assert!(most > 30.0 && l.r.seen[0].pos[0] > 1080.0);

    // A curve in the middle, behind it the track goes south.
    let mut l = Line::new(900, true);
    l.w.set_block(899, Y, 0, rail_cell(4));
    let bend = physics::rail::ends(4);
    assert!(bend.contains(&(2, false)) && bend.contains(&(3, false)));
    for z in 1..200 {
        l.w.set_block(899, Y - 1, z, STONE);
        l.w.set_block(899, Y, z, rail_cell(0));
    }
    l.feed(600.0);
    l.train(&[EXPRESS]);
    let mut in_curve = 0.0f32;
    for _ in 0..70 * 60 {
        l.step();
        let p = l.r.seen[0].pos;
        if (897.5..900.0).contains(&p[0]) && p[2] < 1.5 {
            in_curve = in_curve.max(l.speed().abs());
        }
    }
    println!("in the curve {in_curve:.1}, then at {:?}", l.r.seen[0].pos);
    assert!((2.0..8.0).contains(&in_curve), "{in_curve}");
}

#[test]
fn trains_get_what_others_leave() {
    let mut l = Line::new(2500, true);
    l.feed(100.0);
    // A pump needs 15 of the 100 kilowatts.
    l.put([11, Y, -5], PUMP);
    l.train(&[EXPRESS, EXPRESS]);
    let mut dark = 0;
    for i in 0..40 * 60 {
        l.step();
        dark += (i > 120 && circuit::at(&l.w, [11, Y, -4]) != CABLE_ON) as u32;
    }
    let takes: f32 = l.w.traction.values().sum();
    println!("weak: {:.1} m/s with {takes} kW", l.speed());
    assert_eq!(dark, 0, "the line went out");
    assert!((50.0..=85.0).contains(&takes), "{takes}");
    let weak = l.speed();
    l.w.power.insert([12, Y, -4], 700.0);
    l.w.sparks.push([12, Y, -4]);
    l.run(12.0);
    assert!(l.speed() > weak * 1.15, "{weak} then {}", l.speed());
}

#[test]
fn two_substations_on_one_line_share_it() {
    let mut l = Line::new(900, true);
    l.feed(200.0);
    l.put([11, Y, -5], CABLE);
    l.put([11, Y, -6], SUBSTATION);
    l.train(&[EXPRESS, EXPRESS]);
    let mut dark = 0;
    for i in 0..18 * 60 {
        l.step();
        dark += (i > 120 && circuit::at(&l.w, [11, Y, -4]) != CABLE_ON) as u32;
    }
    assert_eq!(dark, 0);
    assert!(l.w.traction.values().sum::<f32>() <= 200.0);
}

#[test]
fn the_track_wagon_sets_masts() {
    let mut l = Line::new(200, false);
    // Ground beside the track for their feet.
    l.w.ensure_chunks_around(100, 0, 9);
    for (x, z) in (0..200).flat_map(|x| (-3..=3).map(move |z| (x, z))) {
        l.w.set_block(x, Y - 1, z, STONE);
        for y in Y..Y + 6 {
            if z != 0 || y != Y {
                l.w.set_block(x, y, z, AIR);
            }
        }
    }
    l.r.place(&l.w, 1, LOCO, [12, Y, 0], EAST).unwrap();
    l.r.place(&l.w, 2, LAYER, [9, Y, 0], EAST).unwrap();
    assert_eq!(l.r.handle(ME, 2, GANTRY, 20), Use::Taken(GANTRY, 20));
    assert_eq!(l.r.handle(ME, 2, RAIL, 20), Use::Given(GANTRY, 20), "one kind at a time");
    l.r.handle(ME, 2, GANTRY, 20);
    l.r.handle(ME, 1, COAL_ORE, 8);
    l.r.handle(ME, 1, AIR, 0);
    l.r.steer(ME, [1.0, 0.0]);
    l.run(45.0);
    let n = l.w.gantries.len();
    println!("{n} masts, wagon has {:?}", l.r.trains[0].cars.iter().map(|c| c.load).collect::<Vec<_>>());
    assert!((8..=10).contains(&n), "{n}");
    l.r.wire.renew(&l.w);
    assert_eq!(l.r.wire.posts.len(), 1, "all in one line");
}

/// Around a corner the wire stays over the rails.
#[test]
fn the_wire_follows_a_curve() {
    let mut l = Line::new(60, false);
    l.w.ensure_chunks_around(50, 20, 6);
    for (x, z) in (30..70).flat_map(|x| (-5..50).map(move |z| (x, z))) {
        l.w.set_block(x, Y - 1, z, STONE);
        (Y..Y + 6).for_each(|y| l.w.set_block(x, y, z, AIR));
    }
    (30..59).for_each(|x| l.w.set_block(x, Y, 0, rail_cell(1)));
    l.w.set_block(59, Y, 0, rail_cell(4));
    (1..45).for_each(|z| l.w.set_block(59, Y, z, rail_cell(0)));
    let track: Vec<Cell> = (30..59).map(|x| [x, Y, 0]).chain((1..45).map(|z| [59, Y, z])).collect();
    for c in &track {
        overhead::plant(&mut l.w, *c);
    }
    l.r.wire.renew(&l.w);
    assert_eq!(l.r.wire.posts.len(), 1, "{:?}", l.w.gantries);
    let first = track.iter().position(|c| l.r.wire.over([c[0] as f32 + 0.5, Y as f32 + 0.16, c[2] as f32 + 0.5]).is_some()).unwrap();
    let bare: Vec<&Cell> = track[first..60].iter().filter(|c| l.r.wire.over([c[0] as f32 + 0.5, Y as f32 + 0.16, c[2] as f32 + 0.5]).is_none()).collect();
    assert!(bare.is_empty(), "no wire over {bare:?}");
}

/// From the first platform to the second below a wire with enough power: the
/// time of the story can be reached, but not by dawdling.
#[test]
fn the_ride_against_the_clock_can_be_won() {
    for seed in [3, 5, 8, 42] {
        let mut w = World::with_land(land::mix(seed), land::NEWEST);
        let home = w.lines.home().unwrap();
        let mut spot = physics::rail::Spot::middle(&w, home, EAST).unwrap();
        w.ensure_chunks_around(home[0], home[2], 3);
        let mut r = Rails::default();
        r.place(&w, 1, SALOON, spot.cell, EAST).unwrap();
        r.place(&w, 2, EXPRESS, spot.go(&w, 4.0).unwrap().cell, EAST).unwrap();
        r.handle(ME, 2, AIR, 0);
        r.steer(ME, [1.0, 0.0]);
        let (mut n, mut top) = (0, 0.0f32);
        let mut clock = None;
        while w.lines.at_stop(r.seen.last().map_or(home, |s| s.pos.map(math::floor))) != Some(1) && n < 60 * 600 {
            if n % 60 == 0 {
                let at = r.seen.last().map_or(home, |s| s.pos.map(math::floor));
                w.ensure_chunks_around(at[0], at[2], 2);
                w.chunks.retain(|k, _| (k.0 - (at[0] >> 4)).abs() < 14 && (k.1 - (at[2] >> 4)).abs() < 14);
                for _ in 0..200 {
                    if length(sub(spot.point(), at.map(|v| v as f32))) > 130.0 {
                        break;
                    }
                    // The masts stand beside the track, which has to be there.
                    w.ensure_chunks_around(spot.cell[0], spot.cell[2], 1);
                    overhead::plant(&mut w, spot.cell);
                    spot = spot.go(&w, 1.0).unwrap();
                }
                r.wire.renew(&w);
            }
            r.wire.share.iter_mut().for_each(|s| *s = 1.0);
            r.step(&mut w, |p| p == ME, DT);
            top = top.max(r.trains[0].speed);
            n += 1;
            if clock.is_none() && w.lines.at_stop(r.seen.last().unwrap().pos.map(math::floor)) != Some(0) {
                clock = Some(n);
            }
        }
        let time = (n - clock.unwrap()) / 60;
        println!("{seed}: {time} s, top speed {:.0} km/h", top * 3.6);
        assert!((60..600).contains(&time), "{seed}: {time}");
    }
}

#[test]
fn a_step_in_the_track_does_not_take_the_power() {
    // Up a step soon after one mast and down again just before the next.
    let mut w = World::new(164);
    for x in 0..70 {
        let y = Y + (33..=48).contains(&x) as i32;
        w.set_block(x, y - 1, 0, STONE);
        w.set_block(x, y, 0, rail_cell(1));
    }
    [10, 30, 50, 66].iter().for_each(|&x| mast(&mut w, x));
    let mut wire = overhead::Overhead::default();
    wire.renew(&w);
    for x in 10..=66 {
        let y = Y + (33..=48).contains(&x) as i32;
        assert!(wire.over([x as f32 + 0.5, y as f32 + 0.1, 0.5]).is_some(), "no wire at {x}");
        assert!(wire.over([x as f32 + 0.5, y as f32 - 3.0, 0.5]).is_none(), "a wire far above counts at {x}");
    }
}
