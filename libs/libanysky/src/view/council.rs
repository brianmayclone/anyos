//! The town office and the town hall, heaps of waste at the kerb, and the
//! sweepers with their steam carts who take them away.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use super::actors;
use super::buildings::{door, hall, lantern, stack, windows};
use super::models::Looker;
use super::motion::{Deed, Pose, PACE};
use super::scene::{middle, quarter_matrix, upon};
use super::shape::*;
use super::skin::*;
use super::sprites::{Face, Sprites};
use super::{links, traffic};
use crate::math::*;
use crate::rules::council::{sweepers, SWEEP};
use crate::rules::island::place;
use crate::rules::World;

const PAPER: Paint = [0.74, 0.69, 0.56, 0.0];
const RUBBISH: Paint = [0.27, 0.24, 0.21, 0.0];
const SACK: Paint = [0.42, 0.37, 0.31, 0.0];
const PEEL: Paint = [0.33, 0.38, 0.14, 0.0];
const BRISTLE: Paint = [0.40, 0.30, 0.14, 0.0];
const FLAG: Paint = [0.45, 0.13, 0.11, 0.0];
/// The clock of the office and the tower of the hall: middle and radius of the dials.
const CLOCK: (V3, f32) = ([-0.10, 1.20, 0.405], 0.15);
const TOWER: V3 = [0.62, 1.98, 0.48];
const DIAL: f32 = 0.19;
/// Half the width of the tower.
const WIDE: f32 = 0.25;
const TOP: f32 = 3.02;
/// How much of its time a sweeper is on the way.
const RIDE: f32 = 0.62;
/// Milliseconds to turn half round.
const SPIN: f32 = 800.0;

pub(super) fn model(s: &mut Shape, level: u8) {
    if level > 1 { town_hall(s) } else { office(s) }
    notices(s);
}

/// A clock on another house, which always shows the same hour.
pub(super) fn clock(s: &mut Shape, side: u8, at: V3, r: f32) {
    s.within(mul(&moved(at), &turned(1, f32::from(side) * PI / 2.0)), |s| {
        dial(s, r);
        hands(s, r, 0.0);
    });
}

fn dial(s: &mut Shape, r: f32) {
    s.paint(BRASS).of(BRUSHED).tube([0.0; 3], [0.0, 0.0, 0.035], r, r, 18);
    s.paint([1.0, 0.84, 0.52, 2.45]).of(PLAIN).tube([0.0, 0.0, 0.035], [0.0, 0.0, 0.040], r * 0.85, r * 0.85, 18);
    if s.far() { return; }
    for i in 0..12 {
        let h = r * if i % 3 == 0 { 0.22 } else { 0.12 };
        s.within(mul(&moved([0.0, 0.0, 0.042]), &turned(2, i as f32 * TAU / 12.0)), |s| { s.paint(COAL).of(PLAIN).block([0.0, r * 0.79 - h, 0.0], [r * 0.07, h, 0.006]); });
    }
}
/// Both hands. The island wakes up at six.
fn hands(s: &mut Shape, r: f32, seconds: f32) {
    let hour = seconds * 2000.0 / crate::rules::weather::DAY as f32 + 0.5;
    for (turn, width, long) in [(hour, 0.13, 0.48), (hour * 12.0, 0.085, 0.70)] {
        s.within(mul(&moved([0.0, 0.0, 0.048]), &turned(2, -TAU * turn)), |s| { s.paint(COAL).of(PLAIN).block([0.0, -0.1 * r, 0.0], [width * r, (long + 0.1) * r, 0.008]); });
    }
    s.paint(BRASS).ball([0.0, 0.0, 0.052], [r * 0.08, r * 0.08, 0.008], 6);
}

