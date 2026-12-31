//! The slopes of grown ground: heights without gaps, and feet on them.
#![allow(dead_code)]
extern crate alloc;
#[path = "../../libs/libforger/src/block.rs"]
mod block;
#[path = "../../libs/libforger/src/land.rs"]
mod land;
#[path = "../../libs/libforger/src/life.rs"]
mod life;
#[path = "../../libs/libforger/src/math.rs"]
mod math;
#[path = "../../libs/libforger/src/noise.rs"]
mod noise;
#[path = "../../libs/libforger/src/physics.rs"]
mod physics;
#[path = "../../libs/libforger/src/relief.rs"]
mod relief;
#[path = "../../libs/libforger/src/world.rs"]
mod world;

use life::{Life, Person, Species};
use math::*;
use relief::{Column, Slope, Tread};
use world::World;

fn wild() -> World {
    let mut w = World::with_land(42, 2);
    let (x, z) = w.start;
    w.ensure_chunks_around(x, z, 5);
    w
}

/// Cells of the loaded land, a few hundred.
fn columns(w: &World) -> Vec<[i32; 2]> {
    let (x, z) = w.start;
    (-60..60).flat_map(|i| (-60..60).map(move |k| [x + i, z + k])).collect()
}

#[test]
fn neighbours_meet_without_a_gap() {
    let w = wild();
    let mut met = 0;
    for [x, z] in columns(&w) {
        let (Some(a), Some(b)) = (Slope::of(&w, x, z), Slope::of(&w, x + 1, z)) else { continue };
        for (mine, other) in [(1, 0), (3, 2)] {
            assert_eq!(a.shared[mine], b.shared[other]);
            if a.shared[mine] {
                assert_eq!(a.corners[mine], b.corners[other], "at {x},{z}");
                met += 1;
            }
        }
    }
    assert!(met > 1000, "{met}");
}

#[test]
fn corners_follow_the_columns() {
    let open = Column::Open;
    assert_eq!(relief::corner([open(9), open(9), open(10), open(10)], || 0.0), Some(10.5));
    assert_eq!(relief::corner([open(9), open(9), Column::Held(10), open(8)], || 0.0), Some(11.0));
    assert_eq!(relief::corner([open(9), Column::Held(9), Column::Held(10), open(8)], || 0.0), None);
    assert_eq!(relief::corner([open(9), open(9), Column::Cut, open(9)], || 0.0), None);
    // The highest cliff is one wall, not a row of teeth.
    assert_eq!(relief::corner([open(9), open(89), open(9), open(9)], || 0.0), Some(30.0));
    // At a shore the land ends where the water does.
    let shore = relief::corner([open(64), Column::Wet(63), Column::Wet(61), open(65)], || 65.0).unwrap();
    assert!((shore - 65.0).abs() < 0.05);
}

#[test]
fn what_somebody_digs_or_builds_has_edges() {
    let mut w = wild();
    let [x, z] = columns(&w).into_iter().find(|&[x, z]| Slope::of(&w, x, z).is_some_and(|s| s.shared == [true; 4])).unwrap();
    let y = Slope::of(&w, x, z).unwrap().cell;
    w.set_block(x, y, z, block::AIR);
    assert!(Slope::of(&w, x, z).is_none());
    assert_eq!(Column::of(&w, x, z), Column::Cut);
    if let Some(beside) = Slope::of(&w, x + 1, z) {
        // Never lower than the block that is left in the hole.
        assert!(beside.corners[0] >= y as f32 && beside.corners[2] >= y as f32);
    }
    // Filled again, it is grown ground again. A block on top holds it.
    w.set_block(x, y, z, block::DIRT);
    assert!(Slope::of(&w, x, z).is_some());
    w.set_block(x, y + 1, z, block::BRICK);
    assert_eq!(Column::of(&w, x, z), Column::Cut);
}

