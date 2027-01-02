//! Brass collars hold a tapered iron lattice together. A red beacon above the
//! insulators and luminous warning balls along long spans stand out at night.

use crate::math::*;
pub(crate) use crate::rules::energy::wire_height;
use crate::rules::energy::{HIGHEST, SAG};
use crate::rules::island::{HIGH, LEGACY, MEDIUM, STATION};
use crate::rules::World;
use crate::view::dials::Dial;
use crate::view::shape::*;

/// With the beacon above the wires.
pub const MAST_HEIGHT: f32 = HIGHEST + 0.5;

const RED: Paint = [1.0, 0.055, 0.018, 1.98];

pub(super) fn field(s: &mut Shape, world: &World, x: i32, y: i32) {
    let at = [x as f32 + 0.5, 0.0, y as f32 + 0.5];
    s.within(moved(at), |s| {
        let flags = world.field(x, y).above;
        if flags & STATION != 0 {
            station(s, flags);
        } else {
            tower(s, flags);
        }
    });
}

/// The wires of a mast, from its own ground to that of the others.
pub(super) fn spans(s: &mut Shape, world: &World, x: i32, y: i32) {
    let low = world.plane(x, y)[0];
    s.within(moved([x as f32 + 0.5, low, y as f32 + 0.5]), |s| {
        for [a, b] in world.spans(x, y) {
            // Only one end owns the mesh, even across tile boundaries.
            if [a, b] > [x, y] {
                wires(s, [(a - x) as f32, world.plane(a, b)[0] - low, (b - y) as f32], wire_height(world.field(x, y).above));
            }
        }
    });
}

pub(crate) fn tower(s: &mut Shape, flags: u8) {
    let h = wire_height(flags);
    if flags & (HIGH | LEGACY) != 0 {
        lattice(s, h - 0.54);
    } else {
        let medium = flags & MEDIUM != 0;
        let y = h - 0.56;
        s.paint(STONE).taper([0.0; 3], [0.68, 0.18, 0.58], 0.85);
        if medium {
            // Double iron legs and a flared fork above the copper bands.
            for x in [-0.23, 0.23] {
                s.paint(VERDIGRIS).tube([x, 0.18, 0.0], [x * 0.46, y, 0.0], 0.096, 0.065, 6);
                s.paint(BRASS).tube([x, y - 0.8, 0.0], [-x * 1.8, y, 0.0], 0.045, 0.035, 5);
            }
            for h in [0.26, 1.1, 1.94] {
                s.paint(COPPER).block([0.0, h, 0.0], [0.69 - h * 0.10, 0.1, 0.21]);
            }
        } else {
            s.paint(DARK_WOOD).tube([0.0, 0.18, 0.0], [0.0, y, 0.0], 0.15, 0.095, 8);
            for h in [0.18, 0.45, y - 0.51] {
                s.paint(BRASS).post([0.0, h, 0.0], 0.09, 0.155 - h * 0.02, 8);
            }
        }
        let reach = if medium { 0.56 } else { 0.4 };
        s.paint(if medium { BRASS } else { WOOD }).block([0.0, y, 0.0], [2.0 * reach, 0.11, 0.16]);
        for x in [-reach + 0.09, reach - 0.09] {
            s.paint(COPPER).tube([0.0, y - 0.49, 0.0], [x, y, 0.0], 0.035, 0.035, 5);
            bushing(s, x, y + 0.11, if medium { 4 } else { 2 });
        }
    }
    s.paint(COPPER).post([0.0, h - 0.5, 0.0], 0.72, 0.067, 8);
    for level in [h - 0.35, h] {
        s.paint(PLASTER).post([0.0, level - 0.08, 0.0], 0.15, 0.1, 6);
        s.paint(BRASS).post([0.0, level, 0.0], 0.045, 0.18, 8);
    }
    s.paint(VERDIGRIS).post([0.0, h + 0.15, 0.0], 0.08, 0.15, 8);
    s.paint(RED).ball([0.0, h + 0.33, 0.0], [0.115, 0.14, 0.115], 6);
    s.paint(BRASS).dome([0.0, h + 0.43, 0.0], [0.13, 0.06, 0.13], 8);
}

fn bushing(s: &mut Shape, x: f32, y: f32, discs: usize) {
    let height = discs as f32 * 0.086;
    s.paint(PLASTER).post([x, y, 0.0], height, 0.055, 6);
    for i in 0..discs {
        let at = [x, y + i as f32 * 0.086, 0.0];
        s.paint(BLUE_GLASS).post(at, 0.047, 0.109, 8);
    }
    s.paint(BRASS).ball([x, y + height, 0.0], [0.077; 3], 6);
}

/// Four legs that lean towards each other, up to `top`.
fn lattice(s: &mut Shape, top: f32) {
    const FOOT: f32 = 0.16;
    const PARTS: usize = 4;
    let (tall, lean) = ((top - FOOT) / PARTS as f32, 0.07);
    s.paint(STONE).taper([0.0; 3], [0.88, 0.16, 0.88], 0.9);
    s.paint(COPPER).post([0.0, FOOT, 0.0], top + 0.08 - FOOT, 0.07, 6);
    for k in 0..PARTS {
        let (h, r) = (FOOT + k as f32 * tall, 0.38 - k as f32 * lean);
        s.paint(BRASS)
            .block([0.0, h, 0.0], [2.0 * r + 0.08, 0.06, 2.0 * r + 0.08]);
        for a in [-1.0, 1.0] {
            for b in [-1.0, 1.0] {
                let foot = [a * r, h, b * r];
                let head = [a * (r - lean), h + tall, b * (r - lean)];
                s.paint(IRON).tube(foot, head, 0.047, 0.035, 4);
                if !s.far() {
                    s.paint(VERDIGRIS)
                        .tube(foot, [-head[0], head[1], head[2]], 0.021, 0.021, 4);
                    s.tube(foot, [head[0], head[1], -head[2]], 0.021, 0.021, 4);
                }
            }
        }
    }
    s.paint(BRASS).block([0.0, top, 0.0], [0.36, 0.08, 0.36]);
}

