//! The empty skin of a spider: the shape of one, pale and burst open on its
//! back, with thin legs.

use super::devices::beam;
use super::Vec;
use crate::block::SANDSTONE;
use crate::math::*;
use crate::textures::{DARK, STRAW, WOOL};

/// It stands on `base` with its head to the north.
pub fn skin(out: &mut Vec<f32>, base: V3, size: f32) {
    let at = |x: f32, y: f32, z: f32| add(base, scale([x, y, z], size));
    let mut part = |a: V3, b: V3, wide: f32, high: f32, tile| beam(out, a, b, wide * size, high * size, tile);
    // Two halves of the back with a gap between them.
    for side in [-1.0f32, 1.0] {
        // Low and narrow at both ends, high and wide between them.
        for (from, to, wide, y, high) in [(0.05, 0.11, 0.05, 0.21, 0.12), (0.11, 0.18, 0.075, 0.17, 0.21), (0.18, 0.35, 0.088, 0.14, 0.27), (0.35, 0.42, 0.07, 0.17, 0.2), (0.42, 0.46, 0.04, 0.21, 0.11)] {
            part(at((wide + 0.02) * side, y, from), at((wide + 0.025) * side, y, to), wide, high, WOOL);
        }
        part(at(0.2 * side, 0.2, 0.2), at(0.2 * side, 0.2, 0.33), 0.022, 0.14, STRAW);
        // The front part, with holes for the eyes.
        for (from, to, wide, y, high) in [(-0.2, -0.13, 0.05, 0.16, 0.13), (-0.13, 0.0, 0.066, 0.14, 0.16), (0.0, 0.06, 0.045, 0.17, 0.11)] {
            part(at((wide + 0.004) * side, y, from), at((wide + 0.004) * side, y, to), wide, high, WOOL);
        }
        part(at(0.058 * side, 0.2, -0.205), at(0.058 * side, 0.2, -0.195), 0.03, 0.06, DARK);
        for fan in [-1.0f32, -0.36, 0.3, 0.95] {
            let (s, c) = sin_cos(fan);
            let leg = |r: f32, y: f32| at(side * c * r, y, s * r - 0.05);
            part(leg(0.1, 0.18), leg(0.29, 0.36), 0.03, 0.06, WOOL);
            part(leg(0.29, 0.36), leg(0.45, 0.14), 0.025, 0.05, STRAW);
            part(leg(0.45, 0.14), leg(0.54, 0.005), 0.017, 0.034, WOOL);
        }
    }
    part(at(0.0, 0.13, -0.16), at(0.0, 0.13, 0.4), 0.08, 0.05, SANDSTONE);
}
