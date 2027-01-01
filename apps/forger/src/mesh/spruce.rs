//! Hanging shoots around the trunk. Each tier follows its surviving needle cells.
use super::vegetation::{hash, unit, RING};
use super::{block, foliage, Vec, World};
use crate::math::*;
use core::f32::consts::PI;

/// Farthest layer of needles from its trunk.
pub const REACH: i32 = 3;
/// One spoke toward each neighbour, shared by both levels of detail.
const SIDES: usize = 8;

/// Whether the needles or the wood of a cell belong to the middle of a spruce.
fn stem(world: &World, x: i32, y: i32, z: i32) -> bool {
    match world.get_block(x, y, z) {
        // A trunk in needles, and no wall beside them.
        block::WOOD_LOG => {
            (-2..=3).any(|up| world.get_block(x, y + up, z) == block::NEEDLES)
                || (1..8)
                    .find(|up| world.get_block(x, y + up, z) != block::WOOD_LOG)
                    .is_some_and(|up| world.get_block(x, y + up, z) == block::NEEDLES)
        }
        block::NEEDLES => (1..=2).any(|down| world.get_block(x, y - down, z) == block::WOOD_LOG),
        _ => false,
    }
}

/// Whether these needles belong to a spruce with a trunk.
pub fn grown(world: &World, [x, y, z]: [i32; 3]) -> bool {
    if stem(world, x, y, z) {
        return true;
    }
    (1..=REACH).any(|r| {
        (-r..r).any(|k| {
            [(r, k), (-k, r), (-r, -k), (k, -r)].into_iter().any(|(dx, dz)| {
                if dx.abs() + dz.abs() > REACH + 1 || !stem(world, x + dx, y, z + dz) {
                    return false;
                }
                // A cell beside a spoke belongs to it only while that branch
                // still reaches it. After a cut, draw stray needles as ordinary
                // leaf cells rather than hiding them with the missing bough.
                let step = |d: i32| if d.abs() == r { d.signum() } else { 0 };
                (1..=r).all(|t| world.get_block(x + dx - step(dx) * t, y, z + dz - step(dz) * t) == block::NEEDLES)
            })
        })
    })
}

/// Follow the ray from the middle of the trunk to the first missing cell.
/// Step at cell boundaries, crossing both axes together at a corner.
fn extent(world: &World, at: [i32; 3], dir: [f32; 2]) -> f32 {
    span(world, at, dir, false)
}

// Blend alternating wide and narrow whorls only through untouched air.
// Always require needles next to the stem on the spoke's own layer.
fn span(world: &World, [x, y, z]: [i32; 3], [dx, dz]: [f32; 2], blend: bool) -> f32 {
    let (sx, sz) = (if dx < 0.0 { -1 } else { 1 }, if dz < 0.0 { -1 } else { 1 });
    let (step_x, step_z) = (1.0 / dx.abs().max(0.001), 1.0 / dz.abs().max(0.001));
    let (mut next_x, mut next_z) = (0.5 * step_x, 0.5 * step_z);
    let (mut i, mut j) = (0, 0);
    let mut found = false;
    let mut edge = None;
    loop {
        let r = next_x.min(next_z);
        if r == next_x {
            i += 1;
            next_x += step_x;
        }
        if r == next_z {
            j += 1;
            next_z += step_z;
        }
        let a = x + sx * i;
        let b = z + sz * j;
        if i.max(j) > REACH || i + j > REACH + 1 {
            return edge.map_or(r, |start: f32| start.max(r * 0.86));
        }
        let id = world.get_block(a, y, b);
        if id != block::NEEDLES {
            if !found { return 0.0; }
            if !blend || id != block::AIR || world.modifications.contains_key(&(a, y, b))
                || ![-1, 1].iter().any(|dy| world.get_block(a, y + dy, b) == block::NEEDLES) {
                return edge.map_or(r, |start| start.max(r * 0.86));
            }
            edge.get_or_insert(r);
        }
        found = true;
    }
}

