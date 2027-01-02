//! The town watch: the guard post and the precinct, patrols with lanterns, a
//! steam car, an investigator, and those they are after, with their bags.

use alloc::vec::Vec;

use super::buildings::{door, hall, lantern, plinth, stack, windows};
use super::care::{along_at, Turns};
use super::models::Looker;
use super::motion::{Deed, Pose, PACE};
use super::scene::{middle, quarter_matrix, upon};
use super::shape::*;
use super::skin::*;
use super::sprites::{Face, Sprites};
use super::{actors, links, tractor};
use crate::math::*;
use crate::rules::rides::Ride;
use crate::rules::security::{dark, Beat, Phase, Trail};
use crate::rules::{Kind, World};

const BLUE: Paint = [0.10, 0.15, 0.27, 0.15];
const SLATE: Paint = [0.25, 0.28, 0.33, 0.1];
const ALARM: Paint = [1.0, 0.42, 0.12, 1.95];
const BAY: V3 = [0.62, 0.13, 0.52];
/// Milliseconds between the members of a gang.
const GAP: u64 = 900;
/// Keys for `Turns`, one range for each kind of walker.
const SLEUTHS: u16 = 0x4000;
const THIEVES: u16 = 0x8000;

pub(super) fn model(s: &mut Shape, kind: Kind) {
    if kind == Kind::GuardPost { post(s) } else { precinct(s) }
}

/// An eye of brass, the sign of the watch. It looks to +z.
fn eye(s: &mut Shape, at: V3, r: f32) {
    s.within(mul(&moved(at), &turned(0, PI / 2.0)), |s| {
        s.paint(BRASS).of(BRUSHED).post([0.0; 3], 0.014, r, 20).ring([0.0, 0.014, 0.0], r, r * 0.11, 20);
        s.paint([0.90, 0.86, 0.72, 0.1]).of(PLAIN).ball([0.0, 0.014, 0.0], [r * 0.78, r * 0.14, r * 0.42], 12);
        s.paint(BLUE).ball([0.0, 0.020, 0.0], [r * 0.34, r * 0.17, r * 0.34], 10).paint(LAMP).ball([0.0, 0.024, 0.0], [r * 0.14, r * 0.17, r * 0.14], 7);
    });
}

/// One room with a stove, and a turret with the bell.
fn post(s: &mut Shape) {
    plinth(s, 2.0, 2.0);
    hall(s, [0.14, 0.1, -0.24], [1.30, 0.92, 1.06], SOOT_BRICK, STONE);
    s.paint(BLUE).of(SEAM).taper([0.14, 1.02, -0.24], [1.50, 0.42, 1.26], 0.30);
    door(s, 0, [0.14, 0.1, 0.30]);
    for x in [-0.30, 0.58] { windows(s, 0, [x, 0.42, 0.30], 1, 1.0, [0.20, 0.34]); }
    windows(s, 1, [0.80, 0.42, -0.24], 2, 0.44, [0.20, 0.34]);
    windows(s, 2, [0.14, 0.42, -0.78], 3, 0.40, [0.20, 0.34]);
    eye(s, [0.14, 0.90, 0.315], 0.10);
    // The turret at the corner, open at the top.
    s.paint(SOOT_BRICK).of(BRICKS).post([-0.62, 0.1, 0.10], 1.18, 0.27, 14);
    s.paint(STONE).of(ASHLAR).post([-0.62, 1.28, 0.10], 0.06, 0.32, 14).post([-0.62, 0.1, 0.10], 0.09, 0.30, 14);
    for k in 0..4 {
        let a = k as f32 * PI / 2.0 + PI / 4.0;
        s.paint(BRASS).of(BRUSHED).post([-0.62 + 0.24 * cos(a), 1.34, 0.10 + 0.24 * sin(a)], 0.40, 0.020, 7);
    }
    s.paint(BLUE).of(SEAM).lathe([-0.62, 1.74, 0.10], &[[0.0, 0.33], [0.10, 0.24], [0.28, 0.09], [0.40, 0.0]], 14, true);
    s.paint(BRASS).of(BRUSHED).ball([-0.62, 2.17, 0.10], [0.035; 3], 7);
    stack(s, [0.56, 1.22, -0.46], 0.46, 0.065, BRICK);
    // A bench, a board with notes, and a barrier to lean on.
    s.paint(WOOD).of(PLANKS).block([0.58, 0.20, 0.50], [0.42, 0.025, 0.13]);
    s.paint(IRON).of(PLAIN).block([0.42, 0.1, 0.50], [0.025, 0.10, 0.11]).block([0.74, 0.1, 0.50], [0.025, 0.10, 0.11]);
    s.paint(DARK_WOOD).of(PLANKS).block([-0.28, 0.1, 0.78], [0.03, 0.42, 0.03]).block([-0.28, 0.36, 0.80], [0.30, 0.20, 0.02]);
    s.paint([0.86, 0.80, 0.64, 0.0]).of(PLAIN).block([-0.34, 0.40, 0.812], [0.08, 0.11, 0.004]).block([-0.23, 0.42, 0.812], [0.09, 0.09, 0.004]);
    lantern(s, [0.86, 0.1, 0.84]);
}

