//! Snow stays longer in the shade, and trees give way to the wind.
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

/// Only what the spray needs of it, without a context for 3D.
mod smoke {
    pub struct Disc {
        pub pos: [f32; 3],
        pub wide: f32,
        pub high: f32,
        pub light: f32,
        pub dense: f32,
    }
    pub struct Smoke;
    impl Smoke {
        pub fn steam(&mut self, _: [f32; 3], _: usize) {}
    }
}
#[path = "../../apps/forger/src/render/debris.rs"]
mod debris;
#[path = "../../apps/forger/src/render/spray.rs"]
mod spray;

use mesh::{sunny, FLOATS_PER_VERTEX as F};

const Y: i32 = 40;

/// Level grass, and what somebody built on it.
fn meadow(build: &[([i32; 3], block::Id)]) -> world::World {
    let mut w = world::World::new(7);
    for (cx, cz) in (-2..=2).flat_map(|x| (-2..=2).map(move |z| (x, z))) {
        w.generate_chunk(cx, cz);
        let chunk = w.chunks.get_mut(&(cx, cz)).unwrap();
        for i in 0..256 {
            for y in 0..=chunk.max_y {
                chunk.set(i % 16, y, i / 16, if y < Y as usize { block::DIRT } else { block::AIR });
            }
            chunk.set(i % 16, Y as usize, i / 16, block::GRASS);
        }
        chunk.survey();
    }
    for &([x, y, z], id) in build {
        w.set_block(x, y, z, id);
    }
    w
}

fn oak() -> Vec<([i32; 3], block::Id)> {
    let crown = (0..5 * 5 * 3).map(|i| ([6 + i % 5, Y + 5 + i / 25, 6 + i / 5 % 5], block::LEAVES));
    crown.chain((1..=5).map(|k| ([8, Y + k, 8], block::WOOD_LOG))).collect()
}

fn size(v: &[f32]) -> f32 {
    math::length([v[6], v[7], v[8]])
}

#[test]
fn open_land_has_no_shade() {
    assert!(sunny::shade(&meadow(&[]), 0, 0).iter().all(|s| *s == 0.0));
}

#[test]
fn shade_lies_below_trees_and_beside_walls() {
    let below = sunny::shade(&meadow(&oak()), 0, 0);
    let at = |x: usize, z: usize| below[z * 17 + x];
    assert!(at(9, 9) > 0.5 && at(9, 9) > at(9, 13) && at(9, 13) > 0.0, "{} {}", at(9, 9), at(9, 13));
    // The sun never comes from the east or the west.
    assert_eq!(at(3, 8), 0.0);
    // Low light gets in below a crown, but not through a wall.
    let wall: Vec<_> = (0..16 * 6).map(|i| ([i % 16, Y + 1 + i / 16, 8], block::COBBLESTONE)).collect();
    let beside = sunny::shade(&meadow(&wall), 0, 0);
    let (near, far) = (beside[10 * 17 + 8], beside[15 * 17 + 8]);
    assert!(near > 0.3 && near > far && far > 0.0, "{near} {far}");
}

/// Chunks next to each other agree, or the snow would end at a straight line.
#[test]
fn points_at_a_border_are_the_same() {
    let w = meadow(&(0..40).map(|i| ([12 + i % 8, Y + 6, 12 + i / 8], block::LEAVES)).collect::<Vec<_>>());
    let all = [[0, 0], [1, 0], [0, 1]].map(|[x, z]| sunny::shade(&w, x, z));
    assert!((0..17).any(|i| all[0][i * 17 + 16] > 0.0));
    for i in 0..17 {
        assert_eq!(all[0][i * 17 + 16], all[1][i * 17]);
        assert_eq!(all[0][16 * 17 + i], all[2][i]);
    }
}

