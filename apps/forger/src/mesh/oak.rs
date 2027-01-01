//! An oak forks into several unequal fans. The same tips survive in the distance.

use super::vegetation::{hash, tree_column_for, unit};
use super::{block, foliage, Vec, World};
use crate::math::*;

/// Farthest leaves from their trunk.
const REACH: i32 = 2;
/// The highest wood of the tree in this column, if its leaves are around `y`.
fn crown(world: &World, x: i32, y: i32, z: i32, detailed: bool) -> Option<i32> {
    // A trunk beside another trunk or a building can keep its block
    // shape. Its crown still branches if it has a natural cap and stem.
    for top in y - 2..=y + 3 {
        if world.get_block(x, top, z) != block::LEAVES || world.get_block(x, top - 1, z) != block::WOOD_LOG {
            continue;
        }
        if tree_column_for(world, x, top - 1, z, detailed).is_some() {
            return Some(top);
        }
        if world.get_block(x, top + 1, z) != block::LEAVES || !(1..=3).all(|d| world.get_block(x, top - d, z) == block::WOOD_LOG) {
            continue;
        }
        let mut foot = top - 3;
        while top - foot < 16 && world.get_block(x, foot - 1, z) == block::WOOD_LOG {
            foot -= 1;
        }
        if crate::relief::grown(world.get_block(x, foot - 1, z))
            && [(1, 0), (0, 1)]
                .into_iter()
                .any(|(dx, dz)| [-1, 1].into_iter().all(|i| world.get_block(x + dx * i, top, z + dz * i) == block::LEAVES))
        {
            return Some(top);
        }
    }
    None
}

/// Whether these leaves are part of a tree with a trunk.
pub fn grown(world: &World, at: [i32; 3]) -> bool {
    belongs(world, at, foliage::fine() && !foliage::bare())
}

pub fn belongs(world: &World, [x, y, z]: [i32; 3], detailed: bool) -> bool {
    (0..25).any(|i| {
        let (tx, tz) = (x + i % 5 - REACH, z + i / 5 - REACH);
        let Some(top) = crown(world, tx, y, tz, detailed) else { return false };
        let offset = [(x - tx) as f32, (y - top) as f32, (z - tz) as f32];
        reach(world, [tx, top, tz], offset) == offset
    })
}

/// The branches share a spread and a slight lean in both meshes. Broad
/// trees have a flatter top, others stand a little taller on one side.
fn habit(seed: u32) -> V3 {
    let spread = unit(seed, 0) - 0.5;
    [1.0 + 0.32 * spread, 1.0 - 0.34 * spread, 0.37 * (unit(seed, 24) - 0.5)]
}

/// The highest leaves over every trunk in this chunk.
fn tops(world: &World, cx: i32, cz: i32, detailed: bool, mut each: impl FnMut([i32; 3])) {
    let Some(chunk) = world.chunks.get(&(cx, cz)) else { return };
    for (x, z) in (0..16).flat_map(|x| (0..16).map(move |z| (x, z))) {
        for y in 2..=chunk.max_y {
            if chunk.get(x, y, z) != block::LEAVES || chunk.get(x, y - 1, z) != block::WOOD_LOG {
                continue;
            }
            let at = [cx * 16 + x as i32, y as i32, cz * 16 + z as i32];
            if crown(world, at[0], at[1], at[2], detailed).is_some() {
                each(at);
            }
        }
    }
}

/// All trees whose trunk is in this chunk. The boughs around the eye are `bare`
/// where nobody draws the shoots, and carry single leaves in their place then.
pub fn build(out: &mut Vec<f32>, sprays: &mut foliage::Sprays, world: &World, cx: i32, cz: i32, far: bool, bare: bool) {
    let detailed = !far && !bare && foliage::fine();
    tops(world, cx, cz, detailed, |at| {
        let from = out.len();
        let shoots = [sprays.main.len(), sprays.close.len()];
        if detailed {
            fine(out, sprays, world, at);
        } else {
            canopy(out, sprays, world, at, far, bare);
        }
        if !far {
            let trunk = [at[0] as f32 + 0.5, at[2] as f32 + 0.5];
            for part in [&mut out[from..], &mut sprays.main[shoots[0]..], &mut sprays.close[shoots[1]..]] {
                foliage::sway(part, trunk, at[1] as f32, 1.0);
            }
        }
        if far {
            super::distant::root(&mut out[from..], at[0], at[2]);
        }
    });
}

