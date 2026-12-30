//! The open world, without a window. `FORGER_MAP=file.ppm` also draws a map.
#![allow(dead_code)]
extern crate alloc;
#[path = "../../libs/libforger/src/block.rs"]
mod block;
#[path = "../../libs/libforger/src/land.rs"]
mod land;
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

/// A world as older games made it: all of it is kept.
fn before(seed: u32, land: u8) -> World {
    let mut w = World::with_land(seed, land);
    w.lines.kept = land::kept::Kept::of(&(-600..600).map(|z| [-600, z, 1200]).collect::<Vec<_>>());
    w
}

/// The trees drawn beyond the blocks are those one finds on arrival.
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
    let sums = [3, 164, 77_777].map(|seed| sum(&mut before(seed, 1)));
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
    let sums = [3, 164, 77_777].map(|seed| sum_of_places(&mut before(seed, 2)));
    assert_eq!(sums, LAND_2, "{sums:?}");
}

const LAND_2: [u32; 3] = [641057396, 2070074979, 158588266];
const LAND_1: [u32; 3] = [100400750, 2532587467, 2773023546];

#[test]
fn the_height_kept_with_a_chunk_is_the_one_of_the_land() {
    for land in 0..=land::NEWEST {
        let mut w = World::with_land(42, land);
        let (x0, z0) = w.start;
        let paper = World::with_land(42, land);
        w.ensure_chunks_around(x0, z0, 9);
        for (x, z) in (-140..140).flat_map(|x| (-140..140).map(move |z| (x0 + x, z0 + z))) {
            assert_eq!(w.height(x, z), paper.height(x, z), "land {land} at {x}, {z}");
        }
    }
}

/// The land of the campaign, over many seeds.
#[test]
fn every_story_finds_a_land_with_all_it_needs() {
    for seed in [42, 3, 164, 77_777, 5, 9001, 0, u32::MAX] {
        let begin = std::time::Instant::now();
        let of = land::for_story(seed);
        println!("from {seed}: {} further, in {:?}", of.seed.wrapping_sub(seed), begin.elapsed());
        let lines = land::Lines::new(of);
        assert!((0..=8).all(|k| land::stop(of, 0, k).village.is_some()), "{seed}");
        let (gone, buried) = lines.broken();
        assert!(gone > 10 && buried > 8, "{seed}: {gone} {buried}");
        assert_eq!(lines.at_stop(land::stop(of, 0, 2).pos), Some(2));
        let [x, _, z] = land::stop(of, 0, 0).pos;
        assert_eq!(lines.called([x, z]).as_deref(), Some("Eikdal"));
    }
}

/// The third and the fourth village get their water from a river: how far it
/// is, and how many rams it takes.
#[test]
fn dry_villages_of_the_story_have_a_river_in_reach() {
    for seed in [42, 3, 164, 77_777, 5, 9001] {
        let of = land::for_story(seed);
        let w = World::with_land(of.seed, of.land);
        for k in [2, 3] {
            let [x, h, z] = land::stop(of, 0, k).village.unwrap().pos;
            let flows = |x: i32, z: i32| math::length(w.current(x, z)) > 0.4 && land::column(of.seed, x, z, None, None).height < world::SEA_LEVEL;
            let far = (4..700).step_by(4).find(|r| (0..96).any(|i| {
                let (s, c) = (i as f32 * 0.06545).sin_cos();
                flows(x + (c * *r as f32) as i32, z + (s * *r as f32) as i32)
            }));
            println!("{seed} stop {k}: {} above the water, river {far:?} blocks away", h - world::SEA_LEVEL);
            assert!(far.is_some_and(|f| f < 500), "{seed} {k}");
        }
    }
}

