//! The standing parts of the newspaper machine: base, cheeks, frame, boilers,
//! tubes and gauge. Sizes are points of the printed sheet. The bench lies at
//! height 0, x runs to the right and z towards whoever reads.

use alloc::vec::Vec;

use super::shape::*;
use super::skin::*;
use crate::math::*;

pub const SHEET: [f32; 2] = [600.0, 440.0];
/// How far the sheet leans back, and its middle.
pub const LEAN: f32 = 0.62;
pub const MIDDLE: V3 = [0.0, 262.0, 62.0];

pub const OLD_BRASS: Paint = [0.77, 0.565, 0.285, 0.96];
pub const BRIGHT: Paint = [0.90, 0.69, 0.37, 0.98];
pub const RED_COPPER: Paint = [0.78, 0.43, 0.275, 0.94];
pub const CAST: Paint = [0.275, 0.25, 0.235, 0.72];
pub const DARK: Paint = [0.13, 0.115, 0.105, 0.45];
pub const BLUED: Paint = [0.43, 0.41, 0.40, 0.90];
pub const MAHOGANY: Paint = [0.52, 0.22, 0.115, 0.0];

/// Foot of the three tubes, one for each column of the paper.
pub const TUBES: [V3; 3] = [[-476.0, 334.0, 34.0], [380.0, 334.0, 24.0], [466.0, 334.0, 34.0]];
/// Middle of the plates with their names.
pub const NAMES: [V3; 3] = [[-436.0, 324.0, 92.0], [404.0, 352.0, 72.0], [440.0, 320.0, 94.0]];
pub const NAME_SIZE: [f32; 2] = [138.0, 28.0];
pub const NAME_LEAN: f32 = 0.66;
/// The plate with the number of the issue, on the sheet's own plane.
pub const ISSUE: V3 = [0.0, 237.0, 21.0];
pub const DIAL: V3 = [-380.0, 436.0, 46.0];
/// Mouths of the valves.
pub const VENTS: [V3; 2] = [[-430.0, 592.0, -122.0], [436.0, 592.0, -122.0]];
pub const CRANK: V3 = [541.0, 236.0, 12.0];

pub fn sheet() -> M4 {
    mul(&moved(MIDDLE), &turned(0, -LEAN))
}
/// Around the x axis what is built around z.
pub fn sideways(p: V3) -> M4 {
    mul(&moved(p), &turned(1, PI * 0.5))
}

/// A plate with cut corners and a bevel that catches the light. `at` is the
/// middle of its face, the depth runs back from there.
pub fn casting(s: &mut Shape, [x, y, z]: V3, w: f32, h: f32, depth: f32, bevel: f32) {
    let cut = (w.min(h) * 0.24).min(9.0);
    let edge = |inset: f32, z: f32| {
        let (a, b, c) = (w * 0.5 - inset, h * 0.5 - inset, cut - inset * 0.5);
        [[-a + c, -b], [a - c, -b], [a, -b + c], [a, b - c], [a - c, b], [-a + c, b], [-a, b - c], [-a, -b + c]].map(|[u, v]| [x + u, y + v, z])
    };
    let (front, lip, back) = (edge(bevel, z), edge(0.0, z - bevel), edge(0.0, z - depth));
    for i in 0..8 {
        let j = (i + 1) % 8;
        s.tri([[x, y, z], front[i], front[j]], [[0.0, 0.0, 1.0]; 3]);
        s.quad([front[i], lip[i], lip[j], front[j]]);
        s.quad([lip[i], back[i], back[j], lip[j]]);
    }
}
/// A flat head with a slot, no two of them stand alike.
pub fn screw(s: &mut Shape, [x, y, z]: V3, r: f32) {
    s.within(mul(&moved([x, y, z]), &turned(0, PI * 0.5)), |s| {
        s.paint(DARK).lathe([0.0; 3], &[[0.0, r * 1.3], [0.6, r * 1.25], [0.6, r]], 8, false);
        s.paint(BRIGHT).lathe([0.0; 3], &[[0.0, r], [r * 0.35, r * 0.95], [r * 0.55, r * 0.6], [r * 0.6, 0.0]], 8, true);
    });
    s.within(mul(&moved([x, y, z + r * 0.55]), &turned(2, x * 0.37 + y * 0.52)), |s| {
        s.paint(DARK).quad([[-r * 0.8, -r * 0.13, 0.3], [r * 0.8, -r * 0.13, 0.3], [r * 0.8, r * 0.13, 0.3], [-r * 0.8, r * 0.13, 0.3]]);
    });
}
/// A round head along a direction.
pub fn rivet(s: &mut Shape, p: V3, n: V3, r: f32) {
    let help = if n[1].abs() > 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
    let u = normalize(cross(help, n));
    let v = cross(n, u);
    let at = |i: usize, w: f32, h: f32| { let a = i as f32 * TAU / 8.0; add(p, add(scale(n, h * r), add(scale(u, cos(a) * r * w), scale(v, sin(a) * r * w)))) };
    let to = |i: usize, w: f32, h: f32| { let a = i as f32 * TAU / 8.0; normalize(add(scale(n, h), add(scale(u, cos(a) * w), scale(v, sin(a) * w)))) };
    for i in 0..8 {
        s.quad_n([at(i, 1.0, 0.0), at(i + 1, 1.0, 0.0), at(i + 1, 0.7, 0.5), at(i, 0.7, 0.5)], [to(i, 1.0, 0.3), to(i + 1, 1.0, 0.3), to(i + 1, 0.6, 0.8), to(i, 0.6, 0.8)]);
        s.tri([at(i, 0.7, 0.5), at(i + 1, 0.7, 0.5), add(p, scale(n, r * 0.68))], [to(i, 0.6, 0.8), to(i + 1, 0.6, 0.8), n]);
    }
}

