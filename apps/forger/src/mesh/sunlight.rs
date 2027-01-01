//! Shadows of mountains beyond the shadow map. The sun rises in the north and
//! sets in the south, so two numbers per place tell when it is hidden there.

use super::{World, FLOATS_PER_VERTEX};
use crate::math::floor;
use crate::world::skyline::GRID;

/// Steps up to `HIGHEST`, the sine of the height of the sun.
const STEPS: f32 = 31.0;
const HIGHEST: f32 = 0.75;
/// No light value of a vertex is as large as this. Without a card for 3D the
/// steps above it are the light of fire instead, see `firelight.rs`.
pub const ABOVE: f32 = 8.0;

/// Put the horizons of a chunk into the light values of its vertices.
pub fn mark(world: &World, cx: i32, cz: i32, vertices: &mut [f32]) {
    let at: [[f32; 2]; 4] = core::array::from_fn(|i| world.horizons(cx + i as i32 % 2, cz + i as i32 / 2));
    if at.iter().all(|h| h[0].max(h[1]) * STEPS < 0.5 * HIGHEST) {
        return;
    }
    for v in vertices.chunks_exact_mut(FLOATS_PER_VERTEX) {
        let place = |v: f32, from: i32| (v / GRID as f32 - from as f32).clamp(0.0, 1.0);
        let (u, w) = (place(v[0], cx), place(v[2], cz));
        let part = |k: usize| {
            let (a, b) = (at[0][k] + (at[1][k] - at[0][k]) * u, at[2][k] + (at[3][k] - at[2][k]) * u);
            floor(((a + (b - a) * w) / HIGHEST * STEPS + 0.5).min(STEPS)) as f32
        };
        if (0.0..ABOVE).contains(&v[5]) {
            v[5] += ABOVE * (part(0) + 32.0 * part(1));
        }
    }
}