/// Both sites have sand or gravel on an open cave floor under solid rock.
/// A change above the roof must not pull the surface down to that floor.
#[test]
fn digging_sand_or_cutting_a_trunk_keeps_the_cave_below_the_ground() {
    let mut w = World::with_land(42, land::karst::SINCE);
    // Beside the trunk a wild bees' nest hangs above the grass.
    for ([x, y, z], id, [fx, fy, fz], floor) in [
        ([202, 64, 297], block::SAND, [202, 63, 297], block::SANDSTONE),
        ([177, 79, 117], block::WOOD_LOG, [178, 78, 117], block::GRASS),
    ] {
        w.ensure_chunks_around(x, z, 1);
        assert_eq!(w.get_block(x, y, z), id);
        if id == block::WOOD_LOG {
            assert_eq!(block::item(w.get_block(fx, fy + 4, fz)), block::NEST);
        }
        w.set_block(x, y, z, block::AIR);
        let mut bodies = physics::bodies::Bodies::new(7);
        bodies.collapse(&mut w, &mut physics::flow::Flow::default(), &[[x, y, z]], [1.0, 0.0, 0.0]);
        let check = |w: &World| {
            assert_eq!(w.get_block(fx, fy, fz), floor);
            if id == block::WOOD_LOG {
                assert_eq!(w.get_block(fx, fy + 4, fz), block::AIR);
            }
            assert!(!w.is_poured(fx, fz), "buried heap at {fx},{fz}: {:?}", Column::of(w, fx, fz));
            assert!(Slope::of(w, fx, fz).is_none());
            assert!(relief::blocks(w, fx, fy, fz));
        };
        check(&w);
        w.chunks.clear();
        w.generate_chunk(x >> 4, z >> 4);
        check(&w);
    }
}

#[test]
fn a_heap_at_the_bottom_of_a_shaft_stays_below_its_rim() {
    let mut w = World::new(42);
    let mut chunk = world::Chunk::new();
    for x in 6..=8 {
        for z in 6..=8 {
            for y in 19..=70 {
                chunk.set(x, y, z, block::STONE);
            }
        }
    }
    chunk.survey();
    w.chunks.insert((0, 0), chunk);
    for y in (20..=70).rev() {
        w.set_block(7, y, 7, block::AIR);
    }
    w.set_block(7, 20, 7, block::GRAVEL);
    // Water and torches follow their own rules for joining corners.
    for (above, kind) in [(block::AIR, Column::Heap(20)), (block::TORCH, Column::Held(20)), (block::WATER, Column::Wet(20))] {
        w.set_block(7, 21, 7, above);
        assert_eq!(Column::of(&w, 7, 7), kind);
        assert!(Slope::of(&w, 7, 7).is_none(), "floor under {above}");
        assert!(Slope::of(&w, 8, 7).is_none(), "rim over {above}");
        assert!(relief::blocks(&w, 7, 20, 7));
        assert!(relief::blocks(&w, 8, 70, 7));
    }
}

/// A pit in a hillside has a smooth rim. Teeth stood there when each column
/// kept its own height.
#[test]
fn the_rim_of_a_pit_runs_on_without_teeth() {
    let mut w = wild();
    // A place on a slope without trees.
    let bare = |w: &World, x: i32, z: i32| (-1..9).all(|i| (-1..9).all(|k| matches!(Column::of(w, x + i, z + k), Column::Open(_))));
    let steep = |w: &World, x: i32, z: i32| (0..8).map(|i| w.natural(x + i, z - 1)).collect::<std::collections::BTreeSet<_>>().len();
    let [x, z] = columns(&w).into_iter().filter(|&[x, z]| bare(&w, x, z)).max_by_key(|&[x, z]| steep(&w, x, z)).unwrap();
    assert!(steep(&w, x, z) > 2);
    let floor = (0..8).flat_map(|i| (0..8).map(move |k| (i, k))).map(|(i, k)| w.natural(x + i, z + k)).min().unwrap() - 3;
    for (i, k) in (0..8).flat_map(|i| (0..8).map(move |k| (i, k))) {
        (floor + 1..=w.natural(x + i, z + k)).rev().for_each(|y| w.set_block(x + i, y, z + k, block::AIR));
    }
    let smooth = |w: &World| (0..7).filter(|i| {
        let own = |x: i32| w.natural(x, z - 1) as f32 + 1.0;
        let (a, b) = (Slope::of(w, x + i, z - 1), Slope::of(w, x + i + 1, z - 1));
        a.map_or(own(x + i), |s| s.corners[3]) == b.map_or(own(x + i + 1), |s| s.corners[2])
    }).count();
    assert_eq!(smooth(&w), 7);
    // A wall up to the land must not look out behind a lowered rim.
    let top = w.natural(x + 4, z - 1);
    (floor + 1..=top).for_each(|y| w.set_block(x + 4, y, z, block::BRICK));
    for i in 3..=4 {
        let Some(s) = Slope::of(&w, x + i, z - 1) else { continue };
        assert!(s.corners[if i == 3 { 3 } else { 2 }] >= (top + 1).min(s.cell + 1) as f32, "{i}");
    }
}

