//! Exercise the atlas and greedy mesher without a GL context.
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
#[path = "../../apps/forger/src/render/cracks.rs"]
mod cracks;
#[path = "../../apps/forger/src/render/debris.rs"]
mod debris;
#[path = "../../apps/forger/src/render/tread.rs"]
mod tread;
#[path = "../../apps/forger/src/audio/lips.rs"]
mod lips;
#[path = "../../apps/forger/src/render/veil.rs"]
mod veil;
#[path = "../../apps/forger/src/render/waves.rs"]
mod waves;
#[path = "../../apps/forger/src/render/sheet.rs"]
mod sheet;
#[path = "../../apps/forger/src/render/detail.rs"]
mod detail;
#[path = "../../apps/forger/src/render/glow.rs"]
mod glow;
#[path = "../../apps/forger/src/render/surface.rs"]
mod surface;
#[path = "../../apps/forger/src/render/plane.rs"]
mod plane;
#[path = "../../apps/forger/src/render/skies.rs"]
mod skies;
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
#[path = "forger_towers.rs"]
mod towers;

#[test]
fn voxel_skips_cover_only_empty_space_and_use_the_largest_aligned_cube() {
    use surface::{build, BASE, HEIGHT};
    let mut chunk = world::Chunk::new();
    let occupied = [
        (0, 0, 0, block::GRASS),
        (1, 0, 0, block::DIRT),
        (6, 3, 10, block::WOOD_LOG),
        (8, 15, 2, block::BRICK),
        (15, 31, 15, block::LEAVES),
    ];
    for (x, y, z, id) in occupied {
        chunk.set(x, y + BASE, z, id);
    }
    let tile = build(&chunk).unwrap();
    assert_eq!(tile.len(), HEIGHT * 16 * 16);
    for (i, &pixel) in tile.iter().enumerate() {
        let (x, y, z) = (i % 16, i / 256, (i / 16) % 16);
        let mut size = 0;
        for side in [1, 2, 4, 8, 16] {
            if occupied.iter().any(|&(ox, oy, oz, _)| {
                (x / side, y / side, z / side) == (ox / side, oy / side, oz / side)
            }) {
                break;
            }
            size = side;
        }
        assert_eq!(pixel[3], size as u8, "at {x},{y},{z}");
        if size > 0 {
            assert_eq!(pixel[2] as usize * size, 128);
        } else {
            use textures::{face_block_id, slot, Face};
            let id = chunk.get(x, BASE + y, z);
            assert_eq!(pixel[0] as usize, slot(face_block_id(id, Face::North)));
            assert_eq!(pixel[1] as usize, slot(face_block_id(id, Face::Bottom)));
        }
    }
}

#[test]
fn reflection_cache_tracks_covered_voxels_removal_and_texture_boundaries() {
    use surface::{build, copy_tile, BASE, EMPTY, HEIGHT, SIZE};
    let mut scene = world::World::new(0);
    let mut chunk = world::Chunk::new();
    chunk.set(0, BASE - 1, 0, block::STONE);
    chunk.set(0, BASE, 0, block::TORCH);
    chunk.set(0, BASE + HEIGHT, 0, block::LEAVES);
    assert!(build(&chunk).is_none());
    chunk.set(15, BASE + HEIGHT - 1, 15, block::GRASS);
    scene.chunks.insert((-1, 0), chunk);
    let first = mesh::build_chunk_mesh(&scene, -1, 0).surface.unwrap();
    scene.set_block(-1, BASE as i32, 15, block::BRICK);
    let second = mesh::build_chunk_mesh(&scene, -1, 0).surface.unwrap();
    assert_ne!(
        first, second,
        "an unchanged canopy must not hide edits below"
    );
    let mut pixels = vec![EMPTY; SIZE * SIZE * HEIGHT];
    copy_tile(&mut pixels, 7, 7, &second);
    assert_eq!(pixels[SIZE * SIZE - 1][0] as block::Id, block::BRICK);
    assert_eq!(pixels.last().unwrap()[1] as block::Id, block::DIRT);
    assert_eq!(pixels[0], EMPTY);
    scene.set_block(-1, BASE as i32, 15, block::AIR);
    assert_eq!(
        mesh::build_chunk_mesh(&scene, -1, 0).surface.unwrap(),
        first
    );
    scene.set_block(-1, (BASE + HEIGHT - 1) as i32, 15, block::AIR);
    assert!(mesh::build_chunk_mesh(&scene, -1, 0).surface.is_none());
}

#[test]
fn atlas_faces_are_populated_and_inset() {
    use textures::*;
    let atlas = generate_atlas().color;
    let later = block::CONCRETE_WET..=block::AMBER_GLASS;
    assert!(later.clone().all(|id| slot(id) >= 64), "a place of their own");
    for id in (1..block::BLOCK_COUNT as block::Id).chain(later) {
        for face in [Face::Top, Face::North, Face::Bottom] {
            let tile = face_block_id(id, face);
            let (left, top, right, bottom) = block_uv(tile);
            for (u, v) in [(left, top), (right, bottom)] {
                let x = (u * ATLAS_W as f32) as usize;
                let y = (v * ATLAS_H as f32) as usize;
                assert_eq!((y / TEX_SIZE) * ATLAS_COLS + x / TEX_SIZE, slot(tile));
                assert_ne!(atlas[(y * ATLAS_W + x) * 4 + 3], 0);
            }
        }
    }
    for id in [block::GRASS, block::WOOD_LOG, block::LEAVES, block::TORCH] {
        assert_ne!(face_block_id(id, Face::Top), face_block_id(id, Face::North));
    }
}

#[test]
fn every_tile_beside_the_blocks_shows_itself() {
    use textures::*;
    let own = [FLAME, WOOL, SKIN, HAIR, FUR, TROUSERS, METAL, DARK, GLOW, HUSK, RED, SHIRT, SHIRT + 1, SHIRT + 4, COPPER_LIVE, STRAW];
    let mut places: Vec<usize> = own.iter().map(|&t| slot(t)).collect();
    for t in own {
        assert_eq!(face_block_id(t, Face::North), t);
        assert!(!block::known(t), "{t} is also a cell");
        assert!(slot(t) >= block::PAINTED as usize, "{t} borrows the look of a block");
    }
    places.sort();
    places.dedup();
    assert_eq!(places.len(), own.len());
    assert_eq!(slot(face_block_id(block::CHEST + 5, Face::Top)), block::WOOD_PLANKS as usize);
    for lit in [block::LAMP_ON, block::CABLE_ON] {
        assert!(slot(face_block_id(lit, Face::Top)) >= block::PAINTED as usize);
    }
}

#[test]
fn water_gets_deeper_without_steps_and_omits_submerged_voxels() {
    let mut scene = world::World::new(0);
    let mut chunk = world::Chunk::new();
    for (x, depth) in [1, 3, 8, 11].into_iter().enumerate() {
        chunk.set(x, 15 - depth, 0, block::SAND);
        for y in 16 - depth..=15 {
            chunk.set(x, y, 0, block::WATER);
        }
    }
    chunk.set(7, 42, 0, block::LEAVES);
    scene.chunks.insert((0, 0), chunk);
    let out = mesh::build_chunk_mesh(&scene, 0, 0);
    assert!(out.surface.is_none());
    assert_eq!(out.water_vertex_count, 24);
    let water = &out.vertices[out.solid_vertex_count as usize * mesh::FLOATS_PER_VERTEX..];
    // Where columns of 1, 3, 8 and 11 blocks meet, the mean of both.
    for v in water.chunks_exact(mesh::FLOATS_PER_VERTEX) {
        assert_eq!(v[5], [0.125, 0.25, 0.6875, 1.0, 1.0][v[0] as usize]);
    }
}

/// A lake above sea level with a sandy bank on one side and a built
/// retaining wall on the other. The same edge survives the switch to a
/// distant region, even where flat water can become one large face.
#[test]
fn natural_banks_fade_but_built_walls_keep_the_water() {
    use mesh::{distant, Kind, FLOATS_PER_VERTEX as N};
    let mut scene = world::World::new(0);
    let mut chunk = world::Chunk::new();
    let y = world::SEA_LEVEL as usize + 12;
    for z in 0..16 {
        for x in 0..16 {
            let wet = (4..12).contains(&x);
            let floor = if wet { y - 1 - (x == 8) as usize } else { y };
            chunk.set(x, floor, z, if x >= 12 { block::CONCRETE } else { block::SAND });
            for h in floor + 1..=y {
                chunk.set(x, h, z, block::WATER);
            }
        }
    }
    chunk.survey();
    scene.chunks.insert((0, 0), chunk);
    let check = |water: &[f32], far: bool| {
        let mut seen = [false; 3];
        for v in water.chunks_exact(N) {
            let i = match v[0] as i32 {
                4 => 0,
                8 | 9 => 1,
                12 => 2,
                _ => continue,
            };
            assert_eq!(v[1], (y + 1) as f32);
            assert!(v[4] >= 2.0, "no tide in a lake");
            assert_eq!(v[7] > 1.0, i == 0, "bank {i}, far {far}, {v:?}");
            seen[i] = true;
        }
        assert_eq!(seen, [true; 3], "both shores and the middle, far {far}");
    };
    for fine in [false, true] {
        scene.sea.fine = fine;
        let near = mesh::build_chunk_mesh(&scene, 0, 0);
        let (first, count) = near.ranges.all(Kind::Water);
        check(&near.vertices[first as usize * N..(first + count) as usize * N], false);
        let far = distant::region(&scene, [0, 0], fine);
        let mut water = Vec::new();
        far.index.runs(&[Some(2); (distant::SIDE * distant::SIDE) as usize], None, Kind::Water, |first, count| {
            water.extend_from_slice(&far.vertices[first as usize * N..(first + count) as usize * N]);
        });
        check(&water, true);
    }
}

/// Ground as high as the surface has no line where both meet. It lies beyond
/// that line, or the whole cell would be white with foam.
#[test]
fn level_ground_in_the_water_is_not_covered_with_foam() {
    use mesh::{Kind, FLOATS_PER_VERTEX as N};
    let mut scene = world::World::new(0);
    let mut chunk = world::Chunk::new();
    let y = world::SEA_LEVEL as usize;
    for (x, z) in (0..16).flat_map(|x| (0..16).map(move |z| (x, z))) {
        chunk.set(x, y - 2, z, block::SAND);
        let id = if (6..9).contains(&x) && (6..9).contains(&z) { block::DIRT } else if [x, z] == [12, 12] { block::COBBLESTONE } else { block::WATER };
        chunk.set(x, y - 1, z, id);
        chunk.set(x, y, z, id);
    }
    chunk.survey();
    scene.chunks.insert((0, 0), chunk);
    let near = mesh::build_chunk_mesh(&scene, 0, 0);
    let (first, count) = near.ranges.all(Kind::Water);
    let water = &near.vertices[first as usize * N..(first + count) as usize * N];
    // The level middle of a piece of land, and a single stone.
    let inside = |v: &&[f32]| v[3] <= -1.0 && [7.0..=8.0, 12.0..=13.0].iter().any(|r| r.contains(&v[0]) && r.contains(&v[2]));
    let all: Vec<_> = water.chunks_exact(N).filter(inside).map(|v| v[5]).collect();
    assert!(all.len() >= 12, "high water still gets there");
    // FS_SHORE: the line is at -0.8, nothing is left of it from -1.04 on.
    assert!(all.iter().all(|light| *light <= -1.04), "{all:?}");
    assert!(render_text().contains("foam *= clamp((1.3 - vShore) * 5.0, 0.0, 1.0);"));
}

fn render_text() -> &'static str {
    include_str!("../../apps/forger/src/render/gpu_shaders.rs")
}

/// Where sloping ground comes out of the water nothing may be left of it, or it
/// ends at a hard line. And where it is deep enough it is not lost yet.
#[test]
fn the_edge_of_a_lake_follows_the_ground() {
    use mesh::{Kind, FLOATS_PER_VERTEX as N};
    let mut scene = world::World::new(164);
    scene.ensure_chunks_around(0, 0, 6);
    let (mut edge, mut wrong, mut all, mut more) = ([0; 3], [0; 3], 0, 0);
    for (cx, cz) in (-4..4).flat_map(|x| (-4..4).map(move |z| (x, z))) {
        let ground = mesh::ground::Ground::new(&scene, cx, cz);
        let near = mesh::build_chunk_mesh(&scene, cx, cz);
        let (first, count) = near.ranges.all(Kind::Water);
        all += near.vertices.len() / N;
        more += count as usize;
        for t in near.vertices[first as usize * N..(first + count) as usize * N].chunks_exact(N * 3) {
            if t.chunks_exact(N).any(|v| v[4] > 1.0 || v[7] < 0.9) {
                continue;
            }
            // Some points within every triangle.
            for w in [[0.34, 0.33, 0.33], [0.8, 0.1, 0.1], [0.1, 0.8, 0.1], [0.1, 0.1, 0.8]] {
                let [x, z] = [0, 2].map(|k| (0..3).map(|i| t[i * N + k] * w[i]).sum::<f32>());
                let (bx, bz) = (x.floor(), z.floor());
                let Some(high) = ground.sloping(bx as i32, bz as i32, [x - bx, z - bz]) else { continue };
                // Also in a dry summer, when the level sinks. See VS_WATER.
                for (i, rise) in [0.0, -0.2, -0.35f32].into_iter().enumerate() {
                    // High water on land moves less and lies a little lower.
                    let moved = |k: usize| rise * (1.0 - t[k * N + 4].clamp(0.0, 1.0));
                    let own = |light: f32, moved: f32| if light < 0.0 { light + moved * 2.7 } else if moved < 0.0 { light.min(((light * 8.0 - 0.3).max(0.0) + moved) * 2.7) } else { light };
                    let light: f32 = (0..3).map(|k| own(t[k * N + 5], moved(k)) * w[k]).sum();
                    let deep = (0..3).map(|k| (t[k * N + 1] + moved(k)) * w[k]).sum::<f32>() - high;
                    if deep.abs() < 0.5 {
                        edge[i] += 1;
                        // vRim, from 0 to 1.
                        let seen = (2.2 + light * 2.75).clamp(0.0, 1.0);
                        wrong[i] += (deep.abs() < 0.03 && seen > 0.45 || deep > 0.25 && seen < 0.5) as i32;
                    }
                }
            }
        }
    }
    println!("{edge:?} points at the shore, {wrong:?} wrong, water has {more} of {all} corners");
    assert!((0..3).all(|i| edge[i] > 2000 && wrong[i] == 0), "{wrong:?} of {edge:?}");
}

