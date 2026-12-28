//! Prints as dents: the ground they are in, in the shade of its own rim.

use super::movers::Movers;
use crate::block;
use crate::math::*;
use crate::prints::{Print, Shape, LASTS};
use crate::textures::{self, Face};

/// How far prints are seen, and how far with a soft rim.
const SEEN: f32 = 24.0;
const FINE: f32 = 9.0;

/// Outlines of the parts, to the right and to the back.
const HOOF: [&[[f32; 2]]; 2] = [
    &[[0.12, -1.0], [0.62, -0.35], [0.7, 0.45], [0.4, 0.9], [0.1, 0.8]],
    &[[-0.12, -1.0], [-0.62, -0.35], [-0.7, 0.45], [-0.4, 0.9], [-0.1, 0.8]],
];
const PAW: [&[[f32; 2]]; 5] = [
    &[[-0.38, 0.79], [0.38, 0.79], [0.55, 0.49], [0.0, 0.03], [-0.55, 0.49]],
    &[[-0.72, 0.04], [-0.44, 0.04], [-0.38, -0.17], [-0.58, -0.5], [-0.78, -0.17]],
    &[[0.72, 0.04], [0.44, 0.04], [0.38, -0.17], [0.58, -0.5], [0.78, -0.17]],
    &[[-0.36, -0.38], [-0.08, -0.38], [-0.02, -0.62], [-0.22, -0.99], [-0.42, -0.62]],
    &[[0.36, -0.38], [0.08, -0.38], [0.02, -0.62], [0.22, -0.99], [0.42, -0.62]],
];
const BOOT: [&[[f32; 2]]; 2] = [
    &[[0.0, -1.0], [0.19, -0.95], [0.33, -0.78], [0.38, -0.5], [0.27, 0.12], [-0.27, 0.12], [-0.38, -0.5], [-0.33, -0.78], [-0.19, -0.95]],
    &[[-0.27, 0.32], [0.27, 0.32], [0.3, 0.66], [0.17, 0.9], [-0.17, 0.9], [-0.3, 0.66]],
];

impl Movers {
    pub(super) fn prints(&mut self, prints: &[Print]) {
        for p in prints {
            let far = length(sub(p.at, self.eye));
            if far > SEEN {
                continue;
            }
            // The last seconds let them fade by getting smaller.
            let size = p.size * ((LASTS - p.age) / 20.0).clamp(0.0, 1.0);
            // The bottom of a dent looks away from the sun. Trodden grass is
            // no hole, light still falls between the blades.
            let deep = p.ground == block::SNOW || self.sky.white;
            let shade = (normalize([-self.sun[0], if deep { 0.02 } else { 0.05 }, -self.sun[2]]), if deep { 0.72 } else { 0.85 });
            let base = add(p.at, scale(p.turn.0[1], 0.008 + far * 0.0012));
            let parts: &[&[[f32; 2]]] = match p.shape {
                Shape::Hoof => &HOOF,
                Shape::Paw => &PAW,
                Shape::Boot => &BOOT,
            };
            let (u0, v0, u1, v1) = textures::block_uv(textures::face_block_id(p.ground, Face::Top));
            let part = |v: f32| (v * 7.31) - floor(v * 7.31) as f32;
            let spot = [part(p.at[0]) * 0.5 + 0.25, part(p.at[2]) * 0.5 + 0.25];
            for outline in parts {
                self.dent(base, &p.turn, outline, size, far < FINE, shade, |x, z| [-(u0 + (u1 - u0) * (spot[0] + x)), v0 + (v1 - v0) * (spot[1] + z)]);
            }
        }
    }

    fn dent(&mut self, base: V3, turn: &Turn, outline: &[[f32; 2]], size: f32, fine: bool, shade: (V3, f32), uv: impl Fn(f32, f32) -> [f32; 2]) {
        let count = outline.len();
        let middle = [0, 1].map(|k| outline.iter().map(|p| p[k]).sum::<f32>() / count as f32);
        // How much of the way to the rim is the bottom.
        let floor = if fine { 0.72 } else { 0.9 };
        let up = turn.0[1];
        let mut corner = |[x, z]: [f32; 2], k: f32| {
            let [x, z] = [(middle[0] + (x - middle[0]) * k) * size, (middle[1] + (z - middle[1]) * k) * size];
            let (light, normal) = if k > 0.95 { (0.95, up) } else { (shade.1, shade.0) };
            self.vertex(add(base, turn.apply([x, 0.0, z])), uv(x, z), light, normal, 0.0);
        };
        for i in 0..count {
            let (mut a, mut b) = (outline[i], outline[(i + 1) % count]);
            // Counterclockwise from above.
            if (a[0] - middle[0]) * (b[1] - middle[1]) > (a[1] - middle[1]) * (b[0] - middle[0]) {
                (a, b) = (b, a);
            }
            for (p, k) in [(middle, 0.0), (a, floor), (b, floor)] {
                corner(p, k);
            }
            if fine {
                for (p, k) in [(a, floor), (a, 1.0), (b, 1.0), (a, floor), (b, 1.0), (b, floor)] {
                    corner(p, k);
                }
            }
        }
    }
}