#[test]
fn the_rails_of_the_story_end_after_the_platform() {
    let mut w = World::with_land(42, land::STORY);
    let [x, y, z] = w.lines.home().unwrap();
    w.ensure_chunks_around(x, z, 4);
    let rail = |w: &World, x: i32| block::rail(w.get_block(x, y, z)).is_some();
    assert!(rail(&w, x) && rail(&w, x + 20));
    assert_eq!((w.get_block(x + 25, y, z), w.get_block(x + 25, y - 1, z)), (block::AIR, block::GRAVEL));
    assert_eq!(w.lines.rail([x + 25, y, z]), None);
}

fn joined(w: &World) -> i32 {
    let mut inspector = physics::rail::Inspector::default();
    (0..200).find_map(|_| inspector.go(w, 400)).unwrap()
}

/// Rails laid by hand into the old bed fit as they were, and join the stops.
#[test]
fn rails_laid_again_join_the_villages() {
    use physics::rail;
    let mut w = World::with_land(42, land::STORY);
    assert_eq!(joined(&w), 0);
    let old = World::with_land(42, land::STORY);
    let start = w.lines.home().unwrap();
    // Everything of the first two legs that is missing.
    let mut cells = Vec::new();
    let (mut c, mut from) = (start, 3);
    for _ in 0..40_000 {
        let shape = old.lines.planned(c).unwrap();
        if old.lines.rail(c).is_none() {
            cells.push(c);
        }
        if old.lines.at_platform(c) == Some(3) {
            break;
        }
        let (d, high) = *rail::ends(shape).iter().find(|e| e.0 != from).unwrap();
        let side = [[0, -1], [1, 0], [0, 1], [-1, 0]][d];
        let next = [c[0] + side[0], c[1] + high as i32, c[2] + side[1]];
        c = if old.lines.planned(next).is_some() { next } else { [next[0], next[1] - 1, next[2]] };
        from = (d + 2) % 4;
    }
    for &c in &cells {
        rail::put(&mut w, c, [1.0, 0.0, 0.0], &|_| false);
    }
    let begin = std::time::Instant::now();
    assert_eq!(joined(&w), 3);
    println!("{} rails to the fourth stop, followed in {:?}", cells.len(), begin.elapsed());
    // Somebody lays on while it is looked at: seen at once, not after a new round.
    let last = *cells.last().unwrap();
    let mut inspector = physics::rail::Inspector::default();
    w.set_block(last[0], last[1], last[2], block::AIR);
    let before = cells[cells.len() - 200];
    let now = w.modifications[&(before[0], before[1], before[2])];
    w.set_block(before[0], before[1], before[2], block::AIR);
    assert_eq!((0..200).find_map(|_| inspector.go(&w, 400)), Some(2));
    rail::put(&mut w, last, [1.0, 0.0, 0.0], &|_| false);
    w.set_block(before[0], before[1], before[2], now);
    assert_eq!(inspector.go(&w, 400), Some(3));
    // One missing rail and the train stands.
    let gap = cells[cells.len() / 2];
    w.set_block(gap[0], gap[1], gap[2], block::AIR);
    assert_eq!(joined(&w), 1);
}

/// Free up to the fall, then rubble in the whole width, and free behind it.
#[test]
fn the_buried_tunnel_can_be_dug_free() {
    let mut w = World::with_land(43, land::STORY);
    let (_, [before, fall]) = w.lines.wounds().unwrap();
    w.ensure_chunks_around(fall[0], fall[2], 4);
    let d = [(fall[0] - before[0]).signum(), (fall[2] - before[2]).signum()];
    let mut row = String::new();
    for i in -12..28 {
        let (x, z) = (fall[0] + d[0] * i, fall[2] + d[1] * i);
        // The bed goes up and down a little.
        let y = (-4..=4).map(|h| fall[1] + h).find(|y| w.lines.planned([x, *y, z]).is_some()).unwrap();
        let cells: Vec<_> = (-1..=1).flat_map(|a| (0..4).map(move |h| (a, h))).map(|(a, h)| w.get_block(x + d[1] * a, y + h, z + d[0] * a)).collect();
        let free = cells.iter().filter(|c| **c == block::AIR).count();
        row.push(if free == 12 { ' ' } else if free == 0 { '#' } else { '?' });
        if free == 0 && w.lines.way([x, y, z]) == 1 {
            assert!(cells.iter().all(|c| matches!(*c, block::GRAVEL | block::COBBLESTONE)), "{i}: {cells:?}");
        }
    }
    println!("tunnel from {before:?} to {fall:?}: [{row}]");
    assert!(row.contains(" #") && row.contains("# "), "[{row}]");
}

