//! The levels of detail of the distant world.
#![allow(dead_code)]
extern crate alloc;
extern crate self as anyos_std;
pub mod i18n {
    pub fn lang() -> &'static str {
        "en"
    }
}
#[path = "../../libs/libforger/src/block.rs"]
mod block;
#[path = "../../libs/libforger/src/circuit.rs"]
mod circuit;
#[path = "../../libs/libforger/src/math.rs"]
mod math;
#[path = "../../libs/libforger/src/machines.rs"]
mod machines;
#[path = "../../libs/libforger/src/physics.rs"]
mod physics;
#[path = "../../apps/forger/src/mesh.rs"]
mod mesh;
#[path = "../../libs/libforger/src/noise.rs"]
mod noise;
#[path = "../../apps/forger/src/render/glow.rs"]
mod glow;
#[path = "../../apps/forger/src/render/surface.rs"]
mod surface;
#[path = "../../apps/forger/src/textures.rs"]
mod textures;
#[path = "../../libs/libforger/src/land.rs"]
mod land;
#[path = "../../libs/libforger/src/relief.rs"]
mod relief;
#[path = "../../libs/libforger/src/tokamak.rs"]
mod tokamak;
#[path = "../../libs/libforger/src/world.rs"]
mod world;

use mesh::distant::{self, Region, SIDE};
use mesh::{Kind, FLOATS_PER_VERTEX as F};

const ALL: usize = (SIDE * SIDE) as usize;

/// A world as the thread for the distant land builds it, around a region.
fn shallow(land: u8, [rx, rz]: [i32; 2], changes: &[([i32; 3], block::Id)]) -> world::World {
    let mut w = world::World::with_land(42, land);
    w.shallow = true;
    for &([x, y, z], id) in changes {
        w.modifications.insert((x, y, z), id);
    }
    for (z, x) in (-1..=SIDE).flat_map(|z| (-1..=SIDE).map(move |x| (z, x))) {
        w.generate_chunk(rx * SIDE + x, rz * SIDE + z);
    }
    w
}

fn home(land: u8) -> [i32; 2] {
    let start = world::World::with_land(42, land).start;
    [start.0.div_euclid(SIDE * 16), start.1.div_euclid(SIDE * 16)]
}

/// All vertices of a level.
fn level(r: &Region, k: usize) -> Vec<&[f32]> {
    let mut out = Vec::new();
    r.index.runs(&[Some(k as u8); ALL], Some(k), Kind::Terrain, |first, count| {
        out.extend(r.vertices[first as usize * F..(first + count) as usize * F].chunks_exact(F));
    });
    out
}

fn is_ground(v: &[f32]) -> bool {
    v[3] < 0.0 && (0.0099..0.085).contains(&v[9])
}

fn is_leaf(v: &[f32]) -> bool {
    v[3] < 0.0 && v[9] > 0.4
}

/// How far the shader moves a point of the ground.
fn fall(v: &[f32]) -> f32 {
    ((v[4] * textures::ATLAS_ROWS as f32).fract() - 0.5) * 64.0
}