#[test]
fn only_the_ground_around_the_eye_hides_the_view() {
    let mut w = World::new(42);
    w.bare_chunk(0, 0);
    let eye = [7.5, 21.62, 7.5];
    w.set_block(7, 50, 7, block::STONE);
    w.chunks.get_mut(&(0, 0)).unwrap().survey();
    assert_eq!(w.natural(7, 7), 50);
    for id in [block::SAND, block::GRAVEL, block::DIRT, block::STONE, block::LIMESTONE] {
        w.set_block(7, 21, 7, id);
        assert_eq!(relief::buried(&w, eye), Some(id));
    }
    // Dig out of the rubble, still deep under the roof of the cave.
    for id in [block::AIR, block::WATER, block::LAVA, block::GLASS, block::TORCH, block::FENCE] {
        w.set_block(7, 21, 7, id);
        assert_eq!(relief::buried(&w, eye), None, "cell {id}");
    }
}

#[test]
fn a_slope_hides_the_view_only_up_to_its_actual_height() {
    let mut w = World::new(42);
    let mut chunk = world::Chunk::new();
    for x in 6..=8 {
        for z in 6..=8 {
            chunk.set(x, 20, z, block::STONE);
            if x > 7 {
                chunk.set(x, 21, z, block::STONE);
            }
        }
    }
    chunk.survey();
    w.chunks.insert((0, 0), chunk);
    // The shared edge rises half a block above the lower column.
    let eye = |y| relief::buried(&w, [7.5, y, 7.5]);
    assert_eq!(w.get_block(7, 21, 7), block::AIR);
    assert_eq!(eye(21.24), Some(block::STONE));
    assert_eq!(eye(21.25), None);
    assert_eq!(eye(21.9), None);
}

