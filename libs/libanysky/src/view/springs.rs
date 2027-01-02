//! Water from below: the beam pump over its well, the dowser with a forked rod
//! on the way across an area, and the bed of a stream that ran dry.

use super::buildings::{door, gauge, hall, lantern, plinth, windows};
use super::models::Looker;
use super::motion::{Deed, Pose, PACE};
use super::scene::upon;
use super::shape::*;
use super::skin::*;
use super::sprites::Sprites;
use super::{actors, skin};
use crate::math::*;
use crate::rules::springs::{corner_of, AREA};
use crate::rules::World;

/// Where the beam turns, half its length, and the crank that is driven by it.
const PIVOT: [f32; 2] = [0.0, 1.78];
const ARM: f32 = 0.86;
const CRANK: [f32; 2] = [0.86, 0.68];
const THROW: f32 = 0.21;
const ROD: f32 = 1.10;
/// The rod into the well hangs here on the beam.
const WELL: f32 = 0.42;
/// How fast the crank goes round.
const SPEED: f32 = 2.2;

pub(super) fn model(s: &mut Shape) {
    plinth(s, 3.0, 3.0);
    // Brick house for the cylinder, open to the beam.
    hall(s, [-0.86, 0.1, -0.52], [1.05, 1.15, 1.50], BRICK, IRON);
    s.paint(COPPER_ROOF).of(SEAM).gable([-0.86, 1.25, -0.72], [1.20, 0.42, 1.18]);
    windows(s, 3, [-1.385, 0.42, -0.52], 2, 0.62, [0.26, 0.46]);
    windows(s, 2, [-0.86, 0.42, -1.27], 2, 0.46, [0.24, 0.46]);
    door(s, 0, [-1.12, 0.1, 0.23]);
    gauge(s, 0, [-0.66, 0.78, 0.23], 0.11);
    // The cylinder stands before it, clad in wood with hoops of brass.
    s.paint(STONE).of(ASHLAR).block([-ARM, 0.1, 0.52], [0.58, 0.16, 0.56]);
    s.paint(DARK_WOOD).of(PLANKS).post([-ARM, 0.26, 0.52], 0.58, 0.20, 18);
    s.paint(BRASS).of(PLAIN);
    for y in [0.28, 0.46, 0.64, 0.82] {
        s.ring([-ARM, y, 0.52], 0.205, 0.018, 20);
    }
    s.post([-ARM, 0.84, 0.52], 0.05, 0.235, 18).post([-ARM, 0.89, 0.52], 0.06, 0.07, 10);
    s.rivets([-ARM, 0.865, 0.52], 0.235, 0.022, 10);
    s.paint(COPPER).tube([-1.28, 0.22, 0.52], [-1.28, 0.74, 0.52], 0.055, 0.055, 10).tube([-1.28, 0.74, 0.52], [-1.02, 0.74, 0.52], 0.055, 0.055, 10).ball([-1.28, 0.74, 0.52], [0.07; 3], 10);
    // Four columns and an entablature carry the beam.
    s.paint(STONE).of(ASHLAR).block([0.0, 0.1, 0.52], [0.62, 0.20, 0.98]);
    s.paint(VERDIGRIS).of(PATINA);
    for z in [0.18, 0.86] {
        for x in [-0.20, 0.20] {
            s.lathe([x, 0.30, z], &[[0.0, 0.085], [0.05, 0.085], [0.07, 0.060], [1.12, 0.046], [1.16, 0.075], [1.22, 0.085], [1.22, 0.0]], 12, true);
        }
        s.block([0.0, 1.52, z], [0.60, 0.10, 0.13]);
        s.paint(BRASS).of(BRUSHED).taper([0.0, 1.62, z], [0.26, 0.17, 0.11], 0.6).paint(VERDIGRIS).of(PATINA);
    }
    // The well, a ring of stone with water in it.
    s.paint(STONE).of(ASHLAR).ring([WELL, 0.16, 0.52], 0.20, 0.07, 18);
    s.paint([0.035, 0.150, 0.165, 0.52]).of(PLAIN).post([WELL, 0.10, 0.52], 0.07, 0.17, 16);
    // Trough from the well to the side of the stream.
    for z in [-0.11, 0.11] {
        s.paint(STONE).of(ASHLAR).block([1.0, 0.1, -0.60 + z], [0.96, 0.15, 0.07]);
    }
    s.paint([0.035, 0.150, 0.165, 0.52]).of(PLAIN).block([1.0, 0.1, -0.60], [0.96, 0.09, 0.16]);
    s.paint(COPPER).tube([WELL, 0.20, 0.30], [WELL, 0.34, -0.10], 0.06, 0.06, 10).tube([WELL, 0.34, -0.10], [0.56, 0.26, -0.58], 0.06, 0.06, 10);
    // Bearings of the crankshaft.
    s.paint(STONE).of(ASHLAR);
    for z in [0.28, 1.12] {
        s.block([CRANK[0], 0.1, z], [0.26, 0.46, 0.14]);
        s.paint(BRASS).of(BRUSHED).block([CRANK[0], 0.56, z], [0.20, 0.20, 0.12]).paint(STONE).of(ASHLAR);
    }
    lantern(s, [1.32, 0.1, -1.28]);
    lantern(s, [-1.32, 0.1, 1.30]);
}