/// Offices over a gate, with the bell between two blue roofs.
fn precinct(s: &mut Shape) {
    plinth(s, 3.0, 2.0);
    s.paint(STONE).of(COBBLE).block([0.10, 0.10, 0.52], [2.60, 0.025, 0.86]);
    hall(s, [0.42, 0.1, -0.40], [1.90, 1.34, 1.02], SOOT_BRICK, STONE);
    s.paint(BLUE).of(SEAM).taper([0.42, 1.44, -0.40], [2.10, 0.44, 1.22], 0.45);
    s.paint(STONE).of(ASHLAR).block([0.42, 0.80, -0.40], [1.96, 0.05, 1.08]);
    for x in [0.10, 0.92] {
        s.paint(BLUE).of(PLANKS).block([x, 0.1, 0.118], [0.60, 0.56, 0.03]);
        s.paint(BRASS).of(BRUSHED).block([x, 0.1, 0.132], [0.018, 0.56, 0.016]).block([x, 0.36, 0.132], [0.52, 0.018, 0.014]);
        s.paint(STONE).of(ASHLAR).block([x, 0.68, 0.125], [0.72, 0.07, 0.07]).block([x - 0.34, 0.1, 0.125], [0.06, 0.60, 0.07]).block([x + 0.34, 0.1, 0.125], [0.06, 0.60, 0.07]);
    }
    windows(s, 0, [0.42, 0.98, 0.115], 4, 0.44, [0.20, 0.30]);
    for y in [0.34, 0.98] {
        windows(s, 2, [0.42, y, -0.915], 4, 0.44, [0.20, 0.30]);
        windows(s, 1, [1.375, y, -0.40], 2, 0.44, [0.20, 0.30]);
    }
    // The part with the entrance, one floor higher.
    hall(s, [-0.98, 0.1, -0.36], [0.84, 1.78, 0.96], SOOT_BRICK, STONE);
    door(s, 0, [-0.98, 0.1, 0.13]);
    eye(s, [-0.98, 1.00, 0.135], 0.15);
    for y in [1.32] { windows(s, 0, [-0.98, y, 0.125], 2, 0.34, [0.18, 0.34]); windows(s, 3, [-1.405, y, -0.36], 2, 0.40, [0.18, 0.34]); }
    s.paint(STONE).of(ASHLAR).block([-0.98, 1.88, -0.36], [0.98, 0.06, 1.10]);
    for (x, z) in [(-1.24, -0.64), (-0.72, -0.64), (-1.24, -0.08), (-0.72, -0.08)] { s.paint(BRASS).of(BRUSHED).post([x, 1.94, z], 0.38, 0.026, 8); }
    s.paint(BLUE).of(SEAM).taper([-0.98, 2.32, -0.36], [0.82, 0.46, 0.86], 0.06);
    s.paint(BRASS).of(BRUSHED).ball([-0.98, 2.80, -0.36], [0.04; 3], 7);
    // Lamps of blue glass at both sides of the door.
    for x in [-1.30, -0.66] { s.paint(IRON).of(PLAIN).block([x, 0.60, 0.17], [0.02, 0.02, 0.09]).paint([0.20, 0.45, 1.0, 1.7]).ball([x, 0.66, 0.21], [0.038, 0.048, 0.038], 8); }
    lantern(s, [-1.38, 0.1, 0.86]);
    lantern(s, [1.38, 0.1, 0.86]);
}

