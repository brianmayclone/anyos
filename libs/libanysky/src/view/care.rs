//! The practice, the ambulance station and the hospital, the steam car
//! between them, doctors on foot and a blue cross in the window of the sick.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use super::buildings::{door, hall, lantern, plinth, stack, windows};
use super::models::Looker;
use super::motion::{Pose, PACE};
use super::scene::{middle, quarter_matrix, upon};
use super::services::healing;
use super::shape::*;
use super::skin::*;
use super::sprites::{Face, Sprites};
use super::{actors, links, tractor, traffic};
use crate::math::*;
use crate::rules::health::{Care, Errand};
use crate::rules::island::place;
use crate::rules::rides::Ride;
use crate::rules::waste::STOP;
use crate::rules::{Kind, World};

const CREAM: Paint = [0.80, 0.74, 0.60, 0.05];
const WHITE: Paint = [0.74, 0.72, 0.66, 0.0];
const GREEN: Paint = [0.16, 0.36, 0.27, 0.35];
const BLUE: Paint = [0.16, 0.38, 1.0, 1.95];
/// Where the car of the station waits, and the ramp of the hospital.
const BAY: V3 = [0.62, 0.13, 0.52];
const RAMP: [V3; 2] = [[1.72, 0.12, 1.22], [0.42, 0.30, 1.22]];
/// Milliseconds a car takes to turn half round.
const SPIN: f32 = 700.0;

pub(super) fn model(s: &mut Shape, kind: Kind) {
    match kind {
        Kind::Practice => practice(s),
        Kind::Ambulance => station(s),
        _ => hospital(s),
    }
}

/// The house of a doctor: a round bay where people wait, herbs beside the door.
fn practice(s: &mut Shape) {
    plinth(s, 2.0, 2.0);
    hall(s, [-0.06, 0.1, -0.20], [1.42, 1.00, 1.14], PLASTER, GREEN);
    s.paint(COPPER_ROOF).of(SEAM).gable([-0.06, 1.10, -0.20], [1.62, 0.54, 1.34]);
    windows(s, 2, [-0.06, 0.45, -0.77], 3, 0.42, [0.22, 0.36]);
    windows(s, 3, [-0.77, 0.45, -0.20], 2, 0.48, [0.22, 0.36]);
    windows(s, 1, [0.65, 0.45, -0.35], 1, 1.0, [0.22, 0.36]);
    door(s, 0, [-0.46, 0.1, 0.37]);
    // The bay with a little dome of green copper.
    s.paint(PLASTER).of(LIME).post([0.30, 0.1, 0.36], 0.66, 0.30, 16);
    s.paint(GREEN).of(PLANKS).post([0.30, 0.1, 0.36], 0.20, 0.315, 16);
    for k in 0..5 {
        s.within(mul(&moved([0.30, 0.42, 0.36]), &mul(&turned(1, (k as f32 - 2.0) * 0.62), &moved([0.0, 0.0, 0.295]))), |s| {
            s.paint(WINDOW).of(PLAIN).block([0.0, 0.0, 0.0], [0.13, 0.26, 0.02]).paint(BRASS).of(BRUSHED).block([0.0, -0.012, 0.004], [0.15, 0.014, 0.024]).block([0.0, 0.26, 0.004], [0.15, 0.014, 0.024]);
        });
    }
    s.paint(BRASS).of(BRUSHED).ring([0.30, 0.76, 0.36], 0.305, 0.018, 18);
    s.paint(VERDIGRIS).of(PATINA).dome([0.30, 0.76, 0.36], [0.32, 0.22, 0.32], 16);
    s.paint(BRASS).ball([0.30, 1.0, 0.36], [0.03; 3], 7);
    // The sign hangs over the door, where everybody sees it from the street.
    s.paint(IRON).of(PLAIN).tube([-0.46, 1.02, 0.37], [-0.46, 1.02, 0.62], 0.012, 0.012, 5);
    healing(s, [-0.46, 0.89, 0.60], 0.11);
    s.within(mul(&moved([-0.46, 0.89, 0.60]), &turned(1, PI)), |s| healing(s, [0.0; 3], 0.11));
    healing(s, [-0.06, 1.33, 0.475], 0.13);
    stack(s, [0.42, 1.25, -0.55], 0.55, 0.075, BRICK);
    // Herbs in boxes, and a bench for those who wait.
    for (x, z) in [(-0.86, 0.52), (-0.86, 0.80)] {
        s.paint(WOOD).of(PLANKS).block([x, 0.1, z], [0.16, 0.10, 0.22]);
        s.paint(LEAVES).of(ROUGH).dome([x, 0.19, z], [0.075, 0.08, 0.10], 7);
        s.paint([0.60, 0.42, 0.66, 0.0]).ball([x + 0.02, 0.27, z - 0.03], [0.020; 3], 5).ball([x - 0.03, 0.26, z + 0.05], [0.018; 3], 5);
    }
    s.paint(WOOD).of(PLANKS).block([0.30, 0.19, 0.84], [0.48, 0.025, 0.12]);
    s.paint(IRON).of(PLAIN).block([0.12, 0.1, 0.84], [0.03, 0.09, 0.11]).block([0.48, 0.1, 0.84], [0.03, 0.09, 0.11]);
    lantern(s, [-0.12, 0.1, 0.84]);
}

