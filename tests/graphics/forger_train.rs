//! Rails and trains, without a window.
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
#[path = "../../libs/libforger/src/world.rs"]
mod world;

use block::*;
use math::*;
use physics::craft::Refusal;
use physics::hull;
use physics::layer::Halt;
use physics::rail::{self, ends, shape, Spot};
use physics::train::{Call, Rails, Use};
use physics::Cell;
use world::World;

const DT: f32 = 1.0 / 60.0;
const ME: u32 = 1;
const Y: i32 = 100;
const NORTH: V3 = [0.0, 0.0, -1.0];
const EAST: V3 = [1.0, 0.0, 0.0];

struct Yard {
    w: World,
    r: Rails,
    next: u32,
}

impl Yard {
    fn new() -> Self {
        let mut w = World::new(164);
        w.ensure_chunks_around(0, 0, 4);
        for x in -30..=30 {
            for z in -40..=40 {
                w.set_block(x, Y - 1, z, BEDROCK);
                for y in Y..Y + 8 {
                    w.set_block(x, y, z, AIR);
                }
            }
        }
        Self { w, r: Rails::default(), next: 100 }
    }

    fn rail(&mut self, c: Cell, look: V3) {
        let busy = self.r.cells(&self.w);
        rail::put(&mut self.w, c, look, &|c| busy.contains(&c));
    }

    fn line(&mut self, from: i32, to: i32) {
        for z in (to..=from).rev() {
            self.rail([0, Y, z], NORTH);
        }
    }

    fn car(&mut self, kind: block::Id, at: Cell) -> Result<u32, Refusal> {
        self.next += 1;
        self.r.place(&self.w, self.next, kind, at, NORTH)?;
        self.r.step(&mut self.w, |_| true, DT);
        Ok(self.next)
    }

    /// An engine under steam with its driver.
    fn engine(&mut self, at: Cell) -> u32 {
        let id = self.car(LOCO, at).unwrap();
        assert_eq!(self.r.handle(ME, id, COAL_ORE, 20), Use::Taken(COAL_ORE, 8));
        assert_eq!(self.r.handle(ME, id, STONE, 1), Use::Boarded);
        self.run(13.0, [0.0; 2]);
        id
    }

    fn run(&mut self, seconds: f32, wish: [f32; 2]) {
        self.r.steer(ME, wish);
        for _ in 0..(seconds / DT) as usize {
            self.r.step(&mut self.w, |id| id == ME, DT);
            self.check();
        }
    }

    /// Vehicles of a train keep their distance.
    fn check(&self) {
        for t in &self.r.trains {
            for pair in t.cars.windows(2) {
                let d = length(sub(pair[0].rear.point(), pair[1].front.point()));
                assert!((0.45..1.75).contains(&d), "distance {d}");
            }
        }
    }

    fn pos(&self, id: u32) -> V3 {
        self.r.seen.iter().find(|s| s.id == id).unwrap().pos
    }
}

#[test]
fn rails_join_and_bend() {
    let mut y = Yard::new();
    y.rail([0, Y, 0], NORTH);
    y.rail([0, Y, -1], EAST);
    assert_eq!(shape(&y.w, [0, Y, -1]), Some(0), "goes on");
    y.rail([1, Y, -1], EAST);
    assert_eq!(ends(shape(&y.w, [0, Y, -1]).unwrap()), [(1, false), (2, false)], "bends east");
    assert_eq!(shape(&y.w, [1, Y, -1]), Some(1));
    // Up a step: the lower one becomes a slope.
    y.w.set_block(2, Y, -1, STONE);
    y.w.set_block(3, Y, -1, STONE);
    y.rail([2, Y + 1, -1], EAST);
    assert_eq!(shape(&y.w, [1, Y, -1]), Some(7));
    assert!(rail::beyond(&y.w, [1, Y, -1], (1, true)).is_some());
    // A second track beside it stays on its own.
    y.rail([5, Y, 5], NORTH);
    y.rail([5, Y, 4], NORTH);
    y.rail([5, Y, 3], NORTH);
    y.rail([6, Y, 5], NORTH);
    y.rail([6, Y, 4], NORTH);
    assert_eq!(shape(&y.w, [6, Y, 4]), Some(0));
    assert_eq!(shape(&y.w, [5, Y, 4]), Some(0));
    // Every state is known to saves and guests, and is one material.
    for s in 0..RAIL_SHAPES {
        assert!(known(rail_cell(s)) && is_slim(rail_cell(s)));
        assert_eq!(item(rail_cell(s)), RAIL);
    }
}

