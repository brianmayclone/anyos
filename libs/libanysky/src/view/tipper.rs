//! The largest dump truck, after the picture `anysky-vorlage-muldenkipper.png`:
//! a wedge of riveted copper whose roof reaches over the cab, wheels taller
//! than a man and a clear bed for the load. And the shed where it is loaded.

use super::buildings::{door, lantern};
use super::dials::{mounted, Dial};
use super::shape::*;
use super::skin::*;
use super::{tractor, vehicles};
use crate::math::*;
use crate::rules::haul::MATERIAL;
use crate::rules::Good;

/// Radius of the wheels and where the axles are.
const R: f32 = 0.37;
const AXLES: [f32; 2] = [0.55, -0.56];
/// The side of the body: pairs of points at its upper and its lower edge.
const SIDE: [([f32; 2], [f32; 2]); 4] = [([0.30, 1.34], [0.13, 0.74]), ([0.08, 1.30], [-0.10, 0.74]), ([-0.06, 1.28], [-0.24, 0.79]), ([-1.12, 1.10], [-1.16, 0.96])];
/// Half the width at both edges.
const TOP: f32 = 0.42;
const LOW: f32 = 0.35;
/// Mouths of the two exhausts between the wheels. The bed stays clear.
const EXHAUST: V3 = [-0.01, 0.66, 0.435];

/// Where it smokes: at both exhausts, and at the valve below the tail.
pub(super) const SMOKES: [V3; 3] = [EXHAUST, [EXHAUST[0], EXHAUST[1], -EXHAUST[2]], [-0.97, 0.52, 0.0]];

/// The body tips over its tail.
fn bed(stop: f32) -> M4 {
    let lift = smooth(0.22, 0.61, stop) * (1.0 - smooth(0.71, 1.0, stop));
    let hinge = [-0.84, 0.80, 0.0];
    mul(&mul(&moved(hinge), &turned(2, lift * 0.80)), &moved(scale(hinge, -1.0)))
}

/// An open wheel: cleats like arrows, a pierced rim, ten spokes and the gears
/// of the hub in front of them.
fn wheel(s: &mut Shape, side: f32, roll: f32, outer: bool) {
    let plain = s.far() || s.thrift < 1.0;
    let (h, rim) = (0.085, R * 0.74);
    s.within(turned(2, -roll / R), |s| {
        s.within(turned(0, PI / 2.0), |s| {
            s.paint(RUBBER).lathe([0.0; 3], &[[-h * 0.9, rim], [-h, R * 0.86], [-h * 0.7, R * 0.96], [h * 0.7, R * 0.96], [h, R * 0.86], [h * 0.9, rim]], if plain { 14 } else { 24 }, true);
        });
        if !plain {
            s.paint(RUBBER);
            for k in 0..18 {
                for edge in [-1.0f32, 1.0] {
                    let a = (k as f32 + if edge > 0.0 { 0.5 } else { 0.0 }) * TAU / 18.0;
                    s.within(mul(&turned(2, a), &mul(&moved([0.0, R * 0.93, edge * h * 0.48]), &turned(1, edge * 0.62))), |s| { s.block([0.0; 3], [0.036, R * 0.075, h * 1.12]); });
                }
            }
        }
        if !outer { return; }
        // Everything one sees lies on the outer side.
        s.paint(COAL).tube([0.0, 0.0, side * h * 0.10], [0.0, 0.0, side * h * 0.25], rim, rim, 16);
        s.within(mul(&moved([0.0, 0.0, side * h * 0.85]), &turned(0, PI / 2.0)), |s| {
            s.paint(BRASS).ring([0.0; 3], rim * 0.96, 0.020, if plain { 14 } else { 24 }).ring([0.0; 3], rim * 0.76, 0.012, if plain { 12 } else { 20 });
        });
        let z = side * h * 0.62;
        for k in 0..if plain { 6 } else { 10 } {
            let a = k as f32 * TAU / if plain { 6.0 } else { 10.0 };
            let p = |r: f32| [cos(a) * r, sin(a) * r, z];
            s.paint(BRASS).tube(p(0.04), p(rim * 0.95), 0.019, 0.013, 5);
            if plain { continue; }
            s.paint(STEEL).ball([cos(a) * rim * 0.96, sin(a) * rim * 0.96, side * (h * 0.85 + 0.018)], [0.011; 3], 4);
            let b = a + PI / 10.0;
            s.paint(IRON).ball([cos(b) * rim * 0.86, sin(b) * rim * 0.86, z], [0.019; 3], 5);
        }
        s.paint(COPPER).tube([0.0, 0.0, side * 0.01], [0.0, 0.0, side * (h + 0.030)], 0.060, 0.045, 10);
        if plain { return; }
        s.within(moved([0.0, 0.0, side * h]), |s| { s.paint(BRASS).gear(0.088, 0.022, 14); });
        for (r, a, teeth) in [(0.052, 0.5f32, 9), (0.040, 2.3, 8)] {
            let far = 0.088 + r * 0.84;
            s.within(mul(&moved([cos(a) * far, sin(a) * far, side * h]), &turned(2, roll / R * 2.0)), |s| { s.paint(COPPER).gear(r, 0.020, teeth); });
        }
    });
}

