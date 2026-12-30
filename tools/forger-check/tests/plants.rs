//! Small plants stand on the slope as it is drawn, and no leaf hangs in the
//! air without a tree.

use std::collections::BTreeMap;

use forger_check::block;
use forger_check::math::floor;
use forger_check::mesh::{build_chunk_mesh, FLOATS_PER_VERTEX};
use forger_check::relief;
use forger_check::world::World;

mod common;

#[test]
fn small_plants_touch_the_slope() {
    let mut worst: BTreeMap<u16, (usize, usize, f32, [i32; 3])> = BTreeMap::new();
    for (seed, land) in common::lands() {
        let mut world = World::with_land(seed, land);
        world.ensure_chunks_around(0, 0, 9);
        for (cx, cz) in (-7..8).flat_map(|x| (-7..8).map(move |z| (x, z))) {
            let mesh = build_chunk_mesh(&world, cx, cz);
            for (x, z) in (0..16).flat_map(|x| (0..16).map(move |z| (cx * 16 + x, cz * 16 + z))) {
                let y = world.natural(x, z) + 1;
                let id = world.get_block(x, y, z);
                // Sunflowers turn with the sun and are drawn apart, and what
                // grows below a low bough is hidden by it.
                if y < 5 || world.get_block(x, y + 1, z) != block::AIR || id == block::SUNFLOWER || !(block::is_plant(id) || matches!(id, block::FERN | block::REEDS | block::CACTUS)) {
                    continue;
                }
                let own = mesh.vertices[..mesh.solid_vertex_count as usize * FLOATS_PER_VERTEX].chunks_exact(FLOATS_PER_VERTEX).filter(|v| floor(v[0]) == x && floor(v[2]) == z && v[1] > y as f32 - 1.6 && v[1] < y as f32 + 2.0 && !(v[3] < 0.0 && v[9] > 0.0099 && v[9] < 0.085) && v[3] < 0.0);
                let gap = own.map(|v| v[1] - relief::height(&world, [v[0], 200.0, v[2]]).unwrap_or(y as f32)).fold(f32::MAX, f32::min);
                if gap == f32::MAX {
                    continue;
                }
                let e = worst.entry(id as u16).or_insert((0, 0, f32::MIN, [0; 3]));
                e.0 += 1;
                e.1 += (gap > 0.06) as usize;
                if gap > e.2 {
                    (e.2, e.3) = (gap, [x, y, z]);
                }
            }
        }
    }
    let bad: Vec<_> = worst.iter().filter(|(_, w)| w.1 > 0).collect();
    println!("{} kinds, those that float: {bad:?}", worst.len());
    assert!(worst.len() > 8, "only {} kinds of plants", worst.len());
    assert!(bad.is_empty(), "floating plants: {bad:?}");
}

#[test]
fn leaves_belong_to_a_tree() {
    let mut lost = Vec::new();
    for (seed, land) in common::lands() {
        let mut world = World::with_land(seed, land);
        world.ensure_chunks_around(0, 0, 9);
        for (x, z) in (-110..110).flat_map(|x| (-110..110).map(move |z| (x, z))) {
            for y in 60..150 {
                // People cut hedges, those stand on the ground.
                if block::is_leaves(world.get_block(x, y, z)) && !world.is_solid(x, y - 1, z) && !(0..7 * 7 * 12).any(|i| world.get_block(x + i % 7 - 3, y - 9 + i / 49, z + i / 7 % 7 - 3) == block::WOOD_LOG) {
                    lost.push((seed, land, [x, y, z]));
                }
            }
        }
    }
    println!("{} lost leaves", lost.len());
    assert!(lost.is_empty(), "{} leaves without a tree, such as {:?}", lost.len(), &lost[..lost.len().min(8)]);
}