#[test]
fn ground_lies_where_the_exact_one_does_and_moves_onto_the_next_level() {
    let at = home(3);
    let w = shallow(3, at, &[]);
    let r = distant::region(&w, at, true);
    // Heights of the surface, without the edges that go down at the rims.
    let tops = |k: usize| {
        let mut map: std::collections::HashMap<[i32; 2], f32> = Default::default();
        for v in level(&r, k).into_iter().filter(|v| is_ground(v)) {
            let high = map.entry([v[0] as i32, v[2] as i32]).or_insert(f32::MIN);
            *high = high.max(v[1]);
        }
        map
    };
    let maps = [tops(0), tops(1), tops(2)];
    let mut compared = 0;
    for map in &maps {
        for (&[x, z], &high) in map {
            // At a cliff the columns around a point end at different heights.
            let around = [(-0.001, -0.001), (0.001, -0.001), (-0.001, 0.001), (0.001, 0.001)];
            let exact: Vec<f32> = around.iter().filter_map(|(dx, dz)| relief::height(&w, [x as f32 + dx, 200.0, z as f32 + dz])).collect();
            if exact.len() == 4 {
                compared += 1;
                assert!(exact.iter().any(|e| (high - e).abs() < 0.1), "{x} {z}: {high} {exact:?}");
            }
        }
    }
    assert!(compared > 2000, "{compared}");
    let mut moved = 0;
    for (k, step) in [(0, 4), (1, 8)] {
        for v in level(&r, k).into_iter().filter(|v| is_ground(v)) {
            let (x, z) = (v[0] as i32, v[2] as i32);
            if v[1] < maps[k][&[x, z]] - 0.001 || fall(v).abs() < 0.001 {
                continue;
            }
            let (dx, dz) = (x.rem_euclid(step), z.rem_euclid(step));
            let ends = [[x - dx, z - dz], [x + dx, z + dz]].map(|p| maps[k + 1].get(&p));
            if let [Some(a), Some(b)] = ends {
                assert!((v[1] + fall(v) - (a + b) * 0.5).abs() < 0.02, "level {k} at {x} {z}");
                moved += 1;
            }
        }
    }
    assert!(moved > 2000, "{moved}");
}

/// Points on the faces of a level: their corners and some between them.
fn spread(corners: &[[f32; 3]]) -> Vec<[f32; 3]> {
    const PARTS: [[f32; 3]; 7] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [0.5, 0.5, 0.0], [0.0, 0.5, 0.5], [0.5, 0.0, 0.5], [0.33, 0.33, 0.34]];
    corners.chunks_exact(3).flat_map(|t| PARTS.map(|p| [0, 1, 2].map(|k| (0..3).map(|i| t[i][k] * p[i]).sum()))).collect()
}

/// A tree far away has fewer faces, but its leaves are where they are nearby,
/// and no tree is missing. At the horizon it is a hull of a few large faces.
#[test]
fn trees_stand_where_the_exact_ones_do() {
    let at = home(3);
    let w = shallow(3, at, &[]);
    let r = distant::region(&w, at, true);
    let mut exact = Vec::new();
    for i in 0..SIDE * SIDE {
        let m = mesh::build_chunk_mesh(&w, at[0] * SIDE + i % SIDE, at[1] * SIDE + i / SIDE);
        let (first, count) = m.ranges.all(Kind::Terrain);
        exact.extend(m.vertices[first as usize * F..(first + count) as usize * F].chunks_exact(F).filter(|v| is_leaf(v)).map(|v| [v[0], v[1], v[2]]));
    }
    assert!(exact.len() > 1000);
    let near = |points: &[[f32; 3]], p: [f32; 3], far: f32| points.iter().any(|q| (0..3).all(|k| (p[k] - q[k]).abs() < far));
    for k in 0..3 {
        let coarse: Vec<[f32; 3]> = level(&r, k).into_iter().filter(|v| is_leaf(v)).map(|v| [v[0], v[1], v[2]]).collect();
        let hull = k == 2;
        assert!(coarse.len() * if hull { 40 } else { 2 } < exact.len(), "level {k}: {} of {}", coarse.len(), exact.len());
        assert!(coarse.iter().all(|p| near(&exact, *p, if hull { 2.0 } else { 1.6 })), "level {k}: leaves without a tree");
        let coarse = if hull { spread(&coarse) } else { coarse };
        assert!(exact.iter().step_by(7).all(|p| near(&coarse, *p, 2.6)), "level {k}: a tree is missing");
    }
}