fn office(s: &mut Shape) {
    hall(s, [-0.10, 0.1, -0.22], [1.45, 0.84, 1.12], PLASTER, DARK_WOOD);
    s.paint(COPPER_ROOF).of(SEAM).gable([-0.10, 0.94, -0.22], [1.64, 0.52, 1.32]);
    windows(s, 0, [0.24, 0.42, 0.34], 2, 0.42, [0.24, 0.34]);
    windows(s, 1, [0.625, 0.42, -0.22], 2, 0.46, [0.22, 0.32]);
    windows(s, 2, [-0.10, 0.42, -0.78], 3, 0.44, [0.22, 0.32]);
    windows(s, 3, [-0.825, 0.42, -0.22], 2, 0.46, [0.22, 0.32]);
    door(s, 0, [-0.50, 0.1, 0.34]);
    // Two steps, and a little roof over the door.
    s.paint(STONE).of(ASHLAR).block([-0.50, 0.1, 0.44], [0.50, 0.035, 0.20]);
    s.paint(COPPER_ROOF).of(SEAM).gable([-0.50, 0.74, 0.42], [0.50, 0.12, 0.26]);
    // The clock sits in a dormer of its own.
    s.paint(PLASTER).of(LIME).block([CLOCK.0[0], 0.94, 0.20], [0.44, 0.44, 0.40]);
    s.paint(DARK_WOOD);
    for x in [-0.22, 0.22] { s.block([CLOCK.0[0] + x, 0.94, 0.385], [0.05, 0.46, 0.05]); }
    s.within(mul(&moved([CLOCK.0[0], 1.38, 0.17]), &turned(1, PI / 2.0)), |s| { s.paint(COPPER_ROOF).of(SEAM).gable([0.0; 3], [0.56, 0.22, 0.56]); });
    s.within(moved(CLOCK.0), |s| dial(s, CLOCK.1));
    stack(s, [0.38, 1.10, -0.52], 0.62, 0.085, BRICK);
    lantern(s, [-0.86, 0.1, 0.84]);
}