/// Rails on posts along a line.
fn rail(s: &mut Shape, line: &[V3], h: f32) {
    for w in line.windows(2) {
        for k in [0.5, 1.0] {
            s.paint(if k == 1.0 { BRASS } else { IRON }).tube(add(w[0], [0.0, h * k, 0.0]), add(w[1], [0.0, h * k, 0.0]), 0.008, 0.008, 4);
        }
        let n = (length(sub(w[1], w[0])) / 0.11).max(1.0) as usize;
        for i in 0..=n {
            s.paint(IRON).post(mix3(w[0], w[1], i as f32 / n as f32), h, 0.007, 4);
        }
    }
}

fn chassis(s: &mut Shape, roll: f32) {
    let plain = s.far() || s.thrift < 1.0;
    s.paint(IRON).block([-0.02, 0.44, 0.0], [1.86, 0.16, 0.34]);
    for x in AXLES {
        s.paint(IRON).tube([x, R, -0.33], [x, R, 0.33], 0.055, 0.055, 8);
    }
    // The fire between the axles.
    s.paint(BOILER).of(PLATE).block([-0.01, 0.20, 0.0], [0.33, 0.32, 0.62]);
    for z in [-1.0, 1.0] {
        s.paint(FIRE).block([0.0, 0.24, 0.312 * z], [0.18, 0.13, 0.012]);
        // The exhaust comes out of the fire and ends below the edge of the bed.
        let [x, y, far] = EXHAUST;
        s.paint(COPPER).tube([x, 0.44, 0.27 * z], [x, 0.53, far * z], 0.036, 0.036, 8);
        s.paint(BRASS).post([x, 0.51, far * z], y - 0.51, 0.040, 10);
        if plain { continue; }
        for k in 0..8 {
            let a = TAU * k as f32 / 8.0;
            s.paint(COPPER).tube([x + cos(a) * 0.040, y - 0.01, far * z + sin(a) * 0.040], [x + cos(a) * 0.050, y + 0.035, far * z + sin(a) * 0.050], 0.012, 0.0, 4);
        }
        for i in 0..5 {
            s.paint(IRON).block([i as f32 * 0.038 - 0.076, 0.235, 0.322 * z], [0.012, 0.14, 0.010]);
        }
        s.paint(BRASS).within(mul(&moved([0.06, 0.47, 0.35 * z]), &turned(2, 1.5 * roll)), |s| { s.wheel(0.075, 0.016, 6); });
        for (x, h) in [(-0.14, 0.22), (0.15, 0.30)] {
            s.paint(COPPER).tube([x, 0.46, 0.32 * z], [x, 0.46 + h, 0.32 * z], 0.021, 0.021, 6).ball([x, 0.46, 0.32 * z], [0.031; 3], 6);
        }
    }
}

