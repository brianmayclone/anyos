//! The open world, without a window. `FORGER_MAP=file.ppm` also draws a map.
#![allow(dead_code)]
extern crate alloc;
#[path = "../../apps/forger/src/block.rs"]
mod block;
#[path = "../../apps/forger/src/land.rs"]
mod land;
#[path = "../../apps/forger/src/math.rs"]
mod math;
#[path = "../../apps/forger/src/noise.rs"]
mod noise;
#[path = "../../apps/forger/src/physics.rs"]
mod physics;
#[path = "../../apps/forger/src/relief.rs"]
mod relief;
#[path = "../../apps/forger/src/world.rs"]
mod world;

use land::{Kind, Region};
use world::World;

fn sites(seed: u32, r: i32) -> Vec<land::Site> {
    (-r..=r).flat_map(|z| (-r..=r).filter_map(move |x| land::near(seed, x * 192, z * 192))).collect()
}

fn new(seed: u32) -> World {
    World::with_land(seed, land::NEWEST)
}

#[test]
fn every_region_and_place_exists_near_the_start() {
    for seed in [1, 164, 77_777, 0xDEAD_BEEF] {
        let mut seen = [0; 5];
        let (mut lowest, mut highest, mut water) = (999, 0, 0);
        for i in 0..200 * 200 {
            let c = land::column(seed, (i % 200 - 100) * 8, (i / 200 - 100) * 8, None, None);
            seen[c.region as usize] += 1;
            lowest = lowest.min(c.height);
            highest = highest.max(c.height);
            water += (c.height < world::SEA_LEVEL) as i32;
        }
        let places = sites(seed, 6);
        let count = |k| places.iter().filter(|s| s.kind == k).count();
        println!("{seed}: regions {seen:?} heights {lowest}..{highest} water {}% villages {} towers {} temples {} start {:?}", water / 400, count(Kind::Village), count(Kind::Tower), count(Kind::Temple), new(seed).start);
        assert!(seen.iter().all(|&n| n > 400), "{seen:?}");
        assert!(highest > 115 && water > 2000 && water < 16_000);
        assert!(count(Kind::Village) >= 3 && count(Kind::Tower) >= 3 && count(Kind::Temple) >= 1);
    }
}

#[test]
fn chunks_do_not_depend_on_their_order() {
    let mut a = new(164);
    let mut b = new(164);
    let (x, z) = new(164).start;
    let (cx, cz) = (x >> 4, z >> 4);
    let keys: Vec<_> = (-4..=4).flat_map(|i| (-4..=4).map(move |j| (cx + i, cz + j))).collect();
    let begin = std::time::Instant::now();
    keys.iter().for_each(|k| a.generate_chunk(k.0, k.1));
    println!("a chunk takes {:?}", begin.elapsed() / keys.len() as u32);
    keys.iter().rev().for_each(|k| b.generate_chunk(k.0, k.1));
    for &(x, z) in &keys {
        for i in 0..256 * 180 {
            let at = (x * 16 + i % 16, i / 256, z * 16 + i / 16 % 16);
            assert_eq!(a.get_block(at.0, at.1, at.2), b.get_block(at.0, at.1, at.2), "{at:?}");
        }
    }
}

/// The ground as made carries itself, houses stand on it.
#[test]
fn nothing_falls_when_a_player_digs_beside_a_house() {
    let seed = 164;
    for site in sites(seed, 4).iter().filter(|s| s.kind != Kind::Tower).take(4) {
        let mut w = new(seed);
        let [x, y, z] = site.pos;
        w.ensure_chunks_around(x, z, 3);
        // A small thing beside every wall, then away again.
        let mut starts = Vec::new();
        for dx in -26..=26 {
            for dz in -26..=26 {
                for dy in 1..12 {
                    if w.get_block(x + dx, y + dy, z + dz) == block::AIR {
                        starts.push([x + dx, y + dy, z + dz]);
                    }
                }
            }
        }
        let falls = physics::structure::falling(&w, &starts);
        // Loose sand may slide into a cave.
        let blocks: Vec<_> = falls.iter().flatten().filter(|(_, id)| !physics::structure::granular(*id)).map(|(c, id)| ([c[0] - x, c[1] - y, c[2] - z], *id)).collect();
        assert!(blocks.is_empty(), "{:?}: {} blocks {:?}", site.kind, blocks.len(), &blocks[..blocks.len().min(12)]);
    }
}

#[test]
fn players_begin_on_dry_ground_in_reach_of_a_village() {
    for seed in 0..40u32 {
        let seed = land::mix(seed);
        let mut w = new(seed);
        w.load_start();
        let (x, y, z) = w.spawn();
        let (x, y, z) = (math::floor(x), y as i32, math::floor(z));
        assert!(block::is_solid(w.get_block(x, y - 1, z)) && !block::is_solid(w.get_block(x, y, z)), "{seed}");
        assert!(y > world::SEA_LEVEL, "{seed}: {y}");
        let village = land::near(seed, w.start.0, w.start.1).filter(|s| s.kind == Kind::Village);
        assert!(village.is_some(), "{seed}: no village");
    }
}