/// All spruces whose trunk is in this chunk, see `oak::build`.
pub fn build(out: &mut Vec<f32>, cards: &mut foliage::Sprays, world: &World, cx: i32, cz: i32, far: bool, bare: bool) {
    let Some(chunk) = world.chunks.get(&(cx, cz)) else { return };
    let whole = !bare && foliage::fine() && (!far || !foliage::bare());
    for (x, z) in (0..16).flat_map(|x| (0..16).map(move |z| (x, z))) {
        let (wx, wz) = (cx * 16 + x as i32, cz * 16 + z as i32);
        let from = out.len();
        let shoots = [cards.main.len(), cards.close.len()];
        if whole {
            runs(world, chunk, [x, z], [wx, wz], |low, top| fine(out, cards, world, [wx, low, wz], top, far));
        } else {
            for y in 1..=chunk.max_y {
                if matches!(chunk.get(x, y, z), block::WOOD_LOG | block::NEEDLES) && stem(world, wx, y as i32, wz) {
                    layer(out, cards, world, [wx, y as i32, wz], far, bare);
                }
            }
        }
        if far {
            super::distant::root(&mut out[from..], wx, wz);
        } else {
            // Its boughs are stiffer than those of an oak.
            for part in [&mut out[from..], &mut cards.main[shoots[0]..], &mut cards.close[shoots[1]..]] {
                foliage::sway(part, [wx as f32 + 0.5, wz as f32 + 0.5], f32::MAX, 0.7);
            }
        }
    }
}

/// The same trees at the horizon: a few cones on top of each other.
pub fn hulls(out: &mut Vec<f32>, world: &World, cx: i32, cz: i32) {
    let Some(chunk) = world.chunks.get(&(cx, cz)) else { return };
    for (x, z) in (0..16).flat_map(|x| (0..16).map(move |z| (x, z))) {
        let (wx, wz) = (cx * 16 + x as i32, cz * 16 + z as i32);
        let from = out.len();
        runs(world, chunk, [x, z], [wx, wz], |low, top| cones(out, world, [wx, low, wz], top));
        super::distant::root(&mut out[from..], wx, wz);
    }
}

/// Each tree in a column, from its lowest boughs up to its last cell.
fn runs(world: &World, chunk: &crate::world::Chunk, [x, z]: [usize; 2], [wx, wz]: [i32; 2], mut each: impl FnMut(i32, i32)) {
    let mut low = None;
    for y in 1..=chunk.max_y as i32 + 1 {
        let wood = matches!(chunk.get(x, y as usize, z), block::WOOD_LOG | block::NEEDLES) && stem(world, wx, y, wz);
        // A shoot has needles of its own, even without boughs around it.
        let green = || chunk.get(x, y as usize, z) == block::NEEDLES || RING.iter().any(|d| extent(world, [wx, y, wz], *d) > 0.);
        if low.is_none() && wood && green() {
            low = Some(y);
        }
        if !wood {
            if let Some(low) = low.take() {
                each(low, y - 1);
            }
        }
    }
}

/// The full tree for a strong card.
fn fine(out: &mut Vec<f32>, cards: &mut foliage::Sprays, world: &World, [x, low, z]: [i32; 3], top: i32, far: bool) {
    let mut end = top;
    while top - end < 2 && end > 0 && world.get_block(x, end, z) != block::WOOD_LOG {
        end -= 1;
    }
    let mut base = end;
    while end - base < 16 && world.get_block(x, base - 1, z) == block::WOOD_LOG {
        base -= 1;
    }
    let bole = super::bole::Bole::new([x, base, z], end + 1, true);
    let leader = world.get_block(x, top, z) == block::NEEDLES;
    super::crowns::spruce(out, cards, [x, low, z], top, &bole, leader, far, |y, d| span(world, [x, y, z], d, true));
}