fn town_hall(s: &mut Shape) {
    hall(s, [-0.13, 0.1, -0.24], [1.54, 1.42, 1.22], PLASTER, STONE);
    s.paint(STONE).of(ASHLAR).taper([-0.13, 0.1, -0.24], [1.64, 0.28, 1.32], 0.975);
    // A hipped roof with a brass ridge.
    s.paint(COPPER_ROOF).of(SEAM).taper([-0.13, 1.52, -0.24], [1.74, 0.46, 1.42], 0.42);
    s.paint(BRASS).of(BRUSHED).tube([-0.48, 1.99, -0.24], [0.22, 1.99, -0.24], 0.030, 0.030, 8);
    for x in [-0.48, 0.22] { s.ball([x, 2.03, -0.24], [0.050; 3], 8); }
    for y in [0.46, 1.02] {
        windows(s, 2, [-0.13, y, -0.85], 4, 0.36, [0.20, 0.34]);
        windows(s, 3, [-0.90, y, -0.24], 3, 0.36, [0.20, 0.34]);
        windows(s, 1, [0.64, y, -0.42], 2, 0.36, [0.20, 0.34]);
        windows(s, 0, [-0.74, y, 0.37], 1, 1.0, [0.20, 0.34]);
        windows(s, 0, [0.18, y, 0.37], 1, 1.0, [0.20, 0.34]);
    }
    door(s, 0, [-0.28, 0.1, 0.37]);
    windows(s, 0, [-0.28, 0.98, 0.37], 1, 1.0, [0.26, 0.44]);
    // The balcony for speeches, on two columns.
    s.paint(STONE).of(ASHLAR).block([-0.28, 0.1, 0.52], [0.78, 0.05, 0.34]).block([-0.28, 0.86, 0.53], [0.80, 0.06, 0.36]);
    for x in [-0.60, 0.04] {
        s.paint(STONE).of(LIME).post([x, 0.15, 0.64], 0.71, 0.045, 10);
        s.paint(BRASS).of(BRUSHED).ring([x, 0.19, 0.64], 0.048, 0.012, 10).ring([x, 0.83, 0.64], 0.048, 0.012, 10);
    }
    s.paint(BRASS).block([-0.28, 1.12, 0.695], [0.80, 0.028, 0.028]);
    for x in [-0.666, 0.106] { s.block([x, 1.12, 0.53], [0.028, 0.028, 0.34]); }
    for i in 0..9 { s.tube([-0.666 + i as f32 * 0.0965, 0.92, 0.695], [-0.666 + i as f32 * 0.0965, 1.13, 0.695], 0.010, 0.010, 5); }
    for z in [0.45, 0.57] { for x in [-0.666, 0.106] { s.tube([x, 0.92, z], [x, 1.13, z], 0.010, 0.010, 5); } }
    // The tower with a dial on each side, below a green dome.
    let [x, y, z] = TOWER;
    s.paint(STONE).of(ASHLAR).block([x, 0.1, z], [2.0 * WIDE + 0.07, 0.34, 2.0 * WIDE + 0.07]);
    s.paint(PLASTER).of(LIME).block([x, 0.44, z], [2.0 * WIDE, y + 0.30 - 0.44, 2.0 * WIDE]);
    s.paint(STONE).of(ASHLAR);
    for (sx, sz) in [(1.0, 1.0), (-1.0, 1.0), (1.0, -1.0), (-1.0, -1.0)] { s.block([x + sx * WIDE, 0.44, z + sz * WIDE], [0.06, y - 0.14, 0.06]); }
    for (y, more) in [(1.50, 0.07), (y + 0.28, 0.12)] { s.block([x, y, z], [2.0 * WIDE + more, 0.06, 2.0 * WIDE + more]); }
    for side in 0..4 {
        s.within(mul(&moved([x, 0.0, z]), &turned(1, side as f32 * PI / 2.0)), |s| {
            s.within(moved([0.0, y, WIDE]), |s| dial(s, DIAL));
            if side < 2 { windows(s, 0, [0.0, 0.92, WIDE], 1, 1.0, [0.16, 0.36]); }
        });
    }
    // Open arches for the bell.
    s.paint(BRASS).of(BRUSHED).lathe([x, y + 0.40, z], &[[0.0, 0.085], [0.03, 0.078], [0.09, 0.055], [0.13, 0.035], [0.14, 0.0]], 12, true);
    s.paint(STONE).of(LIME);
    for (sx, sz) in [(1.0, 1.0), (-1.0, 1.0), (1.0, -1.0), (-1.0, -1.0)] { s.post([x + sx * 0.18, y + 0.34, z + sz * 0.18], 0.28, 0.030, 8); }
    s.paint(BRASS).of(BRUSHED).ring([x, y + 0.63, z], 0.235, 0.025, 16);
    s.paint(VERDIGRIS).of(PATINA).dome([x, y + 0.62, z], [0.25, 0.26, 0.25], 16);
    s.paint(BRASS).of(BRUSHED).ball([x, y + 0.90, z], [0.05; 3], 8).tube([x, y + 0.90, z], [x, TOP + 0.32, z], 0.014, 0.008, 6);
    lantern(s, [-0.86, 0.1, 0.84]);
}

/// The board where everybody reads what was decided.
fn notices(s: &mut Shape) {
    let [x, z] = [0.24, 0.84];
    s.paint(DARK_WOOD).of(PLANKS);
    for dx in [-0.20, 0.20] { s.block([x + dx, 0.1, z], [0.035, 0.46, 0.035]); }
    s.paint(WOOD).of(PLANKS).block([x, 0.26, z], [0.38, 0.24, 0.022]);
    s.paint(COPPER_ROOF).of(SEAM).gable([x, 0.55, z], [0.50, 0.07, 0.12]);
    if s.far() { return; }
    for (i, (dx, y, w, h)) in [(-0.12, 0.30, 0.10, 0.14), (0.0, 0.34, 0.09, 0.12), (0.115, 0.29, 0.11, 0.17)].into_iter().enumerate() {
        s.paint(PAPER).of(PLAIN).block([x + dx, y, z + 0.013], [w, h, 0.004]);
        s.paint(COAL);
        for k in 0..3 { s.block([x + dx, y + h * (0.25 + 0.2 * k as f32), z + 0.016], [w * if k == i { 0.5 } else { 0.72 }, 0.008, 0.002]); }
    }
}

