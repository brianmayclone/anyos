//! Materials of caves: limestone in beds, sinter, ice, and what people have
//! painted on the walls.

use super::fine::{blend, cloud, crack, noise, smooth, stones, tint, Point};
use crate::block;
use crate::math::{sin_cos, sqrt};

pub fn limestone(u: f32, v: f32) -> Point {
    let broad = cloud(u, v, 3, 5, 1000);
    // Beds lie on each other, with thin seams between them.
    let bed = noise(u, v + broad * 0.05, 2, 9, 1004);
    let seam = 1.0 - smooth(0.0, 0.07, noise(u, v + broad * 0.04, 2, 4, 1005).abs());
    let grain = noise(u, v, 84, 84, 1006);
    let line = crack(u, v, 2, 1007, 0.03) * smooth(0.35, 0.8, noise(u, v, 4, 4, 1011));
    // Pockets in the softer beds, away from the raised bands of calcite.
    let pocked = smooth(0.32, 0.81, noise(u, v, 43, 35, 1012)) * smooth(-0.2, 0.4, -bed);
    let light = broad * 25.0 + bed * 10.0 + grain * 6.0 - seam * 22.0 - line * 18.0 - pocked * 36.0;
    (tint([181.0, 170.0, 147.0], light), broad * 4.5 + bed * 1.8 + grain * 0.35 - seam * 1.8 - line * 0.9 - pocked * 2.0)
}

/// Smooth folds that water has left behind.
pub fn sinter(u: f32, v: f32) -> Point {
    let bend = cloud(u, v, 3, 3, 1020);
    let (fold, _) = sin_cos((v * 5.0 + bend * 0.9) * core::f32::consts::TAU);
    let (thread, _) = sin_cos((u * 6.0 + bend * 1.6) * core::f32::consts::TAU);
    let grain = noise(u, v, 70, 70, 1024);
    let rust = smooth(0.1, 0.75, noise(u, v, 4, 3, 1025));
    let base = blend([215.0, 197.0, 162.0], [196.0, 150.0, 101.0], rust * 0.7);
    (tint(base, bend * 18.0 + fold * 9.0 + thread * 3.0 + grain * 3.0), fold * 1.1 + thread * 0.5 + bend * 2.2 + grain * 0.15)
}

pub fn moss(u: f32, v: f32) -> Point {
    let broad = cloud(u, v, 5, 5, 1040);
    let tuft = noise(u, v, 34, 34, 1044) * 0.6 + noise(u, v, 78, 78, 1045) * 0.4;
    let bare = smooth(0.4, 0.62, noise(u, v, 6, 6, 1046));
    let green = blend([70.0, 100.0, 38.0], [112.0, 138.0, 50.0], smooth(-0.5, 0.6, broad));
    (blend(tint(green, tuft * 26.0), tint([150.0, 142.0, 122.0], tuft * 10.0), bare * 0.8), broad * 2.4 + tuft * 2.8 - bare * 3.4)
}

pub fn guano(u: f32, v: f32) -> Point {
    let broad = cloud(u, v, 4, 4, 1060);
    let (gap, number) = stones(u, v, 22, 22, 1064);
    let crumb = smooth(0.05, 0.4, gap);
    let pale = smooth(0.35, 0.75, noise(u, v, 9, 9, 1067));
    let own = (number % 32) as f32 - 16.0;
    (blend(tint([82.0, 63.0, 46.0], broad * 22.0 + own + crumb * 12.0), [186.0, 178.0, 160.0], pale * 0.5), broad * 2.0 + crumb * 2.0)
}

pub fn ice(u: f32, v: f32) -> Point {
    let broad = cloud(u, v, 3, 3, 1080);
    let line = crack(u, v, 3, 1084, 0.03);
    let bubble = smooth(0.7, 0.95, noise(u, v, 44, 44, 1087));
    let deep = blend([128.0, 178.0, 208.0], [204.0, 230.0, 240.0], smooth(-0.5, 0.6, broad));
    (tint(deep, line * 32.0 + bubble * 16.0), broad * 1.2 - line * 0.8)
}

pub fn crystal(u: f32, v: f32) -> Point {
    let edge = noise(u, v, 7, 2, 1100);
    let streak = noise(u, v, 60, 3, 1101);
    let gleam = smooth(0.35, 0.7, noise(u + v, v, 5, 5, 1102));
    (tint([212.0, 226.0, 240.0], edge * 14.0 + streak * 5.0 + gleam * 14.0), edge * 2.4 + streak * 0.6)
}

/// How far a point is from a line that gets narrower, below 0 inside.
fn stroke(p: [f32; 2], a: [f32; 2], b: [f32; 2], ra: f32, rb: f32) -> f32 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let t = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
    let (x, y) = (p[0] - a[0] - dx * t, p[1] - a[1] - dy * t);
    sqrt(x * x + y * y) - ra - (rb - ra) * t
}

type Line = ([f32; 2], [f32; 2], f32, f32);

fn drawn(p: [f32; 2], lines: &[Line]) -> f32 {
    lines.iter().map(|(a, b, ra, rb)| stroke(p, *a, *b, *ra, *rb)).fold(1.0, f32::min)
}

