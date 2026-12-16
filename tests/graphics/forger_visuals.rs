//! Exercise the atlas and greedy mesher without a GL context.
#![allow(dead_code)]
extern crate alloc;
#[path = "../../apps/forger/src/block.rs"]
mod block;
#[path = "../../apps/forger/src/mesh.rs"]
mod mesh;
#[path = "../../apps/forger/src/noise.rs"]
mod noise;
#[path = "../../apps/forger/src/render/surface.rs"]
mod surface;
#[path = "../../apps/forger/src/textures.rs"]
mod textures;
#[path = "../../apps/forger/src/world.rs"]
mod world;

#[test]
fn reflection_clearance_matches_nearest_visible_column_in_all_directions() {
    use surface::{encode_clearance, SIZE};
    let mut pixels = vec![[23, 45, 67, 65]; SIZE * SIZE];
    let obstacles = [
        (1usize, 16usize, 66),
        (61, 43, 82),
        (95, 98, 255),
        (126, 126, 74),
    ];
    for (x, z, height) in obstacles {
        pixels[z * SIZE + x][3] = height;
    }
    // Out-of-map probes clamp to the outermost texels.
    pixels[0][3] = 90;
    pixels[SIZE * SIZE - 1][3] = 91;
    encode_clearance(&mut pixels);
    for (i, &pixel) in pixels.iter().enumerate() {
        let (x, z) = (i % SIZE, i / SIZE);
        let (distance, height) = obstacles
            .map(|(ox, oz, h)| (x.abs_diff(ox).max(z.abs_diff(oz)), h))
            .into_iter()
            .min()
            .unwrap();
        let alpha = if x == 0 || z == 0 || x == SIZE - 1 || z == SIZE - 1 {
            0
        } else if distance == 0 {
            height
        } else {
            33usize.saturating_sub(distance) as u8
        };
        assert_eq!(pixel, [23, 45, 67, alpha], "at {x},{z}");
    }
}

#[test]
fn atlas_faces_are_populated_and_inset() {
    use textures::*;
    let atlas = generate_atlas();
    for id in 1..block::BLOCK_COUNT as u8 {
        for face in [Face::Top, Face::North, Face::Bottom] {
            let tile = face_block_id(id, face);
            let (left, top, right, bottom) = block_uv(tile);
            for (u, v) in [(left, top), (right, bottom)] {
                let x = (u * ATLAS_W as f32) as usize;
                let y = (v * ATLAS_H as f32) as usize;
                assert_eq!((y / TEX_SIZE) * ATLAS_COLS + x / TEX_SIZE, tile as usize);
                assert_ne!(atlas[(y * ATLAS_W + x) * 4 + 3], 0);
            }
        }
    }
    for id in [block::GRASS, block::WOOD_LOG, block::LEAVES, block::TORCH] {
        assert_ne!(face_block_id(id, Face::Top), face_block_id(id, Face::North));
    }
}

#[test]
fn greedy_water_respects_depth_and_tracks_exposed_terrain() {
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
    assert_eq!(out.surface[7][3], 43);
    assert_eq!(out.surface[0][3], 15);
    assert_eq!(out.water_vertex_count, 18);
    let water = &out.vertices[out.solid_vertex_count as usize * mesh::FLOATS_PER_VERTEX..];
    let depths: Vec<_> = water
        .chunks_exact(6 * mesh::FLOATS_PER_VERTEX)
        .map(|p| p[5])
        .collect();
    assert_eq!(depths, [0.125, 0.375, 1.0]);
}

#[test]
fn adjacent_lanterns_keep_separate_posts_across_negative_coordinates() {
    let mut scene = world::World::new(0);
    let mut chunk = world::Chunk::new();
    chunk.set(0, 4, 0, block::TORCH);
    chunk.set(1, 4, 0, block::TORCH);
    scene.chunks.insert((-1, 0), chunk);
    let out = mesh::build_chunk_mesh(&scene, -1, 0);
    assert_eq!(out.solid_vertex_count, 72);
    for v in out.vertices.chunks_exact(mesh::FLOATS_PER_VERTEX) {
        let local = (v[0] + 16.0).fract();
        assert!((0.38..=0.62).contains(&local));
        assert!((4.0..4.85).contains(&v[1]));
        assert!((0.38..=0.62).contains(&v[2]));
    }
}