/// From the lowest boughs up to the last cell of needles.
fn cones(out: &mut Vec<f32>, world: &World, [x, low, z]: [i32; 3], top: i32) {
    let tree = hash(x, 11, z);
    let light = 0.72 + 0.27 * unit(tree, 8);
    let many = ((top - low + 3) / 4).max(1);
    let level = |i: i32| low + (top - low) * i / many;
    for i in 0..many {
        let (y, next) = (level(i), level(i + 1));
        let rim: [V3; 5] = core::array::from_fn(|k| {
            let (dz, dx) = sin_cos(-(k as f32) * 1.2566 - unit(tree, 0) * 6.28 - i as f32 * 0.6);
            // The widest of the layers up to the next cone.
            let wide = (y..next.max(y + 1)).map(|y| extent(world, [x, y, z], [dx, dz])).fold(0.6, f32::max);
            [x as f32 + 0.5 + dx * wide * 0.92, y as f32 + 0.2, z as f32 + 0.5 + dz * wide * 0.92]
        });
        let tip = if i + 1 != many {
            next as f32 + 1.6
        } else if foliage::fine() && !foliage::bare() && world.get_block(x, top, z) == block::NEEDLES {
            super::crowns::spruce_tip(top, tree)
        } else {
            top as f32 + 1.4
        };
        foliage::cone(out, &rim, [x as f32 + 0.5, tip, z as f32 + 0.5], block::NEEDLES, light);
    }
}