#[test]
fn the_way_is_smooth() {
    let mut y = Yard::new();
    for (c, look) in [([0, 0], NORTH), ([0, -1], NORTH), ([1, -1], EAST), ([1, -2], NORTH), ([1, -3], NORTH)] {
        y.rail([c[0], Y, c[1]], look);
    }
    y.w.set_block(1, Y, -4, STONE);
    y.w.set_block(1, Y, -5, STONE);
    y.rail([1, Y + 1, -4], NORTH);
    y.rail([1, Y + 1, -5], NORTH);
    let start = Spot::middle(&y.w, [0, Y, 0], NORTH).unwrap();
    let mut spot = start;
    let mut steps = 0;
    while let Some(next) = spot.go(&y.w, 0.1) {
        let d = length(sub(next.point(), spot.point()));
        assert!((0.07..0.101).contains(&d), "step {d} at {:?}", spot);
        assert!(dot(next.ahead(), spot.ahead()) > 0.6, "{:?}", spot);
        assert!(dot(normalize(sub(next.point(), spot.point())), spot.ahead()) > 0.65, "{:?}", spot);
        spot = next;
        steps += 1;
    }
    assert_eq!(spot.cell, [1, Y + 1, -5]);
    let home = spot.go(&y.w, -0.1 * steps as f32).unwrap();
    assert!(length(sub(home.point(), start.point())) < 0.01);
}

#[test]
fn an_engine_needs_coal_and_pulls_its_train() {
    let mut y = Yard::new();
    y.line(20, -30);
    assert_eq!(y.car(LOCO, [5, Y, 5]), Err(Refusal::NoRails));
    let loco = y.car(LOCO, [0, Y, 10]).unwrap();
    assert_eq!(y.r.handle(ME, loco, STONE, 1), Use::Boarded);
    y.run(3.0, [1.0, 0.0]);
    assert!(y.pos(loco)[2] > 10.0, "no coal, no steam");
    assert_eq!(y.r.handle(ME, loco, COAL_ORE, 8), Use::Taken(COAL_ORE, 8));
    let coach = y.car(COACH, [0, Y, 13]).unwrap();
    let hopper = y.car(HOPPER, [0, Y, 16]).unwrap();
    assert_eq!(y.r.trains.len(), 1, "coupled");
    assert_eq!(y.r.handle(ME, hopper, STONE, 40), Use::Taken(STONE, 32));
    y.run(12.0, [0.0; 2]);
    y.run(4.0, [1.0, 0.0]);
    let (a, b, c) = (y.pos(loco)[2], y.pos(coach)[2], y.pos(hopper)[2]);
    assert!(a < 0.0 && a < b && b < c, "{a} {b} {c}");
    assert!(y.r.trains[0].speed > 5.0, "{}", y.r.trains[0].speed);
    // It stops at the end of the track.
    y.run(8.0, [1.0, 0.0]);
    assert_eq!(y.r.trains[0].speed, 0.0);
    assert!(y.pos(loco)[2] > -30.0);
    // Cut off, the engine goes back alone? No: it pushes them again.
    y.r.call(ME, Call::Uncouple);
    assert_eq!(y.r.trains.len(), 2);
    y.run(2.0, [-1.0, 0.0]);
    assert_eq!(y.r.trains.len(), 1);
    // Goods come out again.
    y.run(4.0, [0.0; 2]);
    assert_eq!(y.r.handle(ME, hopper, WOOD_PLANKS, 3), Use::Given(STONE, 32));
    assert!(y.r.take(loco).is_none(), "somebody drives");
    y.r.leave(ME);
    y.run(3.0, [0.0; 2]);
    assert!(y.r.take(coach).is_some());
    assert_eq!(y.r.trains.len(), 2);
}