#[test]
fn the_colour_of_a_lake_has_no_seam_between_chunks() {
    let mut scene = world::World::new(164);
    scene.ensure_chunks_around(0, 0, 6);
    let mut corners = std::collections::HashMap::new();
    let mut across = 0;
    for (cx, cz) in (-4..4).flat_map(|x| (-4..4).map(move |z| (x, z))) {
        let out = mesh::build_chunk_mesh(&scene, cx, cz);
        let water = &out.vertices[out.solid_vertex_count as usize * mesh::FLOATS_PER_VERTEX..];
        // Not the hidden sheet of high water on land.
        for v in water.chunks_exact(mesh::FLOATS_PER_VERTEX).filter(|v| v[1] == (world::SEA_LEVEL + 1) as f32 && v[3] >= 0.0) {
            let (depth, first) = *corners.entry(((v[0] * 4.0) as i32, (v[2] * 4.0) as i32)).or_insert((v[5], (cx, cz)));
            // Above a step below the surface both sides have their own depth.
            assert!((depth - v[5]).abs() < 0.05, "corner {} {}: {depth} {}", v[0], v[2], v[5]);
            across += (first != (cx, cz)) as u32;
        }
    }
    assert!(across > 20, "{across} corners lie between two chunks");
}

#[test]
fn the_hands_have_a_place_that_nothing_else_shows() {
    use textures::*;
    assert_eq!(slot(HAND), block::AIR as usize);
    assert!((0..1100).filter(|id| *id != HAND).all(|id| slot(id) != slot(HAND)));
    // Their skin is warm and no copy of the one that figures have.
    let mean = |id| {
        let [colors, _] = layer(slot(id), 64);
        [0, 1, 2].map(|k| colors.chunks_exact(4).map(|c| c[k] as f32).sum::<f32>() / 4096.0)
    };
    let (own, others) = (mean(HAND), mean(SKIN));
    assert!(own[0] > own[1] * 1.3 && own[1] > own[2] * 1.2, "{own:?}");
    assert!((0..3).all(|k| own[k] < others[k] - 8.0), "{own:?} {others:?}");
    // Nothing on a shore shows it.
    let mut scene = world::World::new(164);
    scene.ensure_chunks_around(0, 0, 6);
    let mut wet = 0;
    for (cx, cz) in (-4..4).flat_map(|x| (-4..4).map(move |z| (x, z))) {
        let out = mesh::build_chunk_mesh(&scene, cx, cz);
        wet += out.water_vertex_count;
        for v in out.vertices[..out.solid_vertex_count as usize * mesh::FLOATS_PER_VERTEX].chunks_exact(mesh::FLOATS_PER_VERTEX) {
            let place = (v[4] * ATLAS_ROWS as f32) as usize * ATLAS_COLS + (v[3].abs() * ATLAS_COLS as f32) as usize;
            assert_ne!(place, slot(HAND), "{v:?}");
        }
    }
    assert!(wet > 1000, "{wet}");
}

#[test]
fn a_running_fountain_shows_water() {
    use textures::*;
    let mut out = Vec::new();
    mesh::machines::splash(&mut out, [0, 0, 0], 0.3);
    assert!(!out.is_empty());
    for v in out.chunks_exact(mesh::FLOATS_PER_VERTEX) {
        let place = (v[4] * ATLAS_ROWS as f32) as usize * ATLAS_COLS + (v[3].abs() * ATLAS_COLS as f32) as usize;
        assert_eq!(place, slot(block::WATER));
    }
    let [colors, _] = layer(slot(block::WATER), 64);
    let [r, g, b] = [0, 1, 2].map(|k| colors.chunks_exact(4).map(|c| c[k] as f32).sum::<f32>() / 4096.0);
    assert!(r < 60.0 && g > 120.0 && b > g, "{r} {g} {b}");
}

#[test]
fn adjacent_lanterns_keep_separate_posts_across_negative_coordinates() {
    let mut scene = world::World::new(0);
    let mut chunk = world::Chunk::new();
    chunk.set(0, 4, 0, block::TORCH);
    chunk.set(1, 4, 0, block::TORCH);
    scene.chunks.insert((-1, 0), chunk);
    let out = mesh::build_chunk_mesh(&scene, -1, 0);
    // Two torches of the same size, each in the middle of its own cell.
    let solid = &out.vertices[..out.solid_vertex_count as usize * mesh::FLOATS_PER_VERTEX];
    let in_cell = |x: f32| solid.chunks_exact(mesh::FLOATS_PER_VERTEX).filter(|v| (x..x + 1.0).contains(&v[0])).count();
    assert!(in_cell(-16.0) > 100 && in_cell(-16.0) == in_cell(-15.0) && in_cell(-16.0) * 2 == out.solid_vertex_count as usize);
    for v in solid.chunks_exact(mesh::FLOATS_PER_VERTEX) {
        let local = (v[0] + 16.0).fract();
        assert!((0.38..=0.62).contains(&local));
        assert!((4.0..5.0).contains(&v[1]));
        assert!((0.38..=0.62).contains(&v[2]));
    }
}

#[test]
fn material_normals_are_unit_length_and_preserve_flat_tiles() {
    use textures::*;
    let atlas = generate_atlas();
    assert_eq!(atlas.color.len(), atlas.normals.len());
    for id in [
        block::GRASS,
        block::LEAVES,
        block::WOOD_LOG,
        block::DIRT,
        block::SAND,
        block::GLASS,
    ] {
        let start =
            id as usize / ATLAS_COLS * TEX_SIZE * ATLAS_W + id as usize % ATLAS_COLS * TEX_SIZE;
        let mut slopes = 0;
        for y in 0..TEX_SIZE {
            for x in 0..TEX_SIZE {
                let i = (start + y * ATLAS_W + x) * 4;
                let sample = &atlas.normals[i..i + 4];
                let length_squared = sample[..3]
                    .iter()
                    .map(|n| ((*n as f32 - 128.0) / 127.0).powi(2))
                    .sum::<f32>();
                assert!((0.965..1.035).contains(&length_squared), "{id} {sample:?}");
                assert!(sample[2] > 128);
                if sample[0] != 128 || sample[1] != 128 {
                    slopes += 1;
                }
            }
        }
        if id == block::GLASS {
            assert_eq!(slopes, 0);
        } else {
            assert!(
                slopes > TEX_SIZE * TEX_SIZE / 2,
                "tile {id} has only {slopes} textured normals"
            );
        }
    }
}

#[test]
fn rounded_leaves_keep_a_closed_silhouette_across_chunk_seams() {
    let mut scene = world::World::new(0);
    for (cx, x) in [(-1, 15), (0, 0)] {
        let mut chunk = world::Chunk::new();
        chunk.set(x, 8, 7, block::LEAVES);
        scene.chunks.insert((cx, 0), chunk);
    }
    let mut edges = std::collections::BTreeMap::new();
    for cx in [-1, 0] {
        let mesh = mesh::build_chunk_mesh(&scene, cx, 0);
        assert_eq!(mesh.solid_vertex_count, 30);
        assert!(mesh
            .vertices
            .chunks_exact(mesh::FLOATS_PER_VERTEX)
            .any(|p| p[0].fract() != 0.0));
        for tri in mesh.vertices.chunks_exact(3 * mesh::FLOATS_PER_VERTEX) {
            let at = |i: usize| [0, 1, 2].map(|j| tri[i * mesh::FLOATS_PER_VERTEX + j].to_bits());
            for (a, b) in [(0, 1), (1, 2), (2, 0)] {
                let mut edge = [at(a), at(b)];
                assert_ne!(edge[0], edge[1]);
                edge.sort();
                *edges.entry(edge).or_insert(0) += 1;
            }
        }
    }
    assert!(edges.values().all(|count| *count == 2));
}

#[test]
fn plants_are_sparse_stable_and_disappear_when_covered() {
    let mut scene = world::World::new(0);
    let mut chunk = world::Chunk::new();
    for x in 0..16 {
        for z in 0..16 {
            chunk.set(x, 1, z, block::GRASS);
        }
    }
    scene.chunks.insert((-1, 0), chunk);
    let mesh = mesh::build_chunk_mesh(&scene, -1, 0);
    assert_eq!(
        mesh.vertices,
        mesh::build_chunk_mesh(&scene, -1, 0).vertices
    );
    assert!((2500..7000).contains(&mesh.detail_vertex_count), "{}", mesh.detail_vertex_count);
    let detail =
        (mesh.solid_vertex_count - mesh.detail_vertex_count) as usize * mesh::FLOATS_PER_VERTEX;
    for v in mesh.vertices[detail..].chunks_exact(mesh::FLOATS_PER_VERTEX) {
        // Long blades lean a little over the edge of their cell.
        assert!((-16.4..0.4).contains(&v[0]) && (-0.4..16.4).contains(&v[2]));
        assert!((1.98..2.8).contains(&v[1]));
        assert!(v[3] < 0.0 && v[7] > 0.0);
    }
    // Slim blades, no broad leaves with a picture of a meadow.
    for t in mesh.vertices[detail..].chunks_exact(3 * mesh::FLOATS_PER_VERTEX) {
        let p = |i: usize| core::array::from_fn(|k| t[i % 3 * mesh::FLOATS_PER_VERTEX + k]);
        let least = (0..3).map(|i| math::length(math::sub(p(i), p(i + 1)))).fold(f32::MAX, f32::min);
        assert!(least < 0.05, "{least}");
    }
    let chunk = scene.chunks.get_mut(&(-1, 0)).unwrap();
    for x in 0..16 {
        for z in 0..16 {
            chunk.set(x, 2, z, block::STONE);
        }
    }
    assert_eq!(mesh::build_chunk_mesh(&scene, -1, 0).detail_vertex_count, 0);
}

#[test]
fn harvesting_a_crown_restores_the_original_block_faces_on_logs() {
    let mut scene = world::World::new(0);
    let mut chunk = world::Chunk::new();
    chunk.set(7, 1, 8, block::GRASS);
    for y in 2..6 {
        chunk.set(7, y, 8, block::WOOD_LOG);
    }
    chunk.set(7, 6, 8, block::LEAVES);
    scene.chunks.insert((0, 0), chunk);
    let tree = mesh::build_chunk_mesh(&scene, 0, 0);
    assert!(tree
        .vertices
        .chunks_exact(mesh::FLOATS_PER_VERTEX)
        .any(|v| v[1] == 2.0 && v[3] < 0.0 && v[0].fract() != 0.0));
    assert_eq!(scene.get_block(7, 3, 8), block::WOOD_LOG);
    scene.set_block(7, 6, 8, block::AIR);
    let logs = mesh::build_chunk_mesh(&scene, 0, 0);
    assert!(logs
        .vertices
        .chunks_exact(mesh::FLOATS_PER_VERTEX)
        .all(|v| v[3] >= 0.0));
}

#[test]
fn terrain_ranges_trim_only_clipped_layers_and_never_draw_water_as_solid() {
    // Orthographic box centered at x=z=8, with a vertical half-width of 4.
    let camera = |y: f32| {
        [
            0.125,
            0.,
            0.,
            0.,
            0.,
            0.25,
            0.,
            0.,
            0.,
            0.,
            0.125,
            0.,
            -1.,
            -y * 0.25,
            -1.,
            1.,
        ]
    };
    let mut scene = world::World::new(0);
    let mut chunk = world::Chunk::new();
    for y in [4, 35, 67] {
        chunk.set(7, y, 7, block::STONE);
    }
    chunk.set(8, 67, 8, block::WATER);
    scene.chunks.insert((0, 0), chunk);
    let mesh = mesh::build_chunk_mesh(&scene, 0, 0);
    let draw = |y, water: bool| mesh.ranges.draw(&camera(y), if water { mesh::Kind::Water } else { mesh::Kind::Terrain }, false, 0.0);
    assert_eq!(draw(4., false), (0, 36));
    assert_eq!(draw(35., false), (36, 36));
    assert_eq!(draw(67., false), (72, 36));
    assert_eq!(
        draw(72., false),
        (72, 36),
        "retain geometry touching the plane"
    );
    assert_eq!(draw(73., false), (0, 0));
    assert_eq!(draw(67., true), (108, 6));
    assert_eq!(draw(35., true), (0, 0));

    // The basin stays put at high water. From below its rim the river
    // can still reflect the land, even in the same chunk.
    let river = world::SEA_LEVEL;
    scene.chunks.get_mut(&(0, 0)).unwrap().set(6, river as usize, 8, block::WATER);
    let mesh = mesh::build_chunk_mesh(&scene, 0, 0);
    let level = |eye| mesh.ranges.water_level(&camera(67.), 0.75, eye);
    assert_eq!(level(70.), Some(68.));
    assert_eq!(level(67.), Some(river as f32 + 1.75));
    assert_eq!(level(65.8), None);
    assert_eq!(mesh.ranges.draw(&camera(67.), mesh::Kind::Water, false, 0.75), (108, 12));
    assert_eq!(mesh.ranges.draw(&camera(69.5), mesh::Kind::Water, false, 0.75), (108, 12));
    assert_eq!(mesh.ranges.draw(&camera(69.5), mesh::Kind::Water, false, 0.0), (114, 6));
}

#[test]
fn static_shapes_follow_their_terrain_layer_in_the_draw_range() {
    use mesh::{Kind, FLOATS_PER_VERTEX as N};
    let mut scene = world::World::new(0);
    let mut chunk = world::Chunk::new();
    chunk.set(3, 4, 3, block::BONES);
    chunk.set(4, 35, 4, block::TABLE);
    chunk.set(10, 35, 10, block::CONCRETE);
    chunk.set(12, 67, 12, block::TABLE);
    scene.chunks.insert((0, 0), chunk);
    let m = mesh::build_chunk_mesh(&scene, 0, 0);
    let draw = |y: f32| {
        let camera = [
            0.125, 0., 0., 0.,
            0., 0.25, 0., 0.,
            0., 0., 0.125, 0.,
            -1., -y * 0.25, -1., 1.,
        ];
        m.ranges.draw(&camera, Kind::Terrain, false, 0.)
    };
    let mut end = 0;
    for y in [4., 35., 67.] {
        let (first, count) = draw(y);
        assert!(count > 0);
        assert_eq!(first, end);
        end += count;
        let band = &m.vertices[first as usize * N..end as usize * N];
        assert!(band.chunks_exact(N).all(|p| (p[1] - y).abs() <= 1.1));
        if y == 35. {
            // The table precedes the ordinary faces, without a second draw.
            assert!(band[0] < 6. && band[band.len() - N] >= 10.);
        }
    }
    assert_eq!(m.ranges.all(Kind::Terrain), (0, end));
    assert_eq!(draw(50.), (0, 0));
}

#[test]
fn showcase_visibility_compares_the_same_mesh_and_camera() {
    // Match the initial 800x600 camera, before the next streaming pass.
    let mut scene = world::World::new(164);
    scene.ensure_chunks_around(0, 0, 2);
    let pitch = 0.22f32;
    let (s, c) = pitch.sin_cos();
    let w = 69.6 * s + 0.5 * c;
    let f = 1.0 / 35.0f32.to_radians().tan();
    let mvp = [
        f * 0.75,
        0.,
        0.,
        0.,
        0.,
        c * f,
        -s * 1.0002,
        -s,
        0.,
        -s * f,
        -1.0002 * c,
        -c,
        -0.375 * f,
        (-69.6 * c + 0.5 * s) * f,
        1.0002 * w - 0.20002,
        w,
    ];
    let (mut previous, mut visible) = (0, 0);
    for &(x, z) in scene.chunks.keys() {
        let dx = x as f32 * 16. + 7.5;
        let dz = z as f32 * 16. + 7.5;
        let distance = dx * dx + dz * dz;
        if distance > 38. * 38. {
            continue;
        }
        let mesh = mesh::build_chunk_mesh(&scene, x, z);
        let include_grass = distance < 900.;
        // The former draw loop rejected distant chunks behind the camera.
        if distance <= 256. || dz <= 12. {
            previous += mesh.vertex_count
                - if include_grass {
                    0
                } else {
                    mesh.detail_vertex_count
                };
        }
        let (first, solid) = mesh.ranges.draw(&mvp, mesh::Kind::Terrain, include_grass, 0.0);
        let (start, water) = mesh.ranges.draw(&mvp, mesh::Kind::Water, false, 0.0);
        assert!(first + solid <= mesh.solid_vertex_count);
        if water != 0 {
            assert_eq!(start, mesh.solid_vertex_count);
            assert_eq!(water, mesh.water_vertex_count);
        }
        visible += solid + water;
    }
    println!("showcase vertices, previous selection={previous}, visible ranges={visible}");
    assert!(visible > 0 && visible < previous);
}