/// Every land a campaign can begin in lets itself be joined to the last stop.
#[test]
fn every_story_land_can_be_joined() {
    use physics::rail;
    let check = |ask: u32| {
        let of = land::for_story(ask);
        let mut w = World::with_land(of.seed, of.land);
        let (mut c, mut from, mut stops) = (w.lines.home().unwrap(), 3, Vec::new());
        for n in 0..40_000 {
            let Some(shape) = w.lines.planned(c) else { panic!("land {} has no bed at {c:?} after {n}, stops {stops:?}", of.seed) };
            if rail::shape(&w, c).is_none() {
                w.set_block(c[0], c[1], c[2], block::rail_cell(shape));
            }
            if let Some(k) = w.lines.at_platform(c).filter(|k| stops.last() != Some(k)) {
                stops.push(k);
                if k == 4 {
                    break;
                }
            }
            let Some(&(d, high)) = rail::ends(shape).iter().find(|e| e.0 != from) else { panic!("{of:?} {c:?}", of = of.seed) };
            let side = [[0, -1], [1, 0], [0, 1], [-1, 0]][d];
            let next = [c[0] + side[0], c[1] + high as i32, c[2] + side[1]];
            c = if w.lines.planned(next).is_some() { next } else { [next[0], next[1] - 1, next[2]] };
            from = (d + 2) % 4;
        }
        assert_eq!(stops, [0, 1, 2, 3, 4], "land {}", of.seed);
        assert_eq!(joined(&w), 4, "land {}", of.seed);
    };
    std::thread::scope(|s| {
        for part in 0..4 {
            s.spawn(move || (0..3).for_each(|i| check([42, 7, 99, 1234, 5, 2026, 31337, 8, 77, 640, 11, 900][part * 3 + i])));
        }
    });
}

/// The line to the north needs somewhere to go, and not too far away.
#[test]
fn every_story_has_a_village_in_the_north() {
    let begin = std::time::Instant::now();
    for ask in 0..100 {
        let of = land::for_story(ask * 977);
        let lines = land::Lines::new(of);
        let (home, north) = (lines.home().unwrap(), lines.north().unwrap());
        let (east, up) = ((north.pos[0] - home[0]).abs(), home[2] - north.pos[2]);
        assert!((4500..7500).contains(&up) && east < 1600, "{ask}: {east} {up}");
    }
    println!("choosing takes {:?}", begin.elapsed() / 100);
    // Worlds from before this was asked for have one as well, only farther.
    for seed in 0..300 {
        assert!(land::Lines::new(land::Origin { seed, land: land::STORY }).north().is_some(), "{seed}");
    }
    assert!(land::Lines::new(land::Origin { seed: 42, land: land::NEWEST }).north().is_none());
}

