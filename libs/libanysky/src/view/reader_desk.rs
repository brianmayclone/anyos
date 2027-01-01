//! The bench below the newspaper machine and what somebody left on it.

use super::reader_body::*;
use super::reader_room::BENCH;
use super::shape::*;
use super::skin::*;
use crate::math::*;

const OAK: Paint = [0.475, 0.315, 0.195, 0.0];
const PAPER: Paint = [0.80, 0.70, 0.52, 0.0];
/// The cup stands here, and steams.
pub const TEA: V3 = [716.0, 4.0, 196.0];
const GILT: Paint = [0.80, 0.60, 0.30, 0.95];

/// Flat boards, in so many pieces that soft shadows find their corners.
pub fn boards(s: &mut Shape) {
    let [left, right, back, front] = BENCH;
    const ROWS: usize = 6;
    let wide = (front - back) / ROWS as f32;
    for b in 0..ROWS {
        let shade = 0.86 + 0.24 * unit(hash(b as u32 + 77));
        s.paint(OAK.map(|v| v * shade)).of(PLANKS);
        let (z0, z1) = (back + b as f32 * wide + 1.2, back + (b + 1) as f32 * wide - 1.2);
        let shift = unit(hash(b as u32 + 99)) * 7.0;
        let steps = 90;
        for i in 0..steps {
            let x = |i: usize| mix(left, right, i as f32 / steps as f32);
            for j in 0..5 {
                let z = |j: usize| mix(z0, z1, j as f32 / 5.0);
                let (a, c, d, e) = (x(i), x(i + 1), z(j), z(j + 1));
                let k = 1.0 / SIZES[PLANKS as usize];
                for (p, q) in [(a, e), (c, e), (c, d), (a, e), (c, d), (a, d)] {
                    s.corner([p, 0.0, q], [0.0, 1.0, 0.0], [p * k + shift * 90.0, (q + b as f32 * 31.0) * k], [1.0, 0.0, 0.0]);
                }
            }
        }
        s.quad([[left, -6.0, z1], [right, -6.0, z1], [right, 0.0, z1], [left, 0.0, z1]]);
    }
    s.paint(DARK).block([0.0, -14.0, (back + front) * 0.5], [right - left, 8.0, front - back - 2.0]);
    // The front with its drawers.
    s.paint(OAK).of(PLANKS).tube([left, -11.0, front], [right, -11.0, front], 13.0, 13.0, 12);
    s.paint(OAK.map(|v| v * 0.8)).of(PLANKS).block([0.0, -640.0, front - 40.0], [right - left, 616.0, 20.0]);
    for i in 0..7 {
        let x = -1200.0 + i as f32 * 400.0;
        s.paint(OAK.map(|v| v * 0.92)).of(PLANKS);
        casting(s, [x, -150.0, front - 16.0], 372.0, 210.0, 16.0, 5.0);
        s.paint(OLD_BRASS);
        casting(s, [x, -140.0, front - 11.0], 104.0, 52.0, 5.0, 1.5);
        s.cap([x, -150.0, front - 11.0], [40.0, 30.0, 24.0], 14, 5, 0.0, 1.0);
    }
}

/// A sheet of paper that lies a little wavy, turned by `a`.
fn paper(s: &mut Shape, at: V3, [w, d]: [f32; 2], a: f32, paint: Paint) {
    s.within(mul(&moved(at), &turned(1, a)), |s| {
        s.paint(paint).of(CLOTH);
        let high = |x: f32, z: f32| {
            let (u, v) = (x / w, z / d);
            0.8 + 1.2 * sin(u * 5.0 + 1.0) * sin(v * 4.0) + 26.0 * (smooth(0.34, 0.52, u) * smooth(0.30, 0.52, v))
        };
        let n = 10;
        for i in 0..n {
            for j in 0..n {
                let p = |i: usize, j: usize| { let (x, z) = ((i as f32 / n as f32 - 0.5) * w, (j as f32 / n as f32 - 0.5) * d); [x, high(x, z), z] };
                s.quad([p(i, j + 1), p(i + 1, j + 1), p(i + 1, j), p(i, j)]);
            }
        }
        // A drawing of a wheel and some lines.
        s.paint([0.34, 0.25, 0.18, 0.0]);
        for k in 0..3 {
            let r = d * (0.10 + 0.075 * k as f32);
            for i in 0..40 {
                let q = |i: usize, r: f32| { let a = i as f32 * TAU / 40.0; let (x, z) = (-w * 0.16 + cos(a) * r, -d * 0.08 - sin(a) * r); [x, high(x, z) + 0.5, z] };
                s.quad([q(i, r), q(i + 1, r), q(i + 1, r - 1.3), q(i, r - 1.3)]);
            }
        }
        for k in 0..9 {
            let z = -d * 0.36 + k as f32 * d * 0.085;
            let (x0, x1) = (w * 0.20, w * (0.28 + 0.12 * unit(hash(k + 3))));
            for i in 0..4 {
                let x = |i: usize| mix(x0, x1, i as f32 / 4.0);
                let p = |x: f32, z: f32| [x, high(x, z) + 0.5, z];
                s.quad([p(x(i), z + 1.3), p(x(i + 1), z + 1.3), p(x(i + 1), z), p(x(i), z)]);
            }
        }
    });
}

