//! Rivers: where they run, and how their water moves.

use super::{mix, smooth};
use crate::math::{length, scale, V3};
use crate::noise::noise2d;

/// Blocks a second in the middle of a river.
const FAST: f32 = 1.7;

/// A river winds along the line where this field is zero.
pub(super) fn stream(seed: u32, wx: i32, wz: i32) -> f32 {
    // Every field looks at another part of the noise.
    let at = |k: u32, scale: f32| {
        let n = mix(seed ^ k.wrapping_mul(0x9E37_79B9));
        (wx as f32 * scale + (n & 1023) as f32 + 0.37, wz as f32 * scale + (n >> 10 & 1023) as f32 + 0.71)
    };
    let noise = |k, scale| {
        let (x, z) = at(k, scale);
        noise2d(x, z)
    };
    let (x, z) = at(10, 0.0021);
    let bend = 0.16;
    noise2d(x + noise(11, 0.009) * bend, z + noise(12, 0.009) * bend)
}

/// How the water of a river moves here, in blocks a second. It follows the
/// line and is slow at the banks. Zero away from rivers.
pub fn current(seed: u32, x: i32, z: i32) -> V3 {
    let strength = 1.0 - smooth(0.012, 0.036, stream(seed, x, z).abs());
    if strength <= 0.0 {
        return [0.0; 3];
    }
    let slope = |dx: i32, dz: i32| stream(seed, x + dx, z + dz) - stream(seed, x - dx, z - dz);
    let along = [-slope(0, 3), 0.0, slope(3, 0)];
    let steep = length(along);
    if steep < 1e-6 { [0.0; 3] } else { scale(along, strength * FAST / steep) }
}
