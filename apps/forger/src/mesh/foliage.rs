//! Single leaves and twigs of spruce that stand out of the crowns. There are
//! far too many of them for the whole land, see `render/foliage.rs`.

use super::vegetation::{crown_corners, Corners, hash, unit};
use super::{block, push_vertex, textures, Vec, World, FACE_DIRS};
use crate::math::*;

/// Nobody draws the cutout shoots, which needs a card for 3D. Then the boughs
/// around the eye carry the same clusters of leaves as those far away.
/// Known once the renderer has started, before it asks for any land.
static BARE: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

pub fn without_shoots(yes: bool) {
    BARE.store(yes, core::sync::atomic::Ordering::Relaxed);
}

/// A strong card draws whole crowns of small twigs around the eye, see
/// `crowns.rs`. All others keep the light trees.
static FINE: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

pub fn with_fine_trees(yes: bool) {
    FINE.store(yes, core::sync::atomic::Ordering::Relaxed);
}

pub(super) fn fine() -> bool {
    FINE.load(core::sync::atomic::Ordering::Relaxed)
}

pub(super) fn bare() -> bool {
    BARE.load(core::sync::atomic::Ordering::Relaxed)
}

/// Leaves at each face of a crown, and the corners of one.
pub const EACH: usize = 5;
pub const CORNERS: usize = 18;

/// All leaves in a chunk. They are mixed, so that any first part of them is
/// spread evenly over all crowns. `rounds` is how many each face gets.
pub fn leaves(world: &World, cx: i32, cz: i32, rounds: usize) -> Vec<f32> {
    let Some(chunk) = world.chunks.get(&(cx, cz)) else { return Vec::new() };
    let detailed = fine() && !bare();
    let mut faces = Vec::new();
    for y in 1..=chunk.max_y {
        for (x, z) in (0..16).flat_map(|x| (0..16).map(move |z| (x, z))) {
            let id = chunk.get(x, y, z);
            if !block::is_leaves(id) { continue; }
            let at = [cx * 16 + x as i32, y as i32, cz * 16 + z as i32];
            if (id == block::NEEDLES && super::spruce::grown(world, at))
                || (id == block::LEAVES && ((detailed && !world.modifications.contains_key(&(at[0], at[1], at[2])))
                    || super::oak::grown(world, at) || super::cove::old_crown(world, at))) {
                continue;
            }
            for (face, (dx, dy, dz)) in FACE_DIRS.into_iter().enumerate() {
                if world.get_block(at[0] + dx, at[1] + dy, at[2] + dz) == block::AIR {
                    faces.push((hash(at[0] * 6 + face as i32, at[1], at[2]), at, face, id));
                }
            }
        }
    }
    let mut known = Corners::new();
    faces.sort_unstable_by_key(|f| f.0);
    let faces: Vec<_> = faces.into_iter().map(|(seed, at, face, id)| (seed, crown_corners(world, &mut known, at, face), id)).collect();
    let mut out = Vec::with_capacity(faces.len() * rounds * CORNERS * super::FLOATS_PER_VERTEX);
    for round in 0..rounds as i32 {
        for (seed, corners, id) in &faces {
            // The first ones are also seen from afar, where few have to do.
            let large = 1.0 - round as f32 * 0.055;
            leaf(&mut out, hash(*seed as i32, round, 11), corners, *id, large);
        }
    }
    out
}