#[test]
fn glass_and_parts_of_circuits_have_their_own_passes() {
    let mut w = world::World::new(1);
    w.ensure_chunks_around(0, 0, 0);
    let plain = mesh::build_chunk_mesh(&w, 0, 0);
    w.set_block(4, 150, 4, block::GLASS);
    w.set_block(5, 150, 4, block::GLASS);
    let glass = mesh::build_chunk_mesh(&w, 0, 0);
    // One block of two panes, nothing between them.
    let panes = |m: &mesh::ChunkMesh| m.vertices.chunks_exact(mesh::FLOATS_PER_VERTEX).filter(|v| v[1] > 149.9).count();
    assert_eq!(panes(&glass) - panes(&plain), 36);
    w.set_block(9, 149, 9, block::STONE);
    w.set_block(9, 150, 9, block::CABLE_ON);
    w.set_block(9, 150, 8, block::LAMP_ON);
    let parts = mesh::build_chunk_mesh(&w, 0, 0);
    assert_eq!(parts.torches.len(), 1);
    assert_eq!(parts.vertices.len(), parts.vertex_count as usize * mesh::FLOATS_PER_VERTEX);
    assert!(parts.vertices.iter().all(|v| v.is_finite()));
}

#[test]
fn seasons_recolour_only_green_and_snow_covers_only_tops() {
    use textures::*;
    let plain = generate_atlas().color;
    let still = [[1.0, 1.0, 1.0, 0.0]; 2];
    let mean = |pixels: &[u8], id: block::Id| {
        let (u, v, _, _) = block_uv(id);
        let (x0, y0) = ((u * ATLAS_W as f32) as usize, (v * ATLAS_H as f32) as usize);
        let mut sum = [0u32; 3];
        for y in y0..y0 + TEX_SIZE {
            for x in x0..x0 + TEX_SIZE {
                for k in 0..3 {
                    sum[k] += pixels[(y * ATLAS_W + x) * 4 + k] as u32;
                }
            }
        }
        sum.map(|s| s / (TEX_SIZE * TEX_SIZE) as u32)
    };
    assert_eq!(seasonal(&plain, &still, 0.0), plain);
    let autumn = seasonal(&plain, &[[1.35, 1.05, 0.34, 0.6], [2.05, 0.78, 0.14, 0.92]], 0.0);
    let leaves = mean(&autumn, block::LEAVES);
    assert!(leaves[0] > leaves[1], "{leaves:?}");
    let winter = seasonal(&plain, &still, 1.0);
    assert!(mean(&winter, block::GRASS).iter().all(|&c| c > 190));
    for id in [block::STONE, block::DIRT, block::LEAVES, block::WOOD_PLANKS] {
        assert_eq!(mean(&winter, id), mean(&plain, id));
    }
}

/// An empty place high above the land with a wall of stone at x = 8.
fn walled() -> world::World {
    let mut w = world::World::new(1);
    for cx in -1..=1 {
        for cz in -1..=1 {
            w.generate_chunk(cx, cz);
        }
    }
    for x in -8..24 {
        for z in -8..24 {
            for y in 110..122 {
                let edge = x == -8 || x == 23 || z == -8 || z == 23 || y == 110 || y == 121;
                w.set_block(x, y, z, if edge || x == 8 { block::STONE } else { block::AIR });
            }
        }
    }
    w
}

#[test]
fn torchlight_stops_at_a_wall_and_goes_through_a_door() {
    let mut w = walled();
    let from = glow::Flood::start([8.0, 115.0, 8.0]);
    let flame = [[6.5, 112.8, 8.5]];
    let dark = glow::Flood::new(&w, from, &flame);
    assert_eq!(dark.way(6, 112, 8), Some(0.0));
    assert_eq!(dark.way(6, 112, 5), Some(3.0));
    assert_eq!(dark.way(9, 112, 8), None, "through the wall");
    // Walls take no part in the mean of the shader, unlit air does.
    let pixels = dark.pixels();
    let at = |x: i32, y: i32, z: i32| {
        let [x, y, z] = [x - from[0], y - from[1], z - from[2]];
        let i = ((y / 8 * 64 + z) * glow::WIDTH + y % 8 * 64 + x) as usize * 4;
        (pixels[i], pixels[i + 3])
    };
    assert_eq!(at(6, 112, 8), (255, 255));
    assert_eq!(at(8, 112, 8), (0, 0));
    assert_eq!(at(9, 112, 8), (0, 255));

    w.set_block(8, 112, 11, block::AIR);
    let lit = glow::Flood::new(&w, from, &flame);
    let way = lit.way(9, 112, 8).expect("the door is open");
    // One across and three straight to the door, four behind it.
    assert!((way - 8.4).abs() < 0.01, "{way}");
}

#[test]
fn water_knows_its_shore() {
    let mut w = walled();
    for x in -7..8 {
        for z in -7..23 {
            w.set_block(x, 111, z, block::WATER);
        }
    }
    let mesh = mesh::build_chunk_mesh(&w, 0, 0);
    // Water at the wall reaches from open water at x = 7 to land at x = 8.
    let mut seen = [0; 2];
    for v in mesh.vertices.chunks(10).filter(|v| v[1] == 112.0 && v[9] == 1.0) {
        assert_eq!(v[3], if v[0] == 8.0 { 1.0 } else { 0.0 }, "{v:?}");
        seen[(v[0] == 8.0) as usize] += 1;
    }
    assert!(seen[0] > 0 && seen[1] > 0);
}

#[test]
fn large_tiles_go_on_in_their_border_and_have_true_slopes() {
    use textures::*;
    let (side, border) = (FINE + FINE / 4, FINE / 8);
    let mut count = 0;
    for ([x, y], [colors, slopes]) in fine_tiles() {
        assert!(x + side <= WIDE && y + side <= HIGH);
        assert_eq!((colors.len(), slopes.len()), (side * side * 4, side * side * 4));
        for i in (0..side).step_by(7) {
            for k in 0..border {
                let at = |x: usize, y: usize| &colors[(y * side + x) * 4..][..3];
                assert_eq!(at(k, i), at(k + FINE, i));
                assert_eq!(at(i, k), at(i, k + FINE));
            }
        }
        for n in slopes.chunks_exact(4).step_by(31) {
            let long: f32 = n[..3].iter().map(|&v| ((v as f32 - 127.5) / 127.0).powi(2)).sum();
            assert!((0.95..1.05).contains(&long) && n[2] > 127, "{n:?}");
        }
        count += 1;
    }
    assert!(count > 50);
}

#[test]
fn a_free_cactus_grows_round_and_a_walled_one_stays_a_block() {
    let mesh = |wall: bool| {
        let mut scene = world::World::new(0);
        let mut chunk = world::Chunk::new();
        chunk.set(8, 3, 8, block::SAND);
        (4..8).for_each(|y| chunk.set(8, y, 8, block::CACTUS));
        if wall {
            chunk.set(9, 6, 8, block::BRICK);
        }
        scene.chunks.insert((0, 0), chunk);
        mesh::build_chunk_mesh(&scene, 0, 0)
    };
    let free = mesh(false);
    assert!((1000..6000).contains(&free.solid_vertex_count), "{}", free.solid_vertex_count);
    let mut widest = 0.0f32;
    for v in free.vertices.chunks_exact(mesh::FLOATS_PER_VERTEX).filter(|v| v[1] > 4.01) {
        assert!(v.iter().all(|f| f.is_finite()));
        let far = ((v[0] - 8.5).powi(2) + (v[2] - 8.5).powi(2)).sqrt();
        widest = widest.max(far);
        assert!(v[1] < 8.3 && far < 1.0, "{v:?}");
        assert!((v[6].powi(2) + v[7].powi(2) + v[8].powi(2) - 1.0).abs() < 0.01);
    }
    assert!(widest > 0.6, "it has arms: {widest}");
    assert!(mesh(true).solid_vertex_count < 200);
}

#[test]
fn materials_share_every_border_and_no_cave_looks_out_of_a_slope() {
    let mut scene = world::World::with_land(42, 2);
    let (x, z) = scene.start;
    scene.ensure_chunks_around(x, z, 4);
    // Tile and share at every point of the ground, from all columns there.
    let mut points: std::collections::HashMap<[i32; 3], Vec<(i32, i32, f32)>> = Default::default();
    let mut mixed = 0;
    for (cx, cz) in (-2..=2).flat_map(|i| (-2..=2).map(move |k| (x.div_euclid(16) + i, z.div_euclid(16) + k))) {
        let out = mesh::build_chunk_mesh(&scene, cx, cz);
        for face in out.vertices.chunks_exact(mesh::FLOATS_PER_VERTEX * 3) {
            let v: Vec<&[f32]> = face.chunks_exact(mesh::FLOATS_PER_VERTEX).collect();
            if !(0.0100001..0.085).contains(&v[0][9]) {
                continue;
            }
            // The middle of the triangle, a little inside, tells the column.
            let upright = if v[0][7] == 0.0 { 0.01 } else { 0.0 };
            let mid = [0, 2].map(|i| (v[0][i] + v[1][i] + v[2][i]) / 3.0 - v[0][6 + i] * upright);
            let [bx, bz] = mid.map(|c| c.floor() as i32);
            let slope = relief::Slope::of(&scene, bx, bz);
            for p in &v {
                let code = (p[9] - 0.01) / 0.0007;
                let (other, share) = ((code + 0.02).floor(), (code - (code + 0.02).floor()) / 0.9);
                assert!((-0.01..=0.76).contains(&share), "{share}");
                let own = (-p[3] * textures::ATLAS_COLS as f32).floor() + (p[4] * textures::ATLAS_ROWS as f32).floor() * textures::ATLAS_COLS as f32;
                if let Some(s) = &slope {
                    let ground = s.at(p[0] - bx as f32, p[2] - bz as f32);
                    assert!(p[1] <= ground + 0.01, "{p:?} above {ground}");
                }
                if share > 0.1 {
                    mixed += 1;
                    let at = [p[0], p[1] * 16.0, p[2]].map(|c| c.round() as i32);
                    points.entry(at).or_default().push((own as i32, other as i32, share));
                }
            }
        }
    }
    assert!(mixed > 500, "{mixed}");
    // Where only two materials meet, both sides see the same border.
    let mut agreed = 0;
    for seen in points.values() {
        for a in seen {
            for b in seen.iter().filter(|b| b.0 == a.1 && b.1 == a.0) {
                assert!(a.2 + b.2 < 1.01);
                agreed += ((a.2 + b.2 - 1.0).abs() < 0.01) as usize;
            }
        }
    }
    assert!(agreed > 200, "{agreed}");
}

#[test]
fn land_creeps_over_the_rim_of_old_paving_but_not_of_laid_one() {
    // A path of cobbles through a snowy plain, as the villages have it.
    let blended = |laid: bool, step: i32| {
        let mut scene = world::World::new(0);
        for (cx, cz) in (-1..=1).flat_map(|i| (-1..=1).map(move |k| (i, k))) {
            let mut chunk = world::Chunk::new();
            chunk.ground = Some([20; 256]);
            for i in 0..256 {
                let (x, z) = (i % 16, i / 16);
                let path = cx == 0 && (6..9).contains(&x);
                let top = if path { 20 + step as usize } else { 20 };
                (18..=top).for_each(|y| chunk.set(x, y, z, block::SNOW));
                if path {
                    chunk.set(x, top, z, block::COBBLESTONE);
                }
            }
            chunk.survey();
            scene.chunks.insert((cx, cz), chunk);
        }
        if laid {
            for z in 0..16 {
                scene.modifications.insert((6, 20, z), block::COBBLESTONE);
            }
        }
        let out = mesh::build_chunk_mesh(&scene, 0, 0);
        let snow = textures::slot(block::SNOW) as f32;
        // Corners of cobbles at the western rim that carry half of the snow.
        out.vertices
            .chunks_exact(mesh::FLOATS_PER_VERTEX * 3)
            .filter(|f| f.chunks_exact(mesh::FLOATS_PER_VERTEX).all(|v| v[1] == 21.0 + step as f32 && (6.0..=7.0).contains(&v[0])))
            .flat_map(|f| f.chunks_exact(mesh::FLOATS_PER_VERTEX))
            .filter(|v| v[0] == 6.0 && ((v[9] - 0.01) / 0.0007 - snow - 0.45).abs() < 0.02)
            .count()
    };
    assert!(blended(false, 0) >= 40, "{}", blended(false, 0));
    assert_eq!(blended(true, 0), 0);
    assert_eq!(blended(false, 1), 0);
}

#[test]
fn steep_rock_under_the_open_sky_is_not_taken_for_a_roof() {
    // A wall of rock that rises by twelve blocks with every step.
    let mut scene = world::World::new(0);
    for (cx, cz) in (-1..=1).flat_map(|i| (-1..=1).map(move |k| (i, k))) {
        let mut chunk = world::Chunk::new();
        for i in 0..256 {
            let (x, z) = (i % 16, i / 16);
            let top = 20 + (cx * 16 + x as i32 - 4).clamp(0, 5) as usize * 12;
            (15..=top).for_each(|y| chunk.set(x, y, z, block::STONE));
        }
        chunk.survey();
        scene.chunks.insert((cx, cz), chunk);
    }
    let out = mesh::build_chunk_mesh(&scene, 0, 0);
    let mut tall = 0;
    for f in out.vertices.chunks_exact(mesh::FLOATS_PER_VERTEX * 3) {
        let v: Vec<&[f32]> = f.chunks_exact(mesh::FLOATS_PER_VERTEX).collect();
        // Open ground, not the rim of the small world.
        if !(0.0100001..0.085).contains(&v[0][9]) || v[0][7] <= 0.0 || v.iter().any(|v| v[1] < 20.0) {
            continue;
        }
        let high = v.iter().map(|v| v[1]).fold(f32::MIN, f32::max) - v.iter().map(|v| v[1]).fold(f32::MAX, f32::min);
        tall += (high > 8.0) as u32;
        assert!(v.iter().all(|v| v[5] % 8.0 > 0.7), "{high} high, light {}", v[0][5]);
    }
    assert!(tall > 60, "{tall}");
}

