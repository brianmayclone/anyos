//! Cacti: a ribbed column with a dome, and arms on the older ones.

use super::vegetation::{floor, hash, unit};
use super::{block, push_vertex, textures, Vec, World};
use crate::math::{add, cross, normalize, scale, sin_cos, V3};

/// Points around a stem, every second one is the back of a rib. The tile has
/// eight ribs as well.
const AROUND: usize = 16;

/// One ring of a stem. `way` is the direction it grows in, `flat` a
/// horizontal one across.
#[derive(Clone, Copy)]
struct Ring {
    middle: V3,
    way: V3,
    flat: V3,
    radius: f32,
    /// How far the surface looks along the way.
    tilt: f32,
}

/// Lowest cell and height of a cactus that stands free, judged from its top.
/// Others, that somebody built into something, stay blocks. The lowest cell
/// may lean against a slope.
pub(super) fn column(world: &World, [x, y, z]: [i32; 3]) -> Option<(i32, i32)> {
    // The crown of a tree may hang over it or touch it.
    let above = world.get_block(x, y + 1, z);
    if above != block::AIR && !block::is_leaves(above) {
        return None;
    }
    let mut base = y;
    while world.get_block(x, base - 1, z) == block::CACTUS {
        base -= 1;
    }
    // A steep slope beside it is no wall that somebody built.
    let free = |y| {
        [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().all(|(dx, dz)| {
            let beside = world.get_block(x + dx, y, z + dz);
            matches!(beside, block::AIR | block::CACTUS) || block::is_leaves(beside) || crate::relief::Column::of(world, x + dx, z + dz).cell().is_some_and(|top| y <= top)
        })
    };
    (block::is_solid(world.get_block(x, base - 1, z)) && (base + 1..=y).all(free)).then_some((base, y + 1 - base))
}

/// The top of the column that a cell belongs to.
pub(super) fn top(world: &World, [x, mut y, z]: [i32; 3]) -> [i32; 3] {
    while world.get_block(x, y + 1, z) == block::CACTUS {
        y += 1;
    }
    [x, y, z]
}

/// `ground` is what it stands on where that is level. On a slope it goes on
/// down into the land, which `Ground::below_trees` closes.
pub(super) fn cactus(out: &mut Vec<f32>, [x, base, z]: [i32; 3], tall: i32, ground: Option<block::Id>) {
    let seed = hash(x, base, z);
    let foot = [x as f32 + 0.5, base as f32, z as f32 + 0.5];
    let length = tall as f32 - 0.25 + unit(seed, 0) * 0.35;
    let radius = if tall == 1 { 0.42 } else { 0.31 + unit(seed, 8) * 0.06 };
    let up = [0.0, 1.0, 0.0];
    let straight = |s: f32| (add(foot, [0.0, s, 0.0]), up);
    stem(out, straight, [1.0, 0.0, 0.0], length, radius, true);
    if tall >= 3 {
        for arm in 0..1 + (seed >> 5 & 1) {
            let (sin, cos) = sin_cos((unit(seed, 16) + arm as f32 * 0.44) * core::f32::consts::TAU);
            let out_of = [cos, 0.0, sin];
            let start = add(foot, [0.0, length * (0.36 + 0.17 * arm as f32), 0.0]);
            // Straight out, a quarter of a circle, then up.
            const BEND: f32 = 0.26;
            let (first, turn) = (radius + 0.05, BEND * core::f32::consts::FRAC_PI_2);
            let path = move |s: f32| {
                let (sin, cos) = sin_cos((s - first).clamp(0.0, turn) / BEND);
                let far = s.min(first) + BEND * sin;
                let high = BEND * (1.0 - cos) + (s - first - turn).max(0.0);
                (add(start, add(scale(out_of, far), [0.0, high, 0.0])), add(scale(out_of, cos), [0.0, sin, 0.0]))
            };
            let grown = length * (0.26 + 0.2 * unit(seed, 11 + arm * 7));
            stem(out, path, [sin, 0.0, -cos], first + turn + grown, radius * 0.62, false);
        }
    }
    match ground {
        Some(ground) => floor(out, [x, base, z], ground),
        None => {
            let ring = |s: f32| (s, Ring { middle: add(foot, [0.0, s, 0.0]), way: up, flat: [1.0, 0.0, 0.0], radius: radius * 0.86, tilt: 0.0 });
            for s in [-2.0, -1.0] {
                join(out, ring(s), ring(s + 1.0));
            }
        }
    }
}

/// A stem along a path with a round end.
fn stem(out: &mut Vec<f32>, path: impl Fn(f32) -> (V3, V3), flat: V3, length: f32, radius: f32, rooted: bool) {
    // Shares of the dome, which is as high as it is wide.
    const DOME: [(f32, f32); 4] = [(0.45, 0.893), (0.75, 0.661), (0.93, 0.367), (1.0, 0.0)];
    let ring = |s: f32, share: f32, tilt: f32| {
        let (middle, way) = path(s);
        Ring { middle, way, flat, radius: radius * share, tilt }
    };
    let side = length - radius;
    let steps = ((side * 3.0) as usize).max(1);
    let mut rings: Vec<(f32, Ring)> = Vec::with_capacity(steps + 5);
    for i in 0..=steps {
        let s = side * i as f32 / steps as f32;
        // Narrower at the ground, and never quite even.
        let share = if rooted { 0.86 + 0.14 * (s * 1.6).min(1.0) } else { 1.0 };
        rings.push((s, ring(s, share, 0.0)));
    }
    rings.extend(DOME.map(|(high, wide)| (side + radius * high, ring(side + radius * high, wide, high))));
    for pair in rings.windows(2) {
        join(out, pair[0], pair[1]);
    }
}

fn join(out: &mut Vec<f32>, (from, low): (f32, Ring), (to, high): (f32, Ring)) {
    let (u0, v0, u1, v1) = textures::block_uv(block::CACTUS);
    // A piece stays on one tile.
    let start = (from - from as i32 as f32).min(1.0 - (to - from).min(1.0));
    for i in 0..AROUND {
        for (next, upper) in [(0, false), (0, true), (1, true), (0, false), (1, true), (1, false)] {
            let (ring, along) = if upper { (high, start + to - from) } else { (low, start) };
            let k = i + next;
            let (sin, cos) = sin_cos((k % AROUND) as f32 * core::f32::consts::TAU / AROUND as f32);
            let radial = add(scale(ring.flat, cos), scale(cross(ring.flat, ring.way), sin));
            let back = k % 2 == 1;
            let at = add(ring.middle, scale(radial, ring.radius * if back { 1.0 } else { 0.83 }));
            let normal = normalize(add(radial, scale(ring.way, ring.tilt * 1.6)));
            let u = u0 + (u1 - u0) * k as f32 / AROUND as f32;
            push_vertex(out, at, (-u, v1 + (v0 - v1) * along.min(1.0)), if back { 1.0 } else { 0.62 }, normal, 0.0);
        }
    }
}