#[test]
fn poured_sand_lies_in_a_soft_heap_on_any_floor() {
    let mut w = wild();
    let (x, z) = w.start;
    for (i, k) in (-6..=6).flat_map(|i| (-6..=6).map(move |k| (i, k))) {
        (150..160).for_each(|y| w.set_block(x + i, y, z + k, if y == 150 { block::BRICK } else { block::AIR }));
    }
    let volume = |w: &World| -> f32 {
        let own = |x, z| Slope::of(w, x, z).map_or(0.0, |s| s.corners.iter().sum::<f32>() * 0.25 - 151.0);
        (-6..=6).flat_map(|i| (-6..=6).map(move |k| (i, k))).map(|(i, k)| own(x + i, z + k)).sum()
    };
    // A single load is a low mound with a small edge, not a cube.
    w.set_block(x, 151, z, block::SAND);
    let mound = Slope::of(&w, x, z).unwrap();
    assert_eq!((mound.cell, mound.corners), (151, [151.25; 4]));
    let eye = |y| relief::buried(&w, [x as f32 + 0.5, y, z as f32 + 0.5]);
    assert_eq!(eye(151.24), Some(block::SAND));
    assert_eq!(eye(151.25), None);
    assert_eq!(eye(151.9), None);
    assert!(!relief::blocks(&w, x, 151, z) && relief::blocks(&w, x, 150, z) && Slope::of(&w, x + 1, z).is_none());
    for (i, k) in (-2..=2i32).flat_map(|i| (-2..=2i32).map(move |k| (i, k))) {
        (0..3 - i.abs().max(k.abs())).for_each(|h| w.set_block(x + i, 151 + h, z + k, block::GRAVEL));
    }
    let top = Slope::of(&w, x, z).unwrap();
    assert_eq!((top.cell, top.shared), (153, [true; 4]));
    // 35 blocks, less what the foot would spread beyond the last column.
    assert!((24.0..36.0).contains(&volume(&w)), "{}", volume(&w));
    // Neighbours meet, the foot ends at the floor.
    for i in -2..2 {
        let (a, b) = (Slope::of(&w, x + i, z).unwrap(), Slope::of(&w, x + i + 1, z).unwrap());
        assert_eq!((a.corners[1], a.corners[3]), (b.corners[0], b.corners[2]));
    }
    // At a wall it keeps its height.
    (151..156).for_each(|y| w.set_block(x + 3, y, z, block::BRICK));
    assert!(!Slope::of(&w, x + 2, z).is_some_and(|s| s.shared[1] || s.shared[3]));
    // The same after loading, and nothing is left once it is carried away.
    let before = w.natural(x, z);
    w.chunks.clear();
    w.ensure_chunks_around(x, z, 5);
    assert_eq!((w.natural(x, z), w.is_poured(x, z)), (before, true));
    (151..154).for_each(|y| w.set_block(x, y, z, block::AIR));
    assert!(!w.is_poured(x, z));
}

#[test]
fn feet_go_up_and_down_but_not_through() {
    let w = wild();
    let (mut walked, mut walls) = (0, 0);
    for [x, z] in columns(&w).into_iter().step_by(7) {
        let mut at = [x as f32 + 0.5, 0.0, z as f32 + 0.5];
        let Some(y) = relief::height(&w, [at[0], 200.0, at[2]]) else { continue };
        at[1] = y;
        for _ in 0..60 {
            let next = add(at, [0.07, 0.0, 0.02]);
            match relief::tread(&w, at, next) {
                Tread::Ground(ground) => {
                    assert!(ground - at[1] < 0.63);
                    at = [next[0], ground, next[2]];
                    walked += 1;
                }
                Tread::Wall => {
                    walls += 1;
                    break;
                }
                Tread::Free => break,
            }
            assert!(relief::depth(&w, at).is_none_or(|deep| deep < 0.01));
            // At the knees are only things that stand on the ground, like trees.
            let [x, y, z] = cell(add(at, [0.0, 0.5, 0.0]));
            if relief::blocks(&w, x, y, z) {
                assert!(y > w.natural(x, z), "stuck at {at:?}");
                break;
            }
        }
    }
    assert!(walked > 5000, "{walked} steps, {walls} walls");
}

#[test]
fn animals_stand_on_the_slope() {
    let w = wild();
    let mut life = Life::new(3);
    let mut put = 0;
    for [x, z] in columns(&w).into_iter().step_by(29).filter(|c| (c[0] - w.start.0).abs() < 34 && (c[1] - w.start.1).abs() < 34) {
        let Some(slope) = Slope::of(&w, x, z).filter(|s| s.shared == [true; 4]) else { continue };
        let c = life.add(Species::Woolly, [x as f32 + 0.5, slope.at(0.5, 0.5) + 0.4, z as f32 + 0.5]);
        c.farm.kept = true;
        put += 1;
    }
    assert!(put > 20, "{put}");
    let (x, z) = w.start;
    let who = Person { id: 1, pos: [x as f32, 100.0, z as f32], ahead: [0.0, 0.0, -1.0], hand: 0, mortal: true };
    for _ in 0..60 * 20 {
        life.step(&w, &[who], false, 1.0 / 60.0);
    }
    let on = life.creatures.iter().filter(|c| c.farm.kept).filter(|c| relief::depth(&w, c.pos).is_none_or(|deep| deep.abs() < 0.35)).count();
    assert!(on * 10 >= put * 9, "{on} of {put}");
}