#[test]
fn coloured_panes_tell_the_shader_their_colour() {
    let row = [block::GLASS, block::RED_GLASS, block::GREEN_GLASS, block::AMBER_GLASS];
    for (k, id) in row.into_iter().enumerate() {
        let mut scene = world::World::new(0);
        let mut chunk = world::Chunk::new();
        chunk.set(4, 20, 4, id);
        // No face between two panes, whatever their colours.
        chunk.set(5, 20, 4, block::GLASS);
        scene.chunks.insert((0, 0), chunk);
        let out = mesh::build_chunk_mesh(&scene, 0, 0);
        let faces: Vec<&[f32]> = out.vertices.chunks_exact(mesh::FLOATS_PER_VERTEX * 6).collect();
        let long = |v: &[f32]| (v[6] * v[6] + v[7] * v[7] + v[8] * v[8]).sqrt();
        let own = faces.iter().filter(|f| f.chunks_exact(mesh::FLOATS_PER_VERTEX).all(|v| v[0] <= 5.0)).count();
        assert!(faces.iter().any(|f| (long(f) - 1.0 - k as f32).abs() < 0.001), "{id}");
        assert!(faces.iter().all(|f| f.chunks_exact(mesh::FLOATS_PER_VERTEX).any(|v| v[0] != 5.0)));
        assert!(own <= 5, "{own}");
    }
}

#[test]
fn finished_pictures_are_the_painted_ones_and_foreign_files_are_refused() {
    use textures::{fine_tiles, generate_atlas, store};
    let file = store::pack_small();
    let (loaded, painted) = (store::small(&file).unwrap(), generate_atlas());
    assert!(loaded.color == painted.color && loaded.normals == painted.normals);
    assert!(store::small(&file[..file.len() - 1]).is_none(), "cut off");
    assert!(store::small(&[]).is_none(), "missing");
    let mut other = file.clone();
    other[8] ^= 1;
    assert!(store::small(&other).is_none(), "painted by other sources");

    let large = store::paint_large();
    let step = textures::FINE + textures::FINE / 4;
    for ([x, y], parts) in fine_tiles().step_by(7) {
        for (whole, part) in large.iter().zip(&parts) {
            let at = ((y + step - 1) * textures::WIDE + x) * 4;
            assert!(whole[at..at + step * 4] == part[(step - 1) * step * 4..], "last line at {x} {y}");
        }
    }
}

#[path = "../../apps/forger/src/logo.rs"]
mod logo;
#[path = "../../apps/forger/src/splash/scene.rs"]
mod scene;

#[test]
fn coarse_tiles_and_logos_survive_their_files() {
    use textures::store;
    let flat = [vec![40u8; store::LARGE_BYTES], vec![90u8; store::LARGE_BYTES]];
    let both = store::coarse(&flat);
    assert_eq!(both.len(), store::COARSE_BYTES);
    assert!(both[..store::COARSE_BYTES / 2].iter().all(|&b| b == 40) && both[store::COARSE_BYTES / 2..].iter().all(|&b| b == 90));
    assert_eq!(store::COARSE_SIZE[0] * store::COARSE_SIZE[1] * 8, store::COARSE_BYTES);

    let logos = logo::both(&textures::generate_atlas());
    assert!(logo::open(&logo::pack(&logos)).unwrap() == logos);
    assert!(logo::open(b"FORGTEX1").is_none());
}

#[test]
fn the_start_picture_fits_every_window_and_leaves_the_logo_dark_ground() {
    for (w, h) in [(1, 1), (320, 200), (800, 600), (1920, 1080), (600, 900)] {
        let picture = scene::paint(w, h);
        assert_eq!(picture.len(), w * h);
        assert!(picture.iter().all(|p| p >> 24 == 255));
    }
    let picture = scene::paint(800, 600);
    let light = |y: usize| (0..800).map(|x| picture[y * 800 + x]).map(|p| (p >> 16 & 255) + (p >> 8 & 255) + (p & 255)).sum::<u32>() / 800;
    assert!(light(200) < 160, "behind the logo {}", light(200));
    assert!(light(440) > light(60) * 2, "the valley glows");
    for i in 0..scene::SPARKS {
        for t in 0..200 {
            let s = scene::spark(i, t as f32 * 0.1);
            assert!((0.0..=1.0).contains(&s.light) && s.x.is_finite() && s.y < 1.0 && s.size > 0);
        }
    }
}

/// Reads a block of colours as a graphics card does, by the published layout.
fn read_bc7(block: &[u8]) -> [[i32; 4]; 16] {
    let bits = u128::from_le_bytes(block.try_into().unwrap());
    let take = |at: u32, n: u32| (bits >> at & ((1 << n) - 1)) as i32;
    assert_eq!(take(0, 7), 64, "mode six");
    let end = |e: u32| [0, 1, 2, 3].map(|k| take(7 + k * 14 + e * 7, 7) * 2 + take(63 + e, 1));
    let (a, b) = (end(0), end(1));
    const W: [i32; 16] = [0, 4, 9, 13, 17, 21, 26, 30, 34, 38, 43, 47, 51, 55, 60, 64];
    std::array::from_fn(|i| {
        let w = W[if i == 0 { take(65, 3) } else { take(64 + i as u32 * 4, 4) } as usize];
        std::array::from_fn(|k| ((64 - w) * a[k] + w * b[k] + 32) >> 6)
    })
}

fn read_bc4(block: &[u8]) -> [i32; 16] {
    let bits = u64::from_le_bytes(block.try_into().unwrap());
    let (a, b) = ((bits & 255) as i32, (bits >> 8 & 255) as i32);
    std::array::from_fn(|i| match bits >> (16 + 3 * i) & 7 {
        0 => a,
        1 => b,
        c if a > b => ((8 - c as i32) * a + (c as i32 - 1) * b) / 7,
        _ => panic!("the other mode is not in use"),
    })
}

#[test]
fn layers_in_blocks_look_like_the_painted_ones() {
    use textures::{blocks, layer, store, TILE_COUNT};
    assert_eq!((store::side(store::LEVELS - 1), store::side(store::COARSE_LEVEL)), (1, 64));
    let (mut worst, mut sum) = ((f32::MAX, 0), 0.0);
    for id in 0..TILE_COUNT {
        const SIDE: usize = 128;
        let [colors, slopes] = layer(id, SIDE);
        let (mut off, mut bent) = (0i64, 0i32);
        let squeezed = [blocks::squeeze(&colors, SIDE, blocks::bc7), blocks::squeeze(&slopes, SIDE, blocks::bc5)];
        for n in 0..squeezed[0].len() / 16 {
            let (bx, by) = (n % (SIDE / 4) * 4, n / (SIDE / 4) * 4);
            let read = read_bc7(&squeezed[0][n * 16..][..16]);
            let way = [0, 8].map(|k| read_bc4(&squeezed[1][n * 16 + k..][..8]));
            for i in 0..16 {
                let at = ((by + i / 4) * SIDE + bx + i % 4) * 4;
                off += (0..3).map(|k| (read[i][k] - colors[at + k] as i32).pow(2) as i64).sum::<i64>();
                assert!((read[i][3] - colors[at + 3] as i32).abs() <= 3);
                bent = bent.max((0..2).map(|k| (way[k][i] - slopes[at + k] as i32).abs()).max().unwrap());
            }
        }
        // A step of an eighth part between the ends is the most.
        assert!(bent <= 19, "{id}: {bent}");
        let quality = 10.0 * (255.0f32 * 255.0 / (off as f32 / (SIDE * SIDE * 3) as f32).max(0.01)).log10();
        sum += quality;
        if quality < worst.0 {
            worst = (quality, id);
        }
    }
    println!("worst {worst:?}, mean {} dB", sum / TILE_COUNT as f32);
    assert!(worst.0 > 33.0 && sum / TILE_COUNT as f32 > 38.0, "{worst:?} {}", sum / TILE_COUNT as f32);
}

#[test]
fn a_sail_of_many_cells_is_one_sheet() {
    use mesh::rigging::Sheet;
    let cells: Vec<[i32; 3]> = (0..4).flat_map(|x| (0..3).map(move |y| [x, y, 0])).collect();
    // Cloth put up from the other side belongs to it, cloth across does not.
    let at = |c: [i32; 3]| if cells.contains(&c) { block::SAIL + (c[0] & 1) as block::Id * 2 } else if c == [4, 1, 0] { block::SAIL + 1 } else { block::AIR };
    let mut all: Vec<[f32; 3]> = Vec::new();
    for &c in &cells {
        let mut out = Vec::new();
        Sheet::of(c, at(c), at).unwrap().cloth(&mut out, 1.0, 0.7);
        assert!(out.iter().all(|v| v.is_finite()));
        // The cloth comes first, ten triangles with both sides per strip.
        for v in out.chunks_exact(mesh::FLOATS_PER_VERTEX).take(5 * 5 * 12) {
            all.push([v[0] + c[0] as f32, v[1] + c[1] as f32, v[2]]);
        }
    }
    // Where cells meet there is only one depth.
    let key = |p: &[f32; 3]| ((p[0] * 100.0).round() as i32, (p[1] * 100.0).round() as i32);
    let mut depth = std::collections::BTreeMap::new();
    for p in &all {
        let old = *depth.entry(key(p)).or_insert(p[2]);
        assert!((old - p[2]).abs() < 0.001, "{p:?} {old}");
    }
    assert_eq!(depth.len(), 21 * 16);
    let deepest = depth.values().fold(0.0f32, |a, v| a.max(v.abs()));
    assert!((0.5..1.2).contains(&deepest), "{deepest}");
}

#[test]
fn colours_that_change_against_each_other_keep_their_hue() {
    // Red falls as much as green rises.
    let block: [[u8; 4]; 16] = std::array::from_fn(|i| [200 - i as u8 * 6, 60 + i as u8 * 6, 90, 255]);
    let read = read_bc7(&textures::blocks::bc7(&block));
    for (a, b) in block.iter().zip(&read) {
        assert!((0..4).all(|k| (a[k] as i32 - b[k]).abs() <= 6), "{a:?} {b:?}");
    }
}

/// Nobody disappears who could be in the picture, however wide it is.
#[test]
fn only_who_is_behind_is_left_out() {
    let gaze = detail::Gaze { eye: [10.0, 70.0, 10.0], yaw: 0.7, pitch: 0.1, around: false };
    let (s, c) = math::sin_cos(0.7);
    let at = |ahead: f32, aside: f32| [10.0 + s * ahead + c * aside, 71.0, 10.0 - c * ahead + s * aside];
    assert!(!gaze.misses(at(60.0, 0.0)));
    assert!(!gaze.misses(at(4.0, 60.0)) && !gaze.misses(at(4.0, -60.0)));
    assert!(!gaze.misses(at(-20.0, 0.0)), "its shadow may be seen");
    assert!(gaze.misses(at(-40.0, 5.0)));
    assert!(!detail::Gaze { pitch: -1.2, ..gaze }.misses(at(-40.0, 5.0)));
    assert!(!detail::Gaze { around: true, ..gaze }.misses(at(-40.0, 5.0)));
    let mut last = 99;
    for far in 0..200 {
        let now = detail::sides(far as f32);
        assert!(now <= last && now >= 4);
        last = now;
    }
}

/// Who looks from the open air never sees a face from behind. If that happens
/// there is a hole in front of it, and graphics cards leave such faces out.
fn holes(scene: &world::World, middle: [i32; 3], seen: usize) -> Vec<([f32; 3], [f32; 3])> {
    let (cx, cz) = (middle[0].div_euclid(16), middle[2].div_euclid(16));
    let mut faces: Vec<[[f32; 3]; 3]> = Vec::new();
    for i in 0..25 {
        let m = mesh::build_chunk_mesh(scene, cx + i % 5 - 2, cz + i / 5 - 2);
        // The solid prefix also contains grass and two-sided cutout cards.
        // Test the entire opaque draw, tracing through open leaf folds so
        // their back faces neither count as holes nor hide holes below them.
        let (first, count) = m.ranges.all(mesh::Kind::Terrain);
        let terrain = &m.vertices[first as usize * mesh::FLOATS_PER_VERTEX..(first + count) as usize * mesh::FLOATS_PER_VERTEX];
        for t in terrain.chunks_exact(3 * mesh::FLOATS_PER_VERTEX) {
            if t[3] < 0.0 && [block::LEAVES, block::NEEDLES].iter().any(|&id| t[9] == block::translucency(id) || t[9] == block::translucency(id) + mesh::foliage::HEART) {
                continue;
            }
            faces.push([0, 1, 2].map(|k| [0, 1, 2].map(|j| t[k * mesh::FLOATS_PER_VERTEX + j])));
        }
    }
    let mut random = math::Random(7);
    let mut chance = || (random.next() % 65536) as f32 / 65536.0;
    let mut found = Vec::new();
    for _ in 0..seen {
        let from = [0, 2].map(|i| middle[i] as f32 + chance() * 40.0 - 20.0);
        // Slopes reach above the cells they belong to.
        let ground = (0..9).map(|i| scene.top(math::floor(from[0]) + i % 3 - 1, math::floor(from[1]) + i / 3 - 1)).max().unwrap();
        let from = [from[0], ground as f32 + 2.5 + chance() * 8.0, from[1]];
        let way = math::normalize([chance() - 0.5, -0.1 - 0.4 * chance(), chance() - 0.5]);
        let mut first = (30.0, true);
        for [a, b, c] in &faces {
            let (u, v) = (math::sub(*b, *a), math::sub(*c, *a));
            let n = math::cross(u, v);
            let slant = math::dot(n, way);
            if slant.abs() < 1e-6 {
                continue;
            }
            let far = math::dot(n, math::sub(*a, from)) / slant;
            if far <= 0.0 || far >= first.0 {
                continue;
            }
            let at = math::add(from, math::scale(way, far));
            let inside = [(a, b), (b, c), (c, a)].iter().all(|(p, q)| math::dot(n, math::cross(math::sub(**q, **p), math::sub(at, **p))) >= 0.0);
            if inside {
                first = (far, slant < 0.0);
            }
        }
        if !first.1 {
            found.push((math::add(from, math::scale(way, first.0)), way));
        }
    }
    found
}

/// Where holes are, and how high the land is around them.
fn tell(w: &world::World, holes: &[([f32; 3], [f32; 3])]) {
    for (at, way) in holes.iter().take(14) {
        // The first way into something solid is where the hole is.
        let solid = |p: [f32; 3]| w.is_solid(math::floor(p[0]), math::floor(p[1]), math::floor(p[2]));
        let steps: Vec<_> = (1..3000).map(|k| math::sub(*at, math::scale(*way, k as f32 * 0.01))).take_while(|p| math::length(math::sub(*p, *at)) < 30.0 && p[1] < at[1] + 14.0).collect();
        let to = steps.iter().skip(5).zip(steps.iter().skip(6)).find(|(p, q)| solid(**p) && !solid(**q)).map_or(*at, |(_, q)| *q);
        let c = to.map(math::floor);
        let rows = |f: &dyn Fn(i32, i32) -> String| (-1..=1).map(|b| (-1..=1).map(|a| f(c[0] + a, c[2] + b)).collect::<Vec<_>>().join(" ")).collect::<Vec<_>>().join(" / ");
        println!("hole {to:.2?} way {way:.2?} face {at:.2?} natural {} tops {} below {}", rows(&|x, z| w.natural(x, z).to_string()), rows(&|x, z| w.top(x, z).to_string()), rows(&|x, z| w.get_block(x, c[1] - 1, z).to_string()));
    }
}

