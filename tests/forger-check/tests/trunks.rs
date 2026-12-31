//! Every crown has its trunk, also where one side of its foot is in a slope.

use forger_check::block;
use forger_check::mesh::{build_chunk_mesh, FLOATS_PER_VERTEX};
use forger_check::textures::{slot, ATLAS_COLS, ATLAS_ROWS};
use forger_check::world::World;

mod common;

#[test]
fn no_crown_is_without_a_trunk() {
    let wood = slot(block::WOOD_LOG);
    let (mut trees, mut bare) = (0, Vec::new());
    for (seed, land) in common::lands() {
        let mut world = World::with_land(seed, land);
        world.ensure_chunks_around(0, 0, 9);
        for (cx, cz) in (-7..8).flat_map(|x| (-7..8).map(move |z| (x, z))) {
            let mesh = build_chunk_mesh(&world, cx, cz);
            let stems: Vec<[f32; 3]> = mesh.vertices.chunks_exact(FLOATS_PER_VERTEX).filter(|v| (v[4] * ATLAS_ROWS as f32) as usize * ATLAS_COLS + (v[3].abs() * ATLAS_COLS as f32) as usize == wood).map(|v| [v[0], v[1], v[2]]).collect();
            for (x, z) in (0..16).flat_map(|x| (0..16).map(move |z| (cx * 16 + x, cz * 16 + z))) {
                let Some(y) = (40..200).find(|&y| world.get_block(x, y, z) == block::WOOD_LOG && world.get_block(x, y - 1, z) != block::WOOD_LOG) else { continue };
                let tall = (0..20).take_while(|up| world.get_block(x, y + up, z) == block::WOOD_LOG).count() as i32;
                if tall < 3 || !block::is_leaves(world.get_block(x, y + tall, z)) {
                    continue;
                }
                // Two trunks side by side are drawn as blocks.
                if (y..y + tall).any(|y| [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().any(|(dx, dz)| world.get_block(x + dx, y, z + dz) == block::WOOD_LOG)) {
                    continue;
                }
                trees += 1;
                // Something of it in each of its cells.
                let shown = |y: i32| stems.iter().any(|p| (p[0] - x as f32 - 0.5).abs() < 0.75 && (p[2] - z as f32 - 0.5).abs() < 0.75 && p[1] >= y as f32 - 0.01 && p[1] <= y as f32 + 1.01);
                if !(y + 1..y + tall - 1).all(shown) {
                    bare.push((seed, land, [x, y, z]));
                }
            }
        }
    }
    println!("{} of {trees} trees without a trunk", bare.len());
    assert!(trees > 3000, "only {trees} trees");
    assert!(bare.is_empty(), "{} of {trees} trees have no trunk, such as {:?}", bare.len(), &bare[..bare.len().min(5)]);
}