/// The two ways to the north have to be what they are called.
#[test]
fn the_ways_to_the_north_differ() {
    use land::route::{marks, way, COAST, MARKS, STRAIGHT};
    let mut sums = [[0i64; 4]; 2];
    let (mut higher, mut wetter) = (0, 0);
    for ask in 0..60 {
        let lines = land::Lines::new(land::for_story(ask * 977));
        let of = |which| {
            let way = way(&lines, which).unwrap();
            let (mut long, mut hill, mut wet, mut top) = (0.0, 0, 0, 0);
            for p in way.windows(2) {
                let far = (((p[1][0] - p[0][0]).pow(2) + (p[1][1] - p[0][1]).pow(2)) as f32).sqrt();
                long += far;
                for i in 0..far as i32 / 4 {
                    let at = |k: usize| p[0][k] + (p[1][k] - p[0][k]) * i * 4 / far as i32;
                    let h = lines.height(at(0), at(1)) - world::SEA_LEVEL;
                    hill += (h > 24) as i64 * 4;
                    wet += (h < 0) as i64 * 4;
                    top = top.max(h as i64);
                }
            }
            [long as i64, hill, wet, top]
        };
        let (a, b) = (of(STRAIGHT), of(COAST));
        (0..4).for_each(|i| { sums[0][i] += a[i]; sums[1][i] += b[i]; });
        higher += (a[1] > b[1]) as i32;
        wetter += (b[2] > a[2]) as i32;
        for which in [STRAIGHT, COAST] {
            let marks = marks(&lines, which);
            assert_eq!(marks.len(), MARKS);
            assert!(marks.iter().all(|m| lines.height(m[0], m[1]) > world::SEA_LEVEL), "{ask}: {marks:?}");
        }
    }
    println!("length, hills, water, top: {:?} of 60; more hills straight {higher}, more water beside {wetter}", sums.map(|s| s.map(|v| v / 60)));
}

/// On the wide map the straight way has to cross more mountains than the one
/// along the water. `FORGER_ATLAS=file.ppm` also draws it.
#[test]
fn the_wide_map_shows_mountains_and_water() {
    const SIDE: i32 = 128;
    const SCALE: i32 = 64;
    let (mut higher, mut bluer) = ([0; 2], 0);
    for ask in 0..24 {
        let of = land::for_story(ask * 977 + 42);
        let lines = land::Lines::new(of);
        let (home, north) = (lines.home().unwrap(), lines.north().unwrap());
        let middle = [(home[0] + north.pos[0]) / 2, (home[2] + north.pos[2]) / 2];
        let mut atlas = land::atlas::Atlas::new(of.seed, middle, SCALE, SIDE);
        while atlas.row() {}
        let mut colors = atlas.colors();
        assert_eq!(colors.len(), (SIDE * SIDE) as usize);
        let at = |p: [i32; 2]| [0, 1].map(|i| (p[i] - middle[i]) / SCALE + SIDE / 2);
        let mean = |which| {
            let way = land::route::way(&lines, which).unwrap();
            let seen: Vec<_> = way.iter().map(|p| colors[(at(*p)[1] * SIDE + at(*p)[0]) as usize]).map(|c| [c >> 16 & 255, c >> 8 & 255, c & 255].map(|v| v as i32)).collect();
            // Mountains are dark, and not blue like the lakes.
            (seen.iter().filter(|c| c[0] > c[2] && c[0] + c[1] < 330).count(), seen.iter().map(|c| c[2] - c[0]).sum::<i32>())
        };
        let (a, b) = (mean(land::route::STRAIGHT), mean(land::route::COAST));
        higher[0] += a.0;
        higher[1] += b.0;
        bluer += (b.1 > a.1) as i32;
        if let (0, Ok(file)) = (ask, std::env::var("FORGER_ATLAS")) {
            for which in [land::route::STRAIGHT, land::route::COAST] {
                land::route::way(&lines, which).unwrap().iter().for_each(|p| colors[(at(*p)[1] * SIDE + at(*p)[0]) as usize] = 0xFFC02010);
            }
            let mut out = format!("P6 {SIDE} {SIDE} 255\n").into_bytes();
            out.extend(colors.iter().flat_map(|c| [(c >> 16) as u8, (c >> 8) as u8, *c as u8]));
            std::fs::write(file, out).unwrap();
        }
    }
    println!("of 24: mountains straight and beside water {higher:?}, water bluer {bluer}");
    assert!(higher[0] * 2 > higher[1] * 3 && bluer >= 16, "{higher:?} {bluer}");
}