#[test]
fn nobody_sees_the_ground_from_inside() {
    let mut w = world::World::new(164);
    let (x0, z0) = w.start;
    let z0 = z0 - 21;
    w.ensure_chunks_around(x0, z0, 4);
    let y = w.top(x0, z0 + 15).max(world::SEA_LEVEL + 3);
    let wild = holes(&w, [x0, y, z0], 6000);
    tell(&w, &wild);
    // Level ground cut into the land, like a yard.
    for (x, z) in (-27..=27).flat_map(|x| (-20..=20).map(move |z| (x, z))) {
        for deep in (y - 30..y).filter(|d| *d > 0) {
            if !w.is_solid(x0 + x, deep, z0 + z) {
                w.set_block(x0 + x, deep, z0 + z, block::DIRT);
            }
        }
        for above in 0..24 {
            w.set_block(x0 + x, y + above, z0 + z, if above > 0 { block::AIR } else { block::GRASS });
        }
    }
    let mut yard = Vec::new();
    for (dx, dz) in [(-27, 0), (27, 0), (0, -20), (0, 20)] {
        yard.extend(holes(&w, [x0 + dx, y, z0 + dz], 6000));
    }
    tell(&w, &yard);
    assert!(wild.is_empty() && yard.is_empty(), "{} in the wild, {} around a yard", wild.len(), yard.len());
}

#[test]
fn a_wall_closes_around_a_cable() {
    let [x, y, z] = [8, 80, 8];
    let mut w = world::World::with_land(42, 0);
    w.ensure_chunks_around(x, z, 1);
    let mut put = |x: i32, y: i32, z: i32, id: block::Id| w.set_block(x, y, z, id);
    for a in x - 2..=x + 2 {
        for up in 0..3 {
            put(a, y + up, z, if up == 0 { block::BRICK } else { block::WOOD_PLANKS });
        }
    }
    for c in z - 2..=z + 2 {
        put(x, y, c, block::CABLE);
    }
    assert_eq!(mesh::duct::wall(&w, [x, y, z]), Some(block::BRICK));
    assert!([z - 1, z + 1].iter().all(|c| mesh::duct::wall(&w, [x, y, *c]).is_none()));
    // A gap for a door stays open, and so does a tunnel in the rock.
    w.set_block(x, y + 1, z, block::AIR);
    assert_eq!(mesh::duct::wall(&w, [x, y, z]), None);
    for (a, up) in [(-1, 0), (1, 0), (0, 1)] {
        w.set_block(x + a, y + up, z, block::STONE);
    }
    assert_eq!(mesh::duct::wall(&w, [x, y, z]), None);
}

/// Snow and rain lie where the sky gives more than this light.
#[test]
fn nothing_gets_wet_or_white_below_glass_or_a_roof() {
    let brightest = |roof: block::Id| {
        let mut w = world::World::new(1);
        w.ensure_chunks_around(0, 0, 0);
        for (x, z) in (2..12).flat_map(|x| (2..12).map(move |z| (x, z))) {
            w.set_block(x, 149, z, block::BRICK);
            w.set_block(x, 153, z, roof);
        }
        w.set_block(5, 150, 5, block::TABLE);
        w.set_block(8, 150, 8, block::TORCH);
        w.set_block(7, 149, 5, block::WET_FIELD);
        w.set_block(7, 150, 5, block::wheat_cell(block::RIPE));
        let m = mesh::build_chunk_mesh(&w, 0, 0);
        let inside = |v: &&[f32]| (3.0..11.0).contains(&v[0]) && (3.0..11.0).contains(&v[2]) && (149.2..152.8).contains(&v[1]);
        let lights: Vec<f32> = m.vertices.chunks_exact(mesh::FLOATS_PER_VERTEX).filter(inside).map(|v| v[5]).collect();
        // The torch keeps its own light.
        assert!(lights.iter().any(|l| *l > 2.0));
        lights.into_iter().filter(|l| *l < 1.5).fold(0.0, f32::max)
    };
    let [open, glass, stone] = [block::AIR, block::GLASS, block::STONE].map(brightest);
    println!("open {open}, glass {glass}, stone {stone}");
    assert!(open > 0.9 && glass <= 0.6 && glass > 0.5 && stone <= 0.6);
}

/// A tunnel into a block of stone, and a shaft: the deeper, the darker.
#[test]
fn it_gets_dark_below_ground_and_open_land_stays_bright() {
    let mut w = world::World::new(1);
    w.ensure_chunks_around(0, 0, 1);
    for (x, y, z) in (-15..31).flat_map(|x| (120..140).flat_map(move |y| (-15..31).map(move |z| (x, y, z)))) {
        w.set_block(x, y, z, block::STONE);
    }
    for x in 0..=30 {
        w.set_block(x, 126, 8, block::AIR);
        w.set_block(x, 127, 8, block::AIR);
    }
    w.set_block(31, 127, 8, block::AIR);
    for y in 128..140 {
        w.set_block(2, y, 3, block::AIR);
    }
    let start = std::time::Instant::now();
    let sky = mesh::skylight::Sky::new(&w, 0, 0).unwrap();
    println!("sky of a chunk: {:?}", start.elapsed());
    let floor = |x: f32| sky.at([x, 126.0, 8.5], [0.0, 1.0, 0.0]);
    println!("tunnel {:?}", [15.0, 10.0, 5.0, 1.0].map(floor));
    assert!(floor(15.0) < 0.1 && floor(5.0) < 0.02 && floor(1.0) < 0.01);
    let shaft = |y: f32| sky.at([2.5, y, 3.5], [0.0, 1.0, 0.0]);
    println!("shaft {:?}", [139.0, 137.0, 134.0, 128.0].map(shaft));
    assert!(shaft(139.0) > 0.8 && shaft(134.0) < 0.3 && shaft(128.0) < 0.05);
    assert_eq!(sky.at([8.0, 140.0, 8.0], [0.0, 1.0, 0.0]), 1.0);
}

/// The edge of the water crosses the cells instead of following them.
#[test]
fn water_ends_in_a_round_line_and_gets_clear_there() {
    use mesh::{distant, FLOATS_PER_VERTEX as N};
    let mut distant_checked = false;
    let mut w = world::World::with_land(42, 3);
    let (mut shores, mut between) = (0, 0);
    let places: Vec<(i32, i32)> = (0..6400).map(|i| (i % 80 * 2 - 80, i / 80 * 2 - 80)).collect();
    let mixed = |w: &world::World, c: &(i32, i32)| {
        let wet = (0..16).filter(|i| w.height(c.0 * 16 + i % 4 * 5, c.1 * 16 + i / 4 * 5) < 64).count();
        (4..12).contains(&wet)
    };
    let shores_at: Vec<_> = places.into_iter().filter(|c| mixed(&w, c)).take(24).collect();
    for (cx, cz) in shores_at {
        w.ensure_chunks_around(cx * 16, cz * 16, 1);
        let m = mesh::build_chunk_mesh(&w, cx, cz);
        for v in m.vertices.chunks_exact(mesh::FLOATS_PER_VERTEX).filter(|v| v[1] == 65.0 && v[5] < 0.0) {
            assert!((-1.86..=0.0).contains(&v[5]));
            if !distant_checked && v[3] >= 0.0 && v[4] == 0.0 && v[9] == 1.0 {
                let side = distant::SIDE;
                let far = distant::region(&w, [cx.div_euclid(side), cz.div_euclid(side)], false);
                let mut levels = [None; (distant::SIDE * distant::SIDE) as usize];
                levels[(cz.rem_euclid(side) * side + cx.rem_euclid(side)) as usize] = Some(2);
                far.index.runs(&levels, None, mesh::Kind::Water, |first, count| {
                    let part = &far.vertices[first as usize * N..(first + count) as usize * N];
                    distant_checked |= part.chunks_exact(N).any(|p| p[..3] == v[..3] && p[5] == v[5]);
                });
                assert!(distant_checked, "the same shore in the coarsest region");
            }
            shores += 1;
            between += ((v[5] + 0.8).abs() > 0.1) as i32;
        }
    }
    let keys: Vec<_> = w.chunks.keys().copied().filter(|k| w.enclosed(k.0, k.1)).collect();
    let time = |f: &dyn Fn(i32, i32)| {
        let start = std::time::Instant::now();
        keys.iter().for_each(|k| f(k.0, k.1));
        start.elapsed() / keys.len() as u32
    };
    println!("ground {:?}, a chunk of land {:?}", time(&|x, z| drop(mesh::ground::Ground::new(&w, x, z))), time(&|x, z| world::World::with_land(42, 3).generate_chunk(x, z)));
    let dim = keys.iter().filter(|k| mesh::skylight::Sky::new(&w, k.0, k.1).is_some()).count();
    println!("{dim} of {} chunks with dark places, sky {:?} of {:?}", keys.len(), time(&|x, z| drop(mesh::skylight::Sky::new(&w, x, z))), time(&|x, z| drop(mesh::build_chunk_mesh(&w, x, z))));
    println!("{shores} corners at a shore, {between} off the line");
    assert!(distant_checked);
    assert!(shores > 300 && between * 4 > shores);
}

/// Corners come again and again, and each gets the light of its own place.
#[test]
fn moving_things_get_the_light_of_their_place() {
    let mut w = world::World::with_land(42, 3);
    w.ensure_chunks_around(8, 8, 1);
    // A roof over open land, with a wall on one side.
    for (x, z) in (0..16).flat_map(|x| (0..16).map(move |z| (x, z))) {
        w.set_block(x, 125, z, block::STONE);
        w.set_block(x, 130, z, block::STONE);
        if x == 0 {
            (126..130).for_each(|y| w.set_block(x, y, z, block::STONE));
        }
    }
    let mut skies = skies::Skies::default();
    skies.take((0, 0), mesh::skylight::Sky::new(&w, 0, 0));
    let mut random = math::Random(5);
    // Far more places than are remembered, each of them six times, some glow.
    let places: Vec<[f32; 3]> = (0..3000).map(|i| [random.unit() * 20.0 - 2.0, if i % 7 == 0 { 140.0 } else { 126.0 + random.unit() * 4.0 }, random.unit() * 16.0]).collect();
    let mut vertices = vec![];
    for (i, _) in (0..6).flat_map(|_| places.chunks(4).enumerate()).collect::<Vec<_>>() {
        for (k, p) in places.chunks(4).nth(i).unwrap().iter().enumerate() {
            vertices.extend([p[0], p[1], p[2], 0.0, 0.0, if k == 3 { 5.0 } else { 0.95 }, 0.0, 1.0, 0.0, 0.0]);
        }
    }
    skies.cover(&mut vertices);
    let mut dark = 0;
    for v in vertices.chunks_exact(mesh::FLOATS_PER_VERTEX) {
        let share = skies.at([v[0], v[1], v[2]]);
        dark += (share < 0.6) as u32;
        let wanted = if v[5] > 1.5 { 5.0 } else { 0.95 * share };
        assert!((v[5] - wanted).abs() < 1e-5, "{v:?} wants {wanted}");
    }
    assert!(dark > 1000, "{dark}");
}

/// Steep faces take their tile from the side. From above it would be drawn out
/// to more than twice its length.
#[test]
fn no_tile_is_drawn_out_into_streaks() {
    let (mut steep, mut level) = (0, 0);
    for (land, seed) in [(3, 42), (4, 7)] {
        let mut scene = world::World::with_land(seed, land);
        let (x, _, z) = scene.spawn();
        let (cx, cz) = ((x as i32).div_euclid(16), (z as i32).div_euclid(16));
        scene.ensure_chunks_around(x as i32, z as i32, 5);
        for (i, k) in (-4..=4).flat_map(|i| (-4..=4).map(move |k| (i, k))) {
            let out = mesh::build_chunk_mesh(&scene, cx + i, cz + k);
            for face in out.vertices.chunks_exact(mesh::FLOATS_PER_VERTEX * 3) {
                let p = [0, 1, 2].map(|i| &face[i * mesh::FLOATS_PER_VERTEX..][..mesh::FLOATS_PER_VERTEX]);
                if p[0][3] >= 0.0 || !(0.0100001..0.085).contains(&p[0][9]) {
                    continue;
                }
                let at = |i: usize| [p[i][0], p[i][1], p[i][2]];
                let across = math::cross(math::sub(at(1), at(0)), math::sub(at(2), at(0)));
                let big = math::length(across);
                if big < 0.001 {
                    continue;
                }
                let from_above = p.iter().all(|v| math::length([v[6], v[7], v[8]]) < 1.5);
                let from_beside = p.iter().all(|v| math::length([v[6], v[7], v[8]]) > 3.0);
                assert!(from_above != from_beside);
                assert!(if from_above { across[1].abs() > 0.499 * big } else { across[1].abs() < 0.501 * big }, "{across:?}");
                let from_x = p.iter().all(|v| math::length([v[6], v[7], v[8]]) < 5.0);
                assert!(from_above || from_x == (across[0].abs() > across[2].abs()) || (across[0].abs() - across[2].abs()).abs() < 0.001 * big, "{across:?}");
                *(if from_above { &mut level } else { &mut steep }) += 1;
            }
        }
    }
    println!("{steep} steep and {level} level faces");
    assert!(steep > 100 && level > 5000);
}

/// Upright walls turn from sandstone into rock as softly as the land above.
/// Each cell showed only its own kind, with straight borders in between.
#[test]
fn sandstone_and_rock_share_the_borders_of_a_wall() {
    use std::collections::BTreeMap;
    let slot = |v: f32| (v + 0.02).floor() as usize;
    let mut borders: BTreeMap<([i32; 3], [i32; 2]), Vec<f32>> = BTreeMap::new();
    for (land, seed) in [(3, 42), (4, 7)] {
        let mut scene = world::World::with_land(seed, land);
        let (x, _, z) = scene.spawn();
        let (cx, cz) = ((x as i32).div_euclid(16), (z as i32).div_euclid(16));
        scene.ensure_chunks_around(x as i32, z as i32, 9);
        for (i, k) in (-7..=7).flat_map(|i| (-7..=7).map(move |k| (i, k))) {
            let out = mesh::build_chunk_mesh(&scene, cx + i, cz + k);
            for p in out.vertices.chunks_exact(mesh::FLOATS_PER_VERTEX).filter(|p| p[3] < 0.0 && p[7] == 0.0 && (0.0100001..0.085).contains(&p[9])) {
                let own = (-p[3] * textures::ATLAS_COLS as f32) as usize + (p[4] * textures::ATLAS_ROWS as f32) as usize * textures::ATLAS_COLS;
                let code = (p[9] - 0.01) / 0.0007;
                let share = (code - slot(code) as f32) / 0.9;
                assert_ne!(own, textures::slot(block::SANDSTONE), "looks like rock");
                let sand = |s: usize| (s == textures::slot(block::SAND)) as u32 as f32;
                if (p[1] - p[1].round()).abs() < 0.001 {
                    let at = [p[0], p[1], p[2]].map(|v| v.round() as i32);
                    borders.entry((at, [p[6] as i32, p[8] as i32])).or_default().push(sand(own) * (1.0 - share) + sand(slot(code)) * share);
                }
            }
        }
        scene.chunks.clear();
    }
    let (mut mixed, mut torn) = (0, 0);
    for all in borders.values().filter(|a| a.iter().any(|s| *s > 0.1 && *s < 0.9)) {
        mixed += 1;
        torn += all.iter().any(|s| (s - all[0]).abs() > 0.05) as u32;
    }
    println!("{mixed} borders, {torn} torn");
    assert!(mixed > 20 && torn * 10 < mixed, "{mixed} {torn}");
}