/// The same trees at the horizon: each crown is one hull around its boughs.
pub fn hulls(out: &mut Vec<f32>, world: &World, cx: i32, cz: i32) {
    tops(world, cx, cz, false, |at| {
        let from = out.len();
        hull(out, world, at);
        super::distant::root(&mut out[from..], at[0], at[2]);
    });
}

fn hull(out: &mut Vec<f32>, world: &World, at: [i32; 3]) {
    let seed = hash(at[0], at[1], at[2]);
    let [spread, height, lean] = habit(seed);
    let origin = at.map(|a| a as f32 + 0.5);
    let hue = 0.69 + 0.31 * unit(seed, 12);
    let rim: [V3; 5] = core::array::from_fn(|i| {
        let (dz, dx) = sin_cos(-(i as f32) * 1.2566 - unit(seed, 8) * 6.28);
        let own = hash(seed as i32, i as i32, 745);
        let r = (2.1 + 0.5 * unit(own, 0)) * spread;
        let rise = (-0.9 + 0.9 * unit(own, 16)) * height;
        add(origin, reach(world, at, [dx * r + lean * rise, rise, dz * r]))
    });
    let tip = |rise: f32| add(origin, [lean * rise, rise, 0.]);
    foliage::cone(out, &rim, tip(1.7 * height), block::LEAVES, hue);
    let mut below = rim;
    below.reverse();
    foliage::cone(out, &below, tip(-2.2 * height), block::LEAVES, hue * 0.8);
}

/// Start inside the first leaf above the trunk. Stop just inside the first
/// empty or foreign cell, even when the ray only clips a corner of it.
fn reach(world: &World, mut at: [i32; 3], offset: V3) -> V3 {
    let step = offset.map(|v| if v < 0.0 { -1 } else { 1 });
    let stride = offset.map(|v| 1.0 / v.abs());
    let mut next = stride.map(|v| v * 0.5);
    loop {
        let t = next[0].min(next[1]).min(next[2]);
        if t >= 1.0 {
            return offset;
        }
        for axis in 0..3 {
            if next[axis] == t {
                at[axis] += step[axis];
                next[axis] += stride[axis];
            }
        }
        if !matches!(world.get_block(at[0], at[1], at[2]), block::LEAVES | block::WOOD_LOG) {
            return scale(offset, t * 0.98);
        }
    }
}

/// The full crown for a strong card, with the same habit.
fn fine(out: &mut Vec<f32>, sprays: &mut foliage::Sprays, world: &World, at: [i32; 3]) {
    let [x, y, z] = at;
    let seed = hash(x, y, z);
    let mut base = y - 1;
    while y - base < 16 && world.get_block(x, base - 1, z) == block::WOOD_LOG {
        base -= 1;
    }
    let bole = super::bole::Bole::new([x, base, z], y, false);
    // A wild nest hangs against the underside of a leaf cell. Sparse
    // sprays no longer fill that cell. Give the nest a supporting limb
    // even when a random fork misses it. Read actual cells after edits.
    for (nx, nz) in [(x + 1, z), (x - 1, z), (x, z + 1), (x, z - 1)] {
        for h in base + 1..y {
            if block::item(world.get_block(nx, h, nz)) == block::NEST
                && world.get_block(nx, h + 1, nz) == block::LEAVES
            {
                let top = (h + 1) as f32;
                let start = bole.attachment(top - 0.1);
                let end = [nx as f32 + 0.5, top - 0.04, nz as f32 + 0.5];
                super::bole::bough(out, start, end, 0.22, 0.092, 0.043);
            }
        }
    }
    super::crowns::Oak {
        world,
        at,
        bole,
        habit: habit(seed),
        hue: 0.78 + 0.27 * unit(seed, 12),
        tone: 0.60 + 0.06 * unit(seed, 16),
        bloom: world.in_flower(x, z),
    }
    .build(out, sprays, reach);
}