/// The plant lies on level ground north of the last station, nobody's house
/// is in its way, and its diaries can be reached.
#[test]
fn the_plant_fits_into_every_story() {
    for seed in [42, 3, 164, 77_777, 5] {
        let of = land::for_story(seed);
        let lines = land::Lines::new(of);
        let begin = std::time::Instant::now();
        let ruin = land::ruin::Ruin::of(&lines).expect("no place for the plant");
        let north = lines.north().unwrap().pos;
        let away = north[2] - ruin.middle[2];
        assert!((400..1100).contains(&away), "{seed}: {away}");
        let mut paper = World::with_land(of.seed, of.land);
        let [x, y, z] = ruin.middle;
        paper.ensure_chunks_around(x, z, 4);
        let cells = ruin.cells(&|x, z| paper.height(x, z), &|[x, y, z]| paper.get_block(x, y, z));
        println!("{seed}: {:?}, {} cells, {:?}", ruin.middle, cells.len(), begin.elapsed());
        assert!((3000..40_000).contains(&cells.len()), "{}", cells.len());
        let mut w = World::with_land(of.seed, of.land);
        // Somebody has been here before.
        w.modifications.insert((x + 2, y + 5, z + 2), block::DIAMOND_ORE);
        w.lay(&cells);
        w.ensure_chunks_around(x, z, 4);
        assert_eq!(w.get_block(x + 2, y + 5, z + 2), block::DIAMOND_ORE);
        let [cx, cy, cz] = ruin.core();
        assert_eq!(w.get_block(cx, cy, cz), block::MELT);
        assert!(w.cores.contains(&ruin.core()));
        // From the gate to every diary on foot, a step up or down at most.
        let free = |[x, y, z]: [i32; 3]| !block::is_solid(w.get_block(x, y, z));
        let stands = |c: [i32; 3]| free(c) && free([c[0], c[1] + 1, c[2]]) && !free([c[0], c[1] - 1, c[2]]);
        let mut way = vec![[x + 7, y + 1, z + 23]];
        let mut seen: std::collections::BTreeSet<_> = way.iter().copied().collect();
        assert!(stands(way[0]), "{seed}: the gate is shut");
        while let Some([px, py, pz]) = way.pop() {
            for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                for dy in -1..=1 {
                    let to = [px + dx, py + dy, pz + dz];
                    if (to[0] - x).abs() < 34 && (to[2] - z).abs() < 30 && stands(to) && seen.insert(to) {
                        way.push(to);
                    }
                }
            }
        }
        // Slag lies hidden between the plant and the last village.
        let pockets = land::leak::pockets(&lines, &ruin);
        assert_eq!(pockets.len(), land::leak::POCKETS, "{seed}");
        w.lay(&land::leak::slag(&pockets));
        for p in &pockets {
            assert!(p[2] > z + 40 && p[2] < north[2] - 50, "{seed}: {p:?}");
            w.ensure_chunks_around(p[0], p[2], 1);
            let top = w.height(p[0], p[2]);
            assert!((2..=6).contains(&(top - p[1])), "{seed}: {} below the ground", top - p[1]);
            let far = pockets.iter().filter(|q| *q != p).map(|q| (q[0] - p[0]).abs().max((q[2] - p[2]).abs())).min().unwrap();
            assert!(far >= 18, "{seed}: {far} between two pockets");
            assert!(!land::leak::closed(&|c| w.get_block(c[0], c[1], c[2]), *p));
            land::leak::cells(*p).for_each(|[x, y, z]| w.set_block(x, y, z, block::CONCRETE));
            assert!(land::leak::closed(&|c| w.get_block(c[0], c[1], c[2]), *p));
        }
        for [jx, jy, jz] in ruin.journals() {
            assert_eq!(w.get_block(jx, jy, jz), block::JOURNAL);
            assert!([(1, 0), (-1, 0), (0, 1), (0, -1)].iter().any(|(dx, dz)| seen.contains(&[jx + dx, jy, jz + dz])), "{seed}: no way to {jx} {jy} {jz}");
        }
    }
}