/// Two gates below arches, and a tower from where the bell is heard.
fn station(s: &mut Shape) {
    plinth(s, 3.0, 2.0);
    s.paint(STONE).of(COBBLE).block([0.10, 0.10, 0.52], [2.60, 0.025, 0.86]);
    hall(s, [0.30, 0.1, -0.42], [2.10, 1.02, 0.96], BRICK, IRON);
    s.paint(COPPER_ROOF).of(SEAM).gable([0.30, 1.12, -0.42], [2.30, 0.46, 1.16]);
    for x in [-0.18, 0.78] {
        // Gates with a fan of glass above.
        s.paint(GREEN).of(PLANKS).block([x, 0.1, 0.062], [0.66, 0.56, 0.03]);
        s.paint(BRASS).of(BRUSHED).block([x, 0.1, 0.075], [0.018, 0.56, 0.016]);
        for dx in [-0.21, 0.21] { s.block([x + dx, 0.36, 0.075], [0.20, 0.016, 0.014]); }
        s.paint(WINDOW).of(PLAIN).block([x, 0.68, 0.064], [0.60, 0.13, 0.02]);
        s.paint(STONE).of(ASHLAR).block([x, 0.82, 0.07], [0.78, 0.07, 0.07]).block([x - 0.37, 0.1, 0.07], [0.07, 0.74, 0.07]).block([x + 0.37, 0.1, 0.07], [0.07, 0.74, 0.07]);
        healing(s, [x, 0.48, 0.080], 0.085);
    }
    windows(s, 2, [0.30, 0.42, -0.90], 4, 0.48, [0.24, 0.38]);
    windows(s, 1, [1.35, 0.42, -0.42], 1, 1.0, [0.24, 0.38]);
    // The tower.
    hall(s, [-1.06, 0.1, -0.40], [0.64, 1.72, 0.72], BRICK, STONE);
    door(s, 0, [-1.06, 0.1, -0.03]);
    windows(s, 0, [-1.06, 1.02, -0.03], 1, 1.0, [0.20, 0.44]);
    windows(s, 3, [-1.385, 1.02, -0.40], 1, 1.0, [0.20, 0.44]);
    s.paint(STONE).of(ASHLAR).block([-1.06, 1.80, -0.40], [0.80, 0.06, 0.88]);
    for (x, z) in [(-1.34, -0.72), (-0.78, -0.72), (-1.34, -0.08), (-0.78, -0.08)] { s.paint(BRASS).of(BRUSHED).post([x, 1.86, z], 0.36, 0.028, 8); }
    s.paint(VERDIGRIS).of(PATINA).taper([-1.06, 2.22, -0.40], [0.84, 0.42, 0.90], 0.06);
    s.paint(BRASS).of(BRUSHED).ball([-1.06, 2.66, -0.40], [0.04; 3], 7);
    lantern(s, [-1.36, 0.1, 0.86]);
    lantern(s, [1.38, 0.1, 0.86]);
}