/// Whether leaves hang at the side of a tree where no bough gets to them.
pub fn beside(world: &World, [x, y, z]: [i32; 3]) -> bool {
    (0..49).any(|i| crown(world, x + i % 7 - 3, y, z + i / 7 - 3, true).is_some())
}

fn canopy(out: &mut Vec<f32>, sprays: &mut foliage::Sprays, world: &World, at: [i32; 3], far: bool, bare: bool) {
    let [x, y, z] = at;
    let seed = hash(x, y, z);
    let [spread, height, lean] = habit(seed);
    let origin = at.map(|a| a as f32 + 0.5);
    let hue = 0.69 + 0.31 * unit(seed, 12);
    let tone = 0.60 + 0.10 * unit(seed, 16);
    let bloom = world.in_flower(x, z);
    // Rotate successive boughs away from one another. Each one forks
    // around its own centre rather than filling a shared spherical shell.
    for i in 0..15 {
        let own = hash(seed as i32, i, 745);
        let (dz, dx) = sin_cos(i as f32 * 2.400 + unit(seed, 8) * 6.28 + unit(own, 8) * 0.43);
        let tier = i as f32 / 14.;
        let r = (1.75 + 0.54 * unit(own, 0)) * spread * (1. - tier * tier * 0.91);
        let rise = (-1.75 + 2.92 * tier + 0.66 * (unit(own, 16) - 0.5)) * height;
        let delta = reach(world, at, [dx * r + lean * rise, rise, dz * r]);
        let extent = length(delta);
        // Even a diagonal reaches its first cell wall before 0.87.
        // Leave just one small shoot on an isolated cap.
        if (extent < 0.87 || (delta[0].abs() < 0.5 && delta[2].abs() < 0.5 && delta[1] < 0.)) && i != 14 {
            continue;
        }
        let fork = add(origin, scale(delta, 0.83));
        let base = add(origin, [0., -2.84 + 2.35 * tier, 0.]);
        let knee = add(add(base, scale(sub(fork, base), 0.50)), [-dz * 0.24, 0.19, dx * 0.24]);
        if !far {
            foliage::wood(out, base, knee, 0.10, 0.067);
            foliage::wood(out, knee, fork, 0.078, 0.035);
        }
        let radial = normalize([delta[0], rise * 0.6 + 0.41, delta[2]]);
        let size = (0.91 + 0.25 * unit(own, 24)) * (extent * 0.73).min(1.0);
        if far {
            // Each branch keeps its own mass and gaps against the sky.
            let side = [-dz, 0., dx];
            let top = normalize(cross(radial, side));
            for across in [side, top, scale(side, -1.), scale(top, -1.)] {
                foliage::fold(
                    out,
                    sub(fork, scale(radial, size * 0.68)),
                    scale(radial, size * 1.6),
                    scale(across, size * 0.95),
                    block::LEAVES,
                    hue,
                );
            }
            if bloom {
                foliage::bloom(out, add(fork, scale(radial, size * 0.92)), radial, hash(own as i32, 0, 147), true);
            }
            continue;
        }
        for j in 0..5 {
            let twig = hash(own as i32, j, 147);
            let (s, c) = sin_cos(2.40 * j as f32 + unit(own, 16) * 6.28);
            let off = scale([-dz * c, s, dx * c], if j == 0 { 0.15 } else { 0.68 * size });
            let centre = add(origin, reach(world, at, add(delta, off)));
            let root = add(fork, scale(sub(centre, fork), 0.7));
            let outward = normalize(add(radial, scale(off, 1.58)));
            let light = hue * (0.72 + 0.16 * tier + 0.22 * unit(twig, 0));
            {
                foliage::wood(out, fork, root, 0.031, 0.);
                let along = scale(outward, 0.60 * size);
                let side = scale(normalize(cross(along, [0., 1., 0.1])), 0.20 * size);
                foliage::heart(out, sub(root, scale(along, 0.18)), along, side, block::LEAVES, light * 0.57, !bare);
                if bloom && j == 0 {
                    foliage::bloom(out, add(root, scale(along, 0.82)), outward, twig, false);
                }
            }
            let count = if cfg!(target_family = "wasm") { 2 } else { 3 };
            for k in 0..count {
                let key = hash(twig as i32, k, 917);
                let (b, a) = sin_cos(k as f32 * 2.4 + unit(twig, 16) * 6.28);
                let axis = normalize(add(scale(outward, 0.66), [a, unit(key, 0) * 1.6 - 0.64, b]));
                let flat = normalize(cross(axis, [0., 1., 0.]));
                let (sn, cs) = sin_cos(unit(key, 8) * 3.14);
                let long = (0.70 + unit(key, 16) * 0.40) * size;
                let side = scale(add(scale(flat, cs), scale(cross(axis, flat), sn)), long * 0.59);
                let along = scale(axis, long);
                if bare {
                    // From below as well as from above, as single faces are culled.
                    let side = if k % 2 == 0 { side } else { scale(side, -1.) };
                    foliage::sprig(out, sub(root, scale(along, 0.18)), along, side, block::LEAVES, light, key);
                    continue;
                }
                foliage::spray(
                    if k < 2 { &mut sprays.main } else { &mut sprays.close },
                    sub(root, scale(along, 0.18)),
                    along,
                    side,
                    outward,
                    key,
                    tone,
                    light,
                );
            }
        }
    }
}

