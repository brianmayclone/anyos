//! The instruments of the bar above as bodies, to be mounted on machines:
//! old paper for steam and load, a dark face for current, ten steps, a red
//! end and a needle. They look to +z.

use super::shape::*;
use super::skin;
use crate::math::*;
use crate::rules::World;

#[derive(Clone, Copy, PartialEq)]
pub enum Dial {
    Steam,
    Power,
    Load,
}
use Dial::*;

/// From here on the scale is red.
const RED: f32 = 0.8;
const INK: Paint = [0.15, 0.10, 0.07, 0.0];
const AMBER: Paint = [1.0, 0.74, 0.34, 1.30];

/// A place on the face: `v` runs from 0 to 1 over the scale, `r` outwards.
fn at(v: f32, r: f32, z: f32) -> V3 {
    let a = PI * (1.25 - 1.5 * v);
    [cos(a) * r, sin(a) * r, z]
}

/// One on a wall, alone and at rest. Turned by quarters, 0 looks to +z.
pub fn mounted(s: &mut Shape, dial: Dial, side: u8, at: V3, r: f32) {
    s.within(mul(&moved(at), &turned(1, f32::from(side) * PI / 2.0)), |s| {
        face(s, dial, r);
        hand(s, dial, r);
    });
}

/// The needle at rest, or the place for one that moves.
fn hand(s: &mut Shape, dial: Dial, r: f32) {
    let m = s.m;
    match &mut s.dials {
        Some(list) => list.push((m, dial, r)),
        None => needle(s, dial, r, match dial { Steam => 0.62, Power => 0.48, Load => 0.36 }),
    }
}

/// Need against supply, with the red part where the supply ends, as in the bar.
fn share(demand: i32, supply: i32) -> f32 {
    (demand as f32 / supply.max(1) as f32 * RED).clamp(0.0, 1.0)
}

/// What an instrument on this building shows: its own net, or the weight of
/// the isle. A machine without a net shows how fast it runs.
pub fn reading(world: &World, n: u16, dial: Dial) -> f32 {
    if dial == Load {
        let (tons, most) = world.weight();
        return share(tons, most);
    }
    if let Some(net) = world.net_of(n, dial == Power) {
        return share(net.demand, net.supply);
    }
    world.building(n).filter(|b| world.running(b)).map_or(0.0, |b| {
        0.62 * if b.kind.spec().recipe.is_some() { f32::from(b.rate) / 1000.0 } else { 1.0 }
    })
}

/// The same for the instrument of a substation on this field.
pub fn terminal(world: &World, x: i32, y: i32) -> f32 {
    world.grid_at(x, y).map_or(0.0, |net| share(net.demand, net.supply))
}

/// The case, its face and what belongs beside it.
pub fn case(s: &mut Shape, dial: Dial, r: f32) {
    beside(s, dial, r);
    face(s, dial, r);
    hand(s, dial, r);
    // The lamp that says all is well.
    if !s.far() {
        s.paint(BRASS).tube([r * 0.86, r * 0.86, -0.02], [r * 0.86, r * 0.86, 0.035], r * 0.19, r * 0.19, 10);
        s.paint([0.20, 1.0, 0.45, 1.65]).ball([r * 0.86, r * 0.86, 0.04], [r * 0.13; 3], 8);
    }
}