/// A smooth line through points of height and depth.
fn curve(p: &[[f32; 2]], fine: usize) -> Vec<[f32; 2]> {
    let mut out = Vec::new();
    for i in 0..p.len() - 1 {
        let q = [p[i.saturating_sub(1)], p[i], p[i + 1], p[(i + 2).min(p.len() - 1)]];
        for j in 0..fine {
            let t = j as f32 / fine as f32;
            out.push([0, 1].map(|k| {
                let (a, b, c, d) = (q[0][k], q[1][k], q[2][k], q[3][k]);
                0.5 * (2.0 * b + (c - a) * t + (2.0 * a - 5.0 * b + 4.0 * c - d) * t * t + (3.0 * b - a - 3.0 * c + d) * t * t * t)
            }));
        }
    }
    out.push(p[p.len() - 1]);
    out
}
/// A band along a line of height and depth, as wide as `x0` to `x1`, from
/// `out` in front of the line to `back` behind it.
fn band(s: &mut Shape, line: &[[f32; 2]], [x0, x1]: [f32; 2], out: f32, back: f32) {
    let normal = |i: usize| {
        let (a, b) = (line[i.saturating_sub(1)], line[(i + 1).min(line.len() - 1)]);
        let (y, z) = (b[0] - a[0], b[1] - a[1]);
        let l = sqrt(y * y + z * z).max(1e-4);
        [0.0, -z / l, y / l]
    };
    let at = |i: usize, x: f32, off: f32| { let n = normal(i); [x, line[i][0] + n[1] * off, line[i][1] + n[2] * off] };
    for i in 0..line.len() - 1 {
        let (n, m) = (normal(i), normal(i + 1));
        s.quad_n([at(i, x0, out), at(i, x1, out), at(i + 1, x1, out), at(i + 1, x0, out)], [n, n, m, m]);
        let (o, q) = (scale(n, -1.0), scale(m, -1.0));
        s.quad_n([at(i, x1, -back), at(i, x0, -back), at(i + 1, x0, -back), at(i + 1, x1, -back)], [o, o, q, q]);
        s.quad_n([at(i, x1, out), at(i, x1, -back), at(i + 1, x1, -back), at(i + 1, x1, out)], [[1.0, 0.0, 0.0]; 4]);
        s.quad_n([at(i, x0, -back), at(i, x0, out), at(i + 1, x0, out), at(i + 1, x0, -back)], [[-1.0, 0.0, 0.0]; 4]);
    }
    for (i, n) in [(0, [0.0, -1.0, 0.0]), (line.len() - 1, [0.0, 1.0, 0.0])] {
        s.quad_n([at(i, x0, out), at(i, x1, out), at(i, x1, -back), at(i, x0, -back)], [n; 4]);
    }
}