/// Without a card for 3D nobody draws the cutout shoots. The boughs carry
/// clusters of leaves instead, and no shoots take up memory.
#[test]
fn trees_have_leaves_without_a_card() {
    let at = home(3);
    let w = shallow(3, at, &[]);
    let (mut leaves, mut shoots) = ([0.0f32; 2], [0; 2]);
    for i in 0..SIDE * SIDE {
        for (k, bare) in [false, true].into_iter().enumerate() {
            let m = mesh::chunk_mesh(&w, at[0] * SIDE + i % SIDE, at[1] * SIDE + i / SIDE, bare);
            shoots[k] += m.ranges.all(Kind::Sprays).1 + m.ranges.all(Kind::Tips).1;
            let (first, count) = m.ranges.all(Kind::Terrain);
            for t in m.vertices[first as usize * F..(first + count) as usize * F].chunks_exact(3 * F).filter(|t| is_leaf(&t[..F])) {
                let [a, b, c] = [0, 1, 2].map(|k| [t[k * F], t[k * F + 1], t[k * F + 2]]);
                leaves[k] += math::length(math::cross(math::sub(b, a), math::sub(c, a))) * 0.5;
            }
        }
    }
    assert!(shoots[0] > 1000 && shoots[1] == 0, "{shoots:?}");
    assert!(leaves[1] > leaves[0] * 1.5, "{leaves:?}");
}

/// Somebody took all boughs, only the shoot at the top is left.
#[test]
fn a_bare_spruce_keeps_its_tip() {
    let at = home(3);
    let (x, z) = (at[0] * SIDE * 16 + 40, at[1] * SIDE * 16 + 40);
    let tree: Vec<_> = (149..158).map(|y| ([x, y, z], [block::DIRT, block::WOOD_LOG, block::NEEDLES][(y > 149) as usize + (y > 156) as usize])).collect();
    let r = distant::region(&shallow(3, at, &tree), at, false);
    for k in 0..3 {
        assert!(level(&r, k).into_iter().any(|v| is_leaf(v) && v[1] > 157.0 && (v[0] - x as f32).abs() < 2.0 && (v[2] - z as f32).abs() < 2.0), "level {k}");
    }
}

#[test]
fn buildings_keep_their_walls_and_what_people_built_is_there() {
    let at = home(3);
    let plain = distant::region(&shallow(3, at, &[]), at, false);
    let bricks = |r: &Region, k| {
        let (u0, v0, u1, v1) = textures::block_uv(block::BRICK);
        level(r, k).into_iter().filter(|v| (u0..=u1).contains(&v[3].abs()) && (v0..=v1).contains(&v[4])).count()
    };
    let walls = [bricks(&plain, 1), bricks(&plain, 2)];
    assert!(walls[0] > 100 && walls[0] == walls[1], "a village: {walls:?}");
    // A tower high in the air, nothing else is there.
    let (x, z) = (at[0] * SIDE * 16 + 40, at[1] * SIDE * 16 + 40);
    let changes: Vec<_> = (150..170).map(|y| ([x, y, z], block::BRICK)).collect();
    let built = distant::region(&shallow(3, at, &changes), at, false);
    for k in [1, 2] {
        assert!(bricks(&built, k) >= walls[0] + 24);
    }
    assert!(built.index.height[1] >= 170.0);
}

#[test]
fn every_chunk_is_drawn_once_or_not_at_all() {
    let at = home(3);
    let r = distant::region(&shallow(3, at, &[]), at, true);
    let count = |levels: &[Option<u8>; ALL]| (0..3).map(|k| { let mut n = 0; r.index.runs(levels, Some(k), Kind::Terrain, |_, c| n += c); n }).sum::<u32>();
    let whole = count(&[Some(1); ALL]);
    let one: u32 = (0..ALL).map(|i| { let mut l = [None; ALL]; l[i] = Some(1); count(&l) }).sum();
    assert_eq!(whole, one);
    assert_eq!(count(&[None; ALL]), 0);
    let mut calls = 0;
    r.index.runs(&[Some(1); ALL], Some(1), Kind::Terrain, |_, _| calls += 1);
    assert_eq!(calls, 1, "a region of one level is a single call");
}