/// A hall with two wings. A ramp leads to the door, so that nobody is carried over steps.
fn hospital(s: &mut Shape) {
    plinth(s, 4.0, 3.0);
    for x in [-1.28, 1.28] {
        hall(s, [x, 0.1, -0.38], [1.16, 1.16, 1.86], WHITE, STONE);
        s.paint(COPPER_ROOF).of(SEAM).taper([x, 1.26, -0.38], [1.34, 0.40, 2.04], 0.35);
        for y in [0.38, 0.86] {
            windows(s, 0, [x, y, 0.55], 2, 0.44, [0.22, 0.28]);
            windows(s, 2, [x, y, -1.31], 2, 0.44, [0.22, 0.28]);
            windows(s, if x < 0.0 { 3 } else { 1 }, [x + 0.58 * if x < 0.0 { -1.0 } else { 1.0 }, y, -0.38], 4, 0.42, [0.22, 0.28]);
        }
    }
    hall(s, [0.0, 0.1, -0.30], [1.42, 1.66, 1.56], WHITE, STONE);
    windows(s, 2, [0.0, 0.50, -1.08], 3, 0.40, [0.22, 0.44]);
    windows(s, 2, [0.0, 1.14, -1.08], 3, 0.40, [0.22, 0.34]);
    for x in [-0.48, 0.48] { for y in [0.44, 1.10] { windows(s, 0, [x, y, 0.48], 1, 1.0, [0.22, 0.36]); } }
    // A glass dome over the theatre, held by brass.
    s.paint(STONE).of(ASHLAR).post([0.0, 1.76, -0.30], 0.14, 0.60, 20);
    s.paint([0.60, 0.86, 0.84, 3.28]).of(PLAIN).dome([0.0, 1.90, -0.30], [0.54, 0.46, 0.54], 18);
    for k in 0..3 { s.within(mul(&moved([0.0, 1.90, -0.30]), &mul(&turned(1, k as f32 * PI / 3.0), &turned(0, PI / 2.0))), |s| { s.paint(BRASS).of(BRUSHED).ring([0.0; 3], 0.545, 0.018, 24); }); }
    s.paint(BRASS).of(BRUSHED).ring([0.0, 1.90, -0.30], 0.56, 0.03, 22).post([0.0, 2.34, -0.30], 0.22, 0.018, 6);
    // The porch with the sign, wide doors, and the ramp along the front.
    s.paint(STONE).of(ASHLAR).block([0.0, 0.1, 0.84], [0.92, 0.18, 0.76]);
    for x in [-0.38, 0.38] { s.paint(STONE).of(LIME).post([x, 0.28, 1.12], 0.72, 0.048, 10).paint(BRASS).of(BRUSHED).ring([x, 0.32, 1.12], 0.052, 0.012, 10).ring([x, 0.96, 1.12], 0.052, 0.012, 10); }
    s.paint(STONE).of(ASHLAR).block([0.0, 1.0, 0.82], [0.96, 0.09, 0.76]);
    s.paint(COPPER_ROOF).of(SEAM).block([0.0, 1.09, 0.82], [1.00, 0.03, 0.80]);
    healing(s, [0.0, 1.38, 0.50], 0.19);
    s.paint(GREEN).of(PLANKS).block([0.0, 0.28, 0.485], [0.52, 0.60, 0.02]).paint(BRASS).of(BRUSHED).block([0.0, 0.28, 0.50], [0.016, 0.60, 0.012]);
    for x in [-0.13, 0.13] { s.paint(WINDOW).of(PLAIN).block([x, 0.58, 0.497], [0.14, 0.20, 0.008]); }
    let [low, high] = RAMP;
    let (long, rise) = (low[0] - high[0], high[1] - low[1]);
    let slope = mul(&moved([(low[0] + high[0]) / 2.0, (low[1] + high[1]) / 2.0 - 0.025, low[2]]), &turned(2, -atan2(rise, long)));
    s.within(slope, |s| { s.paint(STONE).of(ASHLAR).block([0.0, -0.01, 0.0], [long + 0.06, 0.035, 0.34]); });
    for (x, y) in [(1.60, 0.0), (1.16, 0.06), (0.72, 0.12)] { s.paint(BRASS).of(BRUSHED).post([x, 0.10, 1.40], 0.24 + y, 0.014, 6); }
    s.paint(BRASS).tube([1.60, 0.34, 1.40], [0.46, 0.50, 1.40], 0.014, 0.014, 6);
    stack(s, [-1.50, 1.45, -0.95], 0.74, 0.09, BRICK);
    lantern(s, [-0.66, 0.1, 1.34]);
    s.paint(LEAVES).of(ROUGH);
    for (x, z, r) in [(-1.55, 0.98, 0.16), (-1.18, 1.05, 0.13), (-0.90, 0.92, 0.11)] { s.dome([x, 0.1, z], [r, r * 1.1, r], 8); }
}

