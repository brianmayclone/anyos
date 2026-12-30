//! Nothing that grows floats over the ground, at no level of detail.

use std::collections::HashMap;

use forger_check::block;
use forger_check::math::floor;
use forger_check::mesh::distant::{region, SIDE};
use forger_check::mesh::{Kind, FLOATS_PER_VERTEX};
use forger_check::textures::{slot, ATLAS_COLS, ATLAS_ROWS};
use forger_check::world::World;

mod common;

fn runs(region: &forger_check::mesh::distant::Region, level: usize) -> Vec<&[f32]> {
    let mut all = Vec::new();
    region.index.runs(&[Some(level as u8); (SIDE * SIDE) as usize], Some(level), Kind::Terrain, |first, count| {
        all.extend(region.vertices[first as usize * FLOATS_PER_VERTEX..(first + count) as usize * FLOATS_PER_VERTEX].chunks_exact(3 * FLOATS_PER_VERTEX));
    });
    all
}

fn is_ground(t: &[f32]) -> bool {
    t[3] < 0.0 && t[9] > 0.0099 && t[9] < 0.085
}

/// What the shader of the land adds to the height of a thing, see `VS_TERRAIN`.
fn lift(v: &[f32], level: usize) -> f32 {
    let number = v[6].abs() + v[7].abs() + v[8].abs();
    if number < 1.9 {
        return 0.0;
    }
    let number = (number - 1.5).floor() as i32;
    [(number & 31) as f32 * 0.25 - 4.0, (number >> 5 & 63) as f32 * 0.25 - 8.0, (number >> 11) as f32 * 0.5 - 16.0][level]
}

/// Height of a triangle over a place, if it lies there.
fn over(t: &[f32], [x, z]: [f32; 2]) -> Option<f32> {
    let p = |i: usize| [t[i * 10], t[i * 10 + 1], t[i * 10 + 2]];
    let (a, b, c) = (p(0), p(1), p(2));
    let whole = (b[0] - a[0]) * (c[2] - a[2]) - (c[0] - a[0]) * (b[2] - a[2]);
    if whole.abs() < 1e-4 {
        return None;
    }
    let u = ((x - a[0]) * (c[2] - a[2]) - (c[0] - a[0]) * (z - a[2])) / whole;
    let v = ((b[0] - a[0]) * (z - a[2]) - (x - a[0]) * (b[2] - a[2])) / whole;
    (u >= -1e-4 && v >= -1e-4 && u + v <= 1.0001).then(|| a[1] + (b[1] - a[1]) * u + (c[1] - a[1]) * v)
}

#[test]
fn trunks_stand_in_the_ground_of_every_level() {
    let wood = slot(block::WOOD_LOG);
    let (mut trees, mut floating, mut old, mut worst, mut before) = (0, 0, 0, 0.0f32, 0.0f32);
    for (seed, land) in common::lands().filter(|(seed, _)| *seed != 7) {
        for at in [[0, 0], [3, -2]] {
            let mut world = World::with_land(seed, land);
            world.ensure_chunks_around((at[0] * SIDE + SIDE / 2) * 16, (at[1] * SIDE + SIDE / 2) * 16, SIDE / 2 + 2);
            let region = region(&world, at, true);
            for level in 0..3 {
                let all = runs(&region, level);
                let mut ground: HashMap<[i32; 2], Vec<&[f32]>> = HashMap::new();
                for t in all.iter().filter(|t| is_ground(t)) {
                    let low = |k: usize| (0..3).map(|i| t[i * 10 + k]).fold(f32::MAX, f32::min);
                    let high = |k: usize| (0..3).map(|i| t[i * 10 + k]).fold(f32::MIN, f32::max);
                    for x in floor(low(0)) >> 3..=floor(high(0)) >> 3 {
                        for z in floor(low(2)) >> 3..=floor(high(2)) >> 3 {
                            ground.entry([x, z]).or_default().push(t);
                        }
                    }
                }
                // The lowest points of each trunk.
                let mut feet: HashMap<[i32; 2], (f32, f32)> = HashMap::new();
                for v in all.iter().filter(|t| !is_ground(t)).flat_map(|t| t.chunks_exact(FLOATS_PER_VERTEX)) {
                    let cell = (v[4] * ATLAS_ROWS as f32) as usize * ATLAS_COLS + (-v[3] * ATLAS_COLS as f32) as usize;
                    // Posts and beams of people have no such notes.
                    if v[3] < 0.0 && cell == wood && v[9] == 0.0 && v[6].abs() + v[7].abs() + v[8].abs() > 1.9 {
                        let foot = feet.entry([floor(v[0]), floor(v[2])]).or_insert((f32::MAX, 0.0));
                        if v[1] < foot.0 {
                            *foot = (v[1], lift(v, level));
                        }
                    }
                }
                for ([x, z], (low, lift)) in feet {
                    let place = [x as f32 + 0.5, z as f32 + 0.5];
                    let under = ground.get(&[x >> 3, z >> 3]).into_iter().flatten().filter_map(|t| over(t, place)).fold(f32::MIN, f32::max);
                    if under == f32::MIN {
                        continue;
                    }
                    trees += 1;
                    // The trunk goes two blocks deeper than the exact ground.
                    let gap = low + lift - under;
                    worst = worst.max(gap);
                    floating += (gap > 0.0) as u32;
                    old += (low - under > 0.0) as u32;
                    before = before.max(low - under);
                }
            }
        }
    }
    println!("{trees} trunks, {floating} float (up to {worst} blocks), {old} without their notes (up to {before})");
    assert!(trees > 3000, "only {trees} trunks");
    assert!(floating == 0, "{floating} of {trees} trunks float, up to {worst} blocks high");
}
