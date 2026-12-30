//! Small plants stand on the slope as it is drawn, and no leaf hangs in the
//! air without a tree.

use std::collections::BTreeMap;

use forger_check::block;
use forger_check::land;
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

/// The middle of the first desert on a spiral around the start.
fn desert(seed: u32) -> [i32; 2] {
    let at = |i: i32| [((i as f32 * 0.37).sin() * i as f32 * 0.5) as i32, ((i as f32 * 0.37).cos() * i as f32 * 0.5) as i32];
    let dry = |[x, z]: [i32; 2]| [(0, 0), (90, 0), (-90, 0), (0, 90), (0, -90)].iter().all(|(dx, dz)| land::column(seed, x + dx, z + dz, None, None).region == land::Region::Desert);
    (0..8000).map(at).find(|&p| dry(p)).expect("a desert")
}

/// Also below the crown of a tree, where one was a bare block once. The land
/// runs on around them, without a level step or a gap beside it.
#[test]
fn cacti_are_round_and_stand_in_the_slope() {
    let (mut all, mut square, mut steps) = (0, Vec::new(), Vec::new());
    // Where players start, and wide deserts further out.
    let starts = common::lands().map(|(seed, land)| (seed, land, [0, 0]));
    for (seed, land, [mx, mz]) in starts.chain([7, 4711, 90210, 815310592].map(|seed| (seed, land::NEWEST, desert(seed)))) {
        let mut world = World::with_land(seed, land);
        world.ensure_chunks_around(mx, mz, 12);
        for (cx, cz) in (-10..11).flat_map(|x| (-10..11).map(move |z| (mx.div_euclid(16) + x, mz.div_euclid(16) + z))) {
            let mut mesh = None;
            for (x, z) in (0..16).flat_map(|x| (0..16).map(move |z| (cx * 16 + x, cz * 16 + z))) {
                let y = world.natural(x, z) + 1;
                if y < 5 || world.get_block(x, y, z) != block::CACTUS {
                    continue;
                }
                all += 1;
                let mesh = mesh.get_or_insert_with(|| build_chunk_mesh(&world, cx, cz));
                let stem = mesh.vertices[..mesh.solid_vertex_count as usize * FLOATS_PER_VERTEX].chunks_exact(FLOATS_PER_VERTEX).filter(|v| {
                    let far = (v[0] - x as f32 - 0.5).hypot(v[2] - z as f32 - 0.5);
                    v[3] < 0.0 && far > 0.2 && far < 0.43 && v[1] > y as f32 + 0.1 && v[1] < y as f32 + 1.0
                });
                if stem.count() < 32 {
                    square.push((seed, land, [x, y, z]));
                }
                // Its own corners are those of the open land around it.
                let own = relief::Slope::of(&world, x, z).map_or([y as f32; 4], |s| s.corners);
                for (dx, dz, mine, theirs) in [(1, 0, [1, 3], [0, 2]), (-1, 0, [0, 2], [1, 3]), (0, 1, [2, 3], [0, 1]), (0, -1, [0, 1], [2, 3])] {
                    let relief::Column::Open(cell) = relief::Column::of(&world, x + dx, z + dz) else { continue };
                    let other = relief::Slope::of(&world, x + dx, z + dz).map_or([cell as f32 + 1.0; 4], |s| s.corners);
                    if (0..2).any(|i| (own[mine[i]] - other[theirs[i]]).abs() > 0.01) {
                        steps.push((seed, land, [x, y, z]));
                    }
                }
            }
        }
    }
    println!("{all} cacti, {} square, {} steps", square.len(), steps.len());
    assert!(all > 500, "only {all} cacti");
    assert!(square.is_empty(), "cacti as blocks: {square:?}");
    assert!(steps.is_empty(), "steps beside cacti: {steps:?}");
}

/// With a stone on top it stays a block, and that one reaches the slope too.
#[test]
fn a_cactus_below_a_stone_reaches_the_slope() {
    let mut world = World::with_land(815310592, land::NEWEST);
    let [mx, mz] = desert(815310592);
    world.ensure_chunks_around(mx, mz, 12);
    let mut edges = 0;
    for (x, z) in (-150..150).flat_map(|x| (-150..150).map(move |z| (mx + x, mz + z))) {
        let base = world.natural(x, z) + 1;
        if world.get_block(x, base, z) != block::CACTUS {
            continue;
        }
        let top = (base..).find(|&y| world.get_block(x, y, z) != block::CACTUS).unwrap();
        world.set_block(x, top, z, block::STONE);
        let Some(slope) = relief::Slope::of(&world, x, z) else { continue };
        let mesh = build_chunk_mesh(&world, x.div_euclid(16), z.div_euclid(16));
        let solid = &mesh.vertices[..mesh.solid_vertex_count as usize * FLOATS_PER_VERTEX];
        for (k, low) in slope.corners.into_iter().enumerate().filter(|(_, h)| *h < base as f32 - 0.05) {
            let at = [(x + k as i32 % 2) as f32, low, (z + k as i32 / 2) as f32];
            // Sides are upright, the land itself is not.
            let hit = solid.chunks_exact(FLOATS_PER_VERTEX).any(|v| (0..3).all(|i| (v[i] - at[i]).abs() < 0.001) && v[7] == 0.0);
            assert!(hit, "a gap below the block at {:?}, corner {k}", [x, base, z]);
            edges += 1;
        }
    }
    assert!(edges > 40, "only {edges} corners");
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