pub(super) fn moving(s: &mut Shape, kind: Kind, t: f32) {
    if kind == Kind::GuardPost { bell(s, [-0.62, 1.72, 0.10], 0.04 * sin(t * 1.2)); } else { bell(s, [-0.98, 2.28, -0.36], 0.04 * sin(t * 1.1)); }
}
fn bell(s: &mut Shape, at: V3, swing: f32) {
    s.within(mul(&moved(at), &turned(2, swing)), |s| { s.paint(BRASS).of(BRUSHED).lathe([0.0, -0.20, 0.0], &[[0.0, 0.11], [0.03, 0.10], [0.10, 0.072], [0.16, 0.044], [0.18, 0.0]], 12, true); });
}

pub(super) fn vents(kind: Kind) -> &'static [(V3, bool)] {
    if kind == Kind::GuardPost { &[([0.56, 1.70, -0.46], false)] } else { &[] }
}

/// Where somebody on foot is on a ride, so many milliseconds behind it, and how far they went.
#[allow(clippy::too_many_arguments)]
fn foot(world: &World, by: &Looker, below: Option<&mut Sprites>, turns: &mut Turns, s: &mut Shape, ride: &Ride, late: u64, lane: f32, key: u16) -> Option<(M4, f32)> {
    let (at, want, gone) = along_at(world, ride, world.now.saturating_sub(late), lane)?;
    let turn = turns.turn((world.here, key), want);
    s.dot = by.dot(at, 0.7).filter(|_| !links::buried(world, at))?;
    if let Some(below) = below { below.below(at, 0.0, [0.22, 0.22], 0.5); }
    Some((mul(&moved(at), &turned(1, turn)), gone))
}

/// Whether the bells ring on this isle: somebody runs with what is not theirs.
pub(super) fn alarm(world: &World) -> bool {
    world.security.crime.as_ref().is_some_and(|c| c.phase == Phase::Flee)
}

#[derive(Default)]
pub struct Watchmen {
    turns: Turns,
}

