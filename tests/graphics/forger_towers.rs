//! Geometry budgets for a complete street grid, including the ground and all
//! render passes. A 24 by 24 tower stands on each 32 by 32 plot.
use crate::{
    block,
    mesh::{self, distant, FLOATS_PER_VERTEX as N},
    world,
};
use std::time::Instant;

fn district(rooms: bool) -> world::World {
    let mut scene = world::World::new(0);
    for (cx, cz) in (-1..9).flat_map(|x| (-1..9).map(move |z| (x, z))) {
        let mut chunk = world::Chunk::new();
        for (x, z) in (0..16).flat_map(|x| (0..16).map(move |z| (x, z))) {
            for y in 60..70 {
                chunk.set(x, y, z, block::STONE);
            }
            let (gx, gz) = (
                (cx * 16 + x as i32).rem_euclid(32),
                (cz * 16 + z as i32).rem_euclid(32),
            );
            if !(4..28).contains(&gx) || !(4..28).contains(&gz) {
                continue;
            }
            let wall = gx == 4 || gx == 27 || gz == 4 || gz == 27;
            for y in 70..190 {
                let id = if (y - 70) % 5 == 0 || wall && (gx + gz) % 4 == 0 {
                    block::CONCRETE
                } else if wall {
                    block::GLASS
                } else if rooms && (gx % 8 == 3 || gz % 8 == 3) && gx % 8 != 6 && gz % 8 != 6 {
                    block::WOOD_PLANKS
                } else {
                    continue;
                };
                chunk.set(x, y, z, id);
            }
        }
        chunk.survey();
        scene.chunks.insert((cx, cz), chunk);
    }
    scene
}

fn budget(rooms: bool) {
    let scene = district(rooms);
    let start = Instant::now();
    let near: usize = (0..2)
        .flat_map(|x| (0..2).map(move |z| (x, z)))
        .map(|(x, z)| {
            let vertices = mesh::build_chunk_mesh(&scene, x, z).vertices;
            assert!(
                vertices.chunks_exact(N).any(|v| v[1] >= 189.9),
                "lost the upper storeys"
            );
            vertices.len() / (N * 3)
        })
        .sum();
    let near_time = start.elapsed();
    let start = Instant::now();
    let region = distant::region(&scene, [0, 0], false);
    let far_time = start.elapsed() / 16;
    let far = region.vertices.len() / (N * 3);
    println!("120 high, rooms={rooms}, triangles per plot near {near} in {near_time:?}, far {:.2} in {far_time:?}", far as f64 / 16.0);
    let mut tops = [false; 16];
    for v in region.vertices.chunks_exact(N).filter(|v| v[1] >= 189.9) {
        tops[v[0] as usize / 32 + 4 * (v[2] as usize / 32)] = true;
    }
    assert!(tops.iter().all(|&top| top), "incomplete skyline {tops:?}");
    assert!(
        near < 10_000 && far <= 16 * 1024,
        "near {near}, far {far} across 16 plots"
    );
}

#[test]
fn shell() {
    budget(false);
}

#[test]
fn furnished() {
    budget(true);
}

/// Probe off the diagonal, including when a single triangle spans many windows.
fn covered(vertices: &[f32], axis: usize, plane: f32, along: f32) -> bool {
    at_height(vertices, axis, plane, along, 122.38)
}

fn at_height(vertices: &[f32], axis: usize, plane: f32, along: f32, y: f32) -> bool {
    vertices.chunks_exact(3 * N).any(|t| {
        if t.chunks_exact(N).any(|v| (v[axis] - plane).abs() > 0.01) {
            return false;
        }
        let sides = [0, 1, 2].map(|i| {
            let (a, b) = (i * N, (i + 1) % 3 * N);
            let u = 2 - axis;
            (t[b + u] - t[a + u]) * (y - t[a + 1]) - (t[b + 1] - t[a + 1]) * (along - t[a + u])
        });
        sides.iter().all(|&d| d > 0.0) || sides.iter().all(|&d| d < 0.0)
    })
}