fn leaf(out: &mut Vec<f32>, seed: u32, corners: &[(V3, V3, f32); 4], id: block::Id, large: f32) {
    let (a, b) = (unit(seed, 0), unit(seed, 8));
    let more = hash(seed as i32, 5, 7);
    // Attach to the actual triangle emitted by crown(), including across
    // its diagonal. The bilinear surface can float outside a bent patch.
    let [p, q, r] = [corners[0], corners[if a > b { 1 } else { 3 }], corners[2]];
    let weights = [1.0 - a.max(b), (a - b).abs(), a.min(b)];
    let between = |of: fn((V3, V3, f32)) -> V3| {
        add(add(scale(of(p), weights[0]), scale(of(q), weights[1])), scale(of(r), weights[2]))
    };
    let normal = normalize(between(|c| c.1));
    let any = [0, 8, 16].map(|shift| unit(more, shift) - 0.5);
    let needles = id == block::NEEDLES;
    // Leaves hang a bit, twigs of spruce point outwards.
    let (sinks, long, wide) = if needles { (0.08, 0.37, 0.045) } else { (0.34, 0.29, 0.096) };
    let ahead = normalize(add(scale(normal, 0.64), add(scale(any, 1.35), [0.0, -sinks, 0.0])));
    let size = (0.72 + unit(seed, 16) * 0.49) * large;
    let root = sub(between(|c| c.0), scale(normal, 0.035));
    let side = cross(ahead, normal);
    let side = if dot(side, side) < 1e-6 {
        normalize(cross(ahead, if ahead[0].abs() < 0.8 { [1., 0., 0.] } else { [0., 1., 0.] }))
    } else { normalize(side) };
    let shown = normalize(add(normal, scale(cross(side, ahead), 0.5)));
    let (u0, v0, u1, v1) = textures::block_uv(textures::face_block_id(id, textures::Face::Top));
    let light = dot([p.2, q.2, r.2], weights) + unit(more, 20) * 0.12;
    // Three pairs of shoulders carry the curved blade. Keep the two
    // triangles between each pair on the same side of the crown.
    let blade = |t: f32, across: f32| {
        let arch = t * (1.0 - t);
        let p = add(add(root, scale(ahead, long * size * t)), add(
            scale(side, wide * size * across), scale(shown, arch * size * 0.091)));
        let n = normalize(add(shown, add(scale(side, across * 0.19), scale(ahead, (t - 0.5) * 0.45))));
        let (s, v) = textures::leaves::uv(t, across);
        let u = u0 + (u1 - u0) * s;
        let v = v0 + (v1 - v0) * v;
        (p, (-u, v), light + 0.16 * t, n)
    };
    let (base, end) = if needles { (0.96, 0.54) } else { (0.64, 0.82) };
    let points = [
        blade(0., 0.), blade(0.22, -base), blade(0.22, base),
        blade(0.54, -1.), blade(0.54, 1.), blade(0.81, -end), blade(0.81, end),
        blade(1., 0.),
    ];
    for i in [0, 2, 1, 1, 2, 3, 3, 2, 4, 3, 4, 5, 5, 4, 6, 5, 6, 7] {
        let (p, uv, light, n) = points[i];
        push_vertex(out, p, uv, light, n, block::translucency(id));
    }
}

#[test]
fn leaf_outline() {
    // Limit both the upload and how far a leaf can fray a crown.
    let patch = [[0., 0., 0.], [1., 0., 0.], [1., 1., 0.5], [0., 1., 0.]].map(|p| (p, [0., 0., 1.], 0.8));
    assert!(EACH * CORNERS <= 96);
    for id in [block::LEAVES, block::NEEDLES] {
        for seed in 0..64 {
            let mut out = Vec::new();
            leaf(&mut out, hash(seed, 17, -3), &patch, id, 1.0);
            let mut outline = Vec::new();
            for v in out.chunks_exact(super::FLOATS_PER_VERTEX) {
                assert!(v.iter().all(|c| c.is_finite()) && v[3] < 0.0);
                let p = [v[0], v[1], v[2]];
                if !outline.contains(&p) {
                    outline.push(p);
                }
            }
            assert_eq!(out.len(), CORNERS * super::FLOATS_PER_VERTEX);
            let [x, y, z] = outline[0];
            assert!((z - 0.5 * x.min(y)).abs() <= 0.04);
            assert!(outline.len() >= 8, "leaf still a diamond: {outline:?}");
            assert!(outline.iter().all(|p| length(sub(*p, outline[0])) <= 0.48));
        }
    }
}