pub(super) fn moving(s: &mut Shape, kind: Kind, t: f32) {
    if kind == Kind::Ambulance {
        // The bell hangs still until the car leaves, a vane turns above it.
        s.within(mul(&moved([-1.06, 2.18, -0.40]), &turned(2, 0.05 * sin(t * 1.3))), |s| { s.paint(BRASS).of(BRUSHED).lathe([0.0, -0.20, 0.0], &[[0.0, 0.10], [0.03, 0.092], [0.10, 0.066], [0.16, 0.04], [0.18, 0.0]], 12, true); });
        s.within(mul(&moved([-1.06, 2.74, -0.40]), &turned(1, 0.6 * sin(t * 0.23))), |s| { s.paint(BRASS).block([0.0, 0.0, 0.0], [0.26, 0.016, 0.016]).tube([0.11, 0.008, 0.0], [0.17, 0.008, 0.0], 0.028, 0.0, 5); });
    }
}

pub(super) fn vents(kind: Kind) -> &'static [(V3, bool)] {
    match kind {
        Kind::Practice => &[([0.42, 1.84, -0.55], false)],
        Kind::Hospital => &[([-1.50, 2.24, -0.95], false)],
        _ => &[],
    }
}

/// Place, direction and the way gone of anybody on a ride.
pub(super) fn along(world: &World, ride: &Ride, lane: f32) -> Option<(V3, f32, f32)> {
    along_at(world, ride, world.now, lane)
}
/// The same at another time.
pub(super) fn along_at(world: &World, ride: &Ride, now: u64, lane: f32) -> Option<(V3, f32, f32)> {
    let way: Vec<[i32; 2]> = ride.route.iter().map(|i| place(usize::from(*i))).collect();
    let last = way.len().checked_sub(1)?;
    let ms = now.saturating_sub(ride.since) as u32;
    let k = ride.passed(now).min(last);
    let gone = if k < last { k as f32 + (ms - ride.times[k]) as f32 / (ride.times[k + 1] - ride.times[k]).max(1) as f32 } else { last as f32 };
    let (at, turn) = traffic::along(world, &way, gone / last.max(1) as f32, 1.0, lane);
    Some((at, turn, gone))
}

/// Which way somebody looks. Not part of the game, they only turn softly.
#[derive(Default)]
pub(super) struct Turns {
    now: u64,
    passed: u64,
    list: BTreeMap<(u8, u16), f32>,
}

impl Turns {
    pub(super) fn begin(&mut self, world: &World) {
        self.passed = world.now.abs_diff(self.now);
        self.now = world.now;
    }
    pub(super) fn turn(&mut self, key: (u8, u16), want: f32) -> f32 {
        let had = self.list.entry(key).or_insert(want);
        let gap = fract((want - *had + PI) / TAU) * TAU - PI;
        let step = PI * self.passed as f32 / SPIN;
        *had = if self.passed > 2000 || gap.abs() <= step { want } else { *had + step.copysign(gap) };
        *had
    }
}

#[derive(Default)]
pub struct Healers {
    turns: Turns,
    /// Ways of the doctors, by house and arrival.
    ways: BTreeMap<(u8, u16), (u64, Vec<[i32; 2]>)>,
}