fn layer(out: &mut Vec<f32>, cards: &mut foliage::Sprays, world: &World, at: [i32; 3], far: bool, bare: bool) {
    let [x, y, z] = at;
    let seed = hash(x, y, z);
    let tree = hash(x, 11, z);
    let shoot = world.get_block(x, y, z) == block::NEEDLES;
    let tip = shoot && world.get_block(x, y + 1, z) == block::AIR;
    let mut reach = RING.map(|d| extent(world, at, d));
    if !shoot && reach.iter().all(|&r| r == 0.) {
        return;
    }
    let narrow = (0..SIDES).all(|i| if i % 2 == 0 { reach[i] == 1.5 } else { reach[i] == 0. });
    let centre = [x as f32 + 0.5, y as f32 + 0.48, z as f32 + 0.5];
    if shoot && !far {
        let mut start = sub(centre, [0., 1., 0.]);
        // Meet the top of the leaning trunk, even when it is thinner
        // than the offset from its column centre.
        if let Some((base, top)) = super::vegetation::tree_column(world, x, y - 1, z) {
            let lean = hash(x, base, z);
            start = [centre[0] + (unit(lean, 0) - 0.5) * 0.33, top as f32 - 0.10, centre[2] + (unit(lean, 8) - 0.5) * 0.33];
        }
        foliage::wood(out, start, centre, 0.067, 0.040);
    }
    let dressed = !far && !bare;
    let tone = 0.39 + 0.10 * unit(tree, 24);
    let light = 0.85 + 0.32 * unit(tree, 8);
    if tip {
        // One upright leader, above the shorter and wider last whorl.
        // Its folded core stays pointed in shadows and at a distance.
        let foot = sub(centre, [0., 0.34, 0.]);
        let axis = [0.09 * (unit(tree, 0) - 0.5), 1.13 + 0.25 * unit(tree, 16), 0.];
        for i in 0..3 {
            let (s, c) = sin_cos(i as f32 * (2. * PI / 3.) + unit(tree, 0));
            let side = [-s, 0., c];
            foliage::heart(out, foot, axis, scale(side, 0.115), block::NEEDLES, light * 0.68, dressed);
            if !far && !bare {
                foliage::spray(&mut cards.main, foot, axis, scale(side, 0.24), [c, 0.5, s], seed.wrapping_add(i), tone, light);
            }
        }
    }
    for i in 0..SIDES {
        if narrow || shoot && !tip {
            reach[i] = reach[i].max(extent(world, [x, y - 1, z], RING[i]) * 0.74);
            if narrow && i % 2 == 1 {
                reach[i] = reach[i].max(1.05);
            }
        }
        let own = hash(seed as i32, i as i32, 19);
        let span = reach[i].max(if tip {
            0.51
        } else if shoot {
            1.0
        } else {
            0.
        });
        if span == 0. {
            continue;
        }
        let long = if tip { 0.25 + 0.46 * unit(own, 12) } else { span * (0.70 + 0.23 * unit(tree, 0) + 0.1 * unit(own, 12)) };
        let turn = (unit(seed, 0) - 0.5) * 0.46 + (unit(own, 0) - 0.5) * 0.22;
        let (dz, dx) = sin_cos(i as f32 * PI * 0.25 + turn);
        let side = [-dz, 0., dx];
        let droop = if tip { 1.04 - long * 1.21 } else { 0.40 * (unit(own, 8) - 0.5) - 0.068 * long };
        let axis = [dx * long, droop, dz * long];
        let root =
            add(if tip { sub(centre, [0., 0.48, 0.]) } else { centre }, [0., (unit(own, 24) - 0.5) * if tip { 0.24 } else { 0.66 }, 0.]);
        let light = light + 0.14 * unit(own, 16);
        let width = (0.105 * long).clamp(0.10, 0.29);
        if !far {
            foliage::wood(out, root, add(root, scale(axis, 0.67)), 0.036, 0.);
        }
        // The narrow folded centre catches the light between the hanging
        // shoots, and still casts a shadow when cutout textures are absent.
        foliage::heart(out, add(root, scale(axis, 0.12)), scale(axis, 0.86), scale(side, width * 0.65), block::NEEDLES, light * 0.54, dressed);
        if far || bare {
            foliage::fold(out, root, axis, scale(side, -width * 1.95), block::NEEDLES, light);
        }
        if far {
            continue;
        }
        // A pair of forked shoulders fills the wedge between spokes.
        // Stagger the attachment points so adjacent layers cast different shadows.
        if long > 1.0 {
            for sign in [-1., 1.] {
                let t = if sign < 0. { 0.25 } else { 0.43 };
                let start = add(root, scale(axis, t + 0.14 * unit(own, 12)));
                let fan = add(scale(axis, 0.24), scale(side, sign * width * 2.45));
                let spread = scale(normalize(cross(fan, [0., 1., 0.])), width * 0.84);
                foliage::heart(out, start, sub(fan, [0., 0.22, 0.]), spread, block::NEEDLES, light * 0.50, dressed);
            }
        }
        let count = if cfg!(target_family = "wasm") { 4 } else { 6 };
        for j in 0..count {
            let key = hash(own as i32, j, 510);
            let outward = [dx, 0.65, dz];
            let (start, along, across) = if j < 2 {
                let (s, c) = sin_cos(if j == 0 { 0.29 } else { -1.08 });
                let wide = if tip { 0.20 } else { (long * 0.32).clamp(0.29, 0.82) };
                (root, axis, scale(add(scale(side, c), [0., s, 0.]), wide))
            } else {
                let sign = if j % 2 == 0 { -1. } else { 1. };
                // Coarse detail keeps both ends of the branch.
                let part = [0.0, 3.0, 2.0, 1.0][(j - 2) as usize];
                let t = 0.17 + 0.69 * (part + unit(key, 0)) * 0.25;
                let hang = if tip { -0.78 } else { -0.49 - 0.66 * unit(key, 8) };
                let along = add(scale(axis, 0.19), add(scale(side, width * sign * if tip { 1.35 } else { 2.35 }), [0., hang, 0.]));
                let across = scale(normalize(cross(along, add(scale(side, sign), outward))), 0.33 + 0.17 * unit(key, 16));
                let start = add(root, scale(axis, t));
                // Overlap the needles along the bough instead of
                // extending the shadow mesh beyond the ends of the cards.
                if !tip && j < 4 {
                    foliage::heart(out, start, scale(along, 0.73), scale(across, 0.42), block::NEEDLES, light * 0.47, dressed);
                }
                (start, along, across)
            };
            if bare {
                continue;
            }
            foliage::spray(
                if j < 4 { &mut cards.main } else { &mut cards.close },
                start,
                along,
                across,
                normalize(outward),
                key,
                tone,
                light,
            );
        }
    }
}
#[test]
fn isolated_diagonal_survives_a_cut() {
    use crate::world::Chunk;
    let mut world = World::new(1);
    let mut chunk = Chunk::new();
    chunk.set(8, 80, 8, block::WOOD_LOG);
    chunk.set(8, 81, 8, block::NEEDLES);
    chunk.set(9, 80, 9, block::NEEDLES);
    world.chunks.insert((0, 0), chunk);
    assert!(grown(&world, [9, 80, 9]));
    let radius = |far| {
        let mut mesh = Vec::new();
        build(&mut mesh, &mut foliage::Sprays::default(), &world, 0, 0, far, false);
        mesh.chunks_exact(super::FLOATS_PER_VERTEX).map(|v| length([v[0] - 8.5, 0.0, v[2] - 8.5])).fold(0.0, f32::max)
    };
    for far in [false, true] {
        assert!((1.3..2.2).contains(&radius(far)));
    }
    world.set_block(9, 80, 9, block::AIR);
    world.set_block(10, 80, 9, block::NEEDLES);
    assert!(!grown(&world, [10, 80, 9]));
    world.set_block(9, 80, 8, block::NEEDLES);
    world.set_block(10, 80, 8, block::NEEDLES);
    assert!(grown(&world, [10, 80, 9]));
}