#[test]
fn branches_stop_at_missing_leaves() {
    use crate::world::Chunk;
    let mut world = World::new(1);
    let mut chunk = Chunk::new();
    for x in 6..=10 {
        for z in 6..=10 {
            for y in 78..=81 {
                chunk.set(x, y, z, block::LEAVES);
            }
        }
    }
    world.chunks.insert((0, 0), chunk);
    let at = [8, 80, 8];
    let (mut out, mut cards) = (Vec::new(), foliage::Sprays::default());
    canopy(&mut out, &mut cards, &world, at, false, false);
    assert!(!cards.main.is_empty() && !out.is_empty());
    assert!(out.chunks_exact(super::FLOATS_PER_VERTEX).all(|p| p[3] >= -1.0));
    assert!(cards.main.chunks_exact(super::FLOATS_PER_VERTEX).all(|p| p[3] < -2.0 && p[4] < 0.5));
    let side = [2.4, 0.0, 0.0];
    assert_eq!(reach(&world, at, side), side);
    world.set_block(9, 80, 8, block::AIR);
    assert!(reach(&world, at, side)[0] < 0.5);
}

#[test]
fn a_cut_separates_a_leaf_cell_from_the_branch() {
    use crate::world::Chunk;
    let mut world = World::new(1);
    let mut chunk = Chunk::new();
    chunk.set(8, 79, 8, block::GRASS);
    for y in 80..85 {
        chunk.set(8, y, 8, block::WOOD_LOG);
    }
    for x in 8..11 {
        chunk.set(x, 85, 8, block::LEAVES);
    }
    world.chunks.insert((0, 0), chunk);
    assert!(grown(&world, [10, 85, 8]));
    world.set_block(9, 85, 8, block::AIR);
    assert!(!grown(&world, [10, 85, 8]));
    let mut cards = foliage::Sprays::default();
    build(&mut Vec::new(), &mut cards, &world, 0, 0, false, false);
    assert!(!cards.main.is_empty());
    assert!(cards.main.chunks_exact(super::FLOATS_PER_VERTEX).all(|p| length(sub([p[0], p[1], p[2]], [8.5, 85.5, 8.5])) < 1.6));
}