/// The length of a normal tells how a tile lies on a steep face. It must not
/// move the place its light is asked for, or whole triangles stand out dark.
#[test]
fn light_does_not_jump_between_the_faces_of_a_slope() {
    use std::collections::BTreeMap;
    let mut scene = world::World::with_land(42, 3);
    let (x, _, z) = scene.spawn();
    let (cx, cz) = ((x as i32).div_euclid(16), (z as i32).div_euclid(16));
    scene.ensure_chunks_around(x as i32, z as i32, 7);
    // Points of the open land, the light from every face that has them.
    let mut points: BTreeMap<[i32; 3], Vec<f32>> = BTreeMap::new();
    for (i, k) in (-5..=5).flat_map(|i| (-5..=5).map(move |k| (i, k))) {
        let out = mesh::build_chunk_mesh(&scene, cx + i, cz + k);
        for p in out.vertices.chunks_exact(mesh::FLOATS_PER_VERTEX).filter(|p| p[3] < 0.0 && p[7] > 0.0 && (0.0100001..0.085).contains(&p[9])) {
            points.entry([p[0], p[1], p[2]].map(|c| (c * 32.0).round() as i32)).or_default().push(p[5]);
        }
    }
    let shared = points.values().filter(|l| l.len() > 1).count();
    let torn = points.values().filter(|l| l.iter().any(|v| (v - l[0]).abs() > 0.05)).count();
    println!("{shared} points, {torn} torn");
    assert!(shared > 10_000 && torn * 500 < shared, "{torn} of {shared}");
}

/// Across an edge of a cell both sides show the same materials with the same
/// shares, also where three or more of them meet.
#[test]
fn no_border_is_torn_where_three_materials_meet() {
    use std::collections::BTreeMap;
    for (land, seed) in [(3, 42), (4, 7)] {
        let mut scene = world::World::with_land(seed, land);
        let (x, z) = scene.start;
        scene.ensure_chunks_around(x, z, 7);
        // Share of every tile at both ends of the edges between two cells.
        let mut edges: BTreeMap<[[i32; 3]; 2], Vec<[BTreeMap<i32, i32>; 2]>> = BTreeMap::new();
        for (i, k) in (-5..=5).flat_map(|i| (-5..=5).map(move |k| (i, k))) {
            let out = mesh::build_chunk_mesh(&scene, x.div_euclid(16) + i, z.div_euclid(16) + k);
            for face in out.vertices.chunks_exact(mesh::FLOATS_PER_VERTEX * 3) {
                let p: Vec<&[f32]> = face.chunks_exact(mesh::FLOATS_PER_VERTEX).collect();
                if p.iter().any(|v| v[3] >= 0.0 || v[7] <= 0.0 || !(0.0100001..0.085).contains(&v[9])) {
                    continue;
                }
                let own = {
                    let mid = [3, 4].map(|c| (p[0][c] + p[1][c] + p[2][c]) / 3.0);
                    (-mid[0] * textures::ATLAS_COLS as f32).floor() as i32 + (mid[1] * textures::ATLAS_ROWS as f32).floor() as i32 * textures::ATLAS_COLS as i32
                };
                let seen = |v: &[f32]| {
                    let code = (v[9] - 0.01) / 0.0007;
                    let other = (code + 0.02).floor();
                    let share = ((code - other) / 0.9 * 100.0).round() as i32;
                    let mut shares = BTreeMap::new();
                    *shares.entry(own).or_insert(0) += 100 - share;
                    *shares.entry(other as i32).or_insert(0) += share;
                    shares.retain(|_, s| *s > 2);
                    shares
                };
                for (a, b) in [(0, 1), (1, 2), (2, 0)] {
                    let whole = |v: &[f32]| v[0].fract() == 0.0 && v[2].fract() == 0.0;
                    let straight = (p[a][0] - p[b][0]).abs() + (p[a][2] - p[b][2]).abs() == 1.0;
                    if !whole(p[a]) || !whole(p[b]) || !straight {
                        continue;
                    }
                    let mut ends = [a, b].map(|n| ([0, 1, 2].map(|c| (p[n][c] * 64.0).round() as i32), seen(p[n])));
                    ends.sort();
                    let [(from, one), (to, two)] = ends;
                    edges.entry([from, to]).or_default().push([one, two]);
                }
            }
        }
        let shared = edges.values().filter(|e| e.len() == 2).count();
        let torn = edges.values().filter(|e| e.len() == 2 && (0..2).any(|n| {
            let (a, b) = (&e[0][n], &e[1][n]);
            a.keys().chain(b.keys()).any(|t| (a.get(t).unwrap_or(&0) - b.get(t).unwrap_or(&0)).abs() > 4)
        })).count();
        assert!(shared > 10_000);
        assert_eq!(torn, 0, "land {land}, {shared} edges");
    }
}

/// Caves lay sandstone bare below the sand. That is ground like any other,
/// while the temples made of it keep their steps.
#[test]
fn bare_sandstone_is_ground_and_a_temple_is_not() {
    let mut scene = world::World::with_land(42, 3);
    // As an older game made it.
    scene.lines.kept = land::kept::Kept::of(&(-20..0).map(|z| [-10, z, 20]).collect::<Vec<_>>());
    scene.ensure_chunks_around(45, -226, 2);
    let bare: Vec<[i32; 2]> = (30..60).flat_map(|x| (-240..-212).map(move |z| [x, z])).filter(|&[x, z]| scene.get_block(x, scene.height(x, z), z) == block::SANDSTONE || {
        let top = (1..scene.top(x, z) + 1).rev().find(|&y| scene.is_solid(x, y, z)).unwrap();
        scene.get_block(x, top, z) == block::SANDSTONE
    }).collect();
    assert!(bare.len() > 5, "{bare:?}");
    for [x, z] in bare {
        assert!(relief::Column::of(&scene, x, z).cell().is_some(), "{x}, {z}");
    }
    let (x0, z0) = scene.start;
    let sites: Vec<_> = (0..13 * 13).filter_map(|i| scene.site(x0 + (i % 13 - 6) * 192, z0 + (i / 13 - 6) * 192)).filter(|s| s.kind != land::Kind::Village).collect();
    let temples = || sites.iter().filter(|s| s.kind == land::Kind::Temple).take(5);
    assert!(temples().count() == 5);
    // Also where a slope reached above the steps before.
    for (site, half) in temples().map(|s| (s, 10)).chain(sites.iter().filter(|s| s.kind == land::Kind::Tower).take(3).map(|s| (s, 3))) {
        let [x, _, z] = site.pos;
        scene.ensure_chunks_around(x, z, 2);
        for (dx, dz) in (-half..=half).flat_map(|i| (-half..=half).map(move |k| (i, k))) {
            assert_eq!(relief::Column::of(&scene, x + dx, z + dz), relief::Column::Cut, "{:?} at {x}, {z}: {dx}, {dz}", site.kind);
        }
    }
}

/// Faces of a crown that meet in a corner have almost the same normal there,
/// so that no edge of a block shows. A spruce ends in a point.
#[test]
fn crowns_are_round_and_spruces_are_pointed() {
    let mut scene = world::World::new(0);
    let mut chunk = world::Chunk::new();
    for (x, z) in (5..8).flat_map(|x| (5..8).map(move |z| (x, z))) {
        (4..7).for_each(|y| chunk.set(x, y, z, block::NEEDLES));
    }
    chunk.set(6, 7, 6, block::NEEDLES);
    scene.chunks.insert((0, 0), chunk);
    // Planted ones, wild needles without a trunk are twigs.
    for (y, i) in (4..8).flat_map(|y| (0..9).map(move |i| (y, i))) {
        scene.modifications.insert((5 + i % 3, y, 5 + i / 3), scene.get_block(5 + i % 3, y, 5 + i / 3));
    }
    let m = mesh::build_chunk_mesh(&scene, 0, 0);
    let mut at = std::collections::BTreeMap::<[u32; 3], Vec<[f32; 3]>>::new();
    let mut top: Vec<[f32; 3]> = Vec::new();
    for v in m.vertices.chunks_exact(mesh::FLOATS_PER_VERTEX) {
        at.entry([0, 1, 2].map(|k| v[k].to_bits())).or_default().push(math::normalize([v[6], v[7], v[8]]));
        if v[1] > 7.3 {
            top.push([v[0], v[1], v[2]]);
        }
    }
    let worst = at.values().filter(|n| n.len() >= 3).flat_map(|n| n.iter().map(|a| math::dot(*a, n[0]))).fold(1.0, f32::min);
    assert!(worst > 0.55, "{worst}");
    assert!(!top.is_empty() && top.iter().all(|p| (p[0] - 6.5).abs() < 0.12 && (p[2] - 6.5).abs() < 0.12), "{top:?}");
}

/// Leaves stand on the crowns, look outwards, and any part of them is spread
/// over all of the crowns.
#[test]
fn leaves_cover_the_crowns_evenly() {
    use mesh::foliage::{leaves, CORNERS, EACH};
    let mut scene = world::World::new(0);
    let mut chunk = world::Chunk::new();
    for (x, y, z) in (2..5).flat_map(|x| (4..7).flat_map(move |y| (2..5).map(move |z| (x, y, z)))) {
        chunk.set(x, y, z, block::LEAVES);
        chunk.set(x + 8, y, z + 8, block::NEEDLES);
    }
    scene.chunks.insert((0, 0), chunk);
    let all = leaves(&scene, 0, 0, EACH);
    const N: usize = mesh::FLOATS_PER_VERTEX;
    assert_eq!(all.len(), 2 * 54 * EACH * CORNERS * N);
    assert_eq!(all, leaves(&scene, 0, 0, EACH));
    let mut left = 0;
    for (i, leaf) in all.chunks_exact(CORNERS * N).enumerate() {
        let p = |k: usize| [leaf[k * N], leaf[k * N + 1], leaf[k * N + 2]];
        let n = [leaf[6], leaf[7], leaf[8]];
        let from = if p(0)[0] < 7.0 { [3.5, 5.5, 3.5] } else { [11.5, 5.5, 11.5] };
        let away = math::sub(p(0), from);
        assert!((0..3).all(|k| away[k].abs() < 2.2), "{away:?}");
        assert!(math::dot(n, away) > 0.0, "looks inwards");
        assert!(leaf[3] < 0.0 && leaf[9] > 0.4);
        left += (i < 54 && p(0)[0] < 7.0) as usize;
    }
    assert!((14..40).contains(&left), "{left} of the first 54 on one crown");
    scene.chunks.insert((0, 0), world::Chunk::new());
    assert!(leaves(&scene, 0, 0, EACH).is_empty());
}

/// Blades stand on grass alone, thin out in order, and none grows on snow,
/// below a block or where the land is too steep.
#[test]
fn blades_cover_the_meadow_evenly() {
    use mesh::turf::{blades, CORNERS, EACH};
    const N: usize = mesh::FLOATS_PER_VERTEX;
    let mut scene = world::World::new(0);
    let mut chunk = world::Chunk::new();
    for (x, z) in (0..16).flat_map(|x| (0..16).map(move |z| (x, z))) {
        chunk.set(x, 5, z, if x < 8 { block::GRASS } else { block::SNOW });
    }
    chunk.survey();
    chunk.set(3, 6, 3, block::STONE);
    scene.chunks.insert((0, 0), chunk);
    let few = blades(&scene, 0, 0, 4);
    assert_eq!(few.len() % (127 * CORNERS * N), 0);
    assert_eq!(few.len() / N / CORNERS, 127 * 4);
    let all = blades(&scene, 0, 0, EACH);
    assert_eq!(all[..few.len()], few);
    let mut last = 0.0;
    for blade in all.chunks_exact(CORNERS * N) {
        let foot = [blade[0], blade[1], blade[2]];
        assert!(foot[0] < 8.1 && (5.9..6.1).contains(&foot[1]), "{foot:?}");
        assert!(!((3.1..3.9).contains(&foot[0]) && (3.1..3.9).contains(&foot[2])));
        assert!(blade[2 * N + 1] - foot[1] < 0.75);
        let order = blade[9];
        assert!((0.3..0.421).contains(&order) && order >= last);
        last = order;
    }
}

/// A cactus beside a steep slope is still a cactus, and no hole opens there.
#[test]
fn cacti_grow_on_steep_slopes() {
    for at in [[116, 72, -482], [145, 70, -463]] {
        let mut w = world::World::with_land(42, 3);
        w.ensure_chunks_around(at[0], at[2], 3);
        assert_eq!(w.get_block(at[0], at[1], at[2]), block::CACTUS);
        assert!((1..=2).any(|up| [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().any(|(i, k)| w.is_solid(at[0] + i, at[1] + up, at[2] + k))) , "no steep slope");
        let m = mesh::build_chunk_mesh(&w, at[0] >> 4, at[2] >> 4);
        // The block had four corners around its top, the plant has a dome.
        let foot = [at[0] as f32, at[2] as f32];
        let block = m.vertices.chunks_exact(mesh::FLOATS_PER_VERTEX).filter(|v| v[1] > at[1] as f32 + 1.0 && [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)].iter().any(|(i, k)| v[0] == foot[0] + i && v[2] == foot[1] + k) && v[6].abs() + v[8].abs() > 0.99 && v[9] == 0.0).count();
        let around = holes(&w, at, 6000);
        tell(&w, &around);
        assert!(around.is_empty() && block == 0, "{} holes, {block} corners", around.len());
    }
}