/// The swung front of a cheek, from its foot to the shelf.
const SWING: [[f32; 2]; 9] = [[50.0, 246.0], [84.0, 250.0], [116.0, 236.0], [150.0, 196.0], [184.0, 146.0], [220.0, 112.0], [256.0, 98.0], [292.0, 92.0], [322.0, 70.0]];

fn cheek(s: &mut Shape, x: f32, thick: f32, out: f32) {
    let front = curve(&SWING, 5);
    let (a, b) = (x - thick * 0.5, x + thick * 0.5);
    s.paint(CAST).of(ROUGH);
    band(s, &front, [a, b], 0.0, 42.0);
    // The back leg, a foot, a strut, and an arch in the middle.
    band(s, &curve(&[[50.0, -150.0], [140.0, -128.0], [230.0, -112.0], [322.0, -118.0]], 4), [a, b], 26.0, 12.0);
    s.block([x, 46.0, 36.0], [thick, 26.0, 380.0]);
    s.block([x, 296.0, -22.0], [thick, 26.0, 190.0]);
    band(s, &curve(&[[72.0, 20.0], [120.0, 34.0], [200.0, 10.0], [300.0, -40.0]], 4), [a + 2.0, b - 2.0], 9.0, 9.0);
    // Brass on the edge towards the reader.
    s.paint(OLD_BRASS);
    band(s, &front, [a - 3.5, b + 3.5], 7.0, 3.0);
    s.paint(BRIGHT);
    for side in [a - 3.5, b + 1.0] {
        band(s, &front, [side, side + 2.5], 9.0, 0.0);
    }
    for i in (3..front.len() - 1).step_by(4) {
        let (p, q) = (front[i - 1], front[i + 1]);
        let n = normalize([0.0, p[1] - q[1], q[0] - p[0]]);
        s.paint(OLD_BRASS);
        rivet(s, [x, front[i][0] + n[1] * 7.0, front[i][1] + n[2] * 7.0], n, 5.0);
    }
    // And a border of brass with rivets on the face that is seen from outside.
    let face = if out > 0.0 { b } else { a };
    s.paint(OLD_BRASS);
    band(s, &front, [face.min(face + out * 3.0), face.max(face + out * 3.0)], 2.0, 15.0);
    for i in (1..front.len()).step_by(3) {
        let (p, q) = (front[i - 1], front[(i + 1).min(front.len() - 1)]);
        let n = normalize([0.0, p[1] - q[1], q[0] - p[0]]);
        s.paint(BRIGHT);
        rivet(s, [face + out * 3.0, front[i][0] - n[1] * 7.0, front[i][1] - n[2] * 7.0], [out, 0.0, 0.0], 3.4);
    }
}

fn base(s: &mut Shape) {
    // Two iron runners across, mahogany between them, brass strips on it.
    for (z, d) in [(232.0, 74.0), (-300.0, 60.0)] {
        s.paint(CAST).of(ROUGH).block([0.0, 12.0, z], [1060.0, 14.0, d]);
        s.taper([0.0, 26.0, z], [1060.0, 7.0, d], 0.985);
    }
    for x in [-505.0, 505.0] {
        s.paint(CAST).of(ROUGH).block([x, 12.0, -34.0], [50.0, 24.0, 540.0]);
    }
    for x in [-455.0, -330.0, 330.0, 455.0] {
        s.paint(CAST).of(ROUGH).taper([x, 0.0, 250.0], [112.0, 20.0, 92.0], 0.90);
        s.paint(OLD_BRASS);
        for d in [-38.0, 38.0] {
            rivet(s, [x + d, 20.0, 280.0], [0.0, 1.0, 0.0], 5.0);
        }
    }
    s.paint(MAHOGANY).of(PLANKS).block([0.0, 30.0, 226.0], [1010.0, 36.0, 44.0]);
    s.block([0.0, 30.0, -60.0], [1000.0, 20.0, 500.0]);
    for x in [-506.0, 506.0] {
        s.paint(MAHOGANY).of(PLANKS).block([x, 34.0, -40.0], [18.0, 30.0, 520.0]);
    }
    s.paint(OLD_BRASS).block([0.0, 30.0, 249.5], [1012.0, 5.0, 3.0]).block([0.0, 61.0, 249.5], [1012.0, 5.0, 3.0]);
    s.paint(CAST).block([0.0, 66.0, 226.0], [650.0, 5.0, 50.0]);
    for i in 0..13 {
        screw(s, [-480.0 + i as f32 * 80.0, 48.5, 248.5], 3.2);
    }
    s.paint(OLD_BRASS);
    casting(s, [0.0, 48.0, 256.0], 176.0, 27.0, 8.0, 2.4);
    s.paint(DARK);
    casting(s, [0.0, 48.0, 256.8], 160.0, 18.0, 3.0, 0.8);
    for x in [-82.0, 82.0] {
        screw(s, [x, 48.0, 256.0], 2.5);
    }
}