pub(super) fn moving(s: &mut Shape, level: u8, t: f32) {
    if level < 2 {
        s.within(moved(CLOCK.0), |s| hands(s, CLOCK.1, t));
        return;
    }
    let [x, y, z] = TOWER;
    for side in 0..4 {
        s.within(mul(&moved([x, 0.0, z]), &mul(&turned(1, side as f32 * PI / 2.0), &moved([0.0, y, WIDE]))), |s| hands(s, DIAL, t));
    }
    // The flag in the wind, strip by strip.
    let at = |k: usize| { let u = k as f32 / 6.0; [x - 0.01 - 0.34 * u, 0.035 * u * sin(t * 5.0 - u * 5.5), z + 0.06 * u * sin(t * 4.0 - u * 6.0)] };
    for k in 0..6 {
        let (a, b) = (at(k), at(k + 1));
        let (low, high) = (TOP + 0.10, TOP + 0.30);
        let p = [[a[0], low + a[1], a[2]], [b[0], low + b[1], b[2]], [b[0], high + b[1], b[2]], [a[0], high + a[1], a[2]]];
        s.paint(if k == 2 || k == 3 { PAPER } else { FLAG }).of(CLOTH).quad(p).quad([p[1], p[0], p[3], p[2]]);
    }
}

pub(super) fn vents(level: u8) -> &'static [(V3, bool)] {
    if level > 1 { &[] } else { &[([0.38, 1.74, -0.52], false)] }
}

/// Where a heap lies: at the edge of its road, so that carts get by.
fn kerb(world: &World, i: u16) -> V3 {
    let [x, y] = place(usize::from(i));
    let h = hash2(x, y, 41);
    let side = (0..4).map(|k| (h as u8 + k) % 4).find(|k| { let [a, b] = World::neighbour(x, y, *k); !world.field(a, b).top.road() });
    let along = (unit(hash(h)) - 0.5) * 0.44;
    let [dx, dz] = match side { Some(0) => [0.36, along], Some(1) => [along, 0.36], Some(2) => [-0.36, along], Some(_) => [along, -0.36], None => [0.36, 0.36] };
    let (x, z) = (x as f32 + 0.5 + dx, y as f32 + 0.5 + dz);
    [x, world.height_at(x, z) + 0.015, z]
}

/// Sacks, kitchen waste or broken boxes. `k`: how much of it is left.
fn heap(s: &mut Shape, look: u32, k: f32) {
    s.within(mul(&turned(1, unit(hash(look)) * TAU), &sized([k.max(0.05); 3])), |s| match look % 3 {
        0 => {
            for (i, (x, y, z, r)) in [(-0.07, 0.05, 0.03, 0.075), (0.07, 0.045, 0.05, 0.068), (0.01, 0.045, -0.08, 0.070), (0.0, 0.125, 0.0, 0.066)].into_iter().enumerate() {
                s.paint(if i % 2 == 0 { RUBBISH } else { SACK }).of(CLOTH).ball([x, y, z], [r, r * 0.78, r * 0.92], 7);
                s.paint(SACK).of(PLAIN).tube([x, y + r * 0.6, z], [x + 0.008, y + r * 1.08, z], 0.018, 0.026, 5);
            }
        }
        1 => {
            s.paint(RUBBISH).of(ROUGH).dome([0.0; 3], [0.15, 0.085, 0.12], 9);
            s.paint(PEEL).dome([0.03, 0.045, 0.02], [0.075, 0.055, 0.07], 7).ball([-0.10, 0.02, 0.07], [0.045, 0.025, 0.035], 6);
            s.paint([0.58, 0.40, 0.14, 0.0]).of(PLAIN).ball([0.085, 0.055, -0.03], [0.024, 0.020, 0.024], 5).ball([-0.02, 0.10, 0.03], [0.022; 3], 5);
            s.paint(COPPER).of(BRUSHED).tube([-0.07, 0.05, -0.05], [-0.10, 0.09, -0.07], 0.022, 0.022, 7);
            s.paint(PAPER).of(PLAIN).block([0.06, 0.07, 0.07], [0.07, 0.006, 0.05]);
        }
        _ => {
            s.within(mul(&moved([-0.05, 0.0, 0.0]), &turned(2, 0.22)), |s| { s.paint(WOOD).of(PLANKS).block([0.0; 3], [0.15, 0.10, 0.13]); });
            s.within(mul(&moved([0.09, 0.02, 0.05]), &turned(2, -0.9)), |s| { s.paint(DARK_WOOD).of(PLANKS).block([0.0; 3], [0.025, 0.17, 0.05]); });
            s.within(mul(&moved([0.07, 0.01, -0.07]), &turned(0, 0.8)), |s| { s.paint(WOOD).of(PLANKS).block([0.0; 3], [0.03, 0.15, 0.03]); });
            s.paint(SACK).of(CLOTH).ball([-0.04, 0.135, 0.01], [0.070, 0.045, 0.060], 7);
            s.paint(STEEL).of(BRUSHED).ring([0.10, 0.02, 0.0], 0.045, 0.008, 9);
            s.paint(RUBBISH).of(ROUGH).dome([0.03, 0.0, 0.0], [0.13, 0.045, 0.12], 8);
        }
    });
}