/// A spruce has boughs as long as its needles go, and none where they were
/// cut off. A hedge of needles without a trunk stays closed.
#[test]
fn boughs_of_a_spruce_follow_its_needles() {
    let tree = |cut: bool| {
        let mut chunk = world::Chunk::new();
        chunk.set(8, 3, 8, block::GRASS);
        (4..10).for_each(|y| chunk.set(8, y, 8, block::WOOD_LOG));
        for (y, r) in [(6, 3i32), (7, 1), (8, 2), (9, 1)] {
            for (dx, dz) in (-r..=r).flat_map(|i| (-r..=r).map(move |k| (i, k))).filter(|d| *d != (0, 0) && d.0.abs() + d.1.abs() <= r + 1) {
                if !(cut && dx > 0) {
                    chunk.set((8 + dx) as usize, y, (8 + dz) as usize, block::NEEDLES);
                }
            }
        }
        (10..12).for_each(|y| chunk.set(8, y, 8, block::NEEDLES));
        let mut scene = world::World::new(0);
        scene.chunks.insert((0, 0), chunk);
        let m = mesh::build_chunk_mesh(&scene, 0, 0);
        // Transparent corners of the cards extend beyond the final needle.
        // Measure the solid shoots used by shadows and rays instead.
        let (first, count) = m.ranges.all(mesh::Kind::Terrain);
        let terrain = &m.vertices[first as usize * mesh::FLOATS_PER_VERTEX..(first + count) as usize * mesh::FLOATS_PER_VERTEX];
        let needles: Vec<_> = terrain.chunks_exact(mesh::FLOATS_PER_VERTEX)
            .filter(|v| v[9] == block::translucency(block::NEEDLES) + mesh::foliage::HEART)
            .map(|v| [v[0], v[1], v[2]]).collect();
        let far = |k: usize, sign: f32| needles.iter().map(|p| (p[k] - 8.5) * sign).fold(0.0, f32::max);
        ([far(0, -1.0), far(0, 1.0), far(2, -1.0), far(2, 1.0)], needles.iter().map(|p| p[1]).fold(0.0, f32::max), needles.len() / 3)
    };
    let (sides, high, count) = tree(false);
    // From the centre of the trunk, the third cell spans 2.5 to 3.5.
    let reaches_last_cell = |s: &f32| (2.5..=3.5).contains(s);
    assert!(sides.iter().all(reaches_last_cell) && (12.25..13.0).contains(&high), "{sides:?} {high}");
    assert!((200..900).contains(&count), "{count} triangles");
    let (cut, ..) = tree(true);
    assert!(cut[1] < 1.6 && [cut[0], cut[2], cut[3]].iter().all(reaches_last_cell), "{cut:?}");
}

/// Looking down at a lake: what stands on its shore is seen upside down just
/// where a ray from the water meets it, and the ground of the lake never is.
#[test]
fn a_level_mirror_shows_the_shore_and_not_the_ground_of_the_lake() {
    // From (0, 12, 0) to the north, 20 degrees down, field of view 70 degrees.
    let (sp, cp) = (0.342f32, 0.9397f32);
    let (tan, aspect, near, far) = (0.7002f32, 1.6f32, 0.1f32, 1000.0f32);
    let see = |p: [f32; 3]| {
        let [x, y, z] = [p[0], p[1] - 12.0, p[2]];
        let (up, ahead) = (y * cp - z * sp, -y * sp - z * cp);
        [x / tan / aspect, up / tan, (ahead * (far + near) - 2.0 * far * near) / (far - near), ahead]
    };
    let mut mvp = [0.0f32; 16];
    let zero = see([0.0; 3]);
    for (i, p) in [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]].into_iter().enumerate() {
        (0..4).for_each(|r| mvp[i * 4 + r] = see(p)[r] - zero[r]);
    }
    mvp[12..].copy_from_slice(&zero);
    let level = 8.9;
    let m = plane::below(&mvp, level, sp + cp * tan).unwrap();
    let drawn = |p: [f32; 3]| [0, 1, 2, 3].map(|r| m[r] * p[0] + m[4 + r] * p[1] + m[8 + r] * p[2] + m[12 + r]);
    let mut seen = 0;
    for i in 0..4000 {
        let p = [(i * 37 % 81) as f32 - 40.0, 2.0 + (i * 13 % 300) as f32 * 0.1, -1.0 - (i * 7 % 109) as f32];
        let [x, y, z, w] = drawn(p);
        let (want, inside) = (see([p[0], 2.0 * level - p[1], p[2]]), w > 0.0 && x.abs() < w && y.abs() < w);
        assert!((x - want[0]).abs() < 0.01 && (y - want[1]).abs() < 0.01 && (w - want[3]).abs() < 0.01);
        if inside {
            assert_eq!(z >= -w && z <= w * 1.0001, p[1] > level - 0.04, "{p:?}: {z} of {w}");
            seen += (p[1] > level) as i32;
        }
    }
    assert!(seen > 200, "{seen}");
    // Two points on one ray: the nearer one covers the other.
    let from = [0.0, 2.0 * level - 12.0, 0.0f32];
    let at = |t: f32| { let [_, _, z, w] = drawn([1.0 * t, from[1] + 6.0 * t, -8.0 * t]); z / w };
    assert!((11..90).all(|t| at(t as f32 * 0.1) < at(t as f32 * 0.1 + 0.1)));
    assert!(plane::below(&mvp, level, -0.2).is_none());
}

/// Two holes reach equally far below the level of the sea. Only the land
/// beside the one with water in it is marked as washed by waves.
#[test]
fn a_pit_far_from_water_stays_dry() {
    use mesh::{damp::DRY, FLOATS_PER_VERTEX};
    use world::SEA_LEVEL;
    let dig = |pond: bool| {
        let mut world = world::World::new(1);
        for (cx, cz) in (0..9).map(|i| (i % 3 - 1, i / 3 - 1)) {
            let mut chunk = world::Chunk::new();
            (0..256).for_each(|i| (50..=SEA_LEVEL as usize).for_each(|y| chunk.set(i % 16, y, i / 16, block::STONE)));
            world.chunks.insert((cx, cz), chunk);
        }
        for (x, z) in (0..16).map(|i| (6 + i % 4, 6 + i / 4)) {
            (SEA_LEVEL - 4..=SEA_LEVEL).for_each(|y| {
                world.set_block(x, y, z, if pond { block::WATER } else { block::AIR });
            });
        }
        let mesh = mesh::build_chunk_mesh(&world, 0, 0);
        // The rim and the walls of the hole: height and mark.
        let solid = &mesh.vertices[..mesh.solid_vertex_count as usize * FLOATS_PER_VERTEX];
        let near = |v: &&[f32]| [v[0], v[2]].iter().all(|p| (6.0..=10.0).contains(p)) && (SEA_LEVEL as f32 - 4.0..=SEA_LEVEL as f32 + 1.0).contains(&v[1]);
        solid.chunks_exact(FLOATS_PER_VERTEX).filter(near).map(|v| (v[1], v[9])).collect::<Vec<_>>()
    };
    let (dry, wet) = (dig(false), dig(true));
    assert!(dry.len() > 20 && dry.iter().all(|v| v.1 == DRY), "{:?}", &dry[..8]);
    assert!(wet.len() > 20 && wet.iter().all(|v| v.1 == 0.0), "{:?}", &wet[..8]);
}

#[test]
fn the_whole_trunk_of_a_tall_tree_sees_the_sky() {
    use mesh::FLOATS_PER_VERTEX;
    for leaves in [block::LEAVES, block::NEEDLES] {
        let mut world = world::World::new(1);
        for (cx, cz) in (0..9).map(|i| (i % 3 - 1, i / 3 - 1)) {
            let mut chunk = world::Chunk::new();
            (0..256).for_each(|i| (50..=70).for_each(|y| chunk.set(i % 16, y, i / 16, if y == 70 { block::GRASS } else { block::STONE })));
            chunk.survey();
            world.chunks.insert((cx, cz), chunk);
        }
        let tall = 9;
        (71..71 + tall).for_each(|y| world.set_block(8, y, 8, block::WOOD_LOG));
        (71 + tall..73 + tall).for_each(|y| world.set_block(8, y, 8, leaves));
        let mesh = mesh::build_chunk_mesh(&world, 0, 0);
        let solid = &mesh.vertices[..mesh.solid_vertex_count as usize * FLOATS_PER_VERTEX];
        // The bark between foot and crown. Above the light stands the horizon.
        let bark = |v: &&[f32]| (v[0] - 8.5).abs() < 0.8 && (v[2] - 8.5).abs() < 0.8 && (71.0..71.0 + tall as f32).contains(&v[1]) && v[9] == 0.0 && v[7] == 0.0;
        let light: Vec<_> = solid.chunks_exact(FLOATS_PER_VERTEX).filter(bark).map(|v| v[5].rem_euclid(8.0)).collect();
        assert!(light.len() > 200 && light.iter().all(|l| *l > 0.9), "{} {:?}", light.len(), light.iter().cloned().fold(9.0, f32::min));
    }
}

/// Nine chunks of land, as high as `height` tells, before anybody changes it.
fn land(height: impl Fn(i32, i32) -> i32) -> world::World {
    let mut world = world::World::new(1);
    for (cx, cz) in (0..9).map(|i| (i % 3 - 1, i / 3 - 1)) {
        let mut chunk = world::Chunk::new();
        for (x, z) in (0..256).map(|i| (i % 16, i / 16)) {
            let top = height(cx * 16 + x as i32, cz * 16 + z as i32);
            (40..=top).for_each(|y| chunk.set(x, y as usize, z, if y == top { block::GRASS } else { block::DIRT }));
        }
        chunk.survey();
        world.chunks.insert((cx, cz), chunk);
    }
    world
}

#[test]
fn levelled_land_has_no_strips_of_shade() {
    // A hillside is dug off on one side and filled up on the other.
    let mut world = land(|x, z| 70 + (x + z / 3 - 8).div_euclid(3));
    for (x, z) in (-16..32).flat_map(|x| (-16..32).map(move |z| (x, z))) {
        for y in 55..=world.top(x, z).max(70) {
            world.set_block(x, y, z, if y > 70 { block::AIR } else if y == 70 { block::GRASS } else { block::DIRT });
        }
    }
    assert!((0..16).any(|x| world.natural(x, 8) < 70) && (0..16).any(|x| world.natural(x, 8) == 70));
    let shade = mesh::sunny::shade(&world, 0, 0);
    // Only points of the land that is still there are drawn with it.
    let before: Vec<bool> = (0..20 * 20).map(|i| world.natural(i % 20 - 1, i / 20 - 1) == 70).collect();
    let old = |x: i32, z: i32| before[((z + 1) * 20 + x + 1) as usize];
    let seen = |i: &usize| (0..4).any(|k| old((i % 17) as i32 - k % 2, (i / 17) as i32 - k / 2));
    let dark = (0..17 * 17).filter(seen).filter(|i| shade[*i] > 0.0).count();
    assert_eq!(dark, 0);
    // A wall throws its shade on all of it, but only the land could show that.
    (-16..32).flat_map(|x| (71..76).map(move |y| (x, y))).for_each(|(x, y)| world.set_block(x, y, 5, block::STONE));
    let mesh = mesh::build_chunk_mesh(&world, 0, 0);
    let solid = &mesh.vertices[..mesh.solid_vertex_count as usize * mesh::FLOATS_PER_VERTEX];
    let (mut inner, mut rim) = (0, 0);
    for v in solid.chunks_exact(mesh::FLOATS_PER_VERTEX).filter(|v| v[1] == 71.0 && v[3] < 0.0 && (0.005..0.085).contains(&v[9]) && v[2] > 6.5 && v[2] < 11.0) {
        let (x, z) = (v[0] as i32, v[2] as i32);
        let whole = (0..4).all(|k| old(x - k % 2, z - k / 2));
        let short = math::length([v[6], v[7], v[8]]) < 0.999;
        assert!(whole || !short, "a hard edge at {x} {z}");
        if whole { inner += short as u32 } else { rim += 1 }
    }
    assert!(inner > 0 && rim > 0, "{inner} {rim}");
}

#[test]
fn a_pillar_of_logs_in_a_house_of_logs_stays_dark() {
    use mesh::FLOATS_PER_VERTEX;
    let mut world = land(|_, _| 70);
    for (x, z) in (2..14).flat_map(|x| (2..14).map(move |z| (x, z))) {
        world.set_block(x, 77, z, block::WOOD_LOG);
    }
    (71..77).for_each(|y| world.set_block(8, y, 8, block::WOOD_LOG));
    let mesh = mesh::build_chunk_mesh(&world, 0, 0);
    let solid = &mesh.vertices[..mesh.solid_vertex_count as usize * FLOATS_PER_VERTEX];
    let pillar = |v: &[f32]| [v[0], v[2]].iter().all(|p| (7.5..=9.5).contains(p)) && (71.0..=77.0).contains(&v[1]);
    let sides = solid.chunks_exact(3 * FLOATS_PER_VERTEX).filter(|t| t.chunks_exact(FLOATS_PER_VERTEX).all(pillar) && t[7].abs() < 0.1);
    let light: Vec<_> = sides.map(|t| t[5].rem_euclid(8.0)).collect();
    assert!(!light.is_empty() && light.iter().all(|l| *l <= 0.6), "{light:?}");
}

#[test]
fn cracks_lie_on_the_worn_rock_of_caves() {
    let mut scene = world::World::with_land(42, 9);
    scene.ensure_chunks_around(8, 8, 2);
    let (mut met, mut opened) = (0, 0);
    for (cx, cz) in [(0, 0), (1, 0), (0, 1), (-1, -1)] {
        let mesh = mesh::build_chunk_mesh(&scene, cx, cz);
        for (x, y, z) in (1..15).flat_map(|x| (12..50).flat_map(move |y| (1..15).map(move |z| (cx * 16 + x, y, cz * 16 + z)))) {
            if scene.get_block(x, y, z) != block::AIR {
                continue;
            }
            for d in [[1, 0, 0], [-1, 0, 0], [0, 1, 0], [0, -1, 0], [0, 0, 1], [0, 0, -1]] {
                let cell = [x + d[0], y + d[1], z + d[2]];
                if scene.get_block(cell[0], cell[1], cell[2]) != block::STONE || cell[0] >> 4 != cx || cell[2] >> 4 != cz {
                    continue;
                }
                met += 1;
                let look = d.map(|v| v as f32);
                let Some(on) = cracks::Surface::new(&mesh.vertices, cell, [x as f32 + 0.5, y as f32 + 0.5, z as f32 + 0.5], look) else { continue };
                let mut some = false;
                on.open(0.9, |t, n| {
                    some = true;
                    assert!(math::dot(n, look) < 0.0);
                    assert!(t.iter().flatten().zip(cell.iter().cycle()).all(|(v, c)| (*c as f32 - 0.32..*c as f32 + 1.32).contains(v)));
                });
                opened += some as u32;
            }
        }
    }
    // Something may hang before the rock, hardly ever more.
    assert!(met > 200 && opened * 100 > met * 97, "{opened} of {met}");
}