fn cup(s: &mut Shape, at: V3) {
    s.within(moved(at), |s| {
        s.paint(GILT).lathe([0.0; 3], &[[2.0, 0.0], [1.0, 42.0], [3.0, 54.0], [12.0, 84.0], [14.0, 86.0], [13.0, 83.0], [6.0, 54.0], [5.0, 38.0], [5.0, 0.0]], 28, true);
        s.lathe([0.0; 3], &[[5.0, 26.0], [10.0, 24.0], [14.0, 27.0], [28.0, 42.0], [52.0, 53.0], [74.0, 58.0], [76.0, 58.5], [75.0, 56.0], [62.0, 52.5]], 28, true);
        s.paint([0.42, 0.15, 0.045, 0.25]).lathe([0.0; 3], &[[62.0, 53.5], [62.0, 0.0]], 24, false);
        let ear = |i: usize| { let a = mix(-1.9, 1.75, i as f32 / 14.0); [50.0 + 27.0 * cos(a) + 2.0, 42.0 + 24.0 * sin(a), 0.0] };
        s.paint(GILT);
        for i in 0..14 {
            s.tube(ear(i), ear(i + 1), 4.6, 4.6, 8);
        }
    });
}

/// A glass for reading with a turned handle.
fn lens(s: &mut Shape, at: V3, r: f32, a: f32) {
    s.within(mul(&moved(at), &turned(1, a)), |s| {
        s.paint(OLD_BRASS).lathe([0.0; 3], &[[0.0, r], [0.0, r + 7.0], [6.0, r + 8.0], [11.0, r + 6.0], [11.0, r]], 28, true);
        s.paint([0.75, 0.88, 0.95, 3.10]).cap([0.0, 4.0, 0.0], [r, 9.0, r], 24, 4, 0.0, 1.0);
        s.paint(OLD_BRASS).tube([r + 4.0, 6.0, 0.0], [r + 34.0, 7.0, 0.0], 5.0, 7.5, 12);
        s.paint(MAHOGANY).of(PLANKS);
        for (x, y, p, q) in [(34.0, 50.0, 8.0, 10.5), (50.0, 90.0, 10.5, 11.5), (90.0, 124.0, 11.5, 9.0)] {
            s.tube([r + x, 9.0, 0.0], [r + y, 9.0, 0.0], p, q, 14);
        }
        s.paint(OLD_BRASS).ball([r + 126.0, 9.0, 0.0], [7.0, 8.5, 8.5], 12);
    });
}

fn oil_can(s: &mut Shape, at: V3) {
    s.within(moved(at), |s| {
        s.paint([0.56, 0.44, 0.30, 0.9]).lathe([0.0; 3], &[[0.0, 0.0], [0.0, 62.0], [5.0, 65.0], [9.0, 62.0], [78.0, 60.0], [84.0, 62.0], [88.0, 58.0], [112.0, 30.0], [120.0, 17.0], [140.0, 14.0], [146.0, 16.0], [150.0, 9.0], [158.0, 6.0]], 26, true);
        for (a, b, r, q) in [([0.0, 150.0, 0.0], [34.0, 190.0, 12.0], 7.0, 5.5), ([34.0, 190.0, 12.0], [128.0, 268.0, 42.0], 5.5, 3.0), ([128.0, 268.0, 42.0], [146.0, 272.0, 48.0], 3.0, 2.4)] {
            s.tube(a, b, r, q, 10);
            s.ball(b, [q; 3], 8);
        }
        let ear = |i: usize| { let a = mix(-1.4, 1.9, i as f32 / 12.0); [-58.0 - 30.0 * cos(a), 66.0 + 48.0 * sin(a), 0.0] };
        for i in 0..12 {
            s.tube(ear(i), ear(i + 1), 4.0, 4.0, 8);
        }
    });
}

fn dividers(s: &mut Shape, at: V3, turn: f32, open: f32) {
    s.within(mul(&moved(at), &turned(1, turn)), |s| {
        for side in [-1.0, 1.0] {
            s.within(turned(1, side * open), |s| {
                s.paint(BLUED).taper([0.0, 0.0, 30.0], [9.0, 6.0, 74.0], 0.7);
                s.tube([0.0, 3.0, 66.0], [0.0, 2.0, 170.0], 4.0, 0.7, 8);
                s.paint(OLD_BRASS).tube([0.0, 3.0, 66.0], [0.0, 3.0, 78.0], 5.5, 5.0, 10);
            });
        }
        s.paint(OLD_BRASS).post([0.0, 0.0, -4.0], 10.0, 12.0, 16);
        s.post([0.0, 10.0, -4.0], 3.0, 6.0, 12);
        s.tube([0.0, 4.0, -14.0], [0.0, 4.0, -40.0], 3.5, 4.5, 10);
    });
}