const BISON: &[Line] = &[
    ([0.34, 0.42], [0.72, 0.5], 0.13, 0.095),
    ([0.36, 0.33], [0.45, 0.36], 0.075, 0.08),
    ([0.2, 0.52], [0.3, 0.45], 0.06, 0.09),
    ([0.17, 0.44], [0.13, 0.35], 0.014, 0.005),
    ([0.23, 0.43], [0.22, 0.33], 0.014, 0.005),
    ([0.3, 0.52], [0.29, 0.74], 0.035, 0.013),
    ([0.4, 0.54], [0.42, 0.75], 0.035, 0.013),
    ([0.67, 0.55], [0.66, 0.75], 0.038, 0.013),
    ([0.76, 0.53], [0.8, 0.74], 0.036, 0.013),
    ([0.8, 0.46], [0.89, 0.58], 0.011, 0.006),
];

const HUNT: &[Line] = &[
    // A deer that looks back, and two people with spears.
    ([0.6, 0.36], [0.82, 0.38], 0.05, 0.042),
    ([0.6, 0.34], [0.54, 0.22], 0.026, 0.02),
    ([0.54, 0.21], [0.48, 0.24], 0.022, 0.012),
    ([0.55, 0.18], [0.6, 0.06], 0.008, 0.004),
    ([0.55, 0.18], [0.48, 0.07], 0.008, 0.004),
    ([0.585, 0.11], [0.64, 0.09], 0.006, 0.004),
    ([0.6, 0.4], [0.57, 0.6], 0.015, 0.007),
    ([0.64, 0.4], [0.67, 0.6], 0.015, 0.007),
    ([0.79, 0.41], [0.77, 0.6], 0.015, 0.007),
    ([0.83, 0.4], [0.87, 0.6], 0.015, 0.007),
    ([0.2, 0.56], [0.21, 0.74], 0.02, 0.016),
    ([0.2, 0.47], [0.2, 0.48], 0.026, 0.026),
    ([0.21, 0.74], [0.15, 0.92], 0.013, 0.008),
    ([0.21, 0.74], [0.28, 0.91], 0.013, 0.008),
    ([0.1, 0.56], [0.41, 0.5], 0.006, 0.005),
    ([0.2, 0.6], [0.3, 0.53], 0.01, 0.008),
    ([0.43, 0.66], [0.43, 0.8], 0.017, 0.013),
    ([0.43, 0.58], [0.43, 0.59], 0.022, 0.022),
    ([0.43, 0.8], [0.38, 0.95], 0.011, 0.007),
    ([0.43, 0.8], [0.49, 0.94], 0.011, 0.007),
    ([0.34, 0.68], [0.62, 0.6], 0.005, 0.004),
];

/// A hand held to the wall, for colour blown around it.
const HAND: &[Line] = &[
    ([0.5, 0.6], [0.5, 0.65], 0.115, 0.1),
    ([0.42, 0.56], [0.36, 0.32], 0.029, 0.023),
    ([0.47, 0.53], [0.45, 0.24], 0.03, 0.024),
    ([0.53, 0.53], [0.55, 0.25], 0.03, 0.024),
    ([0.58, 0.56], [0.65, 0.34], 0.027, 0.021),
    ([0.41, 0.66], [0.27, 0.52], 0.032, 0.024),
    ([0.5, 0.7], [0.5, 0.92], 0.075, 0.07),
];

/// Limestone with a picture, by the number of its block.
pub fn painting(id: block::Id, u: f32, v: f32) -> Point {
    let (wall, height) = limestone(u, v);
    // Fingers are not steady, and some of it has come off.
    let p = [u + noise(u, v, 12, 12, 1120) * 0.007, v + noise(u, v, 12, 12, 1121) * 0.007];
    let worn = smooth(-0.75, 0.15, cloud(u, v, 9, 9, 1122)) * (0.8 + 0.2 * noise(u, v, 70, 70, 1126));
    let ink = |far: f32| 1.0 - smooth(-0.004, 0.008, far);
    const OCHRE: [f32; 3] = [136.0, 52.0, 28.0];
    const SOOT: [f32; 3] = [44.0, 34.0, 30.0];
    let (color, share) = match id - block::PAINTING {
        0 => {
            let far = drawn(p, BISON);
            (blend(SOOT, OCHRE, smooth(-0.005, -0.035, far)), ink(far))
        }
        1 => (OCHRE, ink(drawn(p, HUNT))),
        2 => {
            let far = drawn(p, HAND);
            (OCHRE, (1.0 - ink(far)) * (1.0 - smooth(0.02, 0.15, far)))
        }
        _ => {
            // The sun, or a year, or nothing we know.
            let (x, y) = (p[0] - 0.5, p[1] - 0.46);
            let far = sqrt(x * x + y * y);
            let ring = [0.07f32, 0.16, 0.25].into_iter().map(|r| (far - r).abs() - 0.012).fold(1.0, f32::min);
            let ray = (0..12).map(|i| {
                let (s, c) = sin_cos(i as f32 * core::f32::consts::TAU / 12.0);
                stroke([x, y], [c * 0.3, s * 0.3], [c * 0.38, s * 0.38], 0.011, 0.007)
            });
            (OCHRE, ink(ray.fold(ring, f32::min)))
        }
    };
    (blend(wall, color, share * worn * 0.88), height)
}