impl Healers {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw(&mut self, world: &World, by: &Looker, s: &mut Shape, [smoke, below]: [&mut Sprites; 2], lamps: &mut Vec<V3>, face: Face, t: f32, night: f32, plain: bool, light: V3) {
        let time = (world.now % 600_000) as f32 / 1000.0;
        self.turns.begin(world);
        self.ways.retain(|k, _| k.0 != world.here || world.health.cases.contains_key(&k.1));
        for (n, case) in &world.health.cases {
            let Some(b) = world.building(*n) else { continue };
            let m = mul(&moved(middle(world, b)), &quarter_matrix(b.turn));
            if let Some(dot) = by.dot(point(&m, [0.0, 0.5, 0.0]), 1.0) {
                s.dot = dot;
                for back in [0.0, PI] { s.within(mul(&m, &turned(1, back)), |s| cross_window(s, b.level, t)); }
            }
            let Care::Comes { place: from, until } = case.care else { continue };
            let (Some(p), Some(walk)) = (world.building(from), world.walk(from, *n)) else { continue };
            let k = 1.0 - (until.saturating_sub(world.now) as f32 / walk as f32).min(1.0);
            let key = (world.here, *n);
            if self.ways.get(&key).is_none_or(|w| w.0 != until) { self.ways.insert(key, (until, world.care_way(from, *n))); }
            let way = &self.ways[&key].1;
            let (at, turn, far) = if way.len() > 1 {
                let (at, turn) = traffic::along(world, way, k, 1.0, 0.36);
                (at, turn, k * way.len() as f32)
            } else {
                // No street joins them, so they cross the fields.
                let (a, c) = (middle(world, p), middle(world, b));
                let (x, z) = (mix(a[0], c[0], k), mix(a[2], c[2], k));
                ([x, world.height_at(x, z) + 0.02, z], atan2(a[2] - c[2], c[0] - a[0]), k * length(sub(c, a)))
            };
            let Some(dot) = by.dot(at, 0.6).filter(|_| !links::buried(world, at)) else { continue };
            s.dot = dot;
            let dark = night > 0.35;
            let pose = Pose { step: far * PACE + 0.001, time, lantern: dark, ..Pose::STILL };
            let m = mul(&moved(at), &turned(1, turn));
            s.within(m, |s| {
                actors::healer(s, 80 + u32::from(*n), &pose);
                // The bag.
                s.paint(LEATHER).of(CLOTH).block([0.01, 0.115, 0.095], [0.085, 0.055, 0.035]).paint(BRASS).of(PLAIN).block([0.01, 0.168, 0.095], [0.05, 0.008, 0.010]);
            });
            if dark { lamps.push(point(&m, [0.06, 0.20, -0.10])); }
            if !plain { below.below(at, 0.0, [0.22, 0.22], 0.5); }
        }
        for (n, b) in world.all().filter(|(_, b)| matches!(b.kind, Kind::Ambulance | Kind::Hospital)) {
            let lot = mul(&moved(middle(world, b)), &quarter_matrix(b.turn));
            if b.kind == Kind::Hospital {
                let (k, k0) = (fract(t / 26.0), if world.beds_taken(n).0 > 0 { 1.0 } else { 0.0 });
                if k0 > 0.0 && k < 0.36 {
                    let Some(dot) = by.dot(point(&lot, RAMP[0]), 1.0) else { continue };
                    s.dot = dot;
                    let k = k / 0.36;
                    let at = if k < 0.8 { lerp(RAMP[0], RAMP[1], k / 0.8) } else { lerp(RAMP[1], [0.10, 0.28, 0.66], (k - 0.8) / 0.2) };
                    let turn = PI - 1.2 * smooth(0.76, 0.86, k);
                    s.within(mul(&lot, &mul(&moved(at), &turned(1, turn))), |s| stretcher(s, k * 8.0, time));
                }
                continue;
            }
            let car = world.health.cars.get(&n);
            let (at, want, roll) = match car.and_then(|c| along(world, &c.ride, 0.24)) {
                Some(way) => way,
                None => (point(&lot, BAY), PI / 2.0 - f32::from(b.turn) * PI / 2.0 - PI, 0.0),
            };
            let turn = self.turns.turn((world.here, n), want);
            let Some(dot) = by.dot(at, 1.0).filter(|_| !links::buried(world, at)) else { continue };
            s.dot = dot;
            let m = if car.is_some() { links::platform(s, world, at, turn); upon(world, at, turn, 0.3) } else { mul(&moved(at), &turned(1, turn)) };
            let hurries = car.is_some_and(|c| c.errand != Errand::Home);
            let patient = car.is_some_and(|c| matches!(c.errand, Errand::Bring(_)));
            // While it stands at a door two of them lift the stretcher.
            let loads = car.filter(|c| c.errand != Errand::Home && world.now < c.ride.since).map(|c| 1.0 - (c.ride.since - world.now) as f32 / STOP as f32);
            s.within(m, |s| {
                ambulance(s, roll, patient && loads.is_none(), hurries, t);
                if let Some(k) = loads.filter(|_| patient) { s.within(moved([-0.62 + 0.16 * k, 0.0, 0.0]), |s| stretcher(s, k, time)); }
            });
            if hurries && night > 0.2 { lamps.push(point(&m, [0.16, 0.56, 0.0])); }
            if plain { continue; }
            below.below(at, turn, [1.0, 0.46], 0.68);
            if car.is_some() { smoke.puffs(face, point(&m, [0.36, 0.55, 0.0]), t * 2.1 + f32::from(n), false, 0.22, light); }
        }
    }
}

