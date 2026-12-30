//! Worlds of older games get their lake where nobody has anything.

extern crate std;
use alloc::vec::Vec;

use super::*;
use crate::land::clearing::told;
use crate::land::{for_story, NEWEST};
use crate::block;
use crate::snapshot::fresh_world;

/// Everything the lake shapes lies this near to its middle.
const HALF: i32 = 152;

fn save(seed: u32, land: u8) -> WorldSnapshot {
    let mut save = fresh_world(seed, land, true);
    save.summary.id = "old".into();
    save.player.new_spawn = false;
    save
}

fn middle(lake: [i32; 3]) -> [i32; 2] {
    [lake[0], lake[2] + 33]
}

#[test]
fn every_old_world_gets_one() {
    for land in 0..=NEWEST {
        for seed in [1, 7, 42, 1234] {
            let began = std::time::Instant::now();
            let mut save = save(seed, land);
            let world = save.world();
            let lake = world.lake().unwrap_or_else(|| panic!("no place in {seed} of land {land}"));
            std::println!("land {land} seed {seed}: {lake:?} in {:?}", began.elapsed());
            // The same again, with the place from the save and without it.
            assert_eq!(save.world().lake(), Some(lake));
            save.lake = None;
            assert_eq!(save.world().lake(), Some(lake));
        }
    }
}

#[test]
fn it_is_a_walk_away_from_the_start() {
    for land in [0, 3, 7, 8] {
        for seed in 100..160 {
            let world = save(seed, land).world();
            let lake = world.lake().expect("a place");
            let far = crate::math::length([(lake[0] - world.start.0) as f32, 0.0, (lake[2] - world.start.1) as f32]);
            std::println!("far {land} {far:.0}");
            assert!((150.0..5000.0).contains(&far), "{seed} of land {land}: {far}");
        }
    }
}

#[test]
fn it_keeps_away_from_what_people_made() {
    for land in [0, 3, 7, 8] {
        let mut first = save(5, land);
        let was = middle(first.world().lake().expect("a place"));
        // Somebody has built just there, and far and wide around home.
        let mut old = save(5, land);
        old.modifications.insert((was[0] + 90, 70, was[1] - 60), block::BRICK);
        for (x, z) in (-60..60).flat_map(|x| (-60..60).map(move |z| (x * 16, z * 16))) {
            old.modifications.insert((x, 70, z), block::BRICK);
        }
        old.home = Some([was[0], 70, was[1]]);
        let all = old.modifications.clone();
        let world = old.world();
        let [x, z] = middle(world.lake().expect("another place"));
        assert!(all.keys().all(|c| (c.0 - x).abs().max((c.2 - z).abs()) > HALF + 8), "land {land}");
        assert_eq!(world.modifications, all);
    }
}

#[test]
fn the_campaign_keeps_its_places() {
    for (seed, land) in [(42, 8), (900, 8), (42, 4)] {
        let of = for_story(seed);
        let mut old = save(of.seed, land);
        let world = old.world();
        let [x, z] = middle(world.lake().expect("a place"));
        let told = told(&world.lines);
        assert!(told.len() > 40, "{}", told.len());
        assert!(told.iter().all(|c| (c[0] - x).abs().max((c[1] - z).abs()) > HALF + 40));
    }
}

#[test]
fn beside_it_nothing_changes() {
    for (seed, land) in [(3, 0), (11, 0), (3, 2), (5, 5), (42, 8), (9, 7)] {
        let world = save(seed, land).world();
        let [x, z] = middle(world.lake().expect("a place"));
        let mut old = untouched(seed, land, None, [x, z], 16);
        let mut new = untouched(seed, land, world.lake(), [x, z], 16);
        let (cx, cz) = (x >> 4, z >> 4);
        let mut same = 0;
        for (cx, cz) in (cx - 13..=cx + 13).flat_map(|a| (cz - 13..=cz + 13).map(move |b| (a, b))) {
            old.generate_chunk(cx, cz);
            new.generate_chunk(cx, cz);
            let inside = |v: i32, m: i32| (m - HALF..=m + HALF).contains(&v);
            for (lx, lz) in (0..16).flat_map(|a| (0..16).map(move |b| (a, b))) {
                let (wx, wz) = (cx * 16 + lx, cz * 16 + lz);
                if inside(wx, x) && inside(wz, z) {
                    continue;
                }
                assert!((0..256).all(|y| old.get_block(wx, y, wz) == new.get_block(wx, y, wz)), "land {land} at {wx} {wz}");
                same += 1;
            }
        }
        assert!(same > 20_000);
        // And at the rim of the place the ground meets without a step.
        for k in -HALF..=HALF {
            for (a, b) in [(x + k, z - HALF), (x + k, z + HALF), (x - HALF, z + k), (x + HALF, z + k)] {
                assert_eq!(old.height(a, b), new.height(a, b), "land {land} at {a} {b}");
            }
        }
    }
}