/// The ways of the sweepers and where they look. Not part of the game.
#[derive(Default)]
pub struct Sweepers {
    now: u64,
    ways: BTreeMap<(u8, usize), (u64, Vec<[i32; 2]>)>,
    turns: BTreeMap<(u8, usize), f32>,
}

impl Sweepers {
    fn turn(&mut self, key: (u8, usize), want: Option<f32>, passed: u64) -> f32 {
        let had = self.turns.entry(key).or_insert(want.unwrap_or(0.0));
        let Some(want) = want else { return *had };
        let gap = fract((want - *had + PI) / TAU) * TAU - PI;
        let step = PI * passed as f32 / SPIN;
        *had = if passed > 2000 || gap.abs() <= step { want } else { *had + step.copysign(gap) };
        *had
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw(&mut self, world: &World, by: &Looker, s: &mut Shape, [smoke, below]: [&mut Sprites; 2], face: Face, t: f32, plain: bool, light: V3) {
        let part = |since: u64| (world.now.saturating_sub(since) as f32 / SWEEP as f32).min(1.0);
        for i in &world.council.heaps {
            let at = kerb(world, *i);
            let Some(dot) = by.dot(at, 0.4).filter(|d| *d < 0.03) else { continue };
            s.dot = dot;
            let busy = world.council.sweeps.iter().flatten().find(|w| w.field == *i);
            let left = busy.map_or(1.0, |w| 1.0 - smooth(RIDE + 0.04, 1.0, part(w.since)));
            s.within(moved(at), |s| heap(s, hash(u32::from(*i) + 5), left));
        }
        let passed = world.now.abs_diff(self.now);
        self.now = world.now;
        let Some((_, b)) = world.council_here() else { return };
        for slot in 0..sweepers(b.level) {
            let key = (world.here, slot);
            let sweep = world.council.sweeps[slot];
            let (at, want, gone, work) = if let Some(w) = sweep {
                if self.ways.get(&key).is_none_or(|k| k.0 != w.since) {
                    self.ways.insert(key, (w.since, world.sweep_way(slot)));
                }
                let way = &self.ways[&key].1;
                if way.is_empty() { continue; }
                let k = (part(w.since) / RIDE).min(1.0);
                let (at, turn) = traffic::along(world, way, k, 1.0, 0.22);
                (at, (way.len() > 1).then_some(turn), k * (way.len() - 1) as f32, k >= 1.0)
            } else if let Some(i) = world.council.at[slot] {
                // Waits where the last heap was.
                let [x, y] = place(usize::from(i));
                let (at, _) = traffic::along(world, &[[x, y]], 0.0, 1.0, 0.22);
                (at, None, 0.0, false)
            } else {
                let m = mul(&moved(middle(world, b)), &quarter_matrix(b.turn));
                (point(&m, [-0.62 + 0.42 * slot as f32, 0.1, 0.66]), Some(-PI / 2.0 - f32::from(b.turn) * PI / 2.0), 0.0, false)
            };
            let turn = self.turn(key, want, passed);
            let Some(dot) = by.dot(at, 0.7).filter(|_| !links::buried(world, at)) else { continue };
            s.dot = dot;
            let drives = sweep.is_some() && !work;
            if drives { links::platform(s, world, at, turn); }
            let m = upon(world, at, turn, 0.2);
            let time = (world.now % 600_000) as f32 / 1000.0;
            s.within(m, |s| {
                cart(s, gone, if work { t * 9.0 } else { gone * 6.0 }, t);
                let (place, deed) = if work { ([0.12, 0.0, 0.24], Deed::Sweep) } else if drives { ([-0.27, 0.0, 0.0], Deed::Tinker) } else { ([-0.27, 0.0, 0.0], Deed::Free) };
                let pose = Pose { deed, step: if drives { gone * PACE + 0.001 } else { 0.0 }, time, ..Pose::STILL };
                s.within(moved(place), |s| actors::act(s, 1, 31 + slot as u32 * 7, &pose));
            });
            if plain { continue; }
            below.below(at, turn, [0.62, 0.34], 0.6);
            if sweep.is_some() {
                smoke.puffs(face, point(&m, [-0.02, 0.44, 0.0]), t * 1.8 + slot as f32 * 0.4, false, 0.16, light);
            }
        }
    }
}

/// A steam cart that is pushed, looking towards +x: a brush in front that
/// turns, a tin for what it lifts, and a small boiler.
fn cart(s: &mut Shape, gone: f32, spin: f32, t: f32) {
    const R: f32 = 0.075;
    s.paint(IRON).of(PLATE).block([0.02, 0.075, 0.0], [0.30, 0.03, 0.17]);
    s.tube([-0.03, R, -0.12], [-0.03, R, 0.12], 0.012, 0.012, 5);
    for z in [-0.115, 0.115] {
        s.within(mul(&moved([-0.03, R, z]), &turned(2, -gone / R)), |s| { s.paint(BRASS).wheel(R, 0.022, 6); });
    }
    s.paint([0.20, 0.31, 0.22, 0.5]).of(PLATE).taper([0.07, 0.10, 0.0], [0.15, 0.12, 0.18], 1.12);
    s.paint(BOILER).of(PLATE).post([-0.07, 0.10, 0.0], 0.17, 0.052, 10).dome([-0.07, 0.27, 0.0], [0.052, 0.026, 0.052], 10);
    s.paint(BRASS).of(BRUSHED).ring([-0.07, 0.14, 0.0], 0.053, 0.007, 10).ring([-0.07, 0.25, 0.0], 0.053, 0.007, 10);
    s.paint(IRON).of(PLAIN).post([-0.02, 0.24, 0.0], 0.18, 0.012, 6);
    // Two bars for the hands.
    for z in [-0.055, 0.055] { s.paint(WOOD).of(PLANKS).tube([-0.08, 0.17, z], [-0.175, 0.265, z], 0.008, 0.009, 5); }
    // The brush: bristles in a spiral round a shaft of copper.
    s.paint(BRASS).of(BRUSHED);
    for z in [-0.155, 0.155] { s.tube([0.12, 0.10, z], [0.235, 0.075, z], 0.010, 0.010, 5); }
    s.within(mul(&moved([0.235, 0.068, 0.0]), &turned(2, -spin)), |s| {
        s.paint(COPPER).tube([0.0, 0.0, -0.155], [0.0, 0.0, 0.155], 0.020, 0.020, 8);
        if s.far() {
            s.paint(BRISTLE).of(ROUGH).tube([0.0, 0.0, -0.14], [0.0, 0.0, 0.14], 0.064, 0.064, 8);
            return;
        }
        s.paint(BRISTLE).of(ROUGH).tube([0.0, 0.0, -0.14], [0.0, 0.0, 0.14], 0.048, 0.048, 9);
        for k in 0..18 {
            let (z, a) = (-0.13 + 0.26 * (k / 3) as f32 / 5.0, k as f32 * TAU / 3.0 + (k / 3) as f32 * 0.55);
            s.within(mul(&moved([0.0, 0.0, z]), &turned(2, a)), |s| { s.paint(if k % 2 == 0 { BRISTLE } else { [0.52, 0.42, 0.22, 0.0] }).of(ROUGH).block([0.0, 0.03, 0.0], [0.022, 0.038, 0.040]); });
        }
    });
    // Its valve trembles under steam.
    s.paint(BRASS).ball([-0.07, 0.302 + 0.004 * sin(t * 23.0), 0.0], [0.014; 3], 6);
}