/// The high front with its radiator, the stairs across it and the gallery.
fn front(s: &mut Shape) {
    let plain = s.far() || s.thrift < 1.0;
    s.paint(COPPER).of(PLATE).block([0.90, 0.30, 0.0], [0.18, 0.50, 0.66]);
    s.paint(COAL).block([0.996, 0.36, 0.0], [0.016, 0.40, 0.34]);
    s.paint(IRON).of(PLATE).block([0.99, 0.16, 0.0], [0.24, 0.11, 0.80]);
    for z in [-1.0, 1.0] {
        tractor::lamp(s, [1.01, 0.68, 0.31 * z], 0.050, LAMP);
        tractor::lamp(s, [1.01, 0.68, 0.205 * z], 0.050, LAMP);
        // Mudguards carry the gallery over the wheels.
        s.paint(COPPER).of(PLATE).block([0.54, 0.765, 0.30 * z], [0.80, 0.035, 0.25]);
    }
    s.paint(IRON).block([0.63, 0.80, 0.0], [0.82, 0.03, 0.85]);
    s.paint(BRASS).block([1.035, 0.79, 0.0], [0.02, 0.05, 0.86]);
    if plain { return; }
    for i in 0..9 {
        s.paint(BRASS).block([1.006, 0.38 + i as f32 * 0.042, 0.0], [0.010, 0.012, 0.33]);
    }
    for z in [-0.28, -0.14, 0.0, 0.14, 0.28] {
        s.paint(STEEL).ball([1.115, 0.215, z], [0.018; 3], 5);
    }
    s.paint(FIRE).block([1.0, 0.30, -0.24], [0.02, 0.07, 0.10]);
    s.within(mul(&moved([1.03, 0.37, 0.25]), &turned(1, PI / 2.0)), |s| { s.paint(BRASS).wheel(0.062, 0.014, 6); });
    // Stairs from the bumper up to the gallery.
    let (foot, head) = ([1.085, 0.27, 0.30], [1.085, 0.82, -0.20]);
    for dx in [-0.05, 0.05] {
        let side = [dx, 0.0, 0.0];
        s.paint(IRON).tube(add(foot, side), add(head, side), 0.011, 0.011, 4);
        s.paint(BRASS).tube(add(foot, [dx, 0.15, 0.0]), add(head, [dx, 0.15, 0.0]), 0.008, 0.008, 4);
    }
    for i in 0..9 {
        let p = mix3(foot, head, (i as f32 + 0.5) / 9.0);
        s.paint(WOOD).block(p, [0.11, 0.012, 0.055]);
        if i % 3 == 0 { s.paint(IRON).post([p[0] + 0.05, p[1], p[2]], 0.15, 0.006, 4); }
    }
    rail(s, &[[0.24, 0.83, 0.415], [1.03, 0.83, 0.415], [1.03, 0.83, -0.14]], 0.15);
    rail(s, &[[1.03, 0.83, -0.26], [1.03, 0.83, -0.415], [0.24, 0.83, -0.415]], 0.15);
    for z in [-1.0, 1.0] {
        // Lanterns at the corners, glowing tubes beside the body.
        s.paint(IRON).post([1.03, 0.98, 0.415 * z], 0.05, 0.010, 5).paint(LAMP).ball([1.03, 1.055, 0.415 * z], [0.026, 0.036, 0.026], 6).paint(BRASS).dome([1.03, 1.08, 0.415 * z], [0.032, 0.026, 0.032], 6);
        for x in [0.27, 0.35] {
            s.paint(BRASS).post([x, 0.83, 0.34 * z], 0.03, 0.033, 8).paint(FIRE).post([x, 0.86, 0.34 * z], 0.11, 0.022, 7).dome([x, 0.97, 0.34 * z], [0.022, 0.022, 0.022], 6);
        }
        s.paint(COPPER).tube([0.98, 0.58, 0.36 * z], [0.98, 0.34, 0.36 * z], 0.020, 0.020, 6).tube([0.98, 0.34, 0.36 * z], [0.84, 0.30, 0.36 * z], 0.020, 0.020, 6);
    }
}

fn cab(s: &mut Shape) {
    let (x, z, y) = (0.60, 0.11, 0.83);
    s.paint(BRASS).block([x, y, z], [0.34, 0.11, 0.40]);
    s.paint(COPPER).of(PLATE).block([x, y + 0.11, z], [0.31, 0.17, 0.37]);
    s.paint(BRASS).block([x, y + 0.28, z], [0.36, 0.025, 0.42]);
    s.paint(COPPER).dome([x, y + 0.30, z], [0.18, 0.10, 0.21], 12);
    s.paint(BRASS).post([x, y + 0.39, z], 0.03, 0.05, 8);
    // Arched windows on all sides.
    for (i, k) in [-0.115, 0.0, 0.115].into_iter().enumerate() {
        s.paint(WINDOW).block([x + 0.157, y + 0.12, z + k], [0.008, 0.095, 0.075]).ball([x + 0.157, y + 0.215, z + k], [0.006, 0.036, 0.0375], 8);
        if i == 1 { continue; }
        for side in [-1.0, 1.0] {
            s.paint(WINDOW).block([x + k * 0.72, y + 0.12, z + side * 0.187], [0.085, 0.095, 0.008]).ball([x + k * 0.72, y + 0.215, z + side * 0.187], [0.0425, 0.036, 0.006], 8);
        }
    }
    if s.far() || s.thrift < 1.0 { return; }
    for k in [-0.0575, 0.0575, 0.172, -0.172] {
        s.paint(BRASS).post([x + 0.165, y + 0.11, z + k], 0.17, 0.009, 5);
    }
    // The wall of instruments beside it.
    s.paint(BOILER).of(PLATE).block([0.50, y, -0.24], [0.10, 0.32, 0.26]);
    for (dy, dz, r) in [(0.24, -0.05, 0.050), (0.24, 0.06, 0.036), (0.13, 0.05, 0.042), (0.13, -0.06, 0.030), (0.05, 0.0, 0.026)] {
        let at = [0.55, y + dy, -0.24 + dz];
        s.paint(BRASS).tube(at, add(at, [0.018, 0.0, 0.0]), r, r, 10).paint(LAMP).tube(add(at, [0.016, 0.0, 0.0]), add(at, [0.021, 0.0, 0.0]), r * 0.78, r * 0.78, 10);
    }
}