fn frame(s: &mut Shape) {
    let [w, h] = SHEET;
    s.within(sheet(), |s| {
        s.paint(CAST).of(ROUGH);
        for side in [-1.0, 1.0] {
            casting(s, [side * (w * 0.5 + 12.0), 0.0, 15.0], 30.0, h + 54.0, 34.0, 5.0);
            s.of(ROUGH);
            casting(s, [0.0, side * (h * 0.5 + 12.0), 14.0], w + 54.0, 30.0, 34.0, 5.0);
            s.of(ROUGH);
        }
        for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            screw(s, [x * (w * 0.5 + 13.0), y * (h * 0.5 + 13.0), 15.0], 6.0);
        }
        for i in -4..=4 {
            if i != 0 {
                for y in [-1.0, 1.0] {
                    s.paint(CAST);
                    rivet(s, [i as f32 * 66.0, y * (h * 0.5 + 14.0), 14.0], [0.0, 0.0, 1.0], 4.2);
                }
            }
        }
        for y in [-150.0, -75.0, 75.0, 150.0] {
            for x in [-1.0, 1.0] {
                s.paint(CAST);
                rivet(s, [x * (w * 0.5 + 14.0), y, 15.0], [0.0, 0.0, 1.0], 4.2);
            }
        }
        // Clips hold the plate at its edge.
        for (x, y, w1, h1) in [(-200.0, 1.0, 25.0, 50.0), (200.0, 1.0, 25.0, 50.0), (-215.0, -1.0, 27.0, 44.0), (215.0, -1.0, 27.0, 44.0)] {
            let at = y * (h * 0.5 + 10.0);
            s.paint(OLD_BRASS);
            casting(s, [x, at, 20.0], w1, h1, 8.0, 2.4);
            screw(s, [x, at + y * 11.0, 20.0], 4.0);
            s.paint(BRIGHT).tube([x - w1 * 0.5, at - y * h1 * 0.44, 15.0], [x + w1 * 0.5, at - y * h1 * 0.44, 15.0], 4.6, 4.6, 8);
        }
        for side in [-1.0, 1.0] {
            s.paint(OLD_BRASS);
            casting(s, [side * (w * 0.5 + 12.0), 0.0, 20.0], 34.0, 64.0, 8.0, 2.4);
            for y in [-21.0, 21.0] {
                screw(s, [side * (w * 0.5 + 12.0), y, 20.0], 4.0);
            }
        }
        s.paint(OLD_BRASS);
        casting(s, ISSUE, 196.0, 30.0, 9.0, 2.6);
        s.paint(BRIGHT);
        casting(s, [ISSUE[0], ISSUE[1], ISSUE[2] + 0.8], 184.0, 21.0, 2.0, 0.7);
        for x in [-90.0, 90.0] {
            screw(s, [x, ISSUE[1], ISSUE[2] + 0.5], 2.5);
        }
        s.paint(OLD_BRASS);
        casting(s, [0.0, -h * 0.5 - 13.0, 19.0], 104.0, 18.0, 6.0, 2.0);
    });
    // Two rollers below it, which carried paper once.
    for (y, z, r, paint) in [(92.0, 222.0, 8.0, BLUED), (72.0, 196.0, 6.0, OLD_BRASS)] {
        s.paint(paint).tube([-340.0, y, z], [340.0, y, z], r, r, 14);
        for side in [-1.0, 1.0] {
            s.paint(OLD_BRASS).tube([side * 300.0, y, z], [side * 318.0, y, z], r + 6.0, r + 6.0, 12);
            s.paint(CAST).tube([side * 318.0, y, z], [side * 328.0, y, z], r + 9.0, r + 9.0, 12);
        }
    }
}

