#![allow(dead_code)]
extern crate alloc;
extern crate self as anyos_std;
pub mod i18n { pub fn lang() -> &'static str { "en" } }
#[path = "../../libs/libforger/src/lib.rs"]
mod core_game;
pub use core_game::*;
#[path = "../../apps/forger/src/mesh.rs"]
mod mesh;
#[path = "../../apps/forger/src/render/glow.rs"]
mod glow;
#[path = "../../apps/forger/src/render/surface.rs"]
mod surface;
#[path = "../../apps/forger/src/textures.rs"]
mod textures;

use mesh::{rain::Sheet, FLOATS_PER_VERTEX as F};
use world::{Chunk, World};

#[test]
fn only_the_lake_stays_in_the_static_mesh_when_a_pool_drains() {
    let mut world = World::new(0);
    let mut chunk = Chunk::new();
    chunk.set(2, 15, 3, block::WATER);
    chunk.set(6, 15, 3, block::WATER);
    world.chunks.insert((0, 0), chunk);
    let rain = [2, 15, 3];
    world.catch_rain(rain, 1.0);
    let mut sheet = Sheet::default();
    sheet.update(&world, 0);
    assert_eq!(sheet.vertices.len(), 6 * F);
    assert!(sheet.vertices.chunks_exact(F).all(|p| p[1] == 16.0 && p[4] == 2.0));
    world.catch_rain(rain, 0.25);
    sheet.update(&world, 150);
    assert!(sheet.vertices.chunks_exact(F).all(|p| (15.60..15.65).contains(&p[1])));
    let chunk = mesh::build_chunk_mesh(&world, 0, 0);
    assert_eq!(chunk.water_vertex_count, 6);
    let lake = &chunk.vertices[chunk.solid_vertex_count as usize * F..];
    assert!(lake.chunks_exact(F).all(|p| p[0] >= 6.0 && p[1] == 16.0));
}

#[test]
fn a_new_layer_hides_the_full_layer_and_vanishes_when_dry() {
    let mut world = World::new(0);
    let mut chunk = Chunk::new();
    chunk.set(2, 15, 3, block::WATER);
    world.chunks.insert((0, 0), chunk);
    world.catch_rain([2, 15, 3], 1.0);
    let top = [2, 16, 3];
    world.catch_rain(top, 0.25);
    let mut sheet = Sheet::default();
    sheet.update(&world, 0);
    assert_eq!(sheet.vertices.len(), 6 * F);
    assert!(sheet.vertices.chunks_exact(F).all(|v| v[1] > 16.0 && v[5] > 0.125));
    world.catch_rain(top, 0.75);
    sheet.update(&world, 150);
    assert!(sheet.vertices.chunks_exact(F).all(|v| (16.48..16.52).contains(&v[1])));
    world.catch_rain(top, 0.0);
    sheet.update(&world, 300);
    assert_eq!(sheet.vertices.len(), 6 * F);
    assert!(sheet.vertices.chunks_exact(F).all(|v| v[1] == 16.0));
    world.set_block(2, 15, 3, block::AIR);
    sheet.update(&world, 450);
    assert!(sheet.vertices.is_empty());
}

#[test]
fn moving_corners_match_across_a_chunk_boundary() {
    let mut world = World::new(0);
    for x in [-1, 0] {
        world.chunks.insert((x, 0), Chunk::new());
    }
    world.catch_rain([-1, 15, 0], 0.25);
    world.catch_rain([0, 15, 0], 0.75);
    let mut sheet = Sheet::default();
    let mut heights = Vec::new();
    for time in [0, 600] {
        assert!(sheet.update(&world, time));
        assert_eq!(sheet.vertices.len(), 12 * F);
        let (left, right) = sheet.vertices.split_at(6 * F);
        for z in [0.0, 1.0] {
            let at = |v: &&[f32]| v[0] == 0.0 && v[2] == z;
            let a = left.chunks_exact(F).find(at).unwrap();
            let b = right.chunks_exact(F).find(at).unwrap();
            assert_eq!(a, b);
            assert!((15.48..15.52).contains(&a[1]));
            heights.push(a[1]);
        }
    }
    assert_ne!(heights[0], heights[2]);
}

#[test]
fn the_next_world_starts_at_its_own_level_at_the_same_position() {
    let mut sheet = Sheet::default();
    for (time, amount) in [(100, 1.0), (116, 0.1)] {
        let mut world = World::new(time);
        world.chunks.insert((0, 0), Chunk::new());
        world.catch_rain([2, 15, 3], amount);
        assert!(sheet.update(&world, time));
        assert_eq!(sheet.vertices.len(), 6 * F);
        assert!(sheet.vertices.chunks_exact(F).all(|p| (p[1] - 15.0 - amount).abs() < 0.01));
        sheet.clear();
        assert!(sheet.vertices.is_empty());
    }
}

#[test]
fn settled_water_keeps_the_buffer_until_the_next_change() {
    let mut world = World::new(0);
    world.chunks.insert((0, 0), Chunk::new());
    let cell = [2, 15, 3];
    let mut sheet = Sheet::default();
    assert!(!sheet.update(&world, 0));
    world.catch_rain(cell, 0.25);
    assert!(sheet.update(&world, 10));
    assert!(!sheet.update(&world, 10));
    assert!(sheet.update(&world, 260));
    assert!(sheet.update(&world, 2010));
    let still = sheet.vertices.clone();
    let buffer = sheet.vertices.as_ptr();
    assert!(still.chunks_exact(F).all(|p| p[1] == 15.25));
    for now in [2100, 5000, 21000] {
        assert!(!sheet.update(&world, now));
        assert_eq!(sheet.vertices.as_ptr(), buffer);
        assert_eq!(sheet.vertices, still);
    }

    world.catch_rain(cell, 0.75);
    assert!(sheet.update(&world, 21200));
    assert!(sheet.vertices.chunks_exact(F).all(|p| (15.48..15.52).contains(&p[1])));
    assert!(sheet.update(&world, 23200));
    assert!(sheet.vertices.chunks_exact(F).all(|p| p[1] == 15.75));
    assert!(!sheet.update(&world, 24000));
    world.catch_rain(cell, 0.0);
    assert!(sheet.update(&world, 25000));
    assert!(sheet.vertices.is_empty());
    assert!(!sheet.update(&world, 26000));
}

#[test]
fn a_full_pool_can_start_draining_in_the_same_picture() {
    let mut world = World::new(0);
    world.chunks.insert((0, 0), Chunk::new());
    let cell = [2, 15, 3];
    world.catch_rain(cell, 1.0);
    let mut sheet = Sheet::default();
    assert!(sheet.update(&world, u32::MAX));
    world.catch_rain(cell, 0.5);
    // At zero elapsed time all vertices are still at the brim.
    assert!(!sheet.update(&world, u32::MAX));
    assert!(sheet.update(&world, 149));
    assert!(sheet.vertices.chunks_exact(F).all(|p| (15.73..15.77).contains(&p[1])));
    assert!(sheet.update(&world, 2000));
    assert!(sheet.vertices.chunks_exact(F).all(|p| p[1] == 15.5));
    assert!(!sheet.update(&world, 2100));
}