/// Tapered bark in a frame perpendicular to the branch. Even nearly
/// horizontal limbs have thickness in the shadow and reflection meshes.
pub(super) fn wood(out: &mut Vec<f32>, a: V3, b: V3, r: f32, tip: f32) {
    let dir = normalize(sub(b, a));
    let side = normalize(cross(dir, if dir[1].abs() < 0.9 { [0., 1., 0.] } else { [1., 0., 0.] }));
    let up = cross(dir, side);
    let rim = [side, sub(scale(up, 0.866), scale(side, 0.5)), sub(scale(up, -0.866), scale(side, 0.5))];
    let (u, v, s, t) = textures::block_uv(block::WOOD_LOG);
    for i in 0..3 {
        let strip = [0, 1, 3, 0, 3, 2];
        for &j in &strip[..if tip == 0. { 3 } else { 6 }] {
            let n = rim[(i + j % 2) % 3];
            let (p, y) = if j < 2 { (add(a, scale(n, r)), v) } else { (add(b, scale(n, tip)), t) };
            push_vertex(out, p, (if j % 2 == 0 { -u } else { -s }, y), 0.81, n, 0.);
        }
    }
}

/// A folded group of leaves in the heart of a shoot. Its actual triangles
/// cast broken shadows. No alpha rectangle is ever passed to the ray tracer.
pub(super) fn fold(out: &mut Vec<f32>, root: V3, along: V3, side: V3, id: block::Id, light: f32) {
    let up = normalize(cross(side, along));
    let mid = add(root, scale(along, 0.54));
    let points = [root, add(mid, side), add(root, along), sub(mid, side), add(mid, scale(up, 0.52 * length(side)))];
    let (u, v, s, t) = textures::block_uv(textures::face_block_id(id, textures::Face::Top));
    for i in [0, 1, 4, 1, 2, 4, 2, 3, 4, 3, 0, 4] {
        let n = normalize(add(normalize(sub(points[i], mid)), [0., 0.54, 0.]));
        let x = [0.5, 1., 0.5, 0., 0.5][i];
        let y = [0., 0.5, 1., 0.5, 0.5][i];
        push_vertex(out, points[i], (-(u + (s - u) * x), v + (t - v) * y), light, n, block::translucency(id));
    }
}

/// How much darker the heart of a shoot is than the twigs around it, and what
/// is added to its translucency to tell `VS_TERRAIN` so.
const DARK: f32 = 0.55;
pub const HEART: f32 = 0.02;

/// A fold between the cards of a shoot. Its light must stay that of the sky,
/// or snow would spare it as if it lay below a roof. So with a card for 3D the
/// shader darkens it, without one its light does.
pub(super) fn heart(out: &mut Vec<f32>, root: V3, along: V3, side: V3, id: block::Id, light: f32, cards: bool) {
    let from = out.len();
    fold(out, root, along, side, id, if cards { (light / DARK).min(1.4) } else { light });
    if cards {
        out[from..].chunks_exact_mut(super::FLOATS_PER_VERTEX).for_each(|v| {
            // Snow lies on it as on the twigs, which all look up.
            let n = normalize([v[6] * 0.7, v[7] * 0.7 + 0.2, v[8] * 0.7]);
            v[6..9].copy_from_slice(&n);
            v[9] += HEART;
        });
    }
}

/// Tell the shader how far a tree gives way to the wind: its trunk stands still
/// and the tips of its boughs move most. Wood and leaves at the same place get
/// the same weight, so nothing comes off. Shorter normals carry it.
pub(super) fn sway(vertices: &mut [f32], trunk: [f32; 2], top: f32, most: f32) {
    for v in vertices.chunks_exact_mut(super::FLOATS_PER_VERTEX) {
        let out = length([v[0] - trunk[0], (v[1] - top).max(0.0), v[2] - trunk[1]]);
        let far = ((out - 0.2) / 2.6).clamp(0.0, 1.0);
        let short = 1.0 - super::ground::SHORT * most * far * (0.4 + 0.6 * far);
        v[6..9].iter_mut().for_each(|n| *n *= short);
    }
}

