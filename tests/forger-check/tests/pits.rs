//! The wall of a pit shows what the ground is made of there.
mod common;

use common::{lands, tile_of, Shown};
use forger_check::block::{self, Id};
use forger_check::mesh::{build_chunk_mesh, FLOATS_PER_VERTEX};
use forger_check::textures::{face_block_id, slot, Face};
use forger_check::world::World;

/// Triangles that look sideways or up inside of a cell that was dug out.
fn wrong(world: &World, dug: &[[i32; 3]]) -> (usize, Vec<([i32; 3], Id, Shown)>) {
    let mut chunks: Vec<_> = dug.iter().flat_map(|&[x, _, z]| [[x - 1, z], [x + 1, z], [x, z - 1], [x, z + 1]]).map(|[x, z]| [x.div_euclid(16), z.div_euclid(16)]).collect();
    chunks.sort_unstable();
    chunks.dedup();
    let (mut seen, mut bad) = (0, Vec::new());
    for [cx, cz] in chunks {
        let mesh = build_chunk_mesh(world, cx, cz);
        for t in mesh.vertices[..mesh.solid_vertex_count as usize * FLOATS_PER_VERTEX].chunks_exact(3 * FLOATS_PER_VERTEX) {
            let p: [[f32; 3]; 3] = core::array::from_fn(|i| [0, 1, 2].map(|k| t[i * FLOATS_PER_VERTEX + k]));
            let middle = [0, 1, 2].map(|k| (p[0][k] + p[1][k] + p[2][k]) / 3.0);
            let normal = forger_check::math::normalize([t[6], t[7], t[8]]);
            // Only whole faces of the grid stand around a pit.
            let Some(axis) = (0..3).find(|&k| normal[k].abs() > 0.999) else { continue };
            let [air, solid] = [0.05, -0.05].map(|far| core::array::from_fn::<i32, 3, _>(|k| (middle[k] + if k == axis { far * normal[k] } else { 0.0 }).floor() as i32));
            if axis == 1 || !dug.contains(&air) {
                continue;
            }
            let id = world.get_block(solid[0], solid[1], solid[2]);
            if !matches!(id, block::GRASS | block::DIRT | block::SAND | block::SNOW | block::STONE | block::GRAVEL | block::CLAY | block::SANDSTONE) {
                continue;
            }
            let face = match (axis, normal[axis] > 0.0) { (0, true) => Face::East, (0, false) => Face::West, (_, true) => Face::South, _ => Face::North };
            seen += 1;
            let shown = tile_of(t, normal);
            // Roots, trunks and leaves hang into some of them.
            if [block::WOOD_LOG, block::LEAVES, block::NEEDLES].iter().any(|&id| [Face::North, Face::Top].iter().any(|&f| shown == Shown::Tile(slot(face_block_id(id, f))))) {
                continue;
            }
            // Where the land falls off, the green hangs down a little.
            let green = (1..4).any(|up| world.get_block(solid[0], solid[1] + up, solid[2]) == block::GRASS) && shown == Shown::Tile(slot(face_block_id(block::GRASS, face)));
            // Grass has soil below it, and hangs over its edge.
            let soil = id == block::GRASS && shown == Shown::Tile(slot(block::DIRT));
            if !green && !soil && shown != Shown::Tile(slot(face_block_id(id, face))) {
                bad.push((solid, id, shown));
            }
        }
    }
    (seen, bad)
}

#[test]
fn walls_of_pits_show_their_own_material() {
    let (mut seen, mut bad) = (0, Vec::new());
    for (seed, land) in lands() {
        let mut world = World::with_land(seed, land);
        for i in 0..24 {
            // Also over the borders of chunks.
            let (x, z) = (i * 37 % 200 - 100, i * 53 % 200 - 100);
            world.ensure_chunks_around(x, z, 2);
            let y = world.natural(x, z);
            if y < 5 || world.get_block(x, y + 1, z) != block::AIR {
                continue;
            }
            let mut dug = Vec::new();
            for (dx, dz) in [(0, 0), (1, 0), (0, 1)] {
                let top = world.natural(x + dx, z + dz);
                for y in (y - 3..=top).filter(|_| (top - y).abs() < 4) {
                    world.set_block(x + dx, y, z + dz, block::AIR);
                    dug.push([x + dx, y, z + dz]);
                }
            }
            let (n, mut b) = wrong(&world, &dug);
            seen += n;
            bad.append(&mut b);
        }
    }
    assert!(seen > 500, "only {seen} walls");
    assert!(bad.is_empty(), "{} of {seen} walls look like something else, such as {:?}", bad.len(), &bad[..bad.len().min(5)]);
}