impl Watchmen {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw(&mut self, world: &World, by: &Looker, s: &mut Shape, [smoke, below]: [&mut Sprites; 2], lamps: &mut Vec<V3>, face: Face, t: f32, night: f32, plain: bool, light: V3) {
        let time = (world.now % 600_000) as f32 / 1000.0;
        self.turns.begin(world);
        let rings = alarm(world);
        for (n, b) in world.all().filter(|(_, b)| matches!(b.kind, Kind::GuardPost | Kind::Precinct | Kind::Depot)) {
            let lot = mul(&moved(middle(world, b)), &quarter_matrix(b.turn));
            if b.kind == Kind::Depot {
                // The eye over the yard is open as soon as anybody may come.
                let Some(dot) = by.dot(point(&lot, [1.22, 0.1, 1.22]), 1.0).filter(|_| world.tempting()) else { continue };
                s.dot = dot;
                s.within(mul(&lot, &moved([1.22, 0.1, 1.22])), |s| {
                    s.paint(IRON).of(PLAIN).post([0.0; 3], 0.62, 0.014, 6);
                    for back in [0.0, PI] { s.within(turned(1, back), |s| eye(s, [0.0, 0.70, 0.002], 0.095)); }
                    if world.risk(n) > 0 && dark(world.now) { s.paint(ALARM).of(PLAIN).ball([0.0, 0.83, 0.0], [0.024; 3], 7); }
                });
                continue;
            }
            let patrol = world.security.patrols.get(&n);
            if rings && b.on {
                if let Some(dot) = by.dot(point(&lot, [-0.8, 1.9, 0.0]), 1.0) {
                    s.dot = dot;
                    let (at, high) = if b.kind == Kind::GuardPost { ([-0.62, 1.72, 0.10], 2.26) } else { ([-0.98, 2.28, -0.36], 2.89) };
                    s.within(lot, |s| {
                        bell(s, at, 0.55 * sin(t * 10.0));
                        s.paint(if fract(t * 2.0) < 0.5 { ALARM } else { [0.40, 0.14, 0.06, 0.6] }).of(PLAIN).ball([at[0], high, at[2]], [0.05; 3], 8);
                    });
                }
            }
            if let Some(x) = world.security.sleuths.get(&n) {
                if let Some((m, gone)) = foot(world, by, if plain { None } else { Some(&mut *below) }, &mut self.turns, s, &x.ride, 0, 0.36, SLEUTHS + n) {
                    let pose = if x.ride.stuck { Pose { deed: if x.trail == Trail::Home { Deed::Free } else { Deed::Tinker }, time, ..Pose::STILL } } else { Pose { step: gone * PACE + 0.001, time, ..Pose::STILL } };
                    s.within(m, |s| {
                        actors::act(s, 2, 12 + u32::from(n), &pose);
                        // The glass they look through.
                        if x.ride.stuck && !s.far() { s.within(mul(&moved([0.13, 0.24, 0.02]), &turned(2, 0.5)), |s| { s.paint(BRASS).of(BRUSHED).ring([0.0; 3], 0.032, 0.006, 12).tube([0.032, 0.0, 0.0], [0.075, 0.0, 0.0], 0.006, 0.006, 5); }); }
                    });
                }
            }
            if b.kind == Kind::GuardPost {
                let Some(p) = patrol else { continue };
                let Some((m, gone)) = foot(world, by, if plain { None } else { Some(&mut *below) }, &mut self.turns, s, &p.ride, 0, 0.30, n) else { continue };
                let pose = Pose { deed: if p.ride.stuck { Deed::Look } else { Deed::Free }, step: if p.ride.stuck { 0.0 } else { gone * PACE + 0.001 }, time, lantern: true, ..Pose::STILL };
                s.within(m, |s| actors::watch(s, 30 + u32::from(n), &pose));
                if night > 0.2 { lamps.push(point(&m, [0.06, 0.20, -0.10])); }
                continue;
            }
            let (at, want, roll) = match patrol.and_then(|p| along_at(world, &p.ride, world.now, 0.24)) {
                Some(way) => way,
                None => (point(&lot, BAY), PI / 2.0 - f32::from(b.turn) * PI / 2.0 - PI, 0.0),
            };
            let turn = self.turns.turn((world.here, n), want);
            let Some(dot) = by.dot(at, 1.0).filter(|_| !links::buried(world, at)) else { continue };
            s.dot = dot;
            let m = if patrol.is_some() { links::platform(s, world, at, turn); upon(world, at, turn, 0.3) } else { mul(&moved(at), &turned(1, turn)) };
            let hurries = patrol.is_some_and(|p| p.beat == Beat::Chase && !p.ride.stuck);
            s.within(m, |s| car(s, roll, hurries, t));
            if patrol.is_some() && night > 0.2 { lamps.push(point(&m, [0.62, 0.14, 0.0])); }
            if plain { continue; }
            below.below(at, turn, [0.86, 0.42], 0.66);
            if patrol.is_some_and(|p| !p.ride.stuck) { smoke.puffs(face, point(&m, [-0.33, 0.44, 0.0]), t * 2.4 + f32::from(n), false, 0.20, light); }
        }
        if let Some(c) = &world.security.crime {
            for k in 0..if c.gang { 3 } else { 1 } {
                let key = THIEVES + k as u16;
                let Some((m, gone)) = foot(world, by, if plain { None } else { Some(&mut *below) }, &mut self.turns, s, &c.ride, k * GAP, 0.33, key) else { continue };
                // Who waits keeps a little apart from the others.
                let m = if c.ride.stuck { let a = k as f32 * 2.1; mul(&moved([0.16 * cos(a) * k.min(1) as f32, 0.0, 0.16 * sin(a) * k.min(1) as f32]), &m) } else { m };
                let pose = Pose { deed: match c.phase { Phase::Grab => Deed::Tinker, Phase::Scout => Deed::Look, _ => Deed::Free }, step: if c.ride.stuck { 0.0 } else { gone * PACE * 1.1 + 0.001 }, time: time + k as f32, ..Pose::STILL };
                s.within(m, |s| {
                    actors::thief(s, 50 + k as u32 * 7, &pose);
                    if c.loot.is_some() { booty(s); } else { bag(s); }
                });
            }
        }
        if let Some(h) = world.security.hide {
            let [x, y] = crate::rules::island::place(usize::from(h.field));
            let (x, z) = (x as f32 + 0.5, y as f32 + 0.5);
            // Beside the road, on the first side that is free, next to where a lamp may stand.
            let out = (0..4).map(|k| World::neighbour(x as i32, z as i32, k)).find(|[a, b]| crate::rules::island::inside(*a, *b) && { let f = world.field(*a, *b); !f.top.road() && f.building == 0 && f.ground != crate::rules::island::Ground::Sky });
            let [dx, dz] = out.map_or([0.30, 0.30], |[a, b]| { let (p, q) = (a as f32 + 0.5 - x, b as f32 + 0.5 - z); [p * 0.66 + q * 0.30, q * 0.66 - p * 0.30] });
            let face_to = out.map_or(0.0, |[a, b]| atan2(x - a as f32 - 0.5, z - b as f32 - 0.5));
            let at = [x + dx, world.height_at(x + dx, z + dz), z + dz];
            if let Some(dot) = by.dot(at, 1.0) {
                s.dot = dot;
                s.within(mul(&moved(at), &turned(1, face_to)), |s| shed(s, t));
                if !plain { below.below([at[0], at[1] + 0.005, at[2]], 0.0, [0.5, 0.45], 0.55); }
            }
        }
    }
}