/// Single leaves along a twig, in place of a cutout shoot. Each is one kite
/// with a crease, and they alternate from one side of the twig to the other.
pub(super) fn sprig(out: &mut Vec<f32>, root: V3, along: V3, side: V3, id: block::Id, light: f32, seed: u32) {
    const EACH: i32 = 5;
    let (u, v, s, t) = textures::block_uv(textures::face_block_id(id, textures::Face::Top));
    let up = normalize(cross(side, along));
    for i in 0..EACH {
        let own = hash(seed as i32, i, 331);
        let sign = if i + 1 == EACH { 0.25 } else if i % 2 == 0 { 1. } else { -1. };
        let foot = add(root, scale(along, 0.12 + 0.17 * i as f32));
        let tip = add(add(scale(along, 0.30), scale(side, sign * (0.62 + 0.26 * unit(own, 0)))), scale(up, 0.3 * length(side) * (unit(own, 8) - 0.3)));
        let across = scale(normalize(cross(up, tip)), length(tip) * 0.29);
        let mid = add(foot, scale(tip, 0.46));
        let points = [foot, sub(mid, across), add(foot, tip), add(mid, across)];
        let n = normalize(add(up, [0., 0.54, 0.]));
        let light = light * (0.78 + 0.4 * unit(own, 16));
        // A quarter of the tile, so its grain stays as fine as on the hedges.
        let (x0, y0) = ((own >> 5 & 1) as f32 * 0.5, (own >> 6 & 1) as f32 * 0.5);
        for k in [0, 1, 2, 0, 2, 3] {
            let (x, y) = (x0 + [0.25, 0., 0.25, 0.5][k], y0 + [0., 0.25, 0.5, 0.25][k]);
            push_vertex(out, points[k], (-(u + (s - u) * x), v + (t - v) * y), light, n, block::translucency(id));
        }
    }
}

/// Leaves around a tree at the horizon in one piece: a cone from a rim, that
/// goes round to the left seen from its tip, to that tip.
pub(super) fn cone(out: &mut Vec<f32>, rim: &[V3], tip: V3, id: block::Id, light: f32) {
    let heart = scale(rim.iter().fold([0.; 3], |sum, p| add(sum, *p)), 1. / rim.len() as f32);
    let (u, v, s, t) = textures::block_uv(textures::face_block_id(id, textures::Face::Top));
    for i in 0..rim.len() {
        for (p, x, y) in [(rim[i], 0., 1.), (rim[(i + 1) % rim.len()], 1., 1.), (tip, 0.5, 0.)] {
            // Lit like the boughs it stands for, that all look up a little.
            let n = normalize(add(normalize(sub(p, heart)), [0., 0.54, 0.]));
            push_vertex(out, p, (-(u + (s - u) * x), v + (t - v) * y), light, n, block::translucency(id));
        }
    }
}

/// A short flowering spur. Keep the same three heads on the branch in
/// both meshes, but merge each cup of petals into one fleck at a distance.
pub(super) fn bloom(out: &mut Vec<f32>, centre: V3, outward: V3, seed: u32, far: bool) {
    let up = if outward[1].abs() > 0.9 { [1., 0., 0.] } else { [0., 1., 0.] };
    let side = normalize(cross(outward, up));
    let across = cross(outward, side);
    let pink = (seed % 3) as i32;
    for i in 0..3 {
        let own = hash(seed as i32, i, 173);
        let (s, c) = sin_cos(unit(seed, 8) * 6.28 + i as f32 * 2.094 + unit(own, 8) * 0.36);
        let radial = add(scale(side, c), scale(across, s));
        let n = normalize(add(outward, scale(radial, 0.42)));
        let v = cross(outward, radial);
        let u = cross(v, n);
        let radius = 0.115 + 0.043 * unit(own, 16);
        let middle = add(centre, scale(radial, radius * 0.93));
        let tile = if i == pink { block::FOXGLOVE } else { textures::WOOL };
        let draw = |out: &mut Vec<f32>, tile, points: &[(V3, f32)]| {
            let (a, b, c, d) = textures::block_uv(tile);
            for j in 2..points.len() {
                for k in [0, j - 1, j] {
                    let (p, light) = points[k];
                    push_vertex(out, p, (-(a + c) * 0.5, (b + d) * 0.5), light, n, block::translucency(block::LEAVES));
                }
            }
        };
        let point = |angle: f32, r: f32, rise: f32| {
            let (s, c) = sin_cos(angle);
            add(middle, scale(add(add(scale(u, c * r), scale(v, s * r)), scale(n, rise)), radius))
        };
        if far {
            draw(out, tile, &[(point(0., 1.15, 0.2), 1.14), (point(1.57, 1., 0.1), 1.),
                (point(3.14, 1.12, 0.), 0.89), (point(4.71, 1., 0.1), 1.)]);
            continue;
        }
        let turn = unit(own, 0) * 6.28;
        for j in 0..5 {
            let a = turn + j as f32 * core::f32::consts::TAU / 5.;
            draw(out, tile, &[(middle, 0.72), (point(a - 0.64, 0.75, 0.18), 1.),
                (point(a - 0.25, 1., 0.31), 1.18), (point(a + 0.25, 1., 0.31), 1.18),
                (point(a + 0.64, 0.75, 0.18), 1.)]);
        }
        draw(out, textures::PETAL, &[(point(turn, 0.28, 0.10), 1.12),
            (point(turn + 2.094, 0.28, 0.10), 1.), (point(turn + 4.189, 0.28, 0.10), 1.)]);
    }
}