/// What the side tasks of the story send somebody to can be found in every
/// land: old places, summits and deep water. Returns the highest summit, the
/// deepest water, towers and temples within two kilometres of the start.
fn offers(seed: u32) -> (i32, i32, usize, usize) {
    let w = World::with_land(seed, land::STORY);
    let (x0, z0) = w.start;
    let heights = (0..200 * 200).map(|i| w.lines.height(x0 + (i % 200 - 100) * 20, z0 + (i / 200 - 100) * 20));
    let (low, high) = heights.fold((999, 0), |(low, high), h| (h.min(low), h.max(high)));
    let old: Vec<_> = (0..21 * 21).filter_map(|i| land::near(w.lines.of, x0 + (i % 21 - 10) * 192, z0 + (i / 21 - 10) * 192)).collect();
    let count = |k| old.iter().filter(|s| s.kind == k).count();
    (high, world::SEA_LEVEL - low, count(Kind::Tower), count(Kind::Temple))
}

#[test]
fn the_errands_of_the_story_can_be_done_everywhere() {
    let seeds = [1, 2, 3, 42, 164, 9001, 77_777, 0xDEAD_BEEF];
    let all: Vec<_> = seeds.chunks(4).flat_map(|few| few.iter().map(|&n| std::thread::spawn(move || (n, offers(n)))).collect::<Vec<_>>().into_iter().map(|t| t.join().unwrap()).collect::<Vec<_>>()).collect();
    for (seed, (summit, depth, towers, temples)) in &all {
        println!("{seed}: summit {summit} depth {depth} towers {towers} temples {temples}");
    }
    assert!(all.iter().all(|(_, a)| a.0 >= SUMMIT && a.1 >= DEPTH && a.3 >= 3 && a.2 + a.3 >= 16));
}
const SUMMIT: i32 = 142;
const DEPTH: i32 = 8;

/// Blocks from the village to its mine, and whether it is shut and opens.
fn digs(seed: u32) -> (i32, bool, bool) {
    let mut w = World::with_land(seed, land::STORY);
    let Some(m) = land::mine::mine(&w.lines) else { return (-1, false, false) };
    let ([x, _, z], [vx, _, vz]) = (m.mouth(), w.lines.village(land::mine::STOP).unwrap());
    w.ensure_chunks_around(x, z, 6);
    w.lay(&m.cells());
    // Free cells joined to the mouth.
    let reach = |w: &World| {
        let mut seen = std::collections::BTreeSet::from([m.waits()[0]]);
        let mut open = vec![m.waits()[0]];
        while let Some(c) = open.pop() {
            if c == m.mouth() || seen.len() > 60_000 {
                return true;
            }
            for s in physics::SIDES {
                let n = [c[0] + s[0], c[1] + s[1], c[2] + s[2]];
                if !w.is_solid(n[0], n[1], n[2]) && seen.insert(n) {
                    open.push(n);
                }
            }
        }
        false
    };
    let shut = !reach(&w);
    assert!(m.cells().iter().filter(|(c, _)| w.get_block(c[0], c[1], c[2]) == block::TORCH).count() == 7);
    for (c, id) in m.cells() {
        if id == block::GRAVEL && c[1] < m.mouth()[1] - 1 {
            w.set_block(c[0], c[1], c[2], block::AIR);
        }
    }
    ((x - vx).abs().max((z - vz).abs()), shut, reach(&w))
}

#[test]
fn every_land_has_a_buried_mine() {
    let all: Vec<_> = [1, 2, 3, 42, 164, 9001, 77_777, 0xDEAD_BEEF].map(|n| std::thread::spawn(move || (n, digs(n)))).into_iter().map(|t| t.join().unwrap()).collect();
    println!("{all:?}");
    assert!(all.iter().all(|(_, d)| d.0 > 0 && d.1 && d.2), "{all:?}");
}