/// Still empty, over the shoulder.
fn bag(s: &mut Shape) {
    s.paint([0.30, 0.24, 0.16, 0.0]).of(CLOTH).ball([-0.055, 0.21, 0.02], [0.040, 0.060, 0.045], 8);
}
/// A small crate on the back, held by two belts.
fn booty(s: &mut Shape) {
    s.paint(WOOD).of(PLANKS).block([-0.085, 0.17, 0.0], [0.10, 0.11, 0.13]);
    s.paint(BRASS).of(BRUSHED).block([-0.085, 0.19, 0.0], [0.104, 0.012, 0.134]).block([-0.085, 0.25, 0.0], [0.104, 0.012, 0.134]);
}

/// Old boards, a cloth over the loot, and a mark of chalk that gives it away.
fn shed(s: &mut Shape, t: f32) {
    s.paint(DARK_WOOD).of(PLANKS).block([0.0, 0.0, -0.10], [0.44, 0.34, 0.04]).block([-0.20, 0.0, 0.0], [0.04, 0.34, 0.24]).block([0.20, 0.0, 0.0], [0.04, 0.34, 0.24]);
    s.within(mul(&moved([0.0, 0.34, 0.0]), &turned(0, 0.16)), |s| { s.paint(SLATE).of(SEAM).block([0.0; 3], [0.52, 0.025, 0.36]); });
    s.paint(WOOD).of(PLANKS).block([-0.06, 0.0, 0.0], [0.14, 0.12, 0.13]).block([0.09, 0.0, 0.02], [0.12, 0.10, 0.12]);
    s.paint([0.28, 0.20, 0.13, 0.0]).of(CLOTH).ball([-0.02, 0.12, 0.01], [0.15, 0.05, 0.09], 9);
    // On both sides, so that it is found from everywhere.
    let glow = 0.6 + 0.4 * sin(t * 3.0);
    for m in [moved([0.20, 0.20, 0.125]), mul(&moved([0.0, 0.18, -0.125]), &turned(1, PI))] {
        for a in [PI / 4.0, -PI / 4.0] { s.within(mul(&m, &turned(2, a)), |s| { s.paint([0.95, 0.55 + 0.2 * glow, 0.25, 1.2 + 0.5 * glow]).of(PLAIN).block([0.0, -0.07, 0.0], [0.018, 0.14, 0.006]); }); }
    }
}