/// Two cheeks with shelf, and what stands on it.
fn side(s: &mut Shape, side: f32) {
    cheek(s, side * 352.0, 17.0, -side);
    cheek(s, side * 502.0, 19.0, side);
    let x = side * 427.0;
    s.paint(CAST).of(ROUGH).block([x, 320.0, -26.0], [186.0, 9.0, 204.0]);
    s.paint(OLD_BRASS).block([x, 318.0, 76.0], [190.0, 13.0, 5.0]);
    s.block([x + side * 93.5, 318.0, -26.0], [5.0, 13.0, 206.0]);
    for i in 0..5 {
        rivet(s, [x - 80.0 + i as f32 * 40.0, 324.5, 78.5], [0.0, 0.0, 1.0], 3.0);
    }
    // Rods between the cheeks.
    for (y, z, r, paint) in [(112.0, 168.0, 9.0, BLUED), (206.0, 52.0, 9.0, BLUED), (76.0, -40.0, 8.0, OLD_BRASS), (286.0, 20.0, 7.0, OLD_BRASS), (150.0, -60.0, 8.0, BLUED)] {
        s.paint(paint).tube([side * 334.0, y, z], [side * 520.0, y, z], r, r, 12);
        for x in [338.0, 366.0, 486.0, 514.0] {
            s.paint(OLD_BRASS).tube([side * (x - 4.0), y, z], [side * (x + 4.0), y, z], r + 7.0, r + 7.0, 12);
        }
        s.paint(BRIGHT).tube([side * 518.0, y, z], [side * 524.0, y, z], r * 0.8, r * 0.6, 6);
    }
    s.paint(DARK).of(ROUGH).block([x, 60.0, -126.0], [140.0, 250.0, 10.0]);
    boiler(s, side);
    for (tube, name) in TUBES.iter().zip(NAMES).filter(|t| t.0[0] * side > 0.0) {
        bulb(s, *tube, TUBES.iter().position(|t| t == tube).unwrap_or(0));
        s.within(mul(&moved(name), &turned(0, -NAME_LEAN)), |s| {
            let [w, h] = NAME_SIZE;
            s.paint(OLD_BRASS);
            casting(s, [0.0; 3], w, h, 9.0, 2.6);
            s.paint(BRIGHT);
            casting(s, [0.0, 0.0, 0.8], w - 11.0, h - 8.0, 2.0, 0.7);
            for x in [-1.0, 1.0] {
                screw(s, [x * (w * 0.5 - 6.0), 0.0, 0.6], 2.3);
            }
        });
    }
}