pub fn things(s: &mut Shape) {
    // Left: drawings with glasses and dividers, a can of oil, a roll of plans.
    paper(s, [-742.0, 0.5, 286.0], [330.0, 250.0], 0.34, PAPER);
    paper(s, [-690.0, 2.5, 330.0], [250.0, 190.0], -0.12, PAPER.map(|v| v * 0.93));
    lens(s, [-742.0, 6.0, 258.0], 42.0, -2.75);
    lens(s, [-664.0, 6.0, 300.0], 50.0, -2.55);
    dividers(s, [-600.0, 7.0, 306.0], 0.62, 0.24);
    oil_can(s, [-668.0, 0.0, 24.0]);
    s.within(mul(&moved([-900.0, 0.0, 70.0]), &turned(1, 0.28)), |s| {
        s.paint(MAHOGANY).of(PLANKS).block([0.0, 0.0, 0.0], [300.0, 12.0, 128.0]);
        for z in [-60.0, 60.0] {
            s.paint(MAHOGANY).of(PLANKS).block([0.0, 0.0, z], [300.0, 62.0, 10.0]);
        }
        for x in [-146.0, 146.0] {
            s.paint(MAHOGANY).of(PLANKS).block([x, 0.0, 0.0], [10.0, 74.0, 128.0]);
        }
        s.paint(PAPER).of(CLOTH).tube([-130.0, 52.0, 6.0], [150.0, 52.0, 6.0], 32.0, 32.0, 20);
        for r in [24.0, 17.0, 10.0] {
            s.paint([0.45, 0.36, 0.25, 0.0]).within(mul(&moved([150.6, 52.0, 6.0]), &turned(2, PI * 0.5)), |s| { s.ring([0.0; 3], r, 0.9, 16); });
        }
        s.paint(OLD_BRASS).tube([-136.0, 52.0, 6.0], [-118.0, 52.0, 6.0], 35.0, 35.0, 20);
    });
    for (x, z, a) in [(-574.0, 84.0, 0.3), (-590.0, 128.0, 1.2)] {
        s.within(mul(&moved([x, 7.0, z]), &turned(1, a)), |s| {
            s.paint(OLD_BRASS).tube([-30.0, 0.0, 0.0], [26.0, 0.0, 0.0], 5.0, 5.0, 10).tube([26.0, 0.0, 0.0], [34.0, 0.0, 0.0], 9.0, 9.0, 6);
        });
    }
    s.paint(OLD_BRASS).lathe([-566.0, 0.0, 30.0], &[[0.0, 0.0], [0.0, 17.0], [10.0, 17.0], [12.0, 12.0], [20.0, 9.0], [22.0, 0.0]], 16, false);
    // Right: tea on more drawings, pliers, a tin mug and a box of iron.
    paper(s, [770.0, 0.5, 168.0], [360.0, 280.0], -0.42, PAPER);
    paper(s, [640.0, 2.5, 300.0], [270.0, 200.0], 0.24, PAPER.map(|v| v * 0.95));
    cup(s, TEA);
    dividers(s, [590.0, 7.0, 296.0], -0.30, 0.13);
    s.paint([0.50, 0.48, 0.45, 0.85]).lathe([846.0, 0.0, -78.0], &[[0.0, 0.0], [0.0, 50.0], [4.0, 52.0], [8.0, 50.0], [104.0, 50.0], [110.0, 52.0], [112.0, 49.0], [106.0, 46.0], [30.0, 46.0], [30.0, 0.0]], 26, true);
    for i in 0..10 {
        let a = |i: usize| mix(-1.5, 1.5, i as f32 / 10.0);
        let p = |i: usize| [846.0 + 50.0 + 24.0 * cos(a(i)), 58.0 + 30.0 * sin(a(i)), -78.0];
        s.tube(p(i), p(i + 1), 4.0, 4.0, 8);
    }
    s.within(mul(&moved([944.0, 0.0, 74.0]), &turned(1, -0.3)), |s| {
        s.paint(MAHOGANY).of(PLANKS).block([0.0, 0.0, 0.0], [170.0, 56.0, 110.0]);
        for i in 0..4 {
            s.paint(BLUED).block([-60.0 + i as f32 * 40.0, 56.0, 0.0], [32.0, 26.0 + (i % 2) as f32 * 10.0, 90.0]);
        }
    });
    // A hose runs away to the back.
    let hose = |i: usize| { let t = i as f32 / 18.0; [520.0 + t * 420.0, 9.0 + 24.0 * (1.0 - t) * (1.0 - t) * (1.0 - t), -190.0 - 60.0 * sin(t * 5.0) - t * 90.0] };
    s.paint([0.15, 0.11, 0.09, 0.0]);
    for i in 0..18 {
        s.tube(hose(i), hose(i + 1), 7.0, 7.0, 10);
    }
}