/// The car of the precinct: low, two seats behind a long hood, a searchlight.
fn car(s: &mut Shape, roll: f32, hurries: bool, t: f32) {
    const R: f32 = 0.082;
    s.paint(IRON).of(PLATE).block([0.0, 0.095, 0.0], [0.74, 0.035, 0.19]);
    for x in [0.25, -0.24] {
        s.paint(IRON).tube([x, R, -0.15], [x, R, 0.15], 0.015, 0.015, 5);
        for z in [-0.15, 0.15] { s.within(mul(&moved([x, R, z]), &turned(2, -roll / R)), |s| { s.paint(BRASS).wheel(R, 0.030, 8); }); }
    }
    s.paint(BLUE).of(PLATE).block([0.20, 0.13, 0.0], [0.34, 0.13, 0.21]).paint(BRASS).of(BRUSHED).block([0.372, 0.14, 0.0], [0.014, 0.12, 0.19]).tube([0.05, 0.263, 0.0], [0.37, 0.263, 0.0], 0.010, 0.010, 6);
    s.paint(BLUE).of(PLATE).block([-0.09, 0.13, 0.0], [0.26, 0.07, 0.25]).block([-0.20, 0.20, 0.0], [0.035, 0.12, 0.25]);
    s.paint(LEATHER).of(CLOTH).block([-0.10, 0.20, 0.0], [0.16, 0.030, 0.22]);
    s.paint(BOILER).of(PLATE).post([-0.31, 0.12, 0.0], 0.20, 0.075, 12).paint(BRASS).of(BRUSHED).ring([-0.31, 0.16, 0.0], 0.077, 0.008, 12).ring([-0.31, 0.28, 0.0], 0.077, 0.008, 12);
    s.paint(IRON).of(PLAIN).post([-0.33, 0.32, 0.0], 0.12, 0.020, 7);
    // The light in front, the lamp and the bell.
    tractor::lamp(s, [0.39, 0.215, 0.0], 0.034, LAMP);
    let blink = hurries && fract(t * 1.8) < 0.5;
    s.paint(BRASS).of(BRUSHED).post([0.06, 0.26, 0.085], 0.14, 0.008, 6);
    s.paint(if blink { [0.16, 0.38, 1.0, 1.95] } else { [0.10, 0.20, 0.42, 0.8] }).of(PLAIN).ball([0.06, 0.42, 0.085], [0.024, 0.030, 0.024], 8);
    bell_small(s, [0.06, 0.33, -0.085], if hurries { 0.6 * sin(t * 12.0) } else { 0.0 });
    if s.far() { return; }
    for (k, z) in [-0.055, 0.055].into_iter().enumerate() {
        s.paint(BLUE).of(CLOTH).taper([-0.10, 0.225, z], [0.065, 0.10, 0.085], 0.8).paint([0.78, 0.60, 0.46, 0.0]).of(PLAIN).ball([-0.10, 0.348, z], [0.024, 0.028, 0.024], 7);
        s.paint(BLUE).dome([-0.10, 0.358, z], [0.030, 0.044, 0.030], 8).paint(BRASS).of(BRUSHED).ball([-0.072, 0.376, z], [0.005, 0.008, 0.008], 5);
        if k == 1 { s.paint(IRON).of(PLAIN).tube([0.0, 0.27, z], [-0.05, 0.30, z], 0.006, 0.006, 5).ring([-0.05, 0.30, z], 0.030, 0.005, 10); }
    }
}
fn bell_small(s: &mut Shape, at: V3, swing: f32) {
    s.within(mul(&moved(at), &turned(0, swing)), |s| { s.paint(BRASS).of(BRUSHED).lathe([0.0, -0.06, 0.0], &[[0.0, 0.030], [0.01, 0.027], [0.035, 0.018], [0.048, 0.0]], 9, true); });
}