#[derive(Default)]
pub(super) struct Sprays {
    pub main: Vec<f32>,
    pub close: Vec<f32>,
}

/// A spruce or a cut can separate leaves from their oak. Grow a fan from
/// each exposed patch so that the next cut takes just its own twigs away.
pub(super) fn remnant(out: &mut Vec<f32>, cards: &mut Sprays, corners: [(V3, V3, f32); 4], seed: u32, flowers: bool) {
    let centre = scale(corners.iter().fold([0.; 3], |p, c| add(p, c.0)), 0.25);
    let n = normalize(corners.iter().fold([0.; 3], |p, c| add(p, c.1)));
    let light = corners.iter().map(|c| c.2).sum::<f32>() * 0.25;
    let u = normalize(cross(n, if n[1].abs() < 0.9 { [0., 1., 0.] } else { [1., 0., 0.] }));
    let v = cross(n, u);
    let root = sub(centre, scale(n, 0.42));
    for i in 0..3 {
        let own = hash(seed as i32, i, 723);
        let (s, c) = sin_cos(unit(seed, 8) * 6.28 + i as f32 * 2.4);
        let side = add(scale(u, -s), scale(v, c));
        let axis = add(scale(n, 0.59 + unit(own, 8) * 0.22), scale(add(scale(u, c), scale(v, s)), 0.52));
        let mid = add(add(root, scale(axis, 0.5)), scale(n, 0.09));
        let tip = add(root, axis);
        let dst = if i < 2 { &mut cards.main } else { &mut cards.close };
        bent(dst, [root, mid, tip], scale(side, 0.44), n, own, 0.64, light);
        if i < 2 {
            shade(out, root, scale(axis, 0.95), scale(side, 0.29), block::LEAVES, light);
        }
        if flowers && i == 0 && (seed >> 8) % 3 == 0 {
            bloom(out, tip, n, seed, false);
        }
    }
}

/// The tree is lit as a rounded mass, with a second curve around each
/// twig. Negative U keeps the existing wind and distant terrain morph.
pub(super) fn spray(out: &mut Vec<f32>, a: V3, along: V3, side: V3, normal: V3, seed: u32, tone: f32, light: f32) {
    let u = (seed & 1) as f32 * 0.5;
    // The two tone bands share the wind attribute and select the atlas row.
    let v = if tone < 0.5 { 0.5 } else { 0. };
    let rows = if fine() { 0.5 } else { 1.0 };
    let n = scale(normal, 0.9);
    let s = normalize(side);
    let tip = normalize(along);
    let verts = [(-1., 0.), (1., 0.), (1., 1.), (-1., 1.)].map(|(x, y)| {
        let pos = add(add(a, scale(along, y)), scale(side, x));
        let norm = normalize(add(add(n, scale(s, x * 0.68)), scale(tip, y - 0.18)));
        let uv = (-(2.25 + u + 0.244 * x), rows * (v + 0.006 + 0.488 * y));
        (pos, norm, uv, light * (0.78 + 0.28 * y))
    });
    for i in [0, 1, 2, 0, 2, 3] {
        let (p, n, uv, l) = verts[i];
        push_vertex(out, p, uv, l, n, tone);
    }
}

