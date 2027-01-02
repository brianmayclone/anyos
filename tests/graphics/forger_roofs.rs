//! Sloping roofs: closed, on the right height, and only where there is a ridge.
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
#[path = "../../apps/forger/src/render/detail.rs"]
mod detail;
#[path = "../../apps/forger/src/render/glow.rs"]
mod glow;
#[path = "../../apps/forger/src/render/surface.rs"]
mod surface;
#[path = "../../apps/forger/src/render/past.rs"]
mod past;
mod motion {
    pub use crate::past::Whose;
}
#[path = "../../apps/forger/src/render/damp.rs"]
mod damp;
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

/// A meadow with something built on it.
fn meadow(build: impl Fn(&mut world::World)) -> world::World {
    let mut scene = world::World::new(0);
    for (cx, cz) in (-1..=1).flat_map(|i| (-1..=1).map(move |k| (i, k))) {
        let mut chunk = world::Chunk::new();
        chunk.ground = Some([20; 256]);
        (0..256).for_each(|i| (18..=20).for_each(|y| chunk.set(i % 16, y, i / 16, block::GRASS)));
        chunk.survey();
        scene.chunks.insert((cx, cz), chunk);
    }
    build(&mut scene);
    scene
}

/// Put a block down as a player does.
fn put(scene: &mut world::World, x: i32, y: i32, z: i32, id: block::Id) {
    scene.chunks.get_mut(&(x >> 4, z >> 4)).unwrap().set((x & 15) as usize, y as usize, (z & 15) as usize, id);
    scene.modifications.insert((x, y, z), id);
}

/// A gable roof over x from 2 to 12, whose ridge runs along z.
fn gable(scene: &mut world::World) {
    for (x, z) in (2i32..=12).flat_map(|x| (3..=12).map(move |z| (x, z))) {
        let y = 25 + 5 - (x - 7).abs();
        put(scene, x, y, z, block::BRICK);
        put(scene, x, y - 1, z, block::BRICK);
    }
}

type Corner = [f32; 3];

fn triangles(scene: &world::World) -> Vec<[Corner; 3]> {
    let out = mesh::build_chunk_mesh(scene, 0, 0);
    let solid = &out.vertices[..out.solid_vertex_count as usize * mesh::FLOATS_PER_VERTEX];
    solid.chunks_exact(mesh::FLOATS_PER_VERTEX * 3).map(|f| [0, 1, 2].map(|i| core::array::from_fn(|k| f[i * mesh::FLOATS_PER_VERTEX + k]))).collect()
}

/// The highest surface seen from above at a place.
fn above(all: &[[Corner; 3]], x: f32, z: f32) -> f32 {
    let mut best = f32::MIN;
    for [a, b, c] in all {
        let side = |p: &Corner, q: &Corner| (q[0] - p[0]) * (z - p[2]) - (q[2] - p[2]) * (x - p[0]);
        let (u, v, w) = (side(b, c), side(c, a), side(a, b));
        let area = u + v + w;
        // Only those that look up, as the card draws them.
        if area < -1e-5 && u <= 0.0 && v <= 0.0 && w <= 0.0 {
            best = best.max((u * a[1] + v * b[1] + w * c[1]) / area);
        }
    }
    best
}

#[test]
fn a_gable_roof_is_a_closed_slope_of_shingles() {
    let scene = meadow(gable);
    let all = triangles(&scene);
    for i in 0..110 * 100 {
        let (x, z) = (2.05 + (i % 110) as f32 * 0.099, 3.05 + (i / 110) as f32 * 0.099);
        let slope = 31.0 - (x - 7.5).abs();
        let high = above(&all, x, z);
        assert!((slope - 0.03..slope + 0.2).contains(&high), "{x} {z}: {high}, not {slope}");
    }
}

/// The shader of the land knows gravel and basalt by the number of their tile.
#[test]
fn the_shader_of_the_land_knows_its_tiles() {
    let text = include_str!("../../apps/forger/src/render/gpu_shaders.rs");
    for (id, name) in [(block::STONE, "own"), (block::GRAVEL, "own"), (block::GRAVEL, "other"), (block::BASALT, "own"), (block::BASALT, "other")] {
        assert!(text.contains(&format!("abs({name} - {}.0) < 0.5", textures::slot(id))), "{id}");
    }
}