/// A pane with a cross that glows blue. It breathes a little.
fn cross_window(s: &mut Shape, level: u8, t: f32) {
    let (m, h) = match level {
        1 => (moved([0.32, 0.50, 0.625]), 0.15),
        2 => (moved([0.49, 0.50, 0.70]), 0.16),
        3 => (moved([0.47, 0.54, 0.75]), 0.16),
        _ => (mul(&turned(1, 0.39), &moved([0.0, 0.72, 0.81])), 0.15),
    };
    let glow = 0.85 + 0.15 * sin(t * 2.2);
    s.within(m, |s| {
        s.paint(BRASS).of(BRUSHED).block([0.0, -h, -0.012], [2.0 * h + 0.03, 2.0 * h + 0.03, 0.014]);
        s.paint([0.95, 0.88, 0.70, 1.55]).of(PLAIN).block([0.0, -h + 0.015, 0.0], [2.0 * h, 2.0 * h, 0.008]);
        s.paint([BLUE[0] * glow, BLUE[1] * glow, BLUE[2], BLUE[3]]).block([0.0, -h * 0.72 + 0.015, 0.008], [h * 0.46, h * 1.44, 0.008]).block([0.0, -h * 0.23 + 0.015, 0.008], [h * 1.44, h * 0.46, 0.0085]);
    });
}

fn lerp(a: V3, b: V3, k: f32) -> V3 {
    [0, 1, 2].map(|i| mix(a[i], b[i], k))
}

/// A bed on wheels with somebody in it, pushed by a nurse. It rolls to +x.
fn stretcher(s: &mut Shape, gone: f32, time: f32) {
    for (x, z) in [(-0.13, -0.05), (-0.13, 0.05), (0.13, -0.05), (0.13, 0.05)] {
        s.paint(IRON).of(PLAIN).post([x, 0.02, z], 0.13, 0.007, 4).ball([x, 0.018, z], [0.018, 0.018, 0.008], 6);
    }
    s.paint(BRASS).of(BRUSHED).tube([-0.18, 0.15, -0.06], [0.18, 0.15, -0.06], 0.008, 0.008, 5).tube([-0.18, 0.15, 0.06], [0.18, 0.15, 0.06], 0.008, 0.008, 5);
    s.paint(WHITE).of(CLOTH).block([0.0, 0.15, 0.0], [0.34, 0.025, 0.12]).ball([0.13, 0.19, 0.0], [0.035, 0.016, 0.045], 6);
    s.paint(GREEN).of(CLOTH).ball([-0.02, 0.18, 0.0], [0.13, 0.026, 0.050], 8);
    s.paint([0.76, 0.58, 0.45, 0.0]).of(PLAIN).ball([0.125, 0.212, 0.0], [0.024, 0.022, 0.022], 7);
    if s.far() { return; }
    let pose = Pose { deed: super::motion::Deed::Tinker, step: gone * PACE + 0.001, time, ..Pose::STILL };
    s.within(moved([-0.26, 0.0, 0.0]), |s| actors::healer(s, 97, &pose));
}