#[test]
fn a_ring_with_a_switch() {
    let mut y = Yard::new();
    // Round a square, counter-clockwise from the south-east corner.
    let mut ring: Vec<([i32; 2], V3)> = Vec::new();
    ring.extend((-9..=10).rev().map(|z| ([10, z], NORTH)));
    ring.extend((-9..=10).rev().map(|x| ([x, -10], [-1.0, 0.0, 0.0])));
    ring.extend((-10..=9).map(|z| ([-10, z], [0.0, 0.0, 1.0])));
    ring.extend((-10..=9).map(|x| ([x, 10], EAST)));
    for (c, look) in ring {
        y.rail([c[0], Y, c[1]], look);
    }
    let start = Spot::middle(&y.w, [10, Y, 0], NORTH).unwrap();
    assert!(start.go(&y.w, 200.0).is_none(), "more than 64 rails at once");
    let round = (0..100).try_fold(start, |s, _| s.go(&y.w, 2.0));
    assert!(round.is_some(), "closed");
    // A branch north from the upper right corner.
    for z in (-20..=-11).rev() {
        y.rail([10, Y, z], NORTH);
    }
    assert!(rail::is_switch(&y.w, [10, Y, -10]));
    let loco = y.engine([10, Y, 5]);
    y.car(COACH, [10, Y, 8]).unwrap();
    y.run(7.0, [1.0, 0.0]);
    assert!(y.pos(loco)[0] < 9.0, "round the ring {:?}", y.pos(loco));
    y.run(12.0, [1.0, 1.0]);
    assert!(y.pos(loco)[2] < -13.0, "right at the switch {:?}", y.pos(loco));
    // Back out of the branch: the switch gives way.
    y.run(4.0, [-1.0, 0.0]);
    assert!(y.pos(loco)[2] > -12.0, "{:?}", y.pos(loco));
}

#[test]
fn a_train_climbs_and_loses_what_has_no_rail() {
    let mut y = Yard::new();
    for (z, up) in [(-6, 1), (-7, 2)] {
        for z in -20..=z {
            y.w.set_block(0, Y + up - 1, z, STONE);
        }
    }
    y.line(12, -5);
    y.rail([0, Y + 1, -6], NORTH);
    for z in (-20..=-7).rev() {
        y.rail([0, Y + 2, z], NORTH);
    }
    let loco = y.engine([0, Y, 4]);
    let coach = y.car(COACH, [0, Y, 7]).unwrap();
    y.run(6.0, [1.0, 0.0]);
    assert!(y.pos(loco)[1] > Y as f32 + 2.0 && y.pos(coach)[1] > Y as f32 + 2.0, "{:?}", y.pos(loco));
    let [x, up, z] = cell(y.pos(coach));
    for dz in -1..=1 {
        y.w.set_block(x, up, z + dz, AIR);
    }
    let lost = y.r.step(&mut y.w, |_| true, DT);
    assert_eq!(lost.len(), 1);
    assert_eq!(lost[0].1, [(COACH, 1)]);
    assert_eq!(y.r.seen.len(), 1);
}

/// An engine that pushes a track wagon, with `rails` in it.
fn builder(y: &mut Yard, rails: u16) -> (u32, u32) {
    y.line(8, 0);
    let loco = y.engine([0, Y, 5]);
    let wagon = y.car(LAYER, [0, Y, 2]).unwrap();
    assert_eq!(y.r.trains.len(), 1, "coupled");
    let mut left = rails;
    while left > 0 {
        let Use::Taken(RAIL, n) = y.r.handle(ME, wagon, RAIL, left) else { panic!("it takes no rails") };
        left -= n;
    }
    (loco, wagon)
}