/// Gravel on the basalt of a volcano is cinders and partly black, on both sides
/// of its border alike. Other gravel stays as it is.
#[test]
fn cinders_are_partly_black() {
    let slot = |id| textures::slot(id) as i32;
    for (below, black) in [(block::BASALT, true), (block::STONE, false)] {
        let scene = meadow(|w| {
            for (x, z) in (0..16).flat_map(|x| (0..16).map(move |z| (x, z))) {
                // As the land has it, nobody put it there.
                let chunk = w.chunks.get_mut(&(0, 0)).unwrap();
                chunk.set(x, 19, z, below);
                chunk.set(x, 20, z, if x < 8 { block::GRAVEL } else { below });
            }
        });
        let mut shares: std::collections::BTreeMap<(i32, i32), Vec<(bool, f32)>> = Default::default();
        let mut inner = 0;
        let out = mesh::build_chunk_mesh(&scene, 0, 0);
        let all: Vec<&[f32]> = out.vertices.chunks_exact(mesh::FLOATS_PER_VERTEX).collect();
        for t in all.chunks_exact(3).filter(|t| t.iter().all(|v| v[1] == 21.0 && v[7] > 0.9 && (1.0..=15.0).contains(&v[0]) && (1.0..=15.0).contains(&v[2]))) {
            let gravel = t.iter().map(|v| v[0]).sum::<f32>() < 24.0;
            for v in t {
                let code = (v[9] - 0.01) * 1428.5714;
                let other = (code + 0.02).floor();
                let share = (code - other) / 0.9;
                if v[0] < 7.0 && black {
                    assert!(other as i32 == slot(block::BASALT) && (share - 0.55).abs() < 0.02, "{other} {share}");
                    inner += 1;
                } else if v[0] < 7.0 && v[3] < 0.0 && v[9] > 0.0099 {
                    assert!(share.abs() < 0.02, "{share}");
                }
                if v[0] == 8.0 {
                    assert_eq!(other as i32, slot(if gravel { below } else { block::GRAVEL }));
                    shares.entry((v[0] as i32, v[2] as i32)).or_default().push((gravel, share));
                }
            }
        }
        assert_eq!(inner > 0, black);
        assert!(shares.len() > 10);
        for (at, all) in shares {
            let of = |side| all.iter().find(|(g, _)| *g == side).unwrap().1;
            assert!((of(true) + of(false) - 1.0).abs() < 0.03, "{at:?}: {all:?}");
            assert!((of(true) - if black { 0.775 } else { 0.5 }).abs() < 0.02, "{at:?}: {all:?}");
        }
    }
}

/// Without a card for 3D nothing blends two tiles: cinders are basalt then, and
/// the rock around them is darker, without a step.
#[test]
fn cinders_are_light_basalt_without_a_card() {
    let scene = meadow(|w| {
        let chunk = w.chunks.get_mut(&(0, 0)).unwrap();
        for (x, z) in (0..16).flat_map(|x| (0..16).map(move |z| (x, z))) {
            chunk.set(x, 19, z, block::BASALT);
            chunk.set(x, 20, z, if (5..10).contains(&x) { block::GRAVEL } else { block::BASALT });
        }
    });
    let gravel = textures::block_uv(block::GRAVEL);
    for bare in [false, true] {
        let out = mesh::chunk_mesh(&scene, 0, 0, bare);
        let mut pale = 0;
        for v in out.vertices.chunks_exact(mesh::FLOATS_PER_VERTEX).filter(|v| v[1] == 21.0 && v[7] > 0.9 && (1.0..=15.0).contains(&v[0]) && (1.0..=15.0).contains(&v[2])) {
            pale += (v[3] < 0.0 && (gravel.0..=gravel.2).contains(&-v[3]) && (gravel.1..=gravel.3).contains(&v[4])) as u32;
            let light = match v[0] as i32 {
                5 | 10 if bare => 0.8,
                1..=4 | 11..=15 if bare => 0.6,
                _ => 1.0,
            };
            assert!((v[5] % 8.0 - light).abs() < 1e-4, "{bare} {v:?}");
        }
        assert_eq!(pale == 0, bare, "{pale}");
    }
}

