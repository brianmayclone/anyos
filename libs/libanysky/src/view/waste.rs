//! Bins at the houses, the steam van that empties them, the yard that sorts
//! what it brings and the plant that burns the rest.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use super::buildings::{door, gauge, hall, lantern, plinth, stack, windows};
use super::dials::{mounted, Dial};
use super::models::Looker;
use super::scene::{middle, quarter_matrix, upon};
use super::shape::*;
use super::skin::*;
use super::sprites::{Face, Sprites};
use super::{links, tractor, traffic};
use crate::math::*;
use crate::rules::island::place;
use crate::rules::waste::{Van, HEAP, LOAD, STOP};
use crate::rules::world::Building;
use crate::rules::{Kind, World};

const GREEN: Paint = [0.20, 0.31, 0.22, 0.5];
const RUBBISH: Paint = [0.27, 0.24, 0.21, 0.0];
const PEEL: Paint = [0.33, 0.38, 0.14, 0.0];
/// Where the van stands in the yard, and where the heap lies.
const BAY: V3 = [-0.72, 0.12, 0.56];
const PILE: V3 = [0.95, 0.10, 0.55];
/// The drum that sorts: its two ends and how thick it is.
const DRUM: [V3; 2] = [[-0.55, 0.98, -0.36], [1.02, 0.78, -0.36]];
const ROUND: f32 = 0.25;
/// Milliseconds a van takes to turn half round.
const SPIN: f32 = 700.0;

pub(super) fn model(s: &mut Shape, kind: Kind) {
    if kind == Kind::WasteYard { yard(s) } else { plant(s) }
}

fn yard(s: &mut Shape) {
    plinth(s, 3.0, 2.0);
    s.paint(STONE).of(COBBLE).block([0.0, 0.10, 0.38], [2.80, 0.025, 1.05]);
    // The brick house at the end, where what comes in is weighed.
    hall(s, [-1.02, 0.1, -0.42], [0.72, 0.84, 0.94], SOOT_BRICK, IRON);
    s.paint(COPPER_ROOF).of(SEAM).gable([-1.02, 0.94, -0.42], [0.88, 0.34, 1.08]);
    windows(s, 2, [-1.02, 0.36, -0.89], 1, 0.4, [0.26, 0.36]);
    windows(s, 3, [-1.38, 0.36, -0.42], 2, 0.42, [0.22, 0.36]);
    door(s, 0, [-1.12, 0.1, 0.05]);
    gauge(s, 0, [-0.80, 0.68, 0.05], 0.09);
    stack(s, [-1.22, 0.96, -0.66], 0.72, 0.085, SOOT_BRICK);
    // Trestles below the drum, and a roof of sheet on slender posts.
    s.paint(IRON);
    for x in [-0.40, 0.25, 0.90] {
        for z in [-0.66, -0.06] {
            s.block([x, 0.1, z], [0.055, 0.60, 0.055]);
        }
        s.block([x, 0.50, -0.36], [0.07, 0.06, 0.66]);
    }
    for (x, z) in [(-0.60, -0.84), (1.32, -0.84), (-0.60, 0.08), (1.32, 0.08)] {
        s.post([x, 0.1, z], 1.34, 0.026, 6);
    }
    s.paint(SHEET_ROOF).of(SEAM).gable([0.36, 1.42, -0.38], [2.06, 0.26, 1.08]);
    // Two bays below: peelings on one side, sacks on the other.
    s.paint(DARK_WOOD).of(PLANKS);
    for x in [-0.34, 0.33, 1.02] {
        s.block([x, 0.1, -0.36], [0.04, 0.26, 0.62]);
    }
    s.paint(PEEL).of(ROUGH).dome([0.0, 0.1, -0.36], [0.29, 0.22, 0.28], 12);
    s.paint(RUBBISH).of(CLOTH);
    for (x, y, z) in [(0.50, 0.19, -0.52), (0.74, 0.19, -0.50), (0.52, 0.19, -0.24), (0.80, 0.19, -0.22), (0.64, 0.33, -0.38)] {
        s.ball([x, y, z], [0.125, 0.10, 0.12], 8);
    }
    // Walls of stone around the heap.
    s.paint(STONE).of(ASHLAR).block([PILE[0] + 0.45, 0.1, PILE[2]], [0.09, 0.30, 0.72]).block([PILE[0], 0.1, PILE[2] + 0.35], [0.98, 0.20, 0.08]);
    lantern(s, [-1.36, 0.1, 0.88]);
    lantern(s, [0.28, 0.1, 0.90]);
}