#[test]
fn a_tower_of_stone_is_no_hill() {
    let mut w = World::with_land(42, 2);
    let (x0, z0) = w.start;
    let site = (0..400)
        .filter_map(|i| w.site(x0 + (i % 20 - 10) * 96, z0 + (i / 20 - 10) * 96))
        .find(|s| s.kind == land::Kind::Tower)
        .expect("a tower");
    let [x, h, z] = site.pos;
    w.ensure_chunks_around(x, z, 2);
    for (dx, dz) in (-4..=4).flat_map(|a| (-4..=4).map(move |b| (a, b))) {
        assert!(w.natural(x + dx, z + dz) <= h, "at {dx},{dz}: {}", w.natural(x + dx, z + dz));
    }
    // The meadow around it is still land.
    assert!((-14..=14).any(|d| w.natural(x + d, z + 12) > 0));
}

/// Whoever walks over open land never gets stuck where a slope ends just at
/// the edge of a block.
#[test]
fn wide_feet_get_over_every_edge_of_the_land() {
    let half = 0.3;
    let (mut steps, mut caught, mut saved) = (0, 0, 0);
    for (seed, number) in [(164, 0), (42, 2), (7, 3)] {
        let mut w = World::with_land(seed, number);
        let (sx, sz) = w.start;
        w.ensure_chunks_around(sx, sz, 5);
        for line in 0..240 {
            let (ax, az) = (sx as f32 - 55.0 + line as f32 * 0.46, sz as f32 - 55.0);
            let place = |i: i32| if line % 2 == 0 { [ax, az + i as f32 * 0.072] } else { [az - sz as f32 + sx as f32 + i as f32 * 0.072, ax - sx as f32 + sz as f32] };
            for i in 0..1500 {
                let ([x, z], [nx, nz]) = (place(i), place(i + 1));
                let Some(y) = relief::height(&w, [x, 200.0, z]) else { continue };
                let Tread::Ground(ground) = relief::tread(&w, [x, y, z], [nx, y, nz]) else { continue };
                // Ground at the feet as whole blocks, trees and walls apart.
                let hits = |feet: f32| {
                    [(-half, -half), (half, -half), (-half, half), (half, half)].into_iter().any(|(dx, dz)| {
                        let [cx, cy, cz] = cell([nx + dx, feet + 0.001, nz + dz]);
                        cy <= w.natural(cx, cz) && relief::blocks(&w, cx, cy, cz) && !relief::blocks(&w, cx, cy + 1, cz) && (cy + 1) as f32 - feet < 0.5
                    })
                };
                steps += 1;
                let feet = relief::sill(&w, [nx, ground, nz], half).unwrap_or(ground);
                assert!(feet - ground <= 0.62);
                caught += hits(ground) as u32;
                saved += (hits(ground) && !hits(feet)) as u32;
            }
        }
    }
    assert!(steps > 100_000 && caught > 50, "{steps} {caught}");
    assert_eq!(caught, saved);
    println!("{caught} edges in {steps} steps");
}