/// How far the beam leans for this angle of the crank. Arm, rod and crank have
/// lengths that never change.
fn lean_of(angle: f32) -> f32 {
    let pin = [CRANK[0] + THROW * cos(angle) - PIVOT[0], CRANK[1] + THROW * sin(angle) - PIVOT[1]];
    let far = sqrt(pin[0] * pin[0] + pin[1] * pin[1]);
    let open = (ARM * ARM + far * far - ROD * ROD) / (2.0 * ARM * far);
    atan2(pin[1], pin[0]) + atan2(sqrt((1.0 - open * open).max(0.0)), open)
}

pub(super) fn moving(s: &mut Shape, t: f32, light: f32) {
    let angle = t * SPEED;
    let lean = lean_of(angle);
    let on = |far: f32| [PIVOT[0] + far * cos(lean), PIVOT[1] + far * sin(lean)];
    let z = 0.52;
    s.paint(IRON).tube([PIVOT[0], PIVOT[1], 0.10], [PIVOT[0], PIVOT[1], 0.94], 0.035, 0.035, 10);
    s.within(mul(&moved([PIVOT[0], PIVOT[1], z]), &turned(2, lean)), |s| {
        // Deep in the middle, slender at the ends.
        s.paint(IRON).of(PLATE);
        for side in [0.0, PI] {
            s.within(turned(1, side), |s| {
                s.quad([[0.0, -0.13, 0.055], [ARM, -0.045, 0.045], [ARM, 0.045, 0.045], [0.0, 0.13, 0.055]]);
                s.quad([[ARM, -0.045, -0.045], [0.0, -0.13, -0.055], [0.0, 0.13, -0.055], [ARM, 0.045, -0.045]]);
                s.quad([[0.0, 0.13, 0.055], [ARM, 0.045, 0.045], [ARM, 0.045, -0.045], [0.0, 0.13, -0.055]]);
                s.quad([[0.0, -0.13, -0.055], [ARM, -0.045, -0.045], [ARM, -0.045, 0.045], [0.0, -0.13, 0.055]]);
            });
        }
        s.paint(BRASS).of(BRUSHED);
        for x in [-ARM, -0.0, WELL, ARM] {
            s.tube([x, 0.0, -0.09], [x, 0.0, 0.09], 0.062, 0.062, 12);
        }
    });
    // The piston goes straight, a link makes up for the bow of the beam.
    let end = on(-ARM);
    let head = end[1] - 0.24;
    s.paint(STEEL).of(BRUSHED).tube([-ARM, 0.80, z], [-ARM, head, z], 0.026, 0.026, 8);
    s.paint(BRASS).tube([-ARM, head, z - 0.07], [-ARM, head, z + 0.07], 0.035, 0.035, 8);
    for side in [-0.06, 0.06] {
        s.tube([-ARM, head, z + side], [end[0], end[1], z + side], 0.016, 0.016, 6);
    }
    // So does the rod into the well.
    let hang = on(WELL);
    s.paint(STEEL).tube([WELL, 0.14, z], [WELL, hang[1] - 0.20, z], 0.022, 0.022, 8).tube([WELL, hang[1] - 0.20, z], [hang[0], hang[1], z], 0.022, 0.022, 8);
    // Connecting rod, crank and flywheel.
    let end = on(ARM);
    let pin = [CRANK[0] + THROW * cos(angle), CRANK[1] + THROW * sin(angle)];
    s.paint(STEEL).tube([end[0], end[1], z], [pin[0], pin[1], z], 0.030, 0.036, 8);
    s.paint(BRASS).tube([pin[0], pin[1], z - 0.06], [pin[0], pin[1], z + 0.10], 0.045, 0.045, 10);
    s.paint(IRON).tube([CRANK[0], CRANK[1], z + 0.08], [pin[0], pin[1], z + 0.08], 0.055, 0.045, 8);
    s.tube([CRANK[0], CRANK[1], 0.22], [CRANK[0], CRANK[1], 0.46], 0.04, 0.04, 10).tube([CRANK[0], CRANK[1], z + 0.05], [CRANK[0], CRANK[1], 1.38], 0.04, 0.04, 10);
    s.within(mul(&moved([CRANK[0], CRANK[1], 1.28]), &turned(2, angle)), |s| { s.paint(IRON).wheel(0.56, 0.09, 6).paint(BRASS).wheel(0.16, 0.13, 6); });
    // A pair of gears takes the valves along.
    s.within(mul(&moved([CRANK[0], CRANK[1], 0.20]), &turned(2, angle)), |s| { s.paint(BRASS).gear(0.16, 0.05, 12); });
    s.within(mul(&moved([CRANK[0] - 0.24, CRANK[1], 0.20]), &turned(2, -angle * 2.0 + 0.26)), |s| { s.paint(BRASS).gear(0.085, 0.05, 6); });
    // Water jumps from the pipe with every lift.
    if light <= 0.0 { return; }
    let lift = (-cos(angle)).max(0.0);
    s.paint([0.55, 0.68, 0.68, 0.3]).of(PLAIN).tube([0.56, 0.26, -0.58], [0.70 + 0.08 * lift, 0.17, -0.60], 0.035 + 0.02 * lift, 0.03, 7);
    for k in 0..3 {
        let run = fract(t * 0.5 + k as f32 / 3.0);
        s.block([0.62 + 0.80 * run, 0.185, -0.60 + 0.03 * sin(k as f32 * 2.0)], [0.10, 0.010, 0.03]);
    }
}