fn plant(s: &mut Shape) {
    plinth(s, 3.0, 3.0);
    // The boiler house with the fire behind a tall window.
    hall(s, [-0.42, 0.1, -0.35], [1.75, 1.50, 1.70], SOOT_BRICK, IRON);
    s.paint(COPPER_ROOF).of(SEAM).gable([-0.42, 1.60, -0.35], [1.94, 0.52, 1.88]);
    windows(s, 2, [-0.42, 0.52, -1.20], 3, 0.52, [0.28, 0.70]);
    windows(s, 3, [-1.295, 0.52, -0.35], 3, 0.50, [0.28, 0.70]);
    door(s, 0, [-1.04, 0.1, 0.50]);
    mounted(s, Dial::Power, 0, [0.28, 1.12, 0.50], 0.12);
    s.paint(BRASS).of(BRUSHED).ring([-0.42, 1.66, 0.52], 0.10, 0.02, 14);
    s.within(mul(&moved([-0.42, 0.72, 0.505]), &turned(0, PI / 2.0)), |s| {
        s.paint(BRASS).ring([0.0; 3], 0.315, 0.045, 22).rivets([0.0, 0.03, 0.0], 0.315, 0.022, 14);
    });
    // The funnel for the sacks at its side.
    s.paint(IRON).of(PLATE).taper([0.90, 0.72, -0.86], [0.42, 0.44, 0.52], 1.5);
    s.paint(BRASS).block([0.90, 1.14, -1.24], [0.68, 0.05, 0.05]).block([0.90, 1.14, -0.48], [0.68, 0.05, 0.05]).block([1.23, 1.14, -0.86], [0.05, 0.05, 0.80]);
    s.paint(IRON);
    for (x, z) in [(0.76, -1.08), (1.12, -1.08), (0.76, -0.64), (1.12, -0.64)] {
        s.post([x, 0.1, z], 0.64, 0.03, 6);
    }
    s.paint(COPPER).tube([0.90, 0.76, -0.86], [0.44, 0.55, -0.80], 0.11, 0.13, 10);
    s.paint(RUBBISH).of(CLOTH);
    for (x, y, z) in [(0.78, 1.18, -0.98), (1.02, 1.18, -0.94), (0.90, 1.20, -0.70), (0.94, 1.28, -0.86)] {
        s.ball([x, y, z], [0.13, 0.11, 0.12], 8);
    }
    // Between fire and chimney stand the filters, three drums with brass hoops.
    for x in [-1.02, -0.52, -0.02] {
        s.paint(GREEN).of(PLATE).post([x, 0.1, 0.98], 0.62, 0.19, 14).dome([x, 0.72, 0.98], [0.19, 0.12, 0.19], 14);
        s.paint(BRASS).of(BRUSHED).ring([x, 0.24, 0.98], 0.195, 0.016, 16).ring([x, 0.62, 0.98], 0.195, 0.016, 16);
        s.paint(COPPER).tube([x, 0.84, 0.98], [x, 1.00, 0.98], 0.045, 0.045, 8);
    }
    s.paint(COPPER).tube([-1.02, 1.00, 0.98], [0.46, 1.00, 0.98], 0.06, 0.06, 10).tube([-1.02, 1.00, 0.98], [-1.02, 1.20, 0.50], 0.06, 0.06, 10);
    stack(s, [0.52, 0.1, 1.02], 2.72, 0.175, SOOT_BRICK);
    s.paint(BRASS).of(BRUSHED).ring([0.52, 2.50, 1.02], 0.175, 0.03, 16);
    // The bed of the turbine.
    s.paint(STONE).of(ASHLAR).block([1.06, 0.1, 0.28], [0.62, 0.20, 1.02]);
    s.paint(BOILER).of(PLATE).tube([1.06, 0.58, -0.10], [1.06, 0.58, 0.34], 0.25, 0.20, 16);
    s.paint(BRASS).of(BRUSHED);
    for (z, r) in [(-0.10, 0.262), (0.12, 0.240), (0.34, 0.214)] {
        s.tube([1.06, 0.58, z - 0.018], [1.06, 0.58, z + 0.018], r, r, 16);
    }
    s.paint(COPPER).tube([1.06, 0.80, 0.0], [1.06, 1.24, 0.0], 0.05, 0.05, 8).tube([1.06, 1.24, 0.0], [0.45, 1.24, 0.0], 0.05, 0.05, 8);
    s.paint(COPPER).tube([1.06, 0.44, 0.66], [1.06, 0.72, 0.66], 0.13, 0.13, 12).paint(IRON).post([1.06, 0.30, 0.66], 0.16, 0.05, 8);
    lantern(s, [1.34, 0.1, 1.34]);
    lantern(s, [-1.34, 0.1, 1.34]);
}