/// The copper wedge with its roof over the cab.
fn body(s: &mut Shape, load: [u8; 3], stop: f32) {
    let plain = s.far() || s.thrift < 1.0;
    let at = |p: [f32; 2], z: f32| [p[0], p[1], z];
    for z in [-1.0f32, 1.0] {
        for w in SIDE.windows(2) {
            let ((t0, b0), (t1, b1)) = (w[0], w[1]);
            let out = [at(b1, z * LOW), at(b0, z * LOW), at(t0, z * TOP), at(t1, z * TOP)];
            let inner = out.map(|p| [p[0], p[1] + if p[1] > 1.0 { 0.0 } else { 0.04 }, p[2] - z * 0.035]);
            let turn = |q: [V3; 4], flip: bool| if flip { [q[3], q[2], q[1], q[0]] } else { q };
            s.paint(COPPER).of(PLATE).quad(turn(out, z < 0.0));
            s.paint(BOILER).of(PLATE).quad(turn(inner, z > 0.0));
            s.paint(BRASS).tube(at(t0, z * (TOP - 0.01)), at(t1, z * (TOP - 0.01)), 0.021, 0.021, 6);
            s.paint(IRON).tube(at(b0, z * LOW), at(b1, z * LOW), 0.017, 0.017, 5);
        }
        // Black lattice ribs, glowing windows between them.
        let rib = |k: f32| {
            let (a, b) = (SIDE[1], SIDE[3]);
            let m = |p: [f32; 2], q: [f32; 2]| [mix(p[0], q[0], k), mix(p[1], q[1], k)];
            (m(a.0, b.0), m(a.1, b.1))
        };
        for i in 0..5 {
            let (t, b) = rib(i as f32 * 0.235);
            let b = [b[0], b[1].max(0.80)];
            for dx in if plain { &[0.0][..] } else { &[-0.022, 0.022][..] } {
                s.paint(COAL).tube([t[0] + dx, t[1], z * (TOP + 0.012)], [b[0] + dx, b[1], z * (LOW + 0.022)], 0.013, 0.013, 4);
            }
            if plain { continue; }
            for j in 0..5 {
                let (p, q) = (j as f32 / 5.0, (j + 1) as f32 / 5.0);
                let on = |k: f32, dx: f32| [mix(t[0], b[0], k) + dx, mix(t[1], b[1], k), z * (mix(TOP, LOW, k) + 0.016)];
                s.paint(COAL).tube(on(p, -0.022), on(q, 0.022), 0.005, 0.005, 3).tube(on(p, 0.022), on(q, -0.022), 0.005, 0.005, 3);
            }
        }
        for i in 0..4 {
            let (t, b) = rib(i as f32 * 0.235 + 0.118);
            let on = |k: f32, out: f32| [mix(t[0], b[0], k), mix(t[1], b[1], k), z * (mix(TOP, LOW, k) + out)];
            let c = on(0.34, 0.006);
            s.paint(IRON).block([c[0], c[1] - 0.045, c[2]], [0.115, 0.082, 0.016]);
            s.paint(LAMP).block([c[0], c[1] - 0.033, c[2] + z * 0.008], [0.086, 0.058, 0.012]);
            if plain { continue; }
            for dx in [-0.022, 0.0, 0.022] {
                s.paint(IRON).block([c[0] + dx, c[1] - 0.036, c[2] + z * 0.014], [0.006, 0.064, 0.010]);
            }
            for k in [0.08, 0.62, 0.9] {
                s.paint(STEEL).ball(on(k, 0.006), [0.010; 3], 4);
            }
        }
    }
    // Front wall and floor; the tail is open.
    let ((t0, b0), last) = (SIDE[0], SIDE[3]);
    s.paint(COPPER).of(PLATE).quad([at(b0, LOW), at(b0, -LOW), at(t0, -TOP), at(t0, TOP)]);
    s.paint(BOILER).quad([[b0[0] - 0.03, b0[1], -LOW], [b0[0] - 0.03, b0[1], LOW], [t0[0] - 0.03, t0[1], TOP], [t0[0] - 0.03, t0[1], -TOP]]);
    for w in SIDE.windows(2) {
        let (a, b) = (w[0].1, w[1].1);
        s.paint(IRON).quad([at(a, -LOW), at(a, LOW), at(b, LOW), at(b, -LOW)]);
        let up = |p: [f32; 2], z: f32| [p[0], p[1] + 0.03, z];
        s.paint(BOILER).quad([up(b, -LOW), up(b, LOW), up(a, LOW), up(a, -LOW)]);
    }
    s.paint(IRON).tube(at(last.1, -LOW), at(last.1, LOW), 0.026, 0.026, 6);

    // The roof: wide, with cut corners and a deep edge.
    let rim = [[0.26, 1.33, TOP], [0.94, 1.43, TOP], [1.14, 1.42, 0.25], [1.14, 1.42, -0.25], [0.94, 1.43, -TOP], [0.26, 1.33, -TOP]];
    let down = |p: V3| [p[0], p[1] - 0.075, p[2]];
    s.paint(COPPER).of(PLATE).quad([rim[0], rim[1], rim[4], rim[5]]).quad([rim[1], rim[2], rim[3], rim[4]]);
    s.paint(BOILER).of(PLATE).quad([rim[5], rim[4], rim[1], rim[0]].map(down)).quad([rim[4], rim[3], rim[2], rim[1]].map(down));
    for w in rim.windows(2) {
        s.paint(BRASS).of(PLATE).quad([down(w[0]), down(w[1]), w[1], w[0]]);
        if plain { continue; }
        let n = (length(sub(w[1], w[0])) / 0.07) as usize;
        for i in 0..n {
            let p = mix3(w[0], w[1], (i as f32 + 0.5) / n as f32);
            s.paint(STEEL).ball([p[0], p[1] - 0.038, p[2]], [0.009; 3], 4);
        }
    }
    for z in [-1.0, 1.0] {
        // Curved braces under the roof.
        let arc = [[0.20, 1.02, 0.38 * z], [0.29, 1.18, 0.38 * z], [0.44, 1.28, 0.37 * z], [0.66, 1.315, 0.36 * z]];
        for w in arc.windows(2) {
            s.paint(IRON).tube(w[0], w[1], 0.020, 0.018, 5);
        }
    }
    if !plain {
        for x in [0.42, 0.60, 0.78, 0.96] {
            s.paint(IRON).block([x, 1.335 + (x - 0.42) * 0.08 - 0.075, 0.0], [0.026, 0.035, 0.76]);
        }
    }
    cargo(s, load, stop);
}