/// All faces of the ground tell the same shade at the same place.
#[test]
fn the_ground_has_no_edge_in_its_shade() {
    let w = meadow(&oak());
    let shade = sunny::shade(&w, 0, 0);
    let mesh = mesh::chunk_mesh(&w, 0, 0, false);
    let mut dark = 0;
    for v in mesh.vertices.chunks_exact(F).filter(|v| v[1] == Y as f32 + 1.0 && v[7] > 0.7 && v[9] < 0.085) {
        // Only grass, the foot of the trunk is wood.
        let grass = v[3] < 0.0 && v[9] > 0.0099 || v[3] >= 0.0;
        if !grass || v[0].fract() != 0.0 || v[2].fract() != 0.0 {
            continue;
        }
        let own = shade[v[2] as usize * 17 + v[0] as usize];
        assert!((size(v) - (1.0 - 0.2 * own)).abs() < 0.001, "{v:?} {own}");
        dark += (own > 0.2) as u32;
    }
    assert!(dark > 20, "{dark}");
    // Nothing reads it without a card for 3D.
    let bare = mesh::chunk_mesh(&w, 0, 0, true);
    assert!(bare.vertices.chunks_exact(F).filter(|v| v[3] < 0.0 && (0.0099..0.085).contains(&v[9])).all(|v| size(v) > 0.999));
}

#[test]
fn boughs_swing_and_the_trunk_stands() {
    let w = meadow(&oak());
    for bare in [false, true] {
        let mesh = mesh::chunk_mesh(&w, 0, 0, bare);
        let grown = |v: &&[f32]| v[3] < 0.0 && !(0.0099..0.085).contains(&v[9]) && v[1] > Y as f32 + 1.8;
        let (mut still, mut moving) = (0, 0);
        for v in mesh.vertices.chunks_exact(F).filter(grown) {
            let out = math::length([v[0] - 8.5, 0.0, v[2] - 8.5]);
            assert!((0.79..1.001).contains(&size(v)), "{v:?}");
            if v[1] < Y as f32 + 3.0 && out < 0.2 {
                still += 1;
                assert!(size(v) > 0.999, "{v:?}");
            }
            if out > 1.5 {
                moving += 1;
                assert!(size(v) < 0.95, "{v:?}");
            }
        }
        assert!(moving > 100, "{bare} {still} {moving}");
    }
}

/// Whatever else grows, stands or was built keeps to its place.
#[test]
fn only_trees_have_short_normals() {
    for land in [3, 4, 7, 8] {
        let mut w = world::World::with_land(42, land);
        let (x, z) = (w.start.0 >> 4, w.start.1 >> 4);
        w.ensure_chunks_around(w.start.0, w.start.1, 6);
        for (i, k) in (-4..=4).flat_map(|i| (-4..=4).map(move |k| (x + i, z + k))) {
            let mesh = mesh::chunk_mesh(&w, i, k, false);
            for v in mesh.vertices.chunks_exact(F).filter(|v| v[3] < 0.0 && !(0.0099..0.085).contains(&v[9]) && size(v) < 0.99) {
                let near = (0..14 * 14).any(|n| {
                    let (x, z) = (math::floor(v[0]) + n % 14 - 7, math::floor(v[2]) + n / 14 - 7);
                    (0..14).any(|d| world::World::get_block(&w, x, math::floor(v[1]) + 1 - d, z) == block::WOOD_LOG || block::is_leaves(w.get_block(x, math::floor(v[1]) + 1 - d, z)))
                });
                assert!(near, "land {land}: {v:?}");
            }
        }
    }
}


/// The middle of a face between two slopes is no darker than its corners.
#[test]
fn bent_land_makes_no_shade_of_its_own() {
    let (mut bad, mut all, mut worst, mut mixed) = (0, 0, 1.0f32, 0);
    for land in [3, 4, 7, 8] {
        let mut w = world::World::with_land(42, land);
        let (x, z) = (w.start.0 >> 4, w.start.1 >> 4);
        w.ensure_chunks_around(w.start.0, w.start.1, 6);
        for (i, k) in (-4..=4).flat_map(|i| (-4..=4).map(move |k| (x + i, z + k))) {
            let shade = sunny::shade(&w, i, k);
            let mesh = mesh::chunk_mesh(&w, i, k, false);
            for v in mesh.vertices.chunks_exact(F).filter(|v| v[3] < 0.0 && (0.0099..0.085).contains(&v[9]) && v[0].fract() != 0.0 && v[2].fract() != 0.0) {
                let (cx, cz) = (math::floor(v[0]) - i * 16, math::floor(v[2]) - k * 16);
                if !(0..16).contains(&cx) || !(0..16).contains(&cz) {
                    continue;
                }
                let c = (cz * 17 + cx) as usize;
                let most = [0, 1, 17, 18].map(|d| shade[c + d]).into_iter().fold(0.0, f32::max);
                let s = size(v);
                let kind = if s > 6.0 { 8.0 } else if s > 3.0 { 4.0 } else { 1.0 };
                let less = (5.0 - s / kind * 5.0).clamp(0.0, 1.0);
                all += 1;
                if less > most + 0.1 { bad += 1; worst = worst.min(s / kind); }
                if s > 4.01 && s * s < 30.0 { mixed += 1; }
            }
        }
    }
    println!("middle points {all}, too much shade {bad}, shortest {worst}, z side taken for x {mixed}");
    assert_eq!(bad + mixed, 0);
}