pub(super) fn moving(s: &mut Shape, kind: Kind, t: f32, progress: f32, light: f32) {
    if kind == Kind::WasteYard {
        let (at, d) = (DRUM[0], sub(DRUM[1], DRUM[0]));
        let long = length(d);
        let pose = mul(&moved(at), &mul(&turned(2, atan2(d[1], d[0])), &turned(0, t * 1.3)));
        s.within(pose, |s| {
            // Rings with bars between them: small things fall through.
            s.paint(BRASS).of(BRUSHED);
            for k in 0..5 {
                let x = long * k as f32 / 4.0;
                s.within(mul(&moved([x, 0.0, 0.0]), &turned(2, PI / 2.0)), |s| { s.ring([0.0; 3], ROUND, 0.022, 18); });
            }
            s.paint(IRON).of(PLAIN).tube([-0.10, 0.0, 0.0], [long + 0.10, 0.0, 0.0], 0.03, 0.03, 8);
            for k in 0..14 {
                let a = k as f32 * TAU / 14.0;
                let (y, z) = (ROUND * cos(a), ROUND * sin(a));
                s.paint(if k % 2 == 0 { STEEL } else { COPPER }).tube([0.0, y, z], [long, y, z], 0.013, 0.013, 4);
                if k % 7 == 0 { s.paint(IRON).tube([0.02, 0.0, 0.0], [0.02, y, z], 0.016, 0.016, 4).tube([long, 0.0, 0.0], [long, y, z], 0.016, 0.016, 4); }
            }
        });
        s.within(mul(&moved([at[0] - 0.05, at[1], at[2]]), &mul(&turned(1, PI / 2.0), &turned(2, t * 1.3))), |s| { s.paint(BRASS).gear(0.17, 0.05, 14); });
        s.within(mul(&moved([at[0] - 0.05, at[1] - 0.27, at[2]]), &mul(&turned(1, PI / 2.0), &turned(2, -t * 1.3 * 14.0 / 8.0 + 0.2))), |s| { s.paint(IRON).gear(0.10, 0.05, 8); });
        // Peelings fall on one side, a sack slides out at the end.
        for k in 0..4 {
            let fall = fract(t * 0.9 + k as f32 * 0.27);
            s.paint(PEEL).of(PLAIN).block([-0.16 + 0.11 * k as f32, 0.66 - 0.34 * fall * fall, -0.40 + 0.05 * k as f32], [0.045, 0.025, 0.04]);
        }
        let slide = smooth(0.35, 1.0, progress);
        s.paint(RUBBISH).of(CLOTH).ball([mix(0.45, 1.10, slide), mix(0.72, 0.60, slide) - 0.30 * smooth(0.8, 1.0, slide), -0.36], [0.085, 0.07, 0.08], 7);
        return;
    }
    // Flames behind the round window.
    let flare = 0.75 + 0.25 * sin(t * 9.0) * sin(t * 5.3 + 1.0);
    s.within(mul(&moved([-0.42, 0.72, 0.505]), &turned(0, PI / 2.0)), |s| {
        s.paint([FIRE[0], FIRE[1] * (0.8 + 0.3 * flare), FIRE[2], if light > 0.0 { 1.35 + 0.6 * flare } else { 0.1 }]).of(PLAIN).post([0.0; 3], 0.02, 0.29, 20);
        s.paint(IRON);
        for x in [-0.14, 0.0, 0.14] {
            s.block([x, 0.02, 0.0], [0.025, 0.02, 0.56 - x.abs() * 0.6]);
        }
    });
    if light > 0.0 {
        for k in 0..5 {
            let high = (0.10 + 0.13 * fract(t * 1.7 + k as f32 * 0.37)) * (1.0 - 0.12 * (k as f32 - 2.0).abs());
            s.paint([1.0, 0.72, 0.25, 1.9]).of(PLAIN).tube([-0.60 + 0.09 * k as f32, 0.50, 0.535], [-0.60 + 0.09 * k as f32, 0.50 + high, 0.535], 0.035, 0.004, 5);
        }
    }
    // Turbine and fan, and a sack that goes down the funnel.
    s.within(moved([1.06, 0.58, 0.44]), |s| { s.within(turned(2, t * 5.0), |s| { s.paint(BRASS).wheel(0.27, 0.07, 6); }); });
    s.within(moved([1.06, 0.58, 0.56]), |s| { s.within(turned(2, t * 5.0), |s| { s.paint(COPPER).gear(0.10, 0.05, 9); }); });
    s.within(mul(&moved([-0.42, 1.66, 0.56]), &turned(0, PI / 2.0)), |s| { s.within(turned(1, t * 2.0), |s| {
        for k in 0..4 { s.within(turned(1, k as f32 * PI / 2.0), |s| { s.paint(BRASS).block([0.045, 0.0, 0.0], [0.07, 0.01, 0.03]); }); }
    }); });
    if progress < 0.3 {
        s.paint(RUBBISH).of(CLOTH).ball([0.90, 1.42 - progress * 1.1, -0.86], [0.10, 0.09, 0.10], 7);
    }
}