/// Pair of coils in a closed iron core. The high side carries a taller
/// porcelain stack and a second bank of cooling fins.
pub(crate) fn station(s: &mut Shape, flags: u8) {
    let high = flags & HIGH != 0;
    let cap = if high { 1.19 } else { 0.77 };
    s.paint(STONE).taper([0.0; 3], [0.97, 0.15, 0.97], 0.93);
    s.paint(IRON).block([0.0, 0.15, 0.0], [0.88, 0.16, 0.8])
        .block([0.0, cap, 0.0], [0.87, 0.13, 0.38]);
    for x in [-0.229, 0.229] {
        s.paint(COAL).post([x, 0.31, 0.0], cap - 0.31, 0.165, 10);
        let turns = if s.far() { 3 } else if high { 10 } else { 6 };
        let step = (cap - 0.31) / turns as f32;
        for i in 0..turns {
            s.paint(COPPER).post([x, 0.31 + step * i as f32, 0.0], step * 0.82, 0.199, 10);
        }
        for y in [0.31, cap - 0.04] {
            s.paint(BRASS).post([x, y, 0.0], 0.04, 0.215, 10);
        }
        bushing(s, x, cap + 0.13, if high { 5 } else { 2 });
    }
    s.paint(VERDIGRIS).block([0.0, 0.31, 0.21], [0.48, 0.36, 0.18]);
    super::super::dials::mounted(s, Dial::Power, 0, [0.0, 0.50, 0.30], 0.14);
    if high {
        for i in 0..7 {
            s.paint(IRON).block([-0.36 + i as f32 * 0.12, 0.31, -0.29], [0.055, 0.73, 0.21]);
        }
        s.paint(BRASS).block([0.0, 1.04, -0.29], [0.8, 0.06, 0.20]);
    }
    s.paint(BRASS).post([0.0, cap + 0.13, 0.0], 0.08, 0.09, 8);
    s.paint(if high { RED } else { FIRE }).ball([0.0, cap + 0.27, 0.0], [0.085; 3], 8);
}

fn wires(s: &mut Shape, to: V3, wire: f32) {
    let distance = length([to[0], 0.0, to[2]]);
    let steps = if s.far() { 4 } else { 8 };
    let point = |t: f32, height| {
        let mut p = scale(to, t);
        p[1] += height - SAG * distance * t * (1.0 - t);
        p
    };
    for h in [wire, wire - 0.35] {
        let mut prev = point(0.0, h);
        for i in 1..=steps {
            let next = point(i as f32 / steps as f32, h);
            s.paint(COAL).tube(prev, next, 0.024, 0.024, 4);
            prev = next;
        }
    }
    if distance >= 8.0 {
        let count = if distance >= 12.0 { 3 } else { 1 };
        for i in 1..=count {
            let t = i as f32 / (count + 1) as f32;
            let mut axis = to;
            axis[1] += SAG * distance * (2.0 * t - 1.0);
            lantern(s, point(t, wire), normalize(axis), if i == 2 { LAMP } else { FIRE });
        }
    }
}

/// A glass globe clamped to the local slope of the wire. The curved stays
/// run between the two gland nuts, clear of the luminous glass.
fn lantern(s: &mut Shape, center: V3, axis: V3, light: Paint) {
    let along = |d| add(center, scale(axis, d));
    s.paint(light).ball(center, [0.17; 3], 10);
    for end in [-1.0, 1.0] {
        s.paint(COPPER).tube(along(end * 0.135), along(end * 0.20), 0.134, 0.085, 10);
        s.paint(BRASS).tube(along(end * 0.20), along(end * 0.255), 0.082, 0.082, 6);
        s.paint(VERDIGRIS).tube(along(end * 0.255), along(end * 0.29), 0.052, 0.04, 8);
    }
    if s.far() { return; }
    let side = normalize([-axis[2], 0.0, axis[0]]);
    let up = cross(side, axis);
    for rib in 0..6 {
        let angle = TAU * rib as f32 / 6.0;
        let radial = add(scale(up, cos(angle)), scale(side, sin(angle)));
        let waist = add(center, scale(radial, 0.19));
        for end in [-1.0, 1.0] {
            let shoulder = add(along(end * 0.087), scale(radial, 0.17));
            let rim = add(along(end * 0.14), scale(radial, 0.124));
            s.paint(BRASS).tube(waist, shoulder, 0.014, 0.014, 4)
                .tube(shoulder, rim, 0.014, 0.018, 4);
        }
        let next = angle + TAU / 6.0;
        let arc = |a| add(center, add(scale(up, 0.19 * cos(a)), scale(side, 0.19 * sin(a))));
        let mid = arc((angle + next) * 0.5);
        s.paint(COPPER).tube(waist, mid, 0.019, 0.019, 5)
            .tube(mid, arc(next), 0.019, 0.019, 5);
        s.paint(BRASS).ball(waist, [0.026; 3], 5);
    }
}