/// Whatever changes the shade of a neighbour has it built again.
#[test]
fn neighbours_in_new_shade_are_built_again() {
    let chunks = [[0, -1], [0, 1], [-1, 0], [1, 0], [-1, -1], [1, 1]];
    for (z, x) in (0..16).flat_map(|z| [0, 5, 15].map(|x| (z, x))) {
        let mut w = meadow(&[]);
        for (y, id) in [(1, block::COBBLESTONE), (2, block::COBBLESTONE), (3, block::LEAVES), (8, block::LEAVES), (8, block::AIR), (2, block::AIR), (3, block::AIR), (1, block::AIR)] {
            let old = chunks.map(|[x, z]| sunny::shade(&w, x, z));
            w.chunks.values_mut().for_each(|c| c.dirty = false);
            // Workers lay their blocks another way.
            if z % 2 == 0 {
                w.set_block(x, Y + y, z, id);
            } else {
                w.modifications.clear();
                w.lay(&[([x, Y + y, z], id)]);
            }
            for ([cx, cz], old) in chunks.into_iter().zip(old) {
                assert!(sunny::shade(&w, cx, cz) == old || w.chunks.get(&(cx, cz)).unwrap().dirty, "{x} {y} {z}: {cx} {cz}");
            }
        }
    }
}

/// The end of a bough behind another trunk is a twig, what somebody planted
/// there stays a hedge.
#[test]
fn needles_without_a_tree_are_twigs_unless_planted() {
    let at = [8, Y + 4, 8];
    let mut wild = meadow(&[]);
    wild.chunks.get_mut(&(0, 0)).unwrap().set(8, Y as usize + 4, 8, block::NEEDLES);
    let sprays = |w: &world::World, bare| {
        let mesh = mesh::chunk_mesh(w, 0, 0, bare);
        (mesh.ranges.all(mesh::Kind::Sprays).1, mesh.vertices.chunks_exact(F).filter(|v| v[1] > Y as f32 + 3.2 && v[9] > 0.1).count())
    };
    let (cards, all) = sprays(&wild, false);
    assert!(cards > 0 && all > 36, "{cards} {all}");
    // Without a card for 3D it is folded leaves.
    let (cards, all) = sprays(&wild, true);
    assert!(cards == 0 && all > 0, "{cards} {all}");
    assert_eq!(sprays(&meadow(&[(at, block::NEEDLES)]), false), (0, 36));
}

/// Area that shows a tile from above, in a chunk drawn without a card.
fn shown(w: &world::World, tile: block::Id) -> (f32, Vec<[[f32; 3]; 3]>) {
    let m = mesh::chunk_mesh(w, 0, 0, true);
    let (u0, v0, u1, v1) = textures::block_uv(tile);
    let corners: Vec<&[f32]> = m.vertices.chunks_exact(F).collect();
    let faces: Vec<[[f32; 3]; 3]> = corners.chunks_exact(3).filter(|t| {
        let [u, v] = [3, 4].map(|k| t.iter().map(|c| c[k]).sum::<f32>() / 3.0);
        t.iter().all(|c| (c[1] - (Y + 1) as f32).abs() < 0.01 && c[7] > 0.9) && u < 0.0 && (u0..u1).contains(&-u) && (v0..v1).contains(&v)
    }).map(|t| [0, 1, 2].map(|i| [t[i][0], t[i][1], t[i][2]])).collect();
    let area = |t: &[[f32; 3]; 3]| ((t[1][0] - t[0][0]) * (t[2][2] - t[0][2]) - (t[1][2] - t[0][2]) * (t[2][0] - t[0][0])).abs() * 0.5;
    (faces.iter().map(area).sum(), faces)
}