pub(super) fn vents(kind: Kind) -> &'static [(V3, bool)] {
    if kind == Kind::WasteYard { &[([-1.22, 1.72, -0.66], false)] } else { &[([0.52, 2.90, 1.02], false)] }
}

/// The bin of a house stands at the kerb, where the van can reach it.
fn kerb(world: &World, b: &Building) -> Option<V3> {
    let ([x, y], side) = b.around().find(|([x, y], side)| world.field(*x, *y).top.road() && world.touches(*x, *y, side + 2))?;
    let at = [x as f32 + 0.5, y as f32 + 0.5];
    // Back over the edge of the lot, and off the middle of the field.
    let [a, c] = match side { 0 => [-0.60, 0.34], 1 => [0.34, -0.60], 2 => [0.60, 0.34], _ => [0.34, 0.60] };
    Some([at[0] + a, middle(world, b)[1] + 0.10, at[1] + c])
}

/// A barrel with a lid, in three stages from empty to too full.
fn barrel(s: &mut Shape, full: u32) {
    s.paint(GREEN).of(PLATE).tube([0.0; 3], [0.0, 0.17, 0.0], 0.062, 0.075, 10);
    s.paint(BRASS).of(BRUSHED).ring([0.0, 0.05, 0.0], 0.066, 0.006, 10).ring([0.0, 0.14, 0.0], 0.074, 0.006, 10);
    for z in [-0.075, 0.075] {
        s.tube([-0.02, 0.15, z], [0.02, 0.15, z], 0.008, 0.008, 4);
    }
    let lid = |s: &mut Shape| { s.paint(GREEN).of(PLATE).dome([0.0; 3], [0.08, 0.026, 0.08], 10).paint(BRASS).ball([0.0, 0.032, 0.0], [0.012; 3], 5); };
    match full {
        0..=499 => { s.within(moved([0.0, 0.17, 0.0]), lid); }
        500..=999 => {
            s.paint(PEEL).of(ROUGH).dome([0.0, 0.165, 0.0], [0.068, 0.04, 0.068], 8);
            s.within(mul(&moved([-0.022, 0.215, 0.0]), &turned(2, 0.55)), lid);
        }
        _ => {
            s.paint(RUBBISH).of(CLOTH).ball([0.015, 0.20, 0.01], [0.072, 0.058, 0.066], 7).ball([0.11, 0.05, 0.05], [0.06, 0.05, 0.055], 7);
            s.paint(PEEL).of(ROUGH).dome([-0.02, 0.17, -0.02], [0.055, 0.05, 0.05], 7);
            s.within(mul(&moved([-0.10, 0.062, 0.02]), &turned(2, 1.25)), lid);
        }
    }
}

/// Which way the vans look. Not part of the game, they only turn softly.
#[derive(Default)]
pub struct Vans {
    now: u64,
    turns: BTreeMap<(u8, u16), f32>,
}