/// A step of basalt in a lane between low walls, where no corners are shared, keeps
/// its sides without a card for 3D too.
#[test]
fn a_step_of_basalt_between_walls_has_no_hole() {
    for down in 1..=3 {
        let scene = meadow(|w| {
            for (x, z) in (0..16).flat_map(|x| (0..16).map(move |z| (x, z))) {
                let chunk = w.chunks.get_mut(&(0, 0)).unwrap();
                for y in 14..=20 {
                    chunk.set(x, y, z, if y <= 20 - if z < 8 { 0 } else { down } { block::BASALT } else { block::AIR });
                }
                if x != 7 {
                    (14..=20).for_each(|y| put(w, x as i32, y, z as i32, block::BRICK));
                }
            }
            w.chunks.get_mut(&(0, 0)).unwrap().survey();
        });
        let sides = |bare| {
            let out = mesh::chunk_mesh(&scene, 0, 0, bare);
            let mut area = 0.0;
            for t in out.vertices[..out.solid_vertex_count as usize * mesh::FLOATS_PER_VERTEX].chunks_exact(3 * mesh::FLOATS_PER_VERTEX) {
                let [a, b, c] = [0, 1, 2].map(|k| [0, 1, 2].map(|i| t[k * mesh::FLOATS_PER_VERTEX + i]));
                if [a, b, c].iter().all(|p| (p[2] - 8.0).abs() < 1e-4 && (7.0..=8.0).contains(&p[0])) {
                    area += math::length(math::cross(math::sub(b, a), math::sub(c, a))) * 0.5;
                }
            }
            area
        };
        assert!(sides(false) > down as f32 - 0.01, "{down}: {}", sides(false));
        assert!((sides(true) - sides(false)).abs() < 0.01, "{down}: {} {}", sides(true), sides(false));
    }
}

/// Cinders run into other gravel, with grass beside both. Wherever two columns
/// share an edge they have the same share of basalt or of grass at its ends.
#[test]
fn cinders_run_into_gravel_without_a_seam() {
    let scene = meadow(|w| {
        let chunk = w.chunks.get_mut(&(0, 0)).unwrap();
        for (x, z) in (2..14).flat_map(|x| (4..16).map(move |z| (x, z))) {
            chunk.set(x, 19, z, if x < 8 { block::STONE } else { block::BASALT });
            chunk.set(x, 20, z, block::GRAVEL);
        }
    });
    let out = mesh::build_chunk_mesh(&scene, 0, 0);
    let all: Vec<&[f32]> = out.vertices.chunks_exact(mesh::FLOATS_PER_VERTEX).collect();
    // Both ends of every edge at x = 8, seen from the left and from the right.
    let mut edges: std::collections::BTreeMap<i32, [Option<[f32; 2]>; 2]> = Default::default();
    for t in all.chunks_exact(3).filter(|t| t.iter().all(|v| v[1] == 21.0 && v[7] > 0.9)) {
        let mut on: Vec<_> = t.iter().filter(|v| v[0] == 8.0).collect();
        if on.len() == 2 {
            on.sort_by(|a, b| a[2].total_cmp(&b[2]));
            let right = t.iter().any(|v| v[0] > 8.0);
            edges.entry(on[0][2] as i32).or_default()[right as usize] = Some([on[0][9], on[1][9]]);
        }
    }
    let mark = |id, share: f32| 0.01 + (textures::slot(id) as f32 + share * 0.9) / 1428.5714;
    for z in 4..15 {
        let [Some(left), Some(right)] = edges[&z] else { panic!("no edge at {z}") };
        assert!((0..2).all(|k| (left[k] - right[k]).abs() < 2e-5), "{z}: {left:?} {right:?}");
        if z > 4 {
            assert!(left.iter().all(|m| (m - mark(block::BASALT, 0.275)).abs() < 2e-5), "{z}: {left:?}");
        }
    }
}