#[test]
fn the_first_land_has_levels_too_and_regions_are_quick() {
    for land in [0, 3] {
        let at = home(land);
        let begin = std::time::Instant::now();
        let w = shallow(land, at, &[]);
        let made = begin.elapsed();
        for fine in [false, true] {
            let begin = std::time::Instant::now();
            let r = distant::region(&w, at, fine);
            println!("land {land}: chunks {made:?}, region {:?}, fine {fine}, {} KiB", begin.elapsed(), r.vertices.len() / 256);
            let size = |kind: &dyn Fn(&&[f32]) -> bool, k| level(&r, k).into_iter().filter(|v| kind(v)).count() * 40 / 1024;
            println!("  KiB of ground, leaves, others: {:?}", [0, 1, 2].map(|k| [size(&|v| is_ground(v), k), size(&|v| is_leaf(v), k), size(&|v| !is_ground(v) && !is_leaf(v), k)]));
            assert!(level(&r, 2).len() > 64 * 24);
            assert!(r.vertices.iter().all(|v| v.is_finite()));
        }
    }
}

#[test]
fn mountains_shade_the_land_behind_them() {
    use mesh::sunlight::{mark, ABOVE};
    let mut w = world::World::with_land(42, 3);
    let (x0, z0) = w.start;
    let places: Vec<[i32; 2]> = (0..900).map(|i| [(x0 >> 4) + i % 30 - 15, (z0 >> 4) + i / 30 - 15]).collect();
    let begin = std::time::Instant::now();
    let found: Vec<[f32; 2]> = places.iter().map(|p| w.horizons(p[0], p[1])).collect();
    println!("{:?} for a chunk", begin.elapsed() / 900);
    let shaded = found.iter().filter(|h| h[0].max(h[1]) > 0.1).count();
    println!("{shaded} of 900 places lie behind a mountain when the sun is low");
    assert!(shaded > 20);
    // A marked vertex keeps its light and knows both horizons.
    let k = found.iter().enumerate().max_by(|a, b| a.1[0].total_cmp(&b.1[0])).unwrap().0;
    let [x, z] = places[k];
    w.generate_chunk(x, z);
    let own = w.horizons(x, z);
    let mut v = [(x * 16) as f32, 80.0, (z * 16) as f32, 0.0, 0.0, 0.93, 0.0, 1.0, 0.0, 0.0];
    mark(&w, x, z, &mut v);
    let code = (v[5] / ABOVE).floor();
    assert!((v[5] - code * ABOVE - 0.93).abs() < 0.002);
    for (h, part) in own.into_iter().zip([code % 32.0, (code / 32.0).floor()]) {
        assert!((part / 31.0 * 0.75 - h.min(0.75)).abs() < 0.014, "{h} {part}");
    }
}

/// Woods make the land below them dark at every level of detail, with the same
/// shade on both sides of the border between two regions.
#[test]
fn far_land_lies_in_the_shade_of_its_trees() {
    let [rx, rz] = home(8);
    let sides = [[rx, rz], [rx + 1, rz]].map(|at| distant::region(&shallow(8, at, &[]), at, true));
    let border = ((rx + 1) * SIDE * 16) as f32;
    for level in 0..3u8 {
        let [mut dark, mut all] = [0, 0];
        let rims = sides.each_ref().map(|region| {
            let mut rim = std::collections::BTreeMap::new();
            region.index.runs(&[Some(level); ALL], Some(level as usize), Kind::Terrain, |first, count| {
                for v in region.vertices[first as usize * F..(first + count) as usize * F].chunks_exact(F) {
                    // Ground carries its second material here.
                    if v[3] >= 0.0 || v[9] <= 0.005 || v[9] >= 0.085 {
                        continue;
                    }
                    let size = (v[6] * v[6] + v[7] * v[7] + v[8] * v[8]).sqrt();
                    let shade = 5.0 - size / if size > 6.0 { 8.0 } else if size > 3.0 { 4.0 } else { 1.0 } * 5.0;
                    assert!((-0.001..=1.001).contains(&shade), "level {level}: {shade}");
                    (dark, all) = (dark + (shade > 0.3) as u32, all + 1);
                    if v[0] == border {
                        rim.insert(v[2] as i32, shade);
                    }
                }
            });
            rim
        });
        assert!(dark * 20 > all && dark * 10 < all * 9, "level {level}: {dark} of {all}");
        assert!(rims[0].len() > 8 && rims[0].iter().all(|(z, a)| rims[1].get(z).is_none_or(|b| (a - b).abs() < 0.01)), "level {level}");
    }
}