/// A pond with sand around it and something built beside it. Corners there had
/// no height of their own, so the sand fell down to the bed in sharp points.
#[test]
fn the_shore_of_a_pond_ends_at_what_stands_beside_it() {
    let mut w = wild();
    let (x, z) = w.start;
    let y = 150;
    let round = |i: i32, k: i32| i * i + k * k;
    for (i, k) in (-7..=7).flat_map(|i| (-7..=7).map(move |k| (i, k))) {
        let floor = if round(i, k) < 17 { block::SAND } else { block::BRICK };
        // What is built stands on the land below.
        (w.natural(x + i, z + k) + 1..y - 1).for_each(|y| w.set_block(x + i, y, z + k, block::BRICK));
        w.set_block(x + i, y - 1, z + k, floor);
        w.set_block(x + i, y, z + k, if round(i, k) < 10 { block::WATER } else { floor });
        (y + 1..y + 8).for_each(|y| w.set_block(x + i, y, z + k, block::AIR));
    }
    let top = (y + 1) as f32;
    let (mut land, mut built) = (0, 0);
    for (i, k) in (-6..=6).flat_map(|i| (-6..=6).map(move |k| (i, k))) {
        if !(10..17).contains(&round(i, k)) {
            continue;
        }
        let four = |c: usize| [0, 1, 2, 3].map(|n| Column::of(&w, x + i - 1 + (c % 2) as i32 + n % 2, z + k - 1 + (c / 2) as i32 + n / 2));
        let corners = Slope::of(&w, x + i, z + k).map_or([top; 4], |s| s.corners);
        for (c, h) in corners.into_iter().enumerate() {
            let (wet, cut) = (four(c).iter().any(|c| matches!(c, Column::Wet(_))), four(c).contains(&Column::Cut));
            if wet && cut {
                assert!((h - top).abs() < 0.03, "{h} at {i} {k}");
                built += 1;
            }
            land += 1;
        }
    }
    assert!(land > 40 && built > 3, "{land} {built}");
    // The bed meets the sand there and does not end below it.
    let meets = (-6..=6).flat_map(|i| (-6..=6).map(move |k| (i, k))).filter(|&(i, k)| round(i, k) < 10).all(|(i, k)| Slope::of(&w, x + i, z + k).is_none_or(|s| s.shared == [true; 4]));
    assert!(meets);
}

/// Moss was an ordinary block once. Whoever was saved on it, stands in a hill
/// of today.
fn moss_in_a_hill() -> (World, [i32; 3]) {
    let mut w = wild();
    let [x, z] = columns(&w).into_iter().find(|[x, z]| Slope::of(&w, *x, *z).is_none() && (0..9).all(|i| w.natural(x + i % 3 - 1, z + i / 3 - 1) == w.natural(*x, *z))).unwrap();
    let y = w.natural(x, z);
    for i in 0..9 {
        w.set_block(x + i % 3 - 1, y + 1, z + i / 3 - 1, if i == 4 { block::AIR } else { block::GRASS });
    }
    w.set_block(x, y, z, block::MOSS);
    w.chunks.values_mut().for_each(|c| c.survey());
    (w, [x, y, z])
}

#[test]
fn feet_of_an_old_world_come_out_of_the_ground() {
    let (mut w, [x, y, z]) = moss_in_a_hill();
    let at = [x as f32 + 0.5, y as f32 + 1.0, z as f32 + 0.5];
    let way_out = |w: &World, at| relief::way_out(w, at, |feet| relief::room(w, feet, [0.3, 1.8]));
    assert_eq!(relief::tread(&w, at, at), Tread::Wall);
    let out = way_out(&w, at).unwrap();
    assert!(out[0] == at[0] && out[2] == at[2] && out[1] > at[1] + 0.6, "{out:?}");
    assert!(matches!(relief::tread(&w, out, out), Tread::Ground(g) if (g - out[1]).abs() < 0.001));
    assert_eq!(way_out(&w, out), None, "once is enough");
    // Beside it where something is above, and never out of a cave.
    w.set_block(x, y + 3, z, block::LEAVES);
    let out = way_out(&w, at).unwrap();
    assert!((out[0] != at[0] || out[2] != at[2]) && relief::tread(&w, out, out) != Tread::Wall);
    w.set_block(x, y + 3, z, block::AIR);
    w.set_block(x, y - 1, z, block::AIR);
    assert_eq!(way_out(&w, [at[0], y as f32 - 1.0, at[2]]), None);
}