/// Blocks from the line to the shed, its rubble, and rails below the engine.
fn stands(seed: u32) -> (i32, usize, bool) {
    let mut w = World::with_land(seed, land::STORY);
    let Some(shed) = land::shed::shed(&w.lines) else { return (-1, 0, false) };
    let ([x, y, z], look) = shed.engine();
    w.ensure_chunks_around(x, z, 3);
    w.lay(&shed.cells());
    let line = (0..200).find(|d| w.lines.bed(x, z + d).is_some() || w.lines.bed(x, z - d).is_some()).unwrap_or(-1);
    let rubble = shed.inside().filter(|c| w.get_block(c[0], c[1], c[2]) == block::GRAVEL).count();
    let rails = (-6..=13).all(|a| block::rail(w.get_block(x + a * look[0] as i32, y, z)).is_some());
    let [yx, yy, yz] = shed.yard();
    let free = !w.is_solid(yx, yy, yz) && !w.is_solid(yx, yy + 1, yz) && w.is_solid(yx, yy - 1, yz);
    assert!(shed.holds([x as f32 + 0.5, y as f32, z as f32 + 0.5]) && !shed.holds([yx as f32, yy as f32, yz as f32]));
    (line, rubble, rails && free)
}

#[test]
fn every_land_has_a_fallen_engine_shed() {
    let all: Vec<_> = [1, 2, 3, 42, 164, 9001, 77_777, 0xDEAD_BEEF].map(|n| std::thread::spawn(move || (n, stands(n)))).into_iter().map(|t| t.join().unwrap()).collect();
    println!("{all:?} (blocks to the line, rubble)");
    assert!(all.iter().all(|(_, d)| (8..=100).contains(&d.0) && d.1 > 60 && d.2), "{all:?}");
}

#[test]
fn every_land_has_villages_without_a_train() {
    for seed in [1, 2, 3, 42, 164, 9001, 77_777, 0xDEAD_BEEF] {
        let w = World::with_land(seed, land::STORY);
        let (mut search, mut most) = (land::remote::Search::default(), 0);
        for _ in 0..60 {
            let began = std::time::Instant::now();
            search.go(&w.lines, 4);
            most = most.max(began.elapsed().as_millis());
        }
        let all: Vec<_> = search.found().collect();
        println!("{seed}: {all:?}, at most {most} ms at once");
        assert!(all.len() >= 3 && all.iter().all(|[x, z]| w.village(*x, *z).is_some_and(|v| !v.station)), "{seed}");
    }
}

#[test]
fn the_coal_by_the_platform_belongs_only_to_new_campaigns() {
    for version in (0..=land::NEWEST).filter(|v| *v != land::EIKDAL) {
        assert!(World::with_land(42, version).lines.coal().is_none());
    }
    for seed in [42, 164, 9001, 77_777, 3908490837, u32::MAX] {
        let of = land::for_story(seed);
        let mut world = World::with_land(of.seed, of.land);
        assert!(land::campaign(of.land) && land::campaign(4));
        assert_eq!(land::known(of.land as u64), of.land);
        let [x, y, z] = world.lines.coal().unwrap();
        let [a, _, b] = world.lines.home().unwrap();
        for dz in [0, -land::line::PASS] {
            assert_ne!(land::region(of.seed, a, b + dz), Region::Desert);
        }
        world.ensure_chunks_around(x, z, 1);
        assert_eq!(world.get_block(x, y, z), block::COAL_ORE, "{seed} at {x},{y},{z}");
        assert_eq!(world.get_block(x, y + 1, z), block::AIR, "{seed}");
        let mut ores = [0, 0];
        for i in x-6..=x+6 {
            for j in z..=z+6 {
                let top = world.height(i, j);
                for depth in 0..=4 {
                    match world.get_block(i, top-depth, j) {
                        block::COAL_ORE => ores[0] += 1,
                        block::IRON_ORE => ores[1] += 1,
                        _ => {}
                    }
                }
            }
        }
        assert!(ores[0] >= 56 && ores[1] >= 12, "{seed}: {ores:?}");
    }
}