/// Fields are as large as whole chunks. Single stalks are for those who stand
/// beside them, and the chunk says that it looks different up close.
#[test]
fn a_field_costs_little_from_a_distance() {
    let mut w = world::World::with_land(42, 1);
    for (z, x) in (-1..=1).flat_map(|z| (-1..=1).map(move |x| (z, x))) {
        w.generate_chunk(x, z);
    }
    let count = |w: &world::World, near| {
        let m = mesh::viewed(w, 0, 0, near);
        (m.vertices.len() / F / 3, m.rooms, m.vertices)
    };
    let bare = count(&w, false).0;
    for (x, z) in (0..16).flat_map(|x| (0..16).map(move |z| (x, z))) {
        w.set_block(x, 150, z, block::STONE);
        w.set_block(x, 151, z, block::WET_FIELD);
        w.set_block(x, 152, z, block::wheat_cell(block::RIPE));
    }
    let (apart, beside) = (count(&w, false), count(&w, true));
    assert_eq!((apart.1, beside.1), (Some(false), Some(true)));
    assert!(apart.0 - bare < 20_000, "{} triangles", apart.0 - bare);
    assert!(beside.0 > apart.0 * 4, "no single stalks: {}", beside.0);
    let high = |v: &[f32]| v.chunks_exact(F).map(|v| v[1]).fold(0.0, f32::max);
    assert!((high(&apart.2) - high(&beside.2)).abs() < 0.3);

    w.shallow = true;
    for (z, x) in (-1..=SIDE).flat_map(|z| (-1..=SIDE).map(move |x| (z, x))) {
        w.generate_chunk(x, z);
    }
    let far = distant::region(&w, [0, 0], false);
    let field: Vec<_> = far.vertices.chunks_exact(3 * F).filter(|t| t[1] > 150.5 && t[1] < 153.5 && t[0] <= 16.0 && t[2] <= 16.0 && t[0] >= 0.0 && t[2] >= 0.0).collect();
    assert!(!field.is_empty() && field.len() < 1_500, "{} triangles", field.len());
    // Tops look up, seen from above they turn the way all others do.
    for t in field.iter().filter(|t| t[7] > 0.9) {
        let p = |k: usize| [t[k * F], t[k * F + 1], t[k * F + 2]];
        let (a, b, c) = (p(0), p(1), p(2));
        assert!((b[2] - a[2]) * (c[0] - a[0]) - (b[0] - a[0]) * (c[2] - a[2]) > 0.0);
    }
}

/// Nobody looks through the flank of ripe wheat beside what is lower.
#[test]
fn a_distant_field_is_closed_beside_lower_wheat() {
    for stage in [1, 3, block::RIPE] {
        let mut w = world::World::with_land(42, 1);
        w.shallow = true;
        for (z, x) in (-1..=SIDE).flat_map(|z| (-1..=SIDE).map(move |x| (z, x))) {
            w.generate_chunk(x, z);
        }
        for x in 4..=5 {
            w.set_block(x, 151, 4, block::WET_FIELD);
            w.set_block(x, 152, 4, block::wheat_cell(if x == 4 { block::RIPE } else { stage }));
        }
        let far = distant::region(&w, [0, 0], false);
        let flank: Vec<f32> = far.vertices.chunks_exact(F).filter(|v| v[0] == 5.0 && v[1] >= 152.0 && v[1] < 153.0 && v[2] >= 4.0 && v[2] <= 5.0 && v[6] > 0.9).map(|v| v[1]).collect();
        let (low, high) = flank.iter().fold((f32::MAX, 0.0f32), |(a, b), y| (a.min(*y), b.max(*y)));
        match stage {
            1 => assert!(low == 152.0 && high > 152.8, "{low} {high}"),
            3 => assert!(low > 152.4 && low < 152.6 && high > 152.8, "{low} {high}"),
            _ => assert!(flank.is_empty()),
        }
    }
}