/// Without a card gravel and grass meet in lines across the cells, not along
/// their edges, and together they still cover all of the land.
#[test]
fn materials_meet_in_smooth_lines_without_a_card() {
    let mut w = meadow(&[]);
    for (cx, cz) in (-1..=1).flat_map(|x| (-1..=1).map(move |z| (x, z))) {
        let chunk = w.chunks.get_mut(&(cx, cz)).unwrap();
        for (x, z) in (0..16).flat_map(|x| (0..16).map(move |z| (x, z))) {
            if cx * 16 + x < cz * 16 + z {
                chunk.set(x as usize, Y as usize, z as usize, block::GRAVEL);
            }
        }
        chunk.survey();
    }
    let (gravel, grass) = (shown(&w, textures::face_block_id(block::GRAVEL, textures::Face::Top)), shown(&w, textures::face_block_id(block::GRASS, textures::Face::Top)));
    // Level cells away from the border are drawn as blocks.
    let cells: std::collections::BTreeSet<[i32; 2]> = gravel.1.iter().chain(&grass.1).map(|t| [0, 2].map(|k| ((t[0][k] + t[1][k] + t[2][k]) / 3.0).floor() as i32)).collect();
    assert!(cells.len() > 30 && (gravel.0 + grass.0 - cells.len() as f32).abs() < 0.01, "{} {} of {}", gravel.0, grass.0, cells.len());
    // The border is one straight line, here half a cell beside the diagonal.
    let off = |f: &Vec<[[f32; 3]; 3]>| f.iter().flatten().map(|p| p[0] - p[2]).collect::<Vec<_>>();
    let (a, b) = (off(&gravel.1).into_iter().fold(f32::MIN, f32::max), off(&grass.1).into_iter().fold(f32::MAX, f32::min));
    assert!((a - b).abs() < 0.01, "{a} {b}");
    // A single block among others can still be seen.
    let mut w = meadow(&[]);
    let chunk = w.chunks.get_mut(&(0, 0)).unwrap();
    chunk.set(8, Y as usize, 8, block::GRAVEL);
    chunk.survey();
    let one = shown(&w, textures::face_block_id(block::GRAVEL, textures::Face::Top)).0;
    assert!((0.2..0.9).contains(&one), "{one}");
}

#[test]
fn snow_slides_off_trees_and_nothing_else() {
    let w = meadow(&oak());
    // The top of the crown carries it, its lowest leaves drip.
    assert_eq!(w.laden(7, 7), Some(Y + 7));
    assert_eq!(w.drips(7, 7), Some(Y + 5));
    // Nothing on the meadow beside it.
    assert_eq!((w.laden(2, 2), w.drips(2, 2)), (None, None));
    // The whole crown feels a blow at the trunk.
    let crown = w.shaken([8, Y + 2, 8]);
    assert_eq!(crown.len(), 25, "{crown:?}");
    // A roof over the tree keeps the snow away, and a beam is no tree.
    let roof = (0..16 * 16).map(|i| ([i % 16, Y + 12, i / 16], block::WOOD_PLANKS));
    let covered = meadow(&oak().into_iter().chain(roof).collect::<Vec<_>>());
    assert!(covered.laden(7, 7).is_none() && covered.shaken([8, Y + 2, 8]).is_empty());
    let beams = meadow(&(1..=5).map(|k| ([8, Y + k, 8], block::WOOD_LOG)).collect::<Vec<_>>());
    assert!(beams.shaken([8, Y + 2, 8]).is_empty() && w.shaken([7, Y + 2, 7]).is_empty());
}

#[test]
fn falling_snow_leaves_powder_in_the_air() {
    let w = meadow(&oak());
    // Most of it starts between the leaves.
    let mut spray = spray::Spray::new(5);
    spray.slide([7.5, (Y + 7) as f32 + 0.6, 7.5], 0, 20);
    (0..18).for_each(|_| spray.step(&w, 1.0 / 60.0));
    assert!(spray.dust() >= 16, "{} of 20 after 0.3 s", spray.dust());
    // A lump that falls on the open ground bursts, is heard once and is gone.
    let mut spray = spray::Spray::new(5);
    spray.slide([2.5, (Y + 4) as f32, 2.5], 5, 0);
    let (mut heard, mut most) = (0, 0);
    for _ in 0..120 {
        spray.step(&w, 1.0 / 60.0);
        heard += spray.thumps.len();
        most = most.max(spray.dust());
    }
    assert!(heard == 1 && most >= 4, "heard {heard}, {most} of dust");
    (0..300).for_each(|_| spray.step(&w, 1.0 / 60.0));
    assert!(spray.discs().is_empty());
}