#[test]
fn neighbouring_trunks_keep_their_own_crowns() {
    use crate::world::Chunk;
    let mut world = World::new(1);
    let mut chunk = Chunk::new();
    for x in 7..=8 {
        chunk.set(x, 79, 8, block::GRASS);
        for y in 80..85 {
            chunk.set(x, y, 8, block::WOOD_LOG);
        }
        for z in 7..=9 {
            chunk.set(x, 85, z, block::LEAVES);
        }
        chunk.set(x, 86, 8, block::LEAVES);
    }
    world.chunks.insert((0, 0), chunk);
    for x in 7..=8 {
        assert_eq!(crown(&world, x, 85, 8, false), Some(85));
    }
    world.set_block(8, 86, 8, block::AIR);
    assert_eq!(crown(&world, 8, 85, 8, true), Some(85));
    world.set_block(8, 84, 8, block::AIR);
    assert_eq!(crown(&world, 8, 85, 8, false), None);
}

#[test]
fn lakeside_oaks_flower_in_both_meshes() {
    use crate::world::Chunk;
    let mut world = World::with_land(1, crate::land::NEWEST);
    let [x, _, z] = world.lines.cove().unwrap().pos;
    // A trunk at a chunk centre behind the bench, towards the meadow.
    let (cx, cz) = (x >> 4, (z - 12) >> 4);
    let mut chunk = Chunk::new();
    chunk.set(8, 79, 8, block::GRASS);
    for y in 80..85 {
        chunk.set(8, y, 8, block::WOOD_LOG);
    }
    for y in 85..=86 {
        for x in 6..=10 {
            for z in 6..=10 {
                chunk.set(x, y, z, block::LEAVES);
            }
        }
    }
    world.chunks.insert((cx, cz), chunk);
    let sizes = |world: &World| {
        [false, true].map(|far| {
            let mut out = Vec::new();
            build(&mut out, &mut foliage::Sprays::default(), world, cx, cz, far, false);
            assert!(!out.is_empty());
            out.len()
        })
    };
    let [near, far] = sizes(&world);
    world.bloom_at_the_lake(true);
    let [close, distant] = sizes(&world);
    assert!(distant > far && close > near && distant - far < close - near);
    world.bloom_at_the_lake(false);
    assert_eq!(sizes(&world), [near, far]);
}

#[test]
fn the_nest_hangs_from_a_branch_only_while_its_perch_exists() {
    let mut world = World::new(0);
    let mut chunk = crate::world::Chunk::new();
    chunk.set(8, 3, 8, block::GRASS);
    for y in 4..10 {
        chunk.set(8, y, 8, block::WOOD_LOG);
    }
    chunk.set(8, 10, 8, block::LEAVES);
    chunk.set(9, 8, 8, block::LEAVES);
    chunk.set(9, 7, 8, block::NEST + block::COMBS as block::Id);
    chunk.survey();
    world.chunks.insert((0, 0), chunk);
    let mesh = |w: &World| {
        let mut out = Vec::new();
        fine(&mut out, &mut foliage::Sprays::default(), w, [8, 10, 8]);
        out
    };
    assert_eq!(crown(&world, 8, 10, 8, true), Some(10));
    let full = mesh(&world);
    // The top ring of the paper nest is 0.19 blocks wide on either side.
    assert!(full.chunks_exact(super::FLOATS_PER_VERTEX).any(|p| {
        (7.84..=8.0).contains(&p[1]) && (p[0] - 9.5).abs() < 0.19 && (p[2] - 8.5).abs() < 0.19
    }));
    world.set_block(9, 7, 8, block::NEST);
    assert_eq!(mesh(&world), full);
    world.set_block(9, 7, 8, block::AIR);
    assert!(mesh(&world).len() < full.len(), "no branch reaches the nest");
    world.set_block(9, 8, 8, block::AIR);
    let cut = mesh(&world);
    world.set_block(9, 7, 8, block::NEST);
    assert_eq!(mesh(&world), cut);
}