fn boiler(s: &mut Shape, side: f32) {
    let (y, z, r) = (424.0, -118.0, 88.0);
    let (a, b) = (side * 352.0, side * 506.0);
    s.within(mul(&moved([a, y, z]), &turned(2, -side * PI * 0.5)), |s| {
        let l = (b - a).abs();
        s.paint(RED_COPPER).lathe([0.0; 3], &[[-26.0, 0.0], [-25.0, r * 0.42], [-17.0, r * 0.78], [-4.0, r * 0.97], [0.0, r]], 24, true);
        s.lathe([0.0; 3], &[[0.0, r], [l, r]], 24, true);
        s.lathe([0.0; 3], &[[l, r], [l + 4.0, r * 0.97], [l + 17.0, r * 0.78], [l + 25.0, r * 0.42], [l + 26.0, 0.0]], 24, true);
        for h in [0.0, l * 0.5 - 8.0, l - 16.0] {
            s.paint(OLD_BRASS).lathe([0.0, h, 0.0], &[[0.0, r], [0.0, r + 5.0], [2.0, r + 7.0], [14.0, r + 7.0], [16.0, r + 5.0], [16.0, r]], 24, false);
            for i in 0..18 {
                let d = [cos(i as f32 * TAU / 18.0), 0.0, sin(i as f32 * TAU / 18.0)];
                s.paint(BRIGHT);
                rivet(s, add([0.0, h + 8.0, 0.0], scale(d, r + 7.0)), d, 3.4);
            }
        }
    });
    for x in [side * 384.0, side * 474.0] {
        s.paint(CAST).of(ROUGH).taper([x, 326.0, z], [26.0, 30.0, 130.0], 0.8);
    }
    // The valve on top: flange, body, bonnet and mouth.
    let [vx, top, vz] = VENTS[usize::from(side > 0.0)];
    s.paint(OLD_BRASS).lathe([vx, 506.0, vz], &[[0.0, 27.0], [6.0, 27.0], [6.0, 17.0], [20.0, 15.0], [24.0, 20.0], [30.0, 20.0], [32.0, 14.0], [52.0, 13.0], [55.0, 18.0], [60.0, 18.0], [62.0, 11.0], [top - 508.0, 9.0], [top - 508.0, 6.0], [top - 520.0, 5.0]], 16, false);
    for i in 0..6 {
        let a = i as f32 * TAU / 6.0;
        s.paint(BRIGHT).post([vx + cos(a) * 22.0, 512.0, vz + sin(a) * 22.0], 4.0, 3.0, 6);
    }
    // A bent pipe beside it that ends in the lower works.
    let pipe = curve(&[[500.0, 0.0], [540.0, 2.0], [562.0, 18.0], [560.0, 48.0], [536.0, 62.0], [490.0, 64.0], [430.0, 64.0]], 4);
    let px = vx + side * 42.0;
    s.paint(RED_COPPER);
    for w in pipe.windows(2) {
        let p = |q: [f32; 2]| [px, q[0], vz + 6.0 + q[1]];
        s.tube(p(w[0]), p(w[1]), 9.5, 9.5, 10);
        s.ball(p(w[1]), [9.5; 3], 8);
    }
    for (h, d) in [(508.0, 0.0), (478.0, 64.0)] {
        s.paint(OLD_BRASS).post([px, h, vz + 6.0 + d], 9.0, 14.0, 12);
    }
}

/// A tube with its glowing wire on a turned foot of brass.
fn bulb(s: &mut Shape, [x, y, z]: V3, n: usize) {
    s.paint(DARK).of(ROUGH).post([x, y - 6.0, z], 8.0, 25.0, 14);
    s.paint(OLD_BRASS).lathe([x, y, z], &[[0.0, 27.0], [6.0, 27.0], [9.0, 22.0], [13.0, 22.0], [15.0, 25.0], [19.0, 25.0], [22.0, 19.0], [27.0, 18.0], [27.0, 4.0]], 16, false);
    s.paint(BRIGHT).ring([x, y + 17.0, z], 24.5, 1.6, 16);
    for i in 0..4 {
        let a = i as f32 * TAU / 4.0 + 0.5;
        let p = [x + cos(a) * 5.5, y + 27.0, z + sin(a) * 5.5];
        s.paint(BLUED).tube(p, [x + cos(a) * 8.5, y + 82.0, z + sin(a) * 8.5], 0.9, 0.9, 4);
    }
    let light = [[0.45, 0.80, 1.0, 1.9], [0.45, 0.80, 1.0, 1.9], [1.0, 0.56, 0.16, 1.9]][n];
    let kind = [SEAM, BRICKS, LIME][n];
    for i in 0..4 {
        let (a, b) = (i as f32 * TAU / 4.0 + 0.5, (i + 1) as f32 * TAU / 4.0 + 0.5);
        for (p, h, q, k) in [(a, 36.0, b, 80.0), (a, 80.0, a, 36.0)] {
            s.paint(light).of(kind).tube([x + cos(p) * 7.0, y + h, z + sin(p) * 7.0], [x + cos(q) * 7.0, y + k, z + sin(q) * 7.0], 1.5, 1.5, 5);
        }
    }
    s.paint(light).of(kind).post([x, y + 34.0, z], 44.0, 2.6, 6);
    s.paint([0.80, 0.92, 1.0, 3.06]).lathe([x, y, z], &[[24.0, 16.0], [30.0, 18.5], [78.0, 18.5], [90.0, 15.5], [97.0, 9.0], [100.0, 3.0], [107.0, 0.5]], 16, true);
}