fn face(s: &mut Shape, dial: Dial, r: f32) {
    s.paint(BRASS).tube([0.0, 0.0, -0.03], [0.0, 0.0, 0.045], r, r, 16);
    if dial == Load {
        s.paint([0.36, 0.42, 0.34, 0.6]).of(skin::PATINA).within(moved([0.0, 0.0, 0.025]), |s| { s.gear(r * 1.15, 0.035, 20); });
    }
    let (face, ink) = if dial == Power { ([0.25, 0.135, 0.06, 0.0], AMBER) } else { ([0.88, 0.80, 0.61, 1.06], INK) };
    s.paint(face).of(skin::PLAIN).tube([0.0, 0.0, 0.045], [0.0, 0.0, 0.048], r * 0.82, r * 0.82, 20);
    // The ring that holds the glass.
    s.within(mul(&moved([0.0, 0.0, 0.05]), &turned(0, PI / 2.0)), |s| { s.paint(BRASS).ring([0.0; 3], r * 0.91, r * 0.10, 18); });
    // Large ones are read from afar, small ones only close by.
    if s.pixels(r) < 7.0 {
        return;
    }
    let count = match dial { Steam => 8, Power => 24, Load => 6 };
    for k in 0..count {
        let a = (k as f32 + 0.5) * TAU / count as f32;
        let size = if dial == Power { 0.035 } else { 0.06 } * r;
        s.paint(if dial == Steam { IRON } else { BRASS }).ball([cos(a) * r * 0.92, sin(a) * r * 0.92, 0.05 + r * 0.09], [size; 3], 5);
    }
    // The coloured band, then ten steps, every other one longer.
    const PARTS: usize = 20;
    for k in 0..PARTS {
        let (v, w) = (k as f32 / PARTS as f32, (k + 1) as f32 / PARTS as f32);
        s.paint(if v >= RED - 0.001 { [0.80, 0.14, 0.08, 0.0] } else {
            match dial { Steam => [0.22, 0.46, 0.30, 0.0], Power => [0.62, 0.42, 0.14, 0.0], Load => [0.50, 0.38, 0.20, 0.0] }
        }).of(skin::PLAIN);
        s.quad([at(v, r * 0.66, 0.050), at(w, r * 0.66, 0.050), at(w, r * 0.77, 0.050), at(v, r * 0.77, 0.050)]);
    }
    for k in 0..=10 {
        let (v, long) = (k as f32 / 10.0, k % 2 == 0);
        let (inner, half) = if long { (0.50, 0.030) } else { (0.60, 0.018) };
        let way = at(v, 1.0, 0.0);
        let side = [-way[1] * half * r, way[0] * half * r, 0.0];
        let (p, q) = (at(v, r * inner, 0.052), at(v, r * 0.77, 0.052));
        s.paint(ink).of(skin::PLAIN).quad([add(p, side), sub(p, side), sub(q, side), add(q, side)]);
    }
    // A name plate, a flash or a small gear.
    let low = -r * 0.45;
    match dial {
        Steam => { s.paint(BRASS).block([0.0, low - r * 0.08, 0.050], [r * 0.48, r * 0.17, 0.008]); }
        Power => {
            s.paint([1.0, 0.80, 0.32, 1.7]).of(skin::PLAIN);
            for (x, y) in [(0.03, 0.0), (-0.03, -0.20)] {
                s.quad([[(x - 0.10) * r, low + y * r, 0.051], [(x + 0.02) * r, low + y * r, 0.051], [(x + 0.11) * r, low + (y + 0.22) * r, 0.051], [(x + 0.0) * r, low + (y + 0.22) * r, 0.051]]);
            }
        }
        Load => {
            s.paint(INK).of(skin::PLAIN).tube([0.0, low, 0.048], [0.0, low, 0.050], r * 0.27, r * 0.27, 14);
            s.paint(BRASS).within(moved([0.0, low, 0.054]), |s| { s.gear(r * 0.20, 0.006, 9); });
        }
    }
}

fn beside(s: &mut Shape, dial: Dial, r: f32) {
    match dial {
        Steam => {
            // A pipe brings the steam, a red wheel shuts it.
            s.paint(COPPER).tube([-r, -r * 0.1, 0.0], [-r * 1.42, -r * 0.1, 0.0], r * 0.16, r * 0.16, 8).tube([-r * 1.42, -r * 0.1, 0.0], [-r * 1.42, -r * 0.95, 0.0], r * 0.16, r * 0.16, 8).ball([-r * 1.42, -r * 0.1, 0.0], [r * 0.17; 3], 8);
            s.paint(BRASS).post([-r * 1.42, -r * 0.98, 0.0], r * 0.16, r * 0.23, 10).tube([-r * 1.16, -r * 0.1, 0.0], [-r * 1.04, -r * 0.1, 0.0], r * 0.23, r * 0.23, 10);
            s.tube([r * 0.8, -r * 0.45, 0.0], [r * 1.30, -r * 0.45, 0.0], r * 0.09, r * 0.09, 6);
            s.within(moved([r * 1.38, -r * 0.45, 0.02]), |s| { s.paint([0.66, 0.09, 0.06, 0.3]).wheel(r * 0.28, r * 0.09, 4); });
        }
        Power => {
            for side in [-1.0, 1.0] {
                s.paint(COPPER).post([side * r * 1.24, -r * 0.72, 0.0], r * 1.44, r * 0.07, 6);
                for k in 0..if s.far() { 3 } else { 6 } {
                    let step = if s.far() { 0.48 } else { 0.24 };
                    s.paint(PLASTER).ball([side * r * 1.24, (k as f32 * step - 0.60) * r, 0.0], [r * 0.21, r * 0.11, r * 0.21], 8);
                }
            }
        }
        Load => {
            for side in [-1.0, 1.0] {
                for k in 0..if s.far() { 0 } else { 5 } {
                    let m = mul(&moved([side * r * 1.38, (k as f32 - 2.0) * r * 0.37, 0.0]), &turned(1, k as f32 * PI / 2.0));
                    s.within(mul(&m, &mul(&sized([0.62, 1.0, 1.0]), &turned(0, PI / 2.0))), |s| { s.paint(STEEL).ring([0.0; 3], r * 0.20, r * 0.05, 8); });
                }
            }
        }
    }
}

/// The needle, which shows 0 to 1.
pub fn needle(s: &mut Shape, dial: Dial, r: f32, v: f32) {
    let (tip, back) = (at(v, r * 0.70, 0.060), at(v, -r * 0.18, 0.060));
    let way = at(v, 1.0, 0.0);
    let side = [-way[1] * r * 0.055, way[0] * r * 0.055, 0.0];
    s.paint(if dial == Power { AMBER } else { INK }).of(skin::PLAIN);
    s.tri([sub(back, side), tip, add(back, side)], [[0.0, 0.0, 1.0]; 3]);
    s.paint(BRASS).ball([0.0, 0.0, 0.058], [r * 0.11, r * 0.11, 0.014], 8);
}