#[test]
fn old_worlds_keep_their_land() {
    let mut w = World::new(164);
    w.ensure_chunks_around(0, 0, 1);
    let mut hash = 0u32;
    for i in 0..48 * 48 * 160 {
        let id = w.get_block(i % 48 - 16, i / 2304, i / 48 % 48 - 16);
        hash = (hash ^ id as u32).wrapping_mul(0x0100_0193);
    }
    assert_eq!(hash, OLD_LAND);
}

const OLD_LAND: u32 = 881388745;

#[test]
fn map() {
    let Ok(path) = std::env::var("FORGER_MAP") else { return };
    let seed = 164;
    const N: i32 = 1100;
    let mut out = format!("P6 {N} {N} 255\n").into_bytes();
    for i in 0..N * N {
        let (x, z) = (i % N - N / 2, i / N - N / 2);
        let site = land::near(seed, x, z);
        let c = land::column(seed, x, z, site.as_ref(), None);
        let slope = c.height - land::column(seed, x - 1, z - 1, site.as_ref(), None).height;
        let mut rgb = match c.region {
            Region::Meadow => [130, 180, 80],
            Region::Forest => [60, 130, 60],
            Region::Desert => [225, 200, 130],
            Region::Mountains => [140, 140, 140],
            Region::North => [225, 235, 245],
        };
        if c.height > 116 { rgb = [250, 250, 255] }
        if c.height < world::SEA_LEVEL { rgb = [50, 100, 180] }
        if let Some(s) = site.filter(|s| s.reach(x, z) > 0.9) {
            rgb = match s.kind { Kind::Village => [200, 60, 40], Kind::Tower => [60, 40, 90], Kind::Temple => [240, 130, 20] };
        }
        let light = 1.0 + slope as f32 * 0.12 + (c.height - 80) as f32 * 0.002;
        out.extend(rgb.map(|v| (v as f32 * light).clamp(0.0, 255.0) as u8));
    }
    std::fs::write(path, out).unwrap();
}

/// The trees drawn beyond the blocks are those one finds on arrival.
#[test]
fn trees_seen_from_afar_are_there_when_one_arrives() {
    let (seed, side) = (164, 64);
    let map = land::Map::new(seed.into());
    let (mut seen, mut there) = (0, 0);
    for (x0, z0) in [(-128, -128), (0, 0), (512, -640), (-1280, 960), (1600, 1600)] {
        let mut w = world::World::with_land(seed, land::NEWEST);
        for (cx, cz) in (0..16).map(|i| (x0 / 16 + i % 4, z0 / 16 + i / 4)) {
            w.generate_chunk(cx, cz);
        }
        for tree in map.trees(x0, z0, side) {
            let [x, y, z] = tree.root;
            assert!((x0..x0 + side).contains(&x) && (z0..z0 + side).contains(&z));
            seen += 1;
            there += matches!(w.get_block(x, y, z), block::WOOD_LOG | block::CACTUS) as i32;
        }
    }
    println!("{there} of {seen} trees");
    assert!(seen > 100 && there * 100 >= seen * 97, "{there} of {seen}");
}

/// A village, its surroundings and a piece far away.
fn sum(w: &mut World) -> u32 {
    let mut hash = 0u32;
    for (x, z) in [w.start, (1500, -2900)] {
        w.ensure_chunks_around(x, z, 4);
        for i in 0..96 * 96 * 180 {
            let id = w.get_block(x - 48 + i % 96, i / 9216, z - 48 + i / 96 % 96);
            hash = (hash ^ id as u32).wrapping_mul(0x0100_0193);
        }
    }
    hash
}

#[test]
fn worlds_without_railways_keep_their_land() {
    let sums = [3, 164, 77_777].map(|seed| sum(&mut World::with_land(seed, 1)));
    assert_eq!(sums, LAND_1, "{sums:?}");
}

/// Where a tower and a temple stand as well.
fn sum_of_places(w: &mut World) -> u32 {
    let mut hash = sum(w);
    let all: Vec<_> = (-12..=12).flat_map(|z| (-12..=12).map(move |x| (x, z))).collect();
    for kind in [Kind::Tower, Kind::Temple] {
        let Some(at) = all.iter().find_map(|(x, z)| w.site(x * 192, z * 192).filter(|s| s.kind == kind)) else { continue };
        let [x, _, z] = at.pos;
        w.ensure_chunks_around(x, z, 3);
        for i in 0..64 * 64 * 150 {
            let id = w.get_block(x - 32 + i % 64, i / 4096, z - 32 + i / 64 % 64);
            hash = (hash ^ id as u32).wrapping_mul(0x0100_0193);
        }
    }
    hash
}

#[test]
fn worlds_without_crypts_keep_their_land() {
    let sums = [3, 164, 77_777].map(|seed| sum_of_places(&mut World::with_land(seed, 2)));
    assert_eq!(sums, LAND_2, "{sums:?}");
}

const LAND_2: [u32; 3] = [641057396, 2070074979, 158588266];
const LAND_1: [u32; 3] = [100400750, 2532587467, 2773023546];