fn gauge(s: &mut Shape) {
    s.paint(OLD_BRASS).post([DIAL[0], 334.0, DIAL[2] - 22.0], 54.0, 8.0, 12);
    s.lathe([DIAL[0], 330.0, DIAL[2] - 22.0], &[[0.0, 20.0], [7.0, 19.0], [12.0, 10.0]], 14, false);
    s.within(dial(), |s| {
        s.within(turned(0, PI * 0.5), |s| {
            s.paint(CAST).lathe([0.0; 3], &[[-30.0, 0.0], [-30.0, 34.0], [-22.0, 43.0], [0.0, 44.0]], 24, false);
            s.paint(OLD_BRASS).lathe([0.0; 3], &[[-4.0, 44.0], [-2.0, 49.0], [6.0, 50.0], [11.0, 46.0], [11.0, 42.0], [3.0, 39.0]], 28, true);
            s.paint([0.90, 0.84, 0.69, 0.05]).of(CLOTH).lathe([0.0; 3], &[[2.0, 40.0], [2.0, 0.0]], 24, false);
        });
        for i in 0..=30 {
            s.within(turned(2, (15.0 - i as f32) * PI * 0.05), |s| {
                let long = if i % 5 == 0 { 8.0 } else { 4.5 };
                s.paint(if i >= 24 { [0.70, 0.12, 0.06, 0.0] } else { [0.10, 0.08, 0.07, 0.0] }).block([0.0, 36.0 - long, 2.6], [if i % 5 == 0 { 1.7 } else { 0.9 }, long, 0.5]);
            });
        }
        s.paint([0.85, 0.95, 1.0, 3.03]).within(turned(0, PI * 0.5), |s| { s.cap([0.0, 4.0, 0.0], [41.0, 10.0, 41.0], 20, 4, 0.0, 1.0); });
    });
}
pub fn dial() -> M4 {
    mul(&moved(DIAL), &mul(&turned(1, 0.16), &turned(0, -0.30)))
}

/// The bearing of the crank and the box of gears outside at the right.
fn outside(s: &mut Shape) {
    let [x, y, z] = CRANK;
    s.within(mul(&moved([512.0, y, z]), &turned(2, -PI * 0.5)), |s| {
        s.paint(OLD_BRASS).lathe([0.0; 3], &[[0.0, 78.0], [7.0, 78.0], [10.0, 74.0], [10.0, 64.0], [6.0, 62.0], [6.0, 46.0], [14.0, 44.0], [16.0, 38.0], [16.0, 26.0], [26.0, 24.0], [26.0, 0.0]], 28, false);
        for i in 0..10 {
            let d = [cos(i as f32 * TAU / 10.0), 0.0, sin(i as f32 * TAU / 10.0)];
            s.paint(BRIGHT);
            rivet(s, add([0.0, 10.0, 0.0], scale(d, 69.0)), [0.0, 1.0, 0.0], 4.2);
        }
    });
    let _ = x;
    // Carriers for the three wheels above it.
    for (y, z, r) in [(364.0, 4.0, 20.0), (438.0, -84.0, 22.0), (372.0, -128.0, 16.0)] {
        s.paint(CAST).tube([508.0, y, z], [540.0, y, z], r, r * 0.8, 14);
    }
    // A second, small handle, and the sign of the maker.
    s.paint(OLD_BRASS).tube([512.0, 124.0, 150.0], [540.0, 124.0, 150.0], 15.0, 13.0, 14);
    s.paint(BLUED).tube([540.0, 124.0, 150.0], [566.0, 124.0, 150.0], 7.0, 7.0, 10);
    s.paint(MAHOGANY).of(PLANKS).tube([564.0, 124.0, 150.0], [606.0, 124.0, 150.0], 10.0, 13.0, 12);
    s.paint(OLD_BRASS).tube([606.0, 124.0, 150.0], [612.0, 124.0, 150.0], 12.0, 8.0, 12);
    s.within(sideways([516.0, 84.0, -60.0]), |s| {
        s.paint(OLD_BRASS);
        casting(s, [0.0; 3], 120.0, 46.0, 6.0, 2.2);
        s.paint(DARK);
        casting(s, [0.0, 0.0, 0.6], 106.0, 34.0, 2.0, 0.7);
    });
}