fn count(y: &Yard) -> usize {
    y.w.modifications.values().filter(|id| block::item(**id) == RAIL).count()
}

#[test]
fn a_track_wagon_lays_what_it_carries() {
    let mut y = Yard::new();
    let (_, wagon) = builder(&mut y, 20);
    let before = count(&y);
    let mut halts = Vec::new();
    let mut fastest = 0f32;
    for _ in 0..40 * 60 {
        y.r.steer(ME, [1.0, 0.0]);
        y.r.step(&mut y.w, |_| true, DT);
        halts.extend(y.r.halts.iter().copied());
        if !y.r.laid.is_empty() && y.r.trains[0].cars[0].front.cell[2] < -9 {
            fastest = fastest.max(y.r.trains[0].speed);
        }
    }
    assert_eq!(count(&y) - before, 20, "each rail comes from the wagon");
    assert_eq!(y.r.seen.iter().find(|c| c.id == wagon).unwrap().load.1, 0);
    assert_eq!(halts, [(ME, Halt::Empty)], "told once");
    assert!((2.0..4.6).contains(&fastest), "{fastest}");
    let z = y.pos(wagon)[2];
    assert!((-21.0..-17.0).contains(&z), "{z}");
    assert_eq!(y.r.trains[0].cars.len(), 2);
}

#[test]
fn a_track_wagon_climbs_turns_and_stops() {
    let mut y = Yard::new();
    // One step up, later one down again.
    for z in -14..=-6 {
        y.w.set_block(0, Y, z, STONE);
    }
    let (_, wagon) = builder(&mut y, 300);
    let mut top = 0f32;
    while y.pos(wagon)[2] > -17.0 && top < 999.0 {
        y.run(0.1, [1.0, 0.0]);
        top = top.max(y.pos(wagon)[1]);
        assert!(y.r.halts.is_empty(), "{:?} at {:?}", y.r.halts, y.pos(wagon));
    }
    assert!(top > Y as f32 + 1.1, "{top}");
    assert!(y.pos(wagon)[1] < Y as f32 + 0.5 && y.pos(wagon)[2] < -14.0, "{:?}", y.pos(wagon));
    // A held wish makes one curve, not a circle.
    y.run(3.5, [1.0, 1.0]);
    let [x, _, z] = y.pos(wagon);
    assert!(x > 2.0 && z > -30.0, "to the east {x} {z}");
    y.w.set_block(28, Y, cell(y.pos(wagon))[2], STONE);
    y.w.set_block(28, Y + 1, cell(y.pos(wagon))[2], STONE);
    let mut halts = Vec::new();
    for _ in 0..8 * 60 {
        y.r.steer(ME, [1.0, 0.0]);
        y.r.step(&mut y.w, |_| true, DT);
        halts.extend(y.r.halts.iter().map(|h| h.1));
    }
    assert_eq!(halts, [Halt::Blocked]);
    assert!(y.pos(wagon)[0] < 27.5);
}

#[test]
fn a_track_wagon_needs_ground_and_takes_rails_of_the_train() {
    let mut y = Yard::new();
    for z in -40..=-9 {
        for x in -2..=2 {
            y.w.set_block(x, Y - 1, z, AIR);
            y.w.set_block(x, Y - 2, z, AIR);
        }
    }
    let (_, wagon) = builder(&mut y, 0);
    let hopper = y.car(HOPPER, [0, Y, 8]).unwrap();
    assert_eq!(y.r.handle(ME, hopper, RAIL, 32), Use::Taken(RAIL, 32));
    let mut halts = Vec::new();
    for _ in 0..12 * 60 {
        y.r.steer(ME, [1.0, 0.0]);
        y.r.step(&mut y.w, |_| true, DT);
        halts.extend(y.r.halts.iter().map(|h| h.1));
    }
    assert_eq!(halts, [Halt::NoGround]);
    assert_eq!(y.r.seen.iter().find(|c| c.id == hopper).unwrap().load, (RAIL, 32 - 8));
    assert!(y.pos(wagon)[2] > -8.0);
}