/// The wall goes on up to the shingles, without a step of roof blocks in it,
/// and is seen from outside. Under a roof that stands out it ends below it.
#[test]
fn a_gable_is_made_of_its_wall() {
    let (u0, v0, u1, v1) = textures::block_uv(textures::face_block_id(block::STONE, textures::Face::North));
    for (turned, out) in [(false, false), (false, true), (true, false), (true, true)] {
        // The ridge runs along z, or along x.
        let scene = meadow(|w| {
            let mut put = |s: i32, y: i32, r: i32, id| if turned { put(w, r, y, s, id) } else { put(w, s, y, r, id) };
            for (s, r) in (2i32..=12).flat_map(|s| (3..=12).map(move |r| (s, r))) {
                let y = 25 + 5 - (s - 7).abs();
                put(s, y, r, block::BRICK);
                if !out || (4..=11).contains(&r) {
                    put(s, y - 1, r, block::BRICK);
                }
                if r == 3 + out as i32 || r == 12 - out as i32 {
                    (21..y - 1).for_each(|y| put(s, y, r, block::STONE));
                }
            }
        });
        let mesh = mesh::build_chunk_mesh(&scene, 0, 0);
        let solid = &mesh.vertices[..mesh.solid_vertex_count as usize * mesh::FLOATS_PER_VERTEX];
        let (along, across) = if turned { (0, 2) } else { (2, 0) };
        for (plane, side) in [(3.0 + out as i32 as f32, -1.0), (13.0 - out as i32 as f32, 1.0)] {
            let mut area = 0.0;
            for f in solid.chunks_exact(mesh::FLOATS_PER_VERTEX * 3) {
                let [a, b, c] = [0, 1, 2].map(|i| &f[i * mesh::FLOATS_PER_VERTEX..][..8]);
                if [a, b, c].iter().any(|p| (p[along] - plane).abs() > 0.001 || p[1] < 21.0) {
                    continue;
                }
                let size = ((b[across] - a[across]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[across] - a[across])) * 0.5;
                // The card draws what turns this way.
                let size = if turned { -size } else { size } * side;
                assert!(size >= 0.0, "{turned} {out} {side}: {a:?} {b:?} {c:?}");
                area += size;
                let (u, v) = ((a[3] + b[3] + c[3]).abs() / 3.0, (a[4] + b[4] + c[4]) / 3.0);
                assert!((u0.min(u1)..=u0.max(u1)).contains(&u) && (v0.min(v1)..=v0.max(v1)).contains(&v), "{a:?} {b:?} {c:?}");
            }
            // 11 wide, 4.5 high at the eaves and 10 at the ridge.
            let whole = 11.0 * (4.5 + 10.0) * 0.5 - if out { 11.0 * 0.42 } else { 0.0 };
            assert!((area - whole).abs() < 0.001, "{turned} {out} {side}: {area}, not {whole}");
        }
    }
}

#[test]
fn snow_lies_on_the_slope() {
    let mut scene = meadow(gable);
    scene.cover.level = 4;
    let all = triangles(&scene);
    for i in 0..40 * 30 {
        let (x, z) = (4.03 + (i % 40) as f32 * 0.17, 5.03 + (i / 40) as f32 * 0.19);
        let slope = 31.0 - (x - 7.5).abs();
        let high = above(&all, x, z) - slope;
        assert!((0.05..1.1).contains(&high), "{x} {z}: {high}");
    }
}

#[test]
fn stairs_and_flat_roofs_stay_as_they_are_built() {
    // Stairs up to a floor.
    let stairs = meadow(|w| (2..=12).for_each(|x| (3..=12).for_each(|z| put(w, x, 23 + (x - 2).min(5), z, block::BRICK))));
    let flat = meadow(|w| (2..=12).for_each(|x| (3..=12).for_each(|z| put(w, x, 25, z, block::WOOD_PLANKS))));
    for scene in [stairs, flat] {
        assert!(mesh::shingles::find(&scene, 0, 0).is_empty());
    }
}

#[test]
fn a_roof_costs_little() {
    let (bare, roof) = (triangles(&meadow(|_| ())).len(), triangles(&meadow(gable)).len());
    println!("{} triangles for 110 columns", roof - bare);
    assert!(roof - bare < 110 * 100);
}

/// Rain falls on a head in the open and below leaves, not below a roof.
#[test]
fn a_roof_keeps_figures_dry() {
    let mut world = world::World::new(0);
    world.ensure_chunks_around(0, 0, 1);
    let y = 110;
    for id in [block::AIR, block::LEAVES, block::GLASS, block::STONE] {
        world.set_block(5, y + 6, 5, id);
        assert_eq!(damp::open(&world, [5.5, y as f32, 5.5], 1.8), id == block::AIR || id == block::LEAVES, "{id}");
    }
    assert!(!damp::soaked(&world, [5.5, y as f32, 5.5], 1.8));
    world.set_block(5, y, 5, block::WATER);
    assert!(damp::soaked(&world, [5.5, y as f32, 5.5], 1.8));
}