/// Marks cover that the eye does not see, in place of `HEART`.
pub const SHADE: f32 = 0.03;

/// See `crowns.rs`. Twigs with small leaves hide the stem of this fold, but
/// not its outline, so where twigs are drawn it only casts shadows.
pub(super) fn shade(out: &mut Vec<f32>, root: V3, along: V3, side: V3, id: block::Id, light: f32) {
    let from = out.len();
    fold(out, root, along, side, id, light * 0.6 / DARK);
    out[from..].chunks_exact_mut(super::FLOATS_PER_VERTEX).for_each(|v| v[9] += SHADE);
}

/// A twig of the fine pictures, bent at half its length.
#[allow(clippy::too_many_arguments)]
pub(super) fn bent(out: &mut Vec<f32>, way: [V3; 3], side: V3, normal: V3, seed: u32, tone: f32, light: f32) {
    let u = (seed & 1) as f32 * 0.5;
    let v = if tone < 0.5 { 0.75 } else { 0.5 };
    let s = normalize(side);
    let tip = normalize(sub(way[2], way[0]));
    let point = |row: usize, x: f32| {
        let y = row as f32 * 0.5;
        let norm = normalize(add(add(scale(normal, 0.95), scale(s, x * 0.55)), scale(tip, (y - 0.3) * 0.7)));
        (add(way[row], scale(side, x)), norm, (-(2.25 + u + 0.244 * x), v + 0.003 + 0.244 * y), light * (0.84 + 0.22 * y))
    };
    for row in 0..2 {
        for (up, x) in [(0, -1.), (0, 1.), (1, 1.), (0, -1.), (1, 1.), (1, -1.)] {
            let (p, n, uv, l) = point(row + up, x);
            push_vertex(out, p, uv, l, n, tone);
        }
    }
}

#[test]
fn branches_keep_sky_between_their_shadows() {
    use super::{build_chunk_mesh, Kind, FLOATS_PER_VERTEX};
    use crate::world::Chunk;
    for id in [block::LEAVES, block::NEEDLES] {
        let mut world = World::new(1);
        let mut chunk = Chunk::new();
        chunk.set(8, 79, 8, block::GRASS);
        for y in 80..86 {
            chunk.set(8, y, 8, block::WOOD_LOG);
        }
        for y in 84..=87 {
            for x in 6..=10 {
                for z in 6..=10 {
                    if (x, z) != (8, 8) || y >= 86 {
                        chunk.set(x, y, z, id);
                    }
                }
            }
        }
        world.chunks.insert((0, 0), chunk);
        let mesh = build_chunk_mesh(&world, 0, 0);
        let (first, count) = mesh.ranges.all(Kind::Terrain);
        let n = FLOATS_PER_VERTEX;
        let terrain = &mesh.vertices[first as usize * n..(first + count) as usize * n];
        assert!(terrain.chunks_exact(n).all(|p| p[3] >= -1.0));
        // A ray from the side must find both clear sky and solid leaves
        // inside the crown, away from its outer silhouette and the trunk.
        let mut covered = 0;
        for i in 0..100 {
            let x = 9.0 + (i % 10) as f32 * 0.1;
            let y = 84.9 + (i / 10) as f32 * 0.12;
            let hit = terrain.chunks_exact(3 * n).any(|tri| {
                let edge = |a: usize, b: usize| (tri[a] - x) * (tri[b + 1] - y) - (tri[b] - x) * (tri[a + 1] - y);
                let d = [edge(0, n), edge(n, 2 * n), edge(2 * n, 0)];
                d.iter().all(|v| *v > 0.) || d.iter().all(|v| *v < 0.)
            });
            covered += usize::from(hit);
        }
        assert!((1..100).contains(&covered), "material {id}, {covered} of 100 covered");
    }
}