/// The old bed of the campaign: slopes and curves as they were.
#[test]
fn a_track_wagon_follows_the_old_line() {
    let mut w = World::with_land(42, land::STORY);
    let [x, _, z] = w.lines.home().unwrap();
    w.ensure_chunks_around(x, z, 14);
    let mut end = Spot::middle(&w, w.lines.home().unwrap(), EAST).unwrap();
    let mut laid = 0;
    let busy = Default::default();
    while end.cell[0] < x + 200 {
        match rail::beyond(&w, end.cell, end.exit()) {
            Some((cell, from)) => end = Spot { cell, shape: shape(&w, cell).unwrap(), from, way: 0.0 },
            None => {
                let at = physics::layer::extend(&mut w, end, 0, &busy).unwrap_or_else(|e| panic!("{e:?} behind {:?} after {laid}", end.cell));
                assert_eq!(shape(&w, at), w.lines.planned(at));
                laid += 1;
            }
        }
    }
    assert!(laid > 100, "{laid}");
}

/// The line to the north leaves the first station in the west. Rails along
/// the marks are followed to its end, piece by piece as they are laid.
#[test]
fn the_line_to_the_north_is_followed_from_mark_to_mark() {
    use land::route::{marks, COAST, MARKS, STRAIGHT};
    for which in [STRAIGHT, COAST] {
        let mut w = World::with_land(land::for_story(42).seed, land::STORY);
        let [hx, y, hz] = w.lines.home().unwrap();
        let north = w.lines.north().unwrap();
        let marks = marks(&w.lines, which);
        let mut bits = |w: &World, i: &mut rail::Inspector| {
            let look = |[x, _, z]: Cell| {
                let at = marks.iter().position(|m| (m[0] - x).abs() < 100 && (m[1] - z).abs() < 100).map_or(0, |i| 1u32 << i);
                at | (((north.pos[0] - x).abs() <= 8 && (north.pos[2] - z).abs() <= 48) as u32) << MARKS
            };
            (0..60).find_map(|_| i.follow(w, 3, 400, look)).unwrap()
        };
        let mut inspector = rail::Inspector::default();
        assert_eq!(bits(&w, &mut inspector) & !1, 0);
        // West of the platform, then from corner to corner on one level.
        let west = (0..200).map(|i| hx - i).find(|x| shape(&w, [*x, y, hz]).is_none()).unwrap();
        let mut path = vec![[west, hz]];
        let mut corners: Vec<[i32; 2]> = marks.clone();
        corners.insert(0, [west - 4, hz - 60]);
        corners.push([north.pos[0], north.pos[2] + 30]);
        let mut half = 0;
        for (n, to) in corners.iter().enumerate() {
            for axis in if n == 0 { [0, 1] } else { [1, 0] } {
                while path.last().unwrap()[axis] != to[axis] {
                    let mut next = *path.last().unwrap();
                    next[axis] += (to[axis] - next[axis]).signum();
                    path.push(next);
                }
            }
            if n == 3 {
                half = path.len();
            }
        }
        let side = |a: [i32; 2], b: [i32; 2]| rail::AHEAD.iter().position(|d| [d[0], d[2]] == [b[0] - a[0], b[1] - a[1]]).unwrap();
        let lay = |w: &mut World, i: usize| {
            let back = if i == 0 { 1 } else { side(path[i], path[i - 1]) };
            let on = path.get(i + 1).map_or((back + 2) % 4, |n| side(path[i], *n));
            let shape = (0..6).find(|s| { let e = ends(*s); (e[0].0, e[1].0) == (back, on) || (e[1].0, e[0].0) == (back, on) }).unwrap();
            w.set_block(path[i][0], y, path[i][1], block::rail_cell(shape));
        };
        (0..half).for_each(|i| lay(&mut w, i));
        assert_eq!(bits(&w, &mut inspector) & 0b111, 0b111, "{which}");
        assert_eq!(bits(&w, &mut inspector) >> MARKS, 0);
        (half..path.len()).for_each(|i| lay(&mut w, i));
        assert_eq!(bits(&w, &mut inspector), 0b111111, "{which}: {} rails", path.len());
        // The line to the east is not mistaken for it.
        assert_eq!((0..60).find_map(|_| rail::Inspector::default().go(&w, 40_000)), Some(0));
    }
}