#[test]
fn a_single_leader_rises_above_the_last_whorl() {
    use crate::world::Chunk;
    let mut world = World::new(1);
    let mut chunk = Chunk::new();
    chunk.set(8, 79, 8, block::GRASS);
    for y in 80..88 {
        chunk.set(8, y, 8, block::WOOD_LOG);
    }
    for y in 88..90 {
        chunk.set(8, y, 8, block::NEEDLES);
    }
    world.chunks.insert((0, 0), chunk);
    for far in [false, true] {
        let (mut out, mut cards) = (Vec::new(), foliage::Sprays::default());
        layer(&mut out, &mut cards, &world, [8, 89, 8], far, false);
        let mut high = 0.0f32;
        for v in [&out, &cards.main, &cards.close].into_iter().flat_map(|m| m.chunks_exact(super::FLOATS_PER_VERTEX)) {
            high = high.max(v[1]);
            if v[1] > 90.15 {
                assert!(length([v[0] - 8.5, 0., v[2] - 8.5]) < 0.38);
            }
        }
        assert!(high > 90.25, "leader ends at {high}");
    }
}

/// Boughs without shoots are built in one go: the wood of the near ones, the
/// broad needles of the distance, and no face twice.
#[test]
fn bare_boughs_have_no_face_twice() {
    use crate::world::Chunk;
    let mut world = World::new(1);
    let mut chunk = Chunk::new();
    chunk.set(8, 79, 8, block::GRASS);
    for y in 80..88 {
        chunk.set(8, y, 8, block::WOOD_LOG);
    }
    for (x, y, z) in (6..=10).flat_map(|x| (83..88).flat_map(move |y| (6..=10).map(move |z| (x, y, z)))) {
        if (x, z) != (8, 8) {
            chunk.set(x, y, z, block::NEEDLES);
        }
    }
    chunk.set(8, 88, 8, block::NEEDLES);
    world.chunks.insert((0, 0), chunk);
    let faces = |bare| {
        let (mut out, mut cards) = (Vec::new(), foliage::Sprays::default());
        build(&mut out, &mut cards, &world, 0, 0, false, bare);
        assert_eq!(cards.main.is_empty() && cards.close.is_empty(), bare);
        let mut all: Vec<Vec<[u32; 3]>> = Vec::new();
        for t in out.chunks_exact(3 * super::FLOATS_PER_VERTEX) {
            let mut t: Vec<_> = t.chunks_exact(super::FLOATS_PER_VERTEX).map(|v| [v[0], v[1], v[2]].map(f32::to_bits)).collect();
            t.sort();
            all.push(t);
        }
        all.sort();
        let count = all.len();
        all.dedup();
        assert_eq!(all.len(), count, "faces twice");
        count
    };
    assert!(faces(true) > faces(false));
}

#[test]
fn the_next_whorl_cannot_cover_a_cut_or_a_wall() {
    let mut world = World::new(0);
    let mut chunk = crate::world::Chunk::new();
    chunk.set(9, 6, 8, block::NEEDLES);
    for x in 9..=11 {
        chunk.set(x, 5, 8, block::NEEDLES);
    }
    chunk.survey();
    world.chunks.insert((0, 0), chunk);
    let east = |world: &World| span(world, [8, 6, 8], [1., 0.], true);
    assert!(east(&world) > 2.5);
    world.set_block(10, 6, 8, block::STONE);
    assert_eq!(east(&world), 1.5);
    world.set_block(10, 6, 8, block::AIR);
    assert_eq!(east(&world), 1.5);
    world.set_block(9, 6, 8, block::AIR);
    assert_eq!(east(&world), 0.0);
}