/// The ambulance, looking towards +x: a boiler in front, then the driver, and
/// behind them a cabin with a lamp, a bell and the sign of those who heal.
fn ambulance(s: &mut Shape, roll: f32, patient: bool, hurries: bool, t: f32) {
    const R: f32 = 0.088;
    s.paint(IRON).of(PLATE).block([0.0, 0.10, 0.0], [0.84, 0.04, 0.21]);
    for x in [0.29, -0.25] {
        s.paint(IRON).tube([x, R, -0.16], [x, R, 0.16], 0.016, 0.016, 5);
        for z in [-0.16, 0.16] { s.within(mul(&moved([x, R, z]), &turned(2, -roll / R)), |s| { s.paint(BRASS).wheel(R, 0.032, 8); }); }
    }
    s.paint(BOILER).of(PLATE).tube([0.25, 0.235, 0.0], [0.43, 0.235, 0.0], 0.080, 0.080, 12);
    s.paint(BRASS).of(BRUSHED).tube([0.43, 0.235, 0.0], [0.446, 0.235, 0.0], 0.083, 0.064, 12).tube([0.34, 0.235, 0.0], [0.352, 0.235, 0.0], 0.084, 0.084, 12);
    s.paint(IRON).of(PLAIN).post([0.37, 0.30, 0.0], 0.22, 0.019, 7).paint(BRASS).of(BRUSHED).post([0.37, 0.50, 0.0], 0.022, 0.030, 7);
    // The bench of the driver below a roof on four rods.
    s.paint(GREEN).of(PLATE).block([0.165, 0.14, 0.0], [0.15, 0.13, 0.25]);
    s.paint(BRASS).of(BRUSHED);
    for z in [-0.115, 0.115] { s.block([0.235, 0.27, z], [0.012, 0.23, 0.012]); }
    // The cabin.
    s.paint(CREAM).of(PLATE).block([-0.145, 0.14, 0.0], [0.47, 0.31, 0.29]);
    s.paint(GREEN).block([-0.145, 0.20, 0.0], [0.474, 0.035, 0.294]);
    s.paint(COPPER_ROOF).of(SEAM).taper([-0.065, 0.45, 0.0], [0.66, 0.045, 0.34], 0.88);
    s.paint(BRASS).of(BRUSHED).block([-0.145, 0.135, 0.0], [0.478, 0.014, 0.298]);
    for side in [0.0, PI] {
        s.within(mul(&moved([-0.145, 0.0, 0.0]), &turned(1, side)), |s| {
            healing(s, [0.10 * if side > 0.0 { 1.0 } else { -1.0 }, 0.335, 0.148], 0.066);
            s.paint(if patient { WINDOW } else { [0.20, 0.27, 0.30, 0.7] }).of(PLAIN).block([0.12 * if side > 0.0 { -1.0 } else { 1.0 }, 0.29, 0.146], [0.11, 0.09, 0.006]);
        });
    }
    s.paint(DARK_WOOD).of(PLANKS).block([-0.383, 0.16, 0.0], [0.010, 0.26, 0.20]).paint(BRASS).ball([-0.392, 0.28, 0.03], [0.010; 3], 5);
    // Blue lamp and bell. Both are busy only on the way to somebody.
    let blink = hurries && fract(t * 1.6) < 0.5;
    s.paint(BRASS).of(BRUSHED).post([0.16, 0.495, 0.0], 0.018, 0.032, 8);
    s.paint(if blink { BLUE } else { [0.10, 0.20, 0.42, 0.8] }).of(PLAIN).ball([0.16, 0.535, 0.0], [0.028, 0.034, 0.028], 8);
    let swing = if hurries { 0.5 * sin(t * 11.0) } else { 0.0 };
    s.within(mul(&moved([0.255, 0.49, 0.0]), &turned(0, swing)), |s| { s.paint(BRASS).of(BRUSHED).lathe([0.0, -0.075, 0.0], &[[0.0, 0.034], [0.01, 0.031], [0.04, 0.021], [0.055, 0.0]], 9, true); });
    if s.far() { return; }
    for z in [-0.085, 0.085] { tractor::lamp(s, [0.43, 0.15, z], 0.024, LAMP); }
    s.paint(WHITE).of(CLOTH).taper([0.155, 0.27, 0.0], [0.07, 0.085, 0.10], 0.8).paint([0.78, 0.60, 0.46, 0.0]).of(PLAIN).ball([0.155, 0.380, 0.0], [0.026, 0.030, 0.026], 7).paint(GREEN).dome([0.155, 0.392, 0.0], [0.032, 0.022, 0.032], 7);
}