#[test]
fn removing_one_pane_keeps_the_next() {
    let mut scene = district(false);
    for id in [block::AIR, block::GLASS] {
        scene.set_block(6, 122, 4, id);
        for rooms in [false, true] {
            let mesh = mesh::viewed(&scene, 0, 0, rooms);
            assert_eq!(covered(&mesh.vertices, 2, 4.0, 6.53), id == block::GLASS);
            assert!(covered(&mesh.vertices, 2, 4.0, 7.53));
        }
    }
}

#[test]
fn a_room_keeps_its_interior_and_a_new_doorway() {
    let mut scene = district(true);
    // A partition facing north, behind the middle of a window.
    let room = mesh::viewed(&scene, 0, 0, true);
    assert_eq!(room.rooms, Some(true));
    assert!(covered(&room.vertices, 2, 11.0, 9.53));
    let street = mesh::viewed(&scene, 0, 0, false);
    assert_eq!(street.rooms, Some(false));
    assert!(!covered(&street.vertices, 2, 11.0, 9.53));
    for y in 121..=122 {
        scene.set_block(9, y, 11, block::AIR);
    }
    let edited = mesh::viewed(&scene, 0, 0, true);
    assert!(!covered(&edited.vertices, 2, 11.0, 9.53));
    assert!(covered(&edited.vertices, 2, 11.0, 8.53));
}

#[test]
fn four_outer_faces_and_no_walls_at_chunk_seams() {
    let scene = district(false);
    for (x, z) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
        let mesh = mesh::viewed(&scene, x, z, false);
        assert!(mesh.vertices.iter().all(|v| v.is_finite()));
        assert_eq!(mesh.vertices.len() % (3 * N), 0);
        for (axis, side, across) in [(0, x, z), (2, z, x)] {
            let along = if across == 0 { 6.53 } else { 22.53 };
            assert!(covered(
                &mesh.vertices,
                axis,
                if side == 0 { 4.0 } else { 28.0 },
                along
            ));
            assert!(!covered(&mesh.vertices, axis, 16.0, along));
        }
        for t in mesh.vertices.chunks_exact(3 * N).filter(|t| t[1] > 71.0) {
            let edge = |i: usize, k: usize| t[i * N + k] - t[k];
            let winding: f32 = (0..3)
                .map(|k| {
                    let (u, v) = ((k + 1) % 3, (k + 2) % 3);
                    (edge(1, u) * edge(2, v) - edge(1, v) * edge(2, u)) * t[6 + k]
                })
                .sum();
            assert!(winding > 0.0, "degenerate or reversed face {t:?}");
        }
    }
}

#[test]
fn a_window_tracks_its_lamp_from_the_street_and_afar() {
    let mut scene = district(false);
    for id in [block::LAMP_ON, block::LAMP] {
        scene.set_block(6, 122, 5, id);
        // The distant pass stores both horizons in multiples of eight above the light.
        let lit = |vertices: &[f32]| {
            vertices.chunks_exact(3 * N).any(|t| {
                t.chunks_exact(N)
                    .all(|v| v[5] % 8.0 == 2.5 && v[8] < 0.0 && (4.0..4.5).contains(&v[2]))
                    && covered(t, 2, t[2], 6.53)
            })
        };
        let street = mesh::viewed(&scene, 0, 0, false);
        let (first, count) = street.ranges.all(mesh::Kind::Terrain);
        assert_eq!(
            lit(&street.vertices[first as usize * N..(first + count) as usize * N]),
            id == block::LAMP_ON
        );
        let far = distant::region(&scene, [0, 0], false);
        assert_eq!(lit(&far.vertices), id == block::LAMP_ON);
    }
}