/// Cells of the land in which two worlds differ, around a place.
fn differ(a: &mut World, b: &mut World, [x, z]: [i32; 2], half: i32) -> Vec<[i32; 3]> {
    let mut all = Vec::new();
    for (cx, cz) in ((x - half) >> 4..=(x + half) >> 4).flat_map(|cx| ((z - half) >> 4..=(z + half) >> 4).map(move |cz| (cx, cz))) {
        a.generate_chunk(cx, cz);
        b.generate_chunk(cx, cz);
        for (i, y) in (0..256).flat_map(|i| (1..200).map(move |y| (i, y))) {
            let (x, z) = (cx * 16 + i % 16, cz * 16 + i / 16);
            if a.get_block(x, y, z) != b.get_block(x, y, z) {
                all.push([x, y, z]);
            }
        }
    }
    all
}

/// The world as an older game made it.
fn untouched(seed: u32, land: u8, lake: Option<[i32; 3]>, at: [i32; 2], chunks: i32) -> World {
    let mut world = World::with_land(seed, land);
    let rows: Vec<_> = (-chunks..=chunks).map(|k| [(at[0] >> 4) - chunks, (at[1] >> 4) + k, chunks * 2 + 1]).collect();
    world.settle(lake, Kept::of(&rows), Kept::of(&rows));
    world
}

#[test]
fn holes_close_only_where_nobody_has_anything() {
    for land in [3, 7, 8] {
        let mut old = save(7, land);
        (old.player.x, old.player.y, old.player.z) = (0.0, 200.0, 0.0);
        old.kept = None;
        old.modifications.insert((400, 70, 200), block::TORCH);
        let mut now = old.world();
        now.modifications.clear();
        // New flowers are another matter.
        let all: Vec<_> = (-60..=60).map(|z| [-60, z, 121]).collect();
        now.lines.trodden = Kept::of(&all);
        let lake = now.lake();
        let mut before = untouched(7, land, lake, [200, 200], 30);
        let changed = differ(&mut before, &mut now, [200, 200], 400);
        assert!(changed.len() > 200, "land {land}: {}", changed.len());
        for c in &changed {
            let far = |at: [i32; 2]| (c[0] - at[0]).abs().max((c[2] - at[1]).abs());
            assert!(far([0, 0]) > 64 && far([400, 200]) > 16, "land {land}: {c:?}");
            // Holes are filled. Foundations that reached down into one end on the
            // ground above it.
            assert!(c[1] < now.lines.height(c[0], c[2]) - 2 || !before.is_solid(c[0], c[1], c[2]) || now.is_solid(c[0], c[1], c[2]), "land {land}: {c:?} is gone, {} now {}", before.get_block(c[0], c[1], c[2]), now.get_block(c[0], c[1], c[2]));
        }
        // The save knows, whatever somebody does later.
        let rows = old.kept.clone().expect("kept");
        old.modifications.insert((changed[0][0], 250, changed[0][2]), block::BRICK);
        let mut later = old.world();
        later.modifications.clear();
        later.lines.trodden = Kept::of(&all);
        assert_eq!(old.kept, Some(rows));
        assert!(differ(&mut now, &mut later, [changed[0][0], changed[0][2]], 20).is_empty());
    }
}

#[test]
fn whoever_is_in_a_cave_keeps_the_ways_out() {
    let mut old = save(7, 7);
    (old.player.x, old.player.y, old.player.z) = (900.0, 20.0, 900.0);
    old.kept = None;
    let mut now = old.world();
    let mut before = untouched(7, 7, now.lake(), [900, 900], 16);
    assert!(differ(&mut before, &mut now, [900, 900], 180).is_empty());
}