impl Vans {
    fn turn(&mut self, key: (u8, u16), want: f32, passed: u64) -> f32 {
        let had = self.turns.entry(key).or_insert(want);
        if passed > 2000 {
            *had = want;
        }
        let gap = fract((want - *had + PI) / TAU) * TAU - PI;
        let step = PI * passed as f32 / SPIN;
        *had = if gap.abs() <= step { want } else { *had + step.copysign(gap) };
        *had
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw(&mut self, world: &World, by: &Looker, s: &mut Shape, [smoke, below]: [&mut Sprites; 2], face: Face, t: f32, plain: bool, light: V3) {
        for (n, _) in &world.waste.bins {
            let Some(at) = world.building(*n).and_then(|b| kerb(world, b)) else { continue };
            let Some(dot) = by.dot(at, 0.4).filter(|d| *d < 0.03) else { continue };
            s.dot = dot;
            s.within(moved(at), |s| barrel(s, world.bin_fill(*n)));
        }
        let passed = world.now.abs_diff(self.now);
        self.now = world.now;
        for (n, b) in world.all().filter(|(_, b)| b.kind == Kind::WasteYard) {
            let yard = mul(&moved(middle(world, b)), &quarter_matrix(b.turn));
            if let Some(dot) = by.dot(point(&yard, PILE), 1.0) {
                s.dot = dot;
                let high = world.waste.raw.get(&n).map_or(0.0, |n| (*n as f32 / HEAP as f32).min(1.0));
                if high > 0.02 {
                    let k = sqrt(high);
                    s.within(mul(&yard, &moved(PILE)), |s| {
                        s.paint(RUBBISH).of(ROUGH).dome([0.0; 3], [0.16 + 0.24 * k, 0.10 + 0.36 * k, 0.14 + 0.16 * k], 12);
                        s.paint(PEEL).of(CLOTH).ball([0.10, 0.06 + 0.24 * k, 0.06], [0.09, 0.07, 0.08], 7);
                        s.paint([0.42, 0.37, 0.31, 0.0]).of(CLOTH).ball([-0.11 * k, 0.05 + 0.26 * k, -0.04], [0.10, 0.08, 0.09], 7);
                    });
                }
            }
            let ride = world.waste.vans.get(&n).and_then(|v| Some((v, drive(world, v)?)));
            let (at, turn, roll, load, grip) = match ride {
                Some((v, (at, turn, roll))) => (at, turn, roll, v.load, grip(world, v)),
                None => (point(&yard, BAY), PI - f32::from(b.turn) * PI / 2.0, 0.0, 0, 0.0),
            };
            let turn = self.turn((world.here, n), turn, passed);
            let Some(dot) = by.dot(at, 1.0).filter(|_| !links::buried(world, at)) else { continue };
            s.dot = dot;
            let m = if ride.is_some() { links::platform(s, world, at, turn); upon(world, at, turn, 0.3) } else { mul(&moved(at), &turned(1, turn)) };
            s.within(m, |s| van(s, roll, load, grip, t));
            if plain { continue; }
            below.below(at, turn, [1.05, 0.46], 0.68);
            if ride.is_some() {
                smoke.puffs(face, point(&m, [0.20, 0.55, 0.0]), t * 2.1 + f32::from(n), true, 0.24, light);
            }
        }
    }
}

/// Place, direction and the way gone.
fn drive(world: &World, v: &Van) -> Option<(V3, f32, f32)> {
    let way: Vec<[i32; 2]> = v.route.iter().map(|i| place(usize::from(*i))).collect();
    let last = way.len().checked_sub(1)?;
    let ms = world.now.saturating_sub(v.since) as u32;
    let k = v.times.partition_point(|t| *t <= ms).saturating_sub(1).min(last);
    let gone = if k < last { k as f32 + (ms - v.times[k]) as f32 / (v.times[k + 1] - v.times[k]).max(1) as f32 } else { last as f32 };
    let (at, turn) = traffic::along(world, &way, gone / last.max(1) as f32, 1.0, 0.24);
    Some((at, turn, gone))
}
/// How high the arm holds a barrel, 0 to 1, while the van stands at a house.
fn grip(world: &World, v: &Van) -> f32 {
    if v.load == 0 || v.stuck || world.now >= v.since { return 0.0; }
    let k = 1.0 - (v.since - world.now) as f32 / STOP as f32;
    smooth(0.05, 0.40, k) * (1.0 - smooth(0.62, 0.95, k))
}

/// The van, looking towards +x: a boiler in front, a barrel with a screw that
/// squeezes what is thrown in behind, and an arm for the bins at its side.
fn van(s: &mut Shape, roll: f32, load: u32, grip: f32, t: f32) {
    const R: f32 = 0.085;
    s.paint(IRON).block([0.0, 0.10, 0.0], [0.86, 0.045, 0.22]);
    for x in [0.30, -0.26] {
        s.paint(IRON).tube([x, R, -0.16], [x, R, 0.16], 0.018, 0.018, 5);
        for z in [-0.165, 0.165] {
            s.within(mul(&moved([x, R, z]), &turned(2, -roll / R)), |s| { s.paint(BRASS).wheel(R, 0.035, 6); });
        }
    }
    // Boiler, cab and lamps.
    s.paint(BOILER).tube([0.24, 0.24, 0.0], [0.44, 0.24, 0.0], 0.085, 0.085, 10);
    s.paint(BRASS).tube([0.44, 0.24, 0.0], [0.455, 0.24, 0.0], 0.088, 0.07, 10).tube([0.33, 0.24, 0.0], [0.345, 0.24, 0.0], 0.090, 0.090, 10);
    s.paint(IRON).post([0.38, 0.30, 0.0], 0.24, 0.022, 7).paint(BRASS).post([0.38, 0.52, 0.0], 0.025, 0.034, 7);
    s.paint(GREEN).of(PLATE).block([0.15, 0.14, 0.0], [0.19, 0.20, 0.27]);
    for z in [-0.12, 0.12] {
        s.paint(BRASS).block([0.235, 0.34, z], [0.016, 0.15, 0.016]).block([0.065, 0.34, z], [0.016, 0.15, 0.016]);
    }
    s.paint(COPPER_ROOF).of(SEAM).taper([0.15, 0.49, 0.0], [0.24, 0.035, 0.32], 0.85);
    if !s.far() {
        for z in [-0.09, 0.09] {
            tractor::lamp(s, [0.44, 0.15, z], 0.026, LAMP);
        }
        // The driver.
        s.paint(LEATHER).taper([0.14, 0.34, 0.0], [0.07, 0.075, 0.10], 0.8).paint([0.78, 0.60, 0.46, 0.0]).ball([0.14, 0.438, 0.0], [0.026, 0.030, 0.026], 7).paint(DARK_WOOD).dome([0.14, 0.448, 0.0], [0.034, 0.026, 0.034], 7);
    }
    // The barrel with hoops, and the funnel behind it.
    s.paint(GREEN).of(PLATE).tube([0.02, 0.285, 0.0], [-0.34, 0.285, 0.0], 0.150, 0.158, 14);
    s.paint(BRASS).of(BRUSHED);
    for x in [0.01, -0.16, -0.33] {
        s.tube([x + 0.010, 0.285, 0.0], [x - 0.010, 0.285, 0.0], 0.163, 0.163, 14);
    }
    s.paint(IRON).of(PLATE).taper([-0.43, 0.13, 0.0], [0.14, 0.20, 0.25], 1.25);
    s.within(mul(&moved([-0.425, 0.325, 0.0]), &turned(0, t * if grip > 0.0 { 5.0 } else { 0.0 })), |s| {
        for k in 0..6 {
            s.within(mul(&moved([k as f32 * 0.018 - 0.045, 0.0, 0.0]), &turned(0, k as f32 * 1.05)), |s| { s.paint(STEEL).block([0.0, 0.0, 0.035], [0.014, 0.03, 0.07]); });
        }
    });
    if load > LOAD / 4 {
        let k = (load as f32 / LOAD as f32).min(1.0);
        s.paint(RUBBISH).of(CLOTH).ball([-0.45, 0.33, 0.05], [0.055 * (0.6 + 0.4 * k), 0.05 * k, 0.05], 6).paint(PEEL).ball([-0.42, 0.33, -0.05], [0.05, 0.045 * k, 0.05], 6);
    }
    // The arm swings a barrel up from the kerb and turns it over.
    let a = 2.5 * grip;
    let hinge = [-0.43, 0.30, 0.15];
    let hand = [hinge[0], hinge[1] - 0.17 * cos(a), hinge[2] + 0.02 + 0.17 * sin(a)];
    s.paint(COPPER).tube([-0.28, 0.16, 0.13], hinge, 0.016, 0.016, 5).paint(IRON).tube(hinge, hand, 0.014, 0.014, 5).paint(BRASS).ball(hand, [0.020; 3], 6);
    if grip > 0.02 {
        s.within(mul(&moved(hand), &turned(0, -a)), |s| {
            s.paint(GREEN).of(PLATE).tube([0.0, -0.08, 0.06], [0.0, 0.07, 0.06], 0.050, 0.060, 8).paint(BRASS).ring([0.0, 0.05, 0.06], 0.060, 0.006, 8);
        });
    }
}