/// Slice the six-block oak horizontally. Join cut edges into contours so
/// several triangles of a single wide trunk cannot count as separate limbs.
fn oak_forks(vertices: &[f32]) {
    use mesh::FLOATS_PER_VERTEX as N;
    let (u, v, s, t) = textures::block_uv(block::WOOD_LOG);
    let distance = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
    let mut best = Vec::new();
    for fraction in [0.61, 0.66, 0.71, 0.76, 0.79] {
        let y = 4.0 + 6.0 * fraction;
        let mut edges = Vec::new();
        for tri in vertices.chunks_exact(3 * N) {
            let points = [0, N, 2 * N].map(|i| &tri[i..i + N]);
            if !points.iter().all(|p| (-s..=-u).contains(&p[3]) && (v..=t).contains(&p[4])) {
                continue;
            }
            let mut cut = Vec::new();
            for i in 0..3 {
                let (a, b) = (points[i], points[(i + 1) % 3]);
                if (a[1] < y) != (b[1] < y) {
                    let k = (y - a[1]) / (b[1] - a[1]);
                    cut.push([0, 2].map(|j| a[j] + k * (b[j] - a[j]) - 8.5));
                }
            }
            if cut.len() == 2 {
                edges.push([cut[0], cut[1]]);
            }
        }
        let mut limbs = Vec::new();
        while let Some([start, mut end]) = edges.pop() {
            let mut ring = vec![start];
            while distance(start, end) > 0.0001 {
                ring.push(end);
                let Some(i) = edges.iter().position(|pair| pair.iter().any(|&p| distance(p, end) < 0.0001)) else { break };
                let [a, b] = edges.swap_remove(i);
                end = if distance(a, end) < 0.0001 { b } else { a };
            }
            if ring.len() < 3 || distance(start, end) > 0.0001 {
                continue;
            }
            // Reject thin twigs, including those cut at a shallow angle.
            let span = |dx: f32, dz: f32| ring.iter().map(|p| dx * p[0] + dz * p[1])
                .fold((f32::MAX, f32::MIN), |(lo, hi), d| (lo.min(d), hi.max(d)));
            if (0..16).all(|i| {
                let (dx, dz) = (i as f32 * std::f32::consts::PI / 16.0).sin_cos();
                let (lo, hi) = span(dx, dz);
                hi - lo >= 0.14
            }) {
                let centre = [span(1.0, 0.0), span(0.0, 1.0)].map(|(lo, hi)| (lo + hi) * 0.5);
                if limbs.iter().all(|&p| distance(p, centre) > 0.2) {
                    limbs.push(centre);
                }
            }
        }
        // One leader may remain over the log. Two others must fan apart.
        let side = |p| distance(p, [0.0; 2]) >= 0.26;
        if limbs.len() >= 3 && limbs.iter().any(|&a| side(a) && limbs.iter().any(|&b| side(b) && distance(a, b) > 0.50)) {
            println!("oak at {fraction} height: thick limbs {limbs:?}");
            return;
        }
        if limbs.len() > best.len() {
            best = limbs;
        }
    }
    panic!("expected three thick diverging limbs at 60–80% height, found {best:?}");
}

/// The renderer selects the quality once per process. Isolate that switch
/// from the other mesher tests, even under the default parallel harness.
#[test]
fn fine_trees_keep_their_cells_and_distant_shape() {
    use mesh::{foliage, FLOATS_PER_VERTEX as N};
    const CHILD: &str = "FORGER_FINE_TREE_TEST";
    if std::env::var_os(CHILD).is_none() {
        let run = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "fine_trees_keep_their_cells_and_distant_shape", "--nocapture"])
            .env(CHILD, "1")
            .output()
            .unwrap();
        let log = String::from_utf8_lossy(&run.stdout);
        print!("{log}");
        assert!(run.status.success() && log.contains("trees checked"), "{}", String::from_utf8_lossy(&run.stderr));
        return;
    }

    fn cells(scene: &world::World) -> Vec<block::Id> {
        (0..16 * 16 * 16).map(|i| scene.get_block(i % 16, i / 256, i / 16 % 16)).collect()
    }

    for id in [block::LEAVES, block::NEEDLES] {
        let mut scene = world::World::new(0);
        let mut chunk = world::Chunk::new();
        chunk.set(8, 3, 8, block::GRASS);
        for y in 4..10 {
            chunk.set(8, y, 8, block::WOOD_LOG);
        }
        let layers: [(usize, i32); 4] = if id == block::LEAVES {
            [(8, 2), (9, 2), (10, 2), (11, 1)]
        } else {
            [(6, 3), (7, 1), (8, 2), (9, 1)]
        };
        for (y, r) in layers {
            for dx in -r..=r {
                for dz in -r..=r {
                    if (dx, dz) != (0, 0) && dx.abs() + dz.abs() <= r + 1 {
                        chunk.set((8 + dx) as usize, y, (8 + dz) as usize, id);
                    }
                }
            }
        }
        chunk.set(8, 10, 8, id);
        chunk.set(8, 11, 8, id);
        chunk.survey();
        scene.chunks.insert((0, 0), chunk);
        let mut spread = [0.0f32; 2];
        for cut in 0..2 {
            if cut == 1 {
                for y in 6..=11 {
                    for z in 5..=11 {
                        for x in 9..=11 {
                            if scene.get_block(x, y, z) == id {
                                scene.set_block(x, y, z, block::AIR);
                            }
                        }
                    }
                }
                assert!(!scene.modifications.is_empty());
            }
            let blocks = cells(&scene);
            let edits = scene.modifications.clone();
            let near = |bare| mesh::chunk_mesh(&scene, 0, 0, bare).vertices;
            let far = || mesh::distant::region(&scene, [0, 0], true).vertices;
            let old = near(false);
            let bare = near(true);
            let distant = far();
            assert!(!distant.is_empty());
            foliage::without_shoots(true);
            let simple = far();
            foliage::without_shoots(false);
            foliage::with_fine_trees(true);
            let fine = near(false);
            assert!(fine != old && fine == near(false));
            if id == block::LEAVES && cut == 0 {
                oak_forks(&fine);
                // The e6361fd3fa reference chunk has 6,798 vertices with
                // all foliage batches. Limit this fixture to 2.5 times that.
                assert!(fine.len() / N <= 6798 * 5 / 2);
            }
            // The distant spruce follows the fine silhouette with solid
            // folds. The oak keeps its old distant crown. With no cards
            // both trees must fall back to their original geometry.
            let horizon = far();
            assert!(horizon.iter().all(|n| n.is_finite()));
            assert_eq!(horizon.len() % (3 * N), 0);
            assert_eq!(distant != horizon, id == block::NEEDLES, "distant tree {id}");
            foliage::without_shoots(true);
            assert!(bare == mesh::build_chunk_mesh(&scene, 0, 0).vertices, "bare tree {id}");
            assert!(simple == far(), "bare distant tree {id}");
            foliage::without_shoots(false);
            foliage::with_fine_trees(false);
            assert!(near(false) == old);
            assert_eq!(scene.modifications, edits);
            assert!(cells(&scene) == blocks);
            assert_eq!(fine.len() % (3 * N), 0);
            assert!(fine.iter().all(|n| n.is_finite()));

            // Bent shoots use the lower two atlas rows. Their transparent
            // margins overhang the solid folds used to measure a cut.
            let row = if id == block::LEAVES { 0.5 } else { 0.75 };
            let bent = |v: &[f32]| v[3] < -2.0 && (row..row + 0.25).contains(&v[4]);
            // The old two-row atlas overlaps these V coordinates, but
            // a flat card has no middle strip. Test its original UVs too.
            let base = if id == block::LEAVES { 0.006 } else { 0.506 };
            let mut flat = 0;
            for v in old.chunks_exact(N).filter(|v| v[3] < -2.0) {
                assert!((v[4] - base).abs() < 0.0001 || (v[4] - base - 0.488).abs() < 0.0001);
                flat += 1;
            }
            assert!(flat > 0 && flat % 6 == 0);
            let mut middle = 0;
            let mut cards = 0;
            for v in fine.chunks_exact(N) {
                if bent(v) {
                    assert!((v[0] - 8.5).abs() < 5.0 && (v[2] - 8.5).abs() < 5.0 && (3.0..15.0).contains(&v[1]), "{v:?}");
                    middle += usize::from((v[4] - row - 0.125).abs() < 0.0001);
                    cards += 1;
                }
                if v[9] == block::translucency(id) + foliage::SHADE {
                    spread[cut] = spread[cut].max(v[0] - 8.5);
                }
            }
            assert_eq!(middle * 2, cards);
            assert!(cards > 0 && cards % 12 == 0, "{id} cut={cut} corners={cards}");
            println!("tree {id} cut={cut} vertices={} bent={} east={:.3}", fine.len() / N, cards / 12, spread[cut]);
        }
        assert!(spread[0] > 1.5 && spread[1] < spread[0] - 0.25, "{id}: {spread:?}");
    }
    // Natural leaves cut off from the oak, touching a spruce. A planted
    // hedge at that very spot must still have its old surface and blades.
    let mut scene = world::World::new(0);
    let mut chunk = world::Chunk::new();
    chunk.set(7, 9, 8, block::NEEDLES);
    chunk.set(8, 9, 8, block::LEAVES);
    scene.chunks.insert((0, 0), chunk);
    let blades = |scene: &world::World| foliage::leaves(scene, 0, 0, 1).chunks_exact(N)
        .filter(|v| v[9] == block::translucency(block::LEAVES)).count();
    let old = blades(&scene);
    assert_eq!(old, 5 * foliage::CORNERS);
    let bare = mesh::chunk_mesh(&scene, 0, 0, true).vertices;
    foliage::with_fine_trees(true);
    assert_eq!(blades(&scene), 0);
    assert!(mesh::chunk_mesh(&scene, 0, 0, true).vertices == bare);
    let twigs = |scene: &world::World| mesh::chunk_mesh(scene, 0, 0, false).vertices.chunks_exact(N)
        .filter(|v| v[3] < -2. && (0.5..0.75).contains(&v[4])).count();
    assert!(twigs(&scene) >= 5 * 2 * 12);
    scene.set_block(8, 9, 8, block::AIR);
    assert_eq!(twigs(&scene), 0);
    scene.set_block(8, 9, 8, block::LEAVES);
    assert_eq!(twigs(&scene), 0);
    assert_eq!(blades(&scene), old);
    foliage::with_fine_trees(false);

    // Two adjacent oaks and the same cells after replacing a single log.
    // Slice below the first fork, clear of the root flare and the foliage.
    let mut scene = world::World::new(0);
    let mut chunk = world::Chunk::new();
    for x in [7, 8] {
        chunk.set(x, 3, 8, block::GRASS);
        for y in 4..12 {
            chunk.set(x, y, 8, block::WOOD_LOG);
        }
    }
    for y in 12..14 {
        for x in 6..10 {
            for z in 7..10 {
                chunk.set(x, y, z, block::LEAVES);
            }
        }
    }
    chunk.survey();
    scene.chunks.insert((0, 0), chunk);
    let natural = cells(&scene);
    for placed in [false, true] {
        if placed {
            scene.set_block(8, 7, 8, block::AIR);
            scene.set_block(8, 7, 8, block::WOOD_LOG);
            assert_eq!(scene.modifications.get(&(8, 7, 8)), Some(&block::WOOD_LOG));
        }
        for (fine, bare) in [(false, false), (true, true), (true, false)] {
            foliage::with_fine_trees(fine);
            let mesh = mesh::chunk_mesh(&scene, 0, 0, bare);
            let mut rings = [std::collections::BTreeSet::new(), std::collections::BTreeSet::new()];
            let mut walls = [false; 2];
            for tri in mesh.vertices.chunks_exact(3 * N) {
                let v = [0, N, 2 * N].map(|i| &tri[i..i + N]);
                for p in v {
                    if p[1] == 6.5 && p[3] < 0.0 {
                        rings[(p[0] > 8.0) as usize].insert((p[0].to_bits(), p[2].to_bits()));
                    }
                }
                // Greedy quads can span several blocks without a corner at 6.5.
                if v.iter().any(|p| p[1] < 6.5) && v.iter().any(|p| p[1] > 6.5) {
                    for (i, x) in [7.0, 9.0].into_iter().enumerate() {
                        walls[i] |= v.iter().all(|p| p[0] == x && (8.0..=9.0).contains(&p[2]) && p[3] >= 0.0);
                    }
                }
            }
            let round = fine && !bare && !placed;
            let counts = rings.map(|r| r.len());
            println!("adjacent trunks placed={placed} fine={fine} bare={bare} rings={counts:?} walls={walls:?}");
            assert_eq!(counts, [if round { 12 } else { 0 }; 2]);
            assert_eq!(walls, [!round; 2]);
            assert!(cells(&scene) == natural);
        }
    }
    // A natural grass bank drops a block to the west. Sample each root's
    // centre line at the last exposed ridge and at the buried tip.
    let mut scene = world::World::new(0);
    let mut chunk = world::Chunk::new();
    for x in 0..16 {
        for z in 0..16 {
            let h = if x < 8 { 2 } else { 3 };
            for y in 1..h {
                chunk.set(x, y, z, block::DIRT);
            }
            chunk.set(x, h, z, block::GRASS);
        }
    }
    for y in 4..12 {
        chunk.set(8, y, 8, block::WOOD_LOG);
    }
    for x in 7..10 {
        for z in 7..10 {
            chunk.set(x, 12, z, block::LEAVES);
        }
    }
    chunk.survey();
    scene.chunks.insert((0, 0), chunk);
    assert!(relief::Slope::of(&scene, 8, 8).is_some());
    foliage::with_fine_trees(true);
    let mesh = mesh::chunk_mesh(&scene, 0, 0, false);
    let (u, v, s, t) = textures::block_uv(block::WOOD_LOG);
    let mut seen = [[false; 2]; 2];
    for p in mesh.vertices.chunks_exact(N) {
        if p[1] > 5.0 || (p[3] + (u + s) * 0.5).abs() > 0.00001 {
            continue;
        }
        let (x, z) = (p[0] as i32, p[2] as i32);
        let y = relief::Slope::of(&scene, x, z).map_or_else(
            || (scene.natural(x, z) + 1) as f32,
            |tile| tile.at(p[0] - x as f32, p[2] - z as f32),
        );
        let dy = p[1] - y;
        for (i, along) in [0.78, 1.0].into_iter().enumerate() {
            if (p[4] - (v + (t - v) * along)).abs() < 0.00001 {
                let range = if i == 0 { 0.05..0.10 } else { -0.081..-0.079 };
                let radius = (p[0] - 8.5).hypot(p[2] - 8.5);
                assert!(radius < 1.13, "root beyond its bank at {p:?}");
                assert!(range.contains(&dy), "along={along} above grass={dy} at {p:?}");
                seen[i][usize::from(y > 3.75)] = true;
            }
        }
    }
    assert_eq!(seen, [[true; 2]; 2], "root ridges and tips across the bank");
    foliage::with_fine_trees(false);
    println!("trees checked");
}

/// Ferns grow below trees and clumps on meadows, out of as many blades as
/// before, and none of them without the effect.
#[test]
fn undergrowth_costs_no_more_than_grass() {
    use mesh::turf::{grow, CORNERS, EACH};
    let mut scene = world::World::new(0);
    for (cx, leaves) in [(40, false), (41, true)] {
        let mut chunk = world::Chunk::new();
        for (x, z) in (0..16).flat_map(|x| (0..16).map(move |z| (x, z))) {
            chunk.set(x, 70, z, block::GRASS);
            if leaves {
                chunk.set(x, 77, z, block::LEAVES);
            }
        }
        chunk.survey();
        scene.chunks.insert((cx, 40), chunk);
    }
    let high = |mesh: &[f32]| mesh.chunks_exact(mesh::FLOATS_PER_VERTEX).filter(|v| v[1] > 71.46).count();
    for cx in [40, 41] {
        let [plain, rich] = [false, true].map(|rich| grow(&scene, cx, 40, EACH, rich));
        assert_eq!(plain.len(), rich.len());
        assert_eq!(rich.len(), 256 * EACH * CORNERS * mesh::FLOATS_PER_VERTEX);
        assert!(high(&rich) > high(&plain) + 200, "{cx}: {} {}", high(&plain), high(&rich));
    }
}

#[path = "forger_building.rs"]
mod building_tests;