pub(super) const VENTS: &[(V3, bool)] = &[([-1.28, 0.86, 0.52], false)];

/// The dowser on the way across the area, lane by lane.
pub(super) fn dowser(world: &World, by: &Looker, s: &mut Shape, below: &mut Sprites, signs: bool) {
    let Some(walk) = world.springs.walk else { return };
    let k = (world.now.saturating_sub(walk.since) as f32 / (walk.until - walk.since).max(1) as f32).min(1.0);
    let (at, turn, gone) = lane(k);
    let [x, y] = corner_of(walk.area);
    let (x, z) = (x as f32 + at[0], y as f32 + at[1]);
    let at = [x, world.height_at(x, z), z];
    let Some(dot) = by.dot(at, 0.6) else { return };
    s.dot = dot;
    // Who walks over the sky has a plank bridge in mind: nobody is drawn there.
    if world.field(x as i32, z as i32).ground == crate::rules::island::Ground::Sky {
        return;
    }
    let time = world.now as f32 / 1000.0;
    s.within(upon(world, at, turn, 0.2), |s| {
        const WHO: u32 = 11;
        let pose = Pose { deed: Deed::Tinker, step: gone * PACE + 0.001, time: time % 600.0, ..Pose::STILL };
        actors::act(s, 2, WHO, &pose);
        // The rod trembles the whole time, who knows why.
        let nod = 0.012 * sin(time * 9.0);
        s.paint(WOOD).of(skin::PLAIN);
        let knot = [0.190, 0.262 + nod, 0.0];
        for side in [-0.030, 0.026] {
            s.tube([0.098, 0.262, side], knot, 0.006, 0.006, 5);
        }
        s.tube(knot, [0.265, 0.262 + nod * 2.2, 0.0], 0.007, 0.004, 5);
    });
    if !signs {
        below.below(at, turn, [0.3, 0.3], 0.6);
    }
}

/// Place, direction and way after this part of the walk. Four lanes, there and back.
fn lane(k: f32) -> ([f32; 2], f32, f32) {
    let wide = AREA as f32 - 1.0;
    let apart = wide / 3.0;
    let gone = k * (4.0 * wide + 3.0 * apart);
    let n = floor(gone / (wide + apart)).min(3.0);
    let rest = gone - n * (wide + apart);
    let (from, to) = if n as i32 % 2 == 0 { (0.5, 1.0) } else { (0.5 + wide, -1.0) };
    if rest <= wide {
        ([from + to * rest, 0.5 + n * apart], if to > 0.0 { 0.0 } else { PI }, gone)
    } else {
        ([from + to * wide, 0.5 + n * apart + rest - wide], -PI / 2.0, gone)
    }
}

/// Mud with stones and puddles where a stream ran. The origin is the corner of
/// the field, at the height of its banks.
pub(super) fn bed(s: &mut Shape, x: i32, y: i32, deep: f32) {
    let (fx, fz) = (x as f32, y as f32);
    s.paint([0.23, 0.185, 0.135, 0.0]).of(ROUGH).quad([[fx, deep, fz + 1.0], [fx + 1.0, deep, fz + 1.0], [fx + 1.0, deep, fz], [fx, deep, fz]]);
    for k in 0..3u32 {
        let h = hash2(x, y, k + 40);
        let p = [fx + 0.25 + 0.5 * unit(h), deep, fz + 0.25 + 0.5 * unit(hash(h ^ 5))];
        let r = 0.05 + 0.05 * unit(hash(h ^ 9));
        s.paint([0.33, 0.31, 0.28, 0.0]).of(ROUGH).ball(p, [r, r * 0.6, r], 6);
    }
    let h = hash2(x, y, 47);
    if h % 3 > 0 {
        let r = 0.13 + 0.12 * unit(h);
        s.paint([0.035, 0.120, 0.130, 0.52]).of(PLAIN).cap([fx + 0.35 + 0.3 * unit(hash(h)), deep - 0.02, fz + 0.5], [r, 0.03, r * 0.7], 12, 2, 0.0, 1.0);
    }
}