pub fn body(s: &mut Shape) {
    base(s);
    frame(s);
    side(s, -1.0);
    side(s, 1.0);
    gauge(s);
    outside(s);
    // The drum that carries the plates.
    s.paint(CAST).tube([-330.0, 300.0, -262.0], [360.0, 300.0, -262.0], 62.0, 62.0, 20);
    for x in [-318.0, 318.0] {
        s.paint(CAST).of(ROUGH).taper([x, 50.0, -262.0], [22.0, 250.0, 120.0], 0.5);
    }
}

/// The plate that is read. Its face is laid in small fields for the shadows.
pub fn leaf(s: &mut Shape) {
    let [w, h] = [SHEET[0] - 3.0, SHEET[1] - 3.0];
    s.paint([0.80, 0.55, 0.36, 0.35]).of(PATINA);
    s.block([0.0, -h * 0.5, -3.5], [w, h, 3.0]);
    s.paint([0.535, 0.305, 0.195, 0.48]).of(PATINA);
    let k = 1.0 / SIZES[PATINA as usize];
    let at = |i: usize, j: usize| [(i as f32 / 24.0 - 0.5) * w, (j as f32 / 18.0 - 0.5) * h, 0.0];
    for (i, j) in (0..24).flat_map(|i| (0..18).map(move |j| (i, j))) {
        for p in [at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j), at(i + 1, j + 1), at(i, j + 1)] {
            s.corner(p, [0.0, 0.0, 1.0], [p[0] * k, p[1] * k], [1.0, 0.0, 0.0]);
        }
    }
}
/// What shows behind it while it is up: springs and wheels that press it.
pub fn well(s: &mut Shape) {
    let [w, h] = SHEET;
    s.paint(DARK).of(ROUGH).block([0.0, -h * 0.5 - 8.0, -52.0], [w + 20.0, h + 16.0, 8.0]);
    for y in [-130.0, 0.0, 130.0] {
        s.paint(CAST).of(ROUGH).block([0.0, y - 11.0, -40.0], [w, 22.0, 9.0]);
        for x in [-2.0, -1.0, 0.0, 1.0, 2.0] {
            s.paint(OLD_BRASS);
            rivet(s, [x * 118.0 + 59.0, y, -35.5], [0.0, 0.0, 1.0], 6.0);
        }
    }
    for (x, y, r, teeth, paint) in [(-196.0, 66.0, 78.0, 24, OLD_BRASS), (-90.0, 12.0, 46.0, 14, RED_COPPER), (194.0, -60.0, 82.0, 24, OLD_BRASS), (92.0, -104.0, 42.0, 14, BLUED), (150.0, 110.0, 54.0, 16, RED_COPPER)] {
        s.within(moved([x, y, -28.0]), |s| {
            s.paint(paint).gear(r, 9.0, teeth);
            s.paint(BRIGHT).tube([0.0, 0.0, 4.0], [0.0, 0.0, 12.0], r * 0.16, r * 0.12, 10);
        });
    }
    for x in [-262.0, 0.0, 262.0] {
        s.paint(BLUED).post([x, -h * 0.5, -26.0], h, 7.0, 10);
        for i in 0..24 {
            s.paint(OLD_BRASS).post([x, -h * 0.5 + 12.0 + i as f32 * 17.6, -26.0], 5.0, 12.0, 8);
        }
    }
}

/// One plate of the magazine, its head at the origin, seen from the front.
pub fn card(s: &mut Shape) {
    let w = 286.0;
    s.paint(RED_COPPER);
    casting(s, [0.0, -60.0, 0.0], w * 2.0, 120.0, 4.0, 1.4);
    s.paint(OLD_BRASS).block([0.0, -3.2, -2.0], [w * 2.0 - 18.0, 3.6, 5.2]);
}