/// Somebody walks, and vehicles do with them what they do in the game.
fn walk(y: &Yard, feet: V3, speed: V3, steps: usize) -> V3 {
    (0..steps).fold(feet, |p, _| add(p, scale(add(speed, hull::meet(&y.r.seen, p, DT).shove), DT)))
}

#[test]
fn nobody_walks_through_a_vehicle() {
    let mut y = Yard::new();
    y.line(10, -10);
    for kind in [LOCO, COACH, HOPPER] {
        let id = y.car(kind, [0, Y, 0]).unwrap();
        let [x, h, z] = y.r.seen[0].pos;
        for side in [-1.0, 1.0] {
            let end = walk(&y, [x + side * 3.0, h, z], [-side * 5.0, 0.0, 0.0], 120);
            assert!((end[0] - x) * side > 0.65, "{kind} {end:?}");
            // Along it one goes on.
            let end = walk(&y, [x + side * 0.9, h, z + 1.2], [-side, 0.0, -4.0], 36);
            assert!((end[0] - x) * side > 0.65 && end[2] < z - 1.1, "{kind} {end:?}");
        }
        assert_eq!(hull::meet(&y.r.seen, [x + 1.0, h, z], DT), hull::Contact::default());
        // Built around somebody, it lets them go.
        assert_eq!(hull::meet(&y.r.seen, [x, h, z], DT).shove, [0.0; 3]);
        y.r.take(id);
        y.r.step(&mut y.w, |_| true, DT);
    }
}

#[test]
fn a_moving_vehicle_pushes_aside_and_its_top_takes_along() {
    let mut y = Yard::new();
    y.line(10, -10);
    y.car(COACH, [0, Y, 0]).unwrap();
    y.r.seen[0].speed = 6.0;
    let [x, h, z] = y.r.seen[0].pos;
    let shove = hull::meet(&y.r.seen, [x + 0.2, h, z - 1.0], DT).shove;
    assert!(shove[0] > 1.0 && shove[2].abs() < 0.01, "{shove:?}");
    let (top, way) = hull::meet(&y.r.seen, [x, h + 1.95, z], DT).floor.unwrap();
    assert!((top - h - 1.94).abs() < 0.02 && (way[2] + 6.0).abs() < 0.01, "{top} {way:?}");
}

#[test]
fn who_gets_off_stands_beside_the_vehicle() {
    let mut y = Yard::new();
    y.line(10, -10);
    y.car(COACH, [0, Y, 0]).unwrap();
    let car = y.r.seen[0].clone();
    let off = |y: &Yard| hull::alight(&y.w, &y.r.seen, car.point([0.18, 0.02, 0.45]));
    let at = off(&y);
    assert!((at[0] - car.pos[0]).abs() > 0.8 && at[1] < car.pos[1] + 0.3, "{at:?}");
    // On the platform, if there is one.
    for z in -4..=4 {
        y.w.set_block(-1, Y, z, STONE);
        y.w.set_block(-2, Y, z, STONE);
    }
    let at = off(&y);
    assert!(at[0] < car.pos[0] - 0.8 && at[1] >= (Y + 1) as f32 - 0.05, "{at:?}");
    // On a narrow bridge nobody falls down.
    for (x, z) in (-30..=30).flat_map(|x| (-40..=40).map(move |z| (x, z))).filter(|p| p.0 != 0) {
        (Y - 1..=Y).for_each(|h| y.w.set_block(x, h, z, AIR));
        (Y - 6..Y).for_each(|h| y.w.set_block(x, h, z, AIR));
    }
    let at = off(&y);
    assert!((at[0] - car.pos[0]).abs() < 0.3, "{at:?}");
}