#[test]
fn broad_animals_come_out_beside_a_wall() {
    for species in [Species::Shaggy, Species::Deer, Species::Boar] {
        let (mut w, [x, y, z]) = moss_in_a_hill();
        // Right above is less room than a broad animal needs.
        for i in 0..5 * 4 {
            w.set_block(x - 1, y + 3 + i / 5, z + i % 5 - 2, block::BRICK);
        }
        let mut life = Life::new(1);
        let at = [x as f32 + 0.2, y as f32 + 1.0, z as f32 + 0.5];
        assert_eq!(relief::tread(&w, at, at), Tread::Wall);
        let id = life.add(species, at).id;
        let who = Person { id: 1, pos: add(at, [12.0, 0.0, 0.0]), ahead: [0.0, 0.0, -1.0], hand: 0, mortal: true };
        let mut top = 0.0f32;
        for _ in 0..90 {
            life.step(&w, &[who], false, 1.0 / 60.0);
            let pos = life.creatures.iter().find(|c| c.id == id).unwrap().pos;
            assert!(relief::depth(&w, pos).is_none_or(|deep| deep < 0.62), "{species:?} in the ground at {pos:?}");
            let (half, height) = species.size();
            let half = half.min(0.36) - 0.01;
            let (low, high) = (cell(sub(pos, [half, 0.0, half])), cell(add(pos, [half, height, half])));
            let brick = |[a, b, c]: [i32; 3]| w.get_block(a, b, c) == block::BRICK;
            assert!(!(low[0]..=high[0]).any(|a| (low[1]..=high[1]).any(|b| (low[2]..=high[2]).any(|c| brick([a, b, c])))), "{species:?} in a wall at {pos:?}");
            top = top.max(pos[1]);
        }
        assert!(top < y as f32 + 3.2, "{species:?} climbs to {top}");
    }
}

/// A world as older games made it: all of it is kept.
fn before(seed: u32, land: u8) -> World {
    let mut w = World::with_land(seed, land);
    w.lines.kept = land::kept::Kept::of(&(-600..600).map(|z| [-600, z, 1200]).collect::<Vec<_>>());
    w
}

/// The hill around a shaft does not run together over the floor of the cave.
#[test]
fn a_cave_that_is_open_to_the_sky_stays_open() {
    let (mut shafts, mut hollows) = (0, 0);
    for seed in [164, 2024, 206587237] {
        let mut w = before(seed, 8);
        let (sx, sz) = w.start;
        w.ensure_chunks_around(sx, sz, 7);
        for (x, z) in (-100..100).flat_map(|i| (-100..100).map(move |k| (sx + i, sz + k))) {
            let Some(top) = (1..250).rev().find(|y| w.is_solid(x, *y, z)) else { continue };
            if matches!(w.get_block(x, top, z), block::LIMESTONE | block::MOSS) && top + 2 < w.height(x, z) {
                // Only holes that lead nowhere belong to the land around them.
                if w.natural(x, z) > 0 {
                    hollows += 1;
                    assert!(top + 10 > w.height(x, z), "the shaft at {x},{z} is filled");
                    continue;
                }
                shafts += 1;
                assert!(Slope::of(&w, x, z).is_none(), "the shaft at {x},{z} is filled");
            }
        }
    }
    assert!(shafts > 10 && hollows > 2, "{shafts} {hollows}");
}

#[test]
fn plants_and_crowns_leave_a_cliff_as_it_is() {
    for on in [block::FERN, block::LEAVES, block::NEEDLES] {
        let mut w = wild();
        let [x, z] = columns(&w).into_iter().find(|[x, z]| matches!(Column::of(&w, *x, *z), Column::Open(_))).unwrap();
        let before = Column::of(&w, x, z);
        w.set_block(x, before.cell().unwrap() + 1, z, on);
        assert_eq!(Column::of(&w, x, z), before);
    }
    let top = |id| relief::surface([(9, block::FERN), (8, id), (7, block::STONE)].into_iter());
    assert_eq!([block::MOSS, block::LIMESTONE, block::BRICK].map(top), [8, 8, 0]);
}