#[test]
fn an_open_storey_still_has_a_ceiling() {
    let mut scene = district(false);
    scene.set_block(6, 122, 4, block::AIR);
    let mesh = mesh::viewed(&scene, 0, 0, false);
    assert!(mesh
        .vertices
        .chunks_exact(3 * N)
        .any(|t| t.chunks_exact(N).all(|v| v[1] == 125.0 && v[7] < -0.9)
            && t.chunks_exact(N).any(|v| v[0] == 4.0 && v[2] == 4.0)));
}

#[test]
fn a_terrace_continuing_the_floor_does_not_hide_the_wall() {
    let mut scene = district(false);
    for z in 4..16 {
        for y in 121..125 {
            scene.set_block(15, y, z, block::GLASS);
            scene.set_block(16, y, z, block::AIR);
        }
    }
    let mesh = mesh::viewed(&scene, 0, 0, false);
    assert!(covered(&mesh.vertices, 0, 16., 6.53));
    for y in 121..125 {
        scene.set_block(15, y, 8, block::CONCRETE);
    }
    let framed = mesh::viewed(&scene, 0, 0, false);
    assert!(covered(&framed.vertices, 0, 16., 6.53));
}

#[test]
fn a_solid_pier_does_not_light_the_whole_floor() {
    let mut scene = district(false);
    scene.set_block(8, 122, 5, block::LAMP_ON);
    let far = distant::region(&scene, [0, 0], false);
    assert!(!far
        .vertices
        .chunks_exact(N)
        .any(|v| v[8] < 0.0 && (4.0..4.5).contains(&v[2]) && v[5] % 8.0 == 2.5));
}

#[test]
fn inhabited_high_rise() {
    let house = crate::land::building::House {
        half: [11, 10],
        storeys: 30,
        wall: block::BRICK,
        glass: block::GLASS,
        step: [18, 3],
        bay: 4,
    };
    let mut scene = world::World::new(0);
    for cx in -1..9 {
        for cz in -1..9 {
            let mut chunk = world::Chunk::new();
            for x in 0..16 {
                for z in 0..16 {
                    let u = (cx * 16 + x as i32).rem_euclid(32) - 16;
                    let v = (cz * 16 + z as i32).rem_euclid(32) - 16;
                    chunk.set(x, 69, z, block::STONE);
                    if !house.covers(u, v) {
                        continue;
                    }
                    for h in 0..=house.top() + 4 {
                        if let Some(id) = house.cell([u, h, v], 164) {
                            chunk.set(x, 70 + h as usize, z, id);
                        }
                    }
                }
            }
            chunk.survey();
            scene.chunks.insert((cx, cz), chunk);
        }
    }
    let count = |inside: bool| {
        (0..2)
            .flat_map(|x| (0..2).map(move |z| (x, z)))
            .map(|(x, z)| mesh::viewed(&scene, x, z, inside).vertices.len() / (3 * N))
            .sum::<usize>()
    };
    let inside = count(true);
    let street = count(false);
    let region = distant::region(&scene, [0, 0], false);
    let stored = region.vertices.len() / (3 * N * 16);
    let mut drawn = 0;
    for kind in [mesh::Kind::Terrain, mesh::Kind::Glass, mesh::Kind::Water] {
        region
            .index
            .runs(&[Some(2); 64], Some(2), kind, |_, count| {
                drawn += count as usize
            });
    }
    let far = drawn / (3 * 16);
    println!("30 floors with stairs and lifts: inside {inside}, street {street}, far {far}, all levels {stored}");
    assert!(inside > street && street < 10000 && far <= 1024);
}

#[test]
fn holes_in_outer_slabs_stay_open() {
    let mut scene = district(false);
    scene.set_block(6, 120, 4, block::AIR);
    for inside in [false, true] {
        let v = mesh::viewed(&scene, 0, 0, inside).vertices;
        assert!(!at_height(&v, 2, 4.0, 6.53, 120.38));
        assert!(at_height(&v, 2, 4.0, 7.53, 120.38));
    }
}