/// A heap of each good, one behind the other. It slides out over the tail.
fn cargo(s: &mut Shape, load: [u8; 3], stop: f32) {
    let all: u16 = load.iter().copied().map(u16::from).sum();
    if all == 0 || stop >= 0.78 { return; }
    let slide = smooth(0.42, 0.78, stop);
    let full = 0.45 + 0.55 * (f32::from(all) / 45.0).min(1.0);
    let mut from = 0.10;
    for (good, count) in MATERIAL.into_iter().zip(load) {
        if count == 0 { continue; }
        let long = 1.02 * f32::from(count) / f32::from(all);
        let x = from - long / 2.0 - slide * 0.9;
        from -= long;
        let edge = 1.28 + (from + long / 2.0) * 0.16;
        let y = edge - 0.17 - 0.16 * (1.0 - full) - slide * 0.22;
        s.paint(vehicles::good_paint(good)).of(ROUGH).dome([x, y, 0.0], [long * 0.62, 0.27 * full, 0.355], 12);
        let (size, skin) = match good { Good::Stone => (0.095, ASHLAR), Good::Spoil => (0.075, ROCK), _ => continue };
        for i in 0..if s.far() { 3 } else { 10 } {
            let (a, b) = (unit(hash(i * 3 + 1)) - 0.5, unit(hash(i * 3 + 2)) - 0.5);
            let p = [x + a * long * 0.9, y + 0.25 * full * (1.0 - 1.6 * (a * a + b * b)), b * 0.54];
            let k = size * (0.75 + 0.5 * unit(hash(i * 3)));
            if skin == ASHLAR {
                s.within(mul(&moved(p), &mul(&turned(1, a * 5.0), &turned(2, b * 0.7))), |s| { s.paint(STONE).of(skin).block([0.0, -k * 0.5, 0.0], [k * 1.4, k, k]); });
            } else {
                s.paint(STONE).of(skin).ball(p, [k, k * 0.8, k * 0.9], 5);
            }
        }
    }
}

pub(super) fn truck(s: &mut Shape, roll: f32, load: [u8; 3], stop: f32) {
    for (i, x) in AXLES.into_iter().enumerate() {
        for side in [-1.0, 1.0] {
            s.within(moved([x, R, side * 0.335]), |s| wheel(s, side, roll, true));
            if i == 1 {
                s.within(moved([x, R, side * 0.155]), |s| wheel(s, side, roll, false));
            }
        }
    }
    chassis(s, roll);
    front(s);
    cab(s);
    let bed = bed(stop);
    for z in [-0.12, 0.12] {
        let a = [0.20, 0.55, z];
        let b = point(&bed, [0.06, 0.76, z]);
        s.paint(BOILER).tube(a, mix3(a, b, 0.6), 0.05, 0.05, 8).paint(STEEL).tube(mix3(a, b, 0.5), b, 0.030, 0.030, 6);
    }
    s.within(bed, |s| body(s, load, stop));
}

/// Where the truck stands below the hoppers, and how large it is there.
pub(super) const BAY: V3 = [0.10, 0.115, 0.42];
pub(super) const SIZE: f32 = 0.88;

/// Three hoppers on an iron frame behind the bay of the truck, and beside
/// them the office with the weighbridge.
pub(super) fn shed(s: &mut Shape) {
    s.paint(STONE).of(COBBLE).block([0.0, 0.08, 0.0], [2.85, 0.03, 1.85]);
    for z in [0.13, 0.71] {
        s.paint(IRON).block([BAY[0], 0.10, z], [2.30, 0.02, 0.07]);
    }
    for x in [-1.30, -0.52, 0.26, 1.04] {
        for z in [-0.82, -0.20] {
            s.paint(IRON).block([x, 0.1, z], [0.07, 1.12, 0.07]);
            s.paint(BRASS).block([x, 0.1, z], [0.11, 0.05, 0.11]);
        }
        s.paint(IRON).tube([x, 0.18, -0.82], [x, 1.10, -0.20], 0.018, 0.018, 5);
    }
    for z in [-0.82, -0.20] {
        s.paint(IRON).block([-0.13, 1.16, z], [2.45, 0.08, 0.08]);
    }
    for (x, good) in [-0.91, -0.13, 0.65].into_iter().zip(MATERIAL) {
        s.paint(BOILER).of(PLATE).taper([x, 0.86, -0.51], [0.34, 0.62, 0.30], 2.05);
        s.paint(BRASS);
        for (dx, dz, w, d) in [(0.0, -0.31, 0.74, 0.04), (0.0, 0.31, 0.74, 0.04), (-0.35, 0.0, 0.04, 0.64), (0.35, 0.0, 0.04, 0.64)] {
            s.block([x + dx, 1.46, -0.51 + dz], [w, 0.045, d]);
        }
        s.paint(vehicles::good_paint(good)).of(ROUGH).dome([x, 1.45, -0.51], [0.32, 0.17, 0.28], 12);
        // The chute swings out over the truck.
        s.paint(COPPER).of(PLATE).tube([x, 0.92, -0.45], [x, 1.02, -0.20], 0.11, 0.10, 8);
        mounted(s, Dial::Load, 0, [x + 0.20, 1.30, -0.165], 0.06);
    }
    s.paint(BRICK).of(BRICKS).block([1.25, 0.1, -0.62], [0.34, 0.80, 0.56]);
    s.paint(COPPER_ROOF).taper([1.25, 0.90, -0.62], [0.44, 0.24, 0.66], 0.35);
    door(s, 0, [1.25, 0.1, -0.33]);
    lantern(s, [1.34, 0.1, 0.84]);
    lantern(s, [-1.34, 0.1, 0.84]);
}
