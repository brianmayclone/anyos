//! Caves in limestone: their shape, their lakes, what is found in them, bad
//! air and what lives there. Older lands keep the caves they had.
#![allow(dead_code)]
extern crate alloc;
#[path = "../../libs/libforger/src/tokamak.rs"]
mod tokamak;
#[path = "../../libs/libforger/src/reactor.rs"]
mod reactor;
#[path = "../../libs/libforger/src/research.rs"]
mod research;
#[path = "../../libs/libforger/src/inventory.rs"]
mod inventory;
#[path = "../../libs/libforger/src/diving.rs"]
mod diving;
#[path = "../../libs/libforger/src/survival.rs"]
mod survival;
#[path = "../../libs/libforger/src/lab.rs"]
mod lab;
#[path = "../../libs/libforger/src/archery.rs"]
mod archery;
#[path = "../../libs/libforger/src/angling.rs"]
mod angling;
#[path = "../../libs/libforger/src/fire.rs"]
mod fire;
#[path = "../../libs/libforger/src/hearth.rs"]
mod hearth;
#[path = "../../libs/libforger/src/block.rs"]
mod block;
#[path = "../../libs/libforger/src/circuit.rs"]
mod circuit;
#[path = "../../libs/libforger/src/life.rs"]
mod life;
#[path = "../../libs/libforger/src/math.rs"]
mod math;
#[path = "../../libs/libforger/src/noise.rs"]
mod noise;
#[path = "../../libs/libforger/src/plants.rs"]
mod plants;
#[path = "../../libs/libforger/src/physics.rs"]
mod physics;
#[path = "../../libs/libforger/src/machines.rs"]
mod machines;
#[path = "../../libs/libforger/src/sim.rs"]
mod sim;
#[path = "../../libs/libforger/src/weather.rs"]
mod weather;
#[path = "../../libs/libforger/src/land.rs"]
mod land;
#[path = "../../libs/libforger/src/relief.rs"]
mod relief;
#[path = "../../libs/libforger/src/world.rs"]
mod world;

use block::*;
use land::karst::{self, Find, Kind};
use life::{Person, Species};
use math::*;
use sim::Sim;
use world::{World, SEA_LEVEL};

const DT: f32 = 1.0 / 60.0;
type Cell = [i32; 3];

/// A world as older games made it: all of it is kept.
fn before(seed: u32, land: u8) -> World {
    let mut w = World::with_land(seed, land);
    w.lines.kept = land::kept::Kept::of(&(-600..600).map(|z| [-600, z, 1200]).collect::<Vec<_>>());
    w
}

/// A checksum over all blocks of some chunks.
fn sum(seed: u32, land: u8) -> u32 {
    let mut w = before(seed, land);
    let (x, z) = w.start;
    let mut sum = 0x811C_9DC5u32;
    for (i, j) in (-5..5).flat_map(|i| (-5..5).map(move |j| (i * 7, j * 7))) {
        let (cx, cz) = ((x >> 4) + i, (z >> 4) + j);
        w.generate_chunk(cx, cz);
        for n in 0..256 * 128 {
            let id = w.get_block(cx * 16 + n % 16, n / 256, cz * 16 + n / 16 % 16);
            sum = (sum ^ id as u32).wrapping_mul(0x0100_0193);
        }
    }
    sum
}

/// Taken before there was a second kind of caves.
const BEFORE: [[u32; 5]; 2] = [[3268076330, 2041287796, 2453574297, 2453574297, 2582329181], [2305524238, 3417179802, 710950831, 1908704407, 230068648]];

#[test]
fn older_lands_keep_every_block() {
    let sums = [42, 77_777].map(|seed| [0, 1, 2, 3, 4].map(|land| sum(seed, land)));
    assert_eq!(sums, BEFORE, "{sums:?}");
}

/// Finds around the start of a world, and where they are.
fn finds(w: &World, r: i32) -> Vec<std::sync::Arc<Find>> {
    (-r..r).flat_map(|i| (-r..r).map(move |j| (i, j))).filter_map(|(i, j)| w.lines.find(i * karst::WIDE, j * karst::WIDE)).collect()
}

fn world(seed: u32) -> World {
    World::with_land(seed, karst::SINCE)
}

/// The land around a find of some kind, and the find.
fn around(seed: u32, want: impl Fn(&Find) -> bool) -> (World, std::sync::Arc<Find>) {
    let mut w = world(seed);
    let f = finds(&w, 14).into_iter().find(|f| want(f)).expect("nothing found");
    w.ensure_chunks_around(f.at[0], f.at[2], 4);
    (w, f)
}

fn person([x, y, z]: Cell) -> Person {
    Person { id: 1, pos: [x as f32 + 0.5, y as f32, z as f32 + 0.5], ahead: [1.0, 0.0, 0.0], hand: AIR, mortal: false }
}

fn waters(w: &World, [x, _, z]: Cell) -> usize {
    (-40..40).flat_map(|i| (-40..40).map(move |j| (x + i, z + j))).map(|(x, z)| (6..52).filter(|y| w.get_block(x, *y, z) == WATER && *y <= w.natural(x, z)).count()).sum()
}

#[test]
fn caves_have_their_share_and_everything_in_them() {
    let mut w = world(42);
    let (x0, z0) = w.start;
    let begin = std::time::Instant::now();
    w.ensure_chunks_around(x0, z0, 14);
    println!("a chunk takes {:?}", begin.elapsed() / (29 * 29));
    let (mut rock, mut air, mut seen) = (0, 0, std::collections::BTreeMap::new());
    for (x, z) in (-220..220).flat_map(|x| (-220..220).map(move |z| (x0 + x, z0 + z))) {
        for y in 8..w.height(x, z).min(60) - 6 {
            let id = w.get_block(x, y, z);
            *(if is_solid(id) { &mut rock } else { &mut air }) += 1;
            *seen.entry(id).or_insert(0) += 1;
        }
    }
    let share = air as f32 / (air + rock) as f32;
    println!("{:.1} % free", share * 100.0);
    let mouths = |id| (-220..220).flat_map(|x| (-220..220).map(move |z| (x0 + x, z0 + z))).any(|(x, z)| (20..127).any(|y| w.get_block(x, y, z) == id));
    assert!(mouths(MOSS) && mouths(FERN), "nothing green at the mouths");
    (384..402).for_each(|id| println!("{id} {}: {}", name(id), seen.get(&id).unwrap_or(&0)));
    assert!((0.06..0.2).contains(&share), "{share}");
    for id in [LIMESTONE, FLOWSTONE, GUANO, GLOWCAP, DRIPSTONE, STALACTITE, STALAGMITE] {
        assert!(seen.contains_key(&id), "no {}", name(id));
    }
}

#[test]
fn all_kinds_are_found_and_stay_in_their_square() {
    for seed in [42, 7] {
        let w = world(seed);
        let all = finds(&w, 14);
        for kind in [Kind::Lake, Kind::Siphon, Kind::Den, Kind::Hearth, Kind::Grave, Kind::Crystals, Kind::Gas] {
            let n = all.iter().filter(|f| f.kind == kind).count();
            println!("{seed}: {n} {kind:?}");
            assert!(n > 2);
        }
        println!("{seed}: {} squares of 784", all.len());
        for f in &all {
            let square = |[x, _, z]: Cell| [x.div_euclid(karst::WIDE), z.div_euclid(karst::WIDE)];
            assert!(f.cells.keys().all(|c| square(*c) == square(f.at) && c[1] > 4), "{:?} at {:?}", f.kind, f.at);
        }
    }
}

#[test]
fn chunks_do_not_depend_on_their_order() {
    let (mut a, mut b) = (world(164), world(164));
    let (x, z) = a.start;
    let keys: Vec<_> = (-6..=6).flat_map(|i| (-6..=6).map(move |j| ((x >> 4) + i, (z >> 4) + j))).collect();
    keys.iter().for_each(|k| a.generate_chunk(k.0, k.1));
    keys.iter().rev().for_each(|k| b.generate_chunk(k.0, k.1));
    for (cx, cz) in keys {
        for n in 0..256 * 128 {
            let (x, y, z) = (cx * 16 + n % 16, n / 256, cz * 16 + n / 16 % 16);
            assert_eq!(a.get_block(x, y, z), b.get_block(x, y, z), "{x} {y} {z}");
        }
    }
}

#[test]
fn no_lake_leaks() {
    for seed in [42, 5] {
        let mut w = world(seed);
        for f in finds(&w, 9).iter().filter(|f| matches!(f.kind, Kind::Lake | Kind::Siphon)) {
            w.ensure_chunks_around(f.at[0], f.at[2], 3);
            for (&[x, y, z], _) in f.cells.iter().filter(|(_, id)| **id == WATER) {
                assert_eq!(w.get_block(x, y, z), WATER);
                for [a, b, c] in [[1, 0, 0], [-1, 0, 0], [0, 0, 1], [0, 0, -1], [0, -1, 0]] {
                    let id = w.get_block(x + a, y + b, z + c);
                    assert!(id == WATER || is_solid(id) && !is_shaped(id), "{seed}: {} beside {:?} {x} {y} {z}", name(id), f.kind);
                }
            }
        }
    }
}

#[test]
fn a_lake_runs_out_and_is_gone() {
    let (w, f) = around(42, |f| f.kind == Kind::Lake && f.at[1] > 24);
    let before = waters(&w, f.at);
    let mut sim = Sim::new(w);
    // A cellar beside and below the lake, and a hole towards it.
    let [x, y, z] = f.at;
    let mut far = 0;
    while f.cells.contains_key(&[x + far, y - 2, z]) {
        far += 1;
    }
    for (a, b, c) in (0..7).flat_map(|a| (-3..4).flat_map(move |b| (-9..-2).map(move |c| (a, c, b)))) {
        sim.world.set_block(x + far + 1 + a, y + b, z + c, AIR);
    }
    sim.dig([x + far, y - 3, z], [0.0; 3]);
    sim.dig([x + far - 1, y - 3, z], [0.0; 3]);
    (0..60 * 25).for_each(|_| drop(sim.step(&[], false, DT)));
    let after = waters(&sim.world, f.at);
    let cellar = (0..7).flat_map(|a| (-3..4).flat_map(move |b| (-9..-2).map(move |c| [x + far + 1 + a, y + c, z + b]))).filter(|c| sim.world.get_block(c[0], c[1], c[2]) == WATER).count();
    println!("{before} cells of water, {after} afterwards, {cellar} in the cellar");
    assert!(cellar > 20);
    assert!(after <= before && after + 3 >= before);
}

#[test]
fn bad_air_puts_torches_out() {
    let (mut w, f) = around(42, |f| f.kind == Kind::Gas);
    let [x, y, z] = f.at;
    assert!(w.lines.stale([x, y, z]) && w.lines.stale([x, y + 1, z]) && !w.lines.stale([x, y + 2, z]) && !w.lines.stale([x + 9, y, z]));
    w.set_block(x, y, z, TORCH);
    w.set_block(x + 1, y + 4, z, TORCH);
    let mut sim = Sim::new(w);
    (0..90).for_each(|_| drop(sim.step(&[person([x + 2, y, z])], false, DT)));
    assert_eq!(sim.world.get_block(x, y, z), TORCH_OUT);
    assert_eq!(sim.world.get_block(x + 1, y + 4, z), TORCH);
    // Nobody knew of bad air in an older land.
    assert!(!World::with_land(42, 4).lines.stale([x, y, z]));
}

#[test]
fn dripstone_falls_with_its_ceiling() {
    let (w, f) = around(42, |f| f.kind == Kind::Lake);
    let [x0, _, z0] = f.at;
    let hung = (-40..40).flat_map(|a| (-40..40).map(move |b| (x0 + a, z0 + b))).find_map(|(x, z)| (10..50).find(|y| hangs(w.get_block(x, *y, z)) && hangs(w.get_block(x, *y - 1, z)) && !hangs(w.get_block(x, *y + 1, z))).map(|y| [x, y, z]));
    let [x, y, z] = hung.expect("no stalactite");
    let mut sim = Sim::new(w);
    sim.dig([x, y + 1, z], [0.0; 3]);
    (0..30).for_each(|_| drop(sim.step(&[], false, DT)));
    assert!([y, y - 1].iter().all(|y| sim.world.get_block(x, *y, z) == AIR));
}

#[test]
fn graves_hold_what_the_dead_were_given() {
    let (w, f) = around(42, |f| f.kind == Kind::Grave);
    let mut sim = Sim::new(w);
    let found = sim.open_chest(1, f.at).expect("no chest");
    println!("{:?}", found.goods.iter().map(|(id, n)| (name(*id), n)).collect::<Vec<_>>());
    assert!(!found.goods.is_empty());
    assert!(sim.open_chest(1, f.at).is_none());
}

#[test]
fn bats_come_wake_and_never_enter_rock() {
    let (w, f) = around(42, |f| f.kind == Kind::Crystals);
    let mut sim = Sim::new(w);
    let who = [person(f.at)];
    let (mut most, mut flew, mut slept) = (0, 0, 0);
    for i in 0..60 * 60 {
        sim.step(&who, false, DT);
        let bats: Vec<_> = sim.life.creatures.iter().filter(|c| c.species == Species::Bat).collect();
        most = most.max(bats.len());
        for b in &bats {
            let [x, y, z] = b.pos.map(floor);
            assert!(!sim.world.is_solid(x, floor(b.pos[1] + 0.15), z), "bat in rock at {:?}, step {i}", b.pos);
            assert!((4..127).contains(&y));
            flew += (length(b.vel) > 1.0) as u32;
            slept += b.roosts() as u32;
        }
        if i == 2400 {
            sim.life.creatures.iter_mut().filter(|c| c.species == Species::Bat).for_each(|c| c.hurt = 0.0);
        }
    }
    println!("{most} bats, {flew} steps in the air, {slept} asleep");
    assert!(most > 2 && most < 13 && flew > 100 && slept > 1000);
}

#[test]
fn swimmers_stay_in_their_lake() {
    let (w, f) = around(42, |f| f.kind == Kind::Lake);
    let mut sim = Sim::new(w);
    let who = [person([f.at[0], f.at[1] + 2, f.at[2]])];
    let mut most = 0;
    for _ in 0..60 * 45 {
        sim.step(&who, false, DT);
        let all: Vec<_> = sim.life.creatures.iter().filter(|c| matches!(c.species, Species::Olm | Species::Blindfish)).collect();
        most = most.max(all.len());
        for c in all {
            let [x, y, z] = c.pos.map(floor);
            assert_eq!(sim.world.get_block(x, y, z), WATER, "{:?}", c.pos);
        }
    }
    assert!((2..=4).contains(&most), "{most}");
}

#[test]
fn nothing_of_it_is_in_the_campaign() {
    let (w, _) = around(42, |f| f.kind == Kind::Lake);
    let old = World::with_land(42, 4);
    assert!(finds(&old, 14).is_empty());
    let mut sim = Sim::new(old);
    let (x, z) = sim.world.start;
    sim.world.ensure_chunks_around(x, z, 3);
    (0..60 * 20).for_each(|_| drop(sim.step(&[person([x, 14, z])], true, DT)));
    assert!(sim.life.creatures.iter().all(|c| !c.species.is_adrift()));
    assert!(w.land > 4);
}

#[test]
fn volcanoes_stand_on_firm_ground_without_finds() {
    let mut w = World::with_land(164, land::NEWEST);
    let v = (-3..=3).flat_map(|a| (-3..=3).map(move |b| (a * 768, b * 768))).find_map(|(x, z)| w.lines.volcano(x, z)).expect("a volcano");
    let [vx, y, vz] = v.pos;
    w.ensure_chunks_around(vx, vz, 7);
    let foot = land::volcano::FOOT;
    let (mut below, mut lava) = (0, 0);
    for (x, z) in (vx - foot..=vx + foot).flat_map(|x| (vz - foot..=vz + foot).map(move |z| (x, z))).filter(|(x, z)| v.far(*x, *z) < foot as f32) {
        for h in 6..w.natural(x, z) {
            let open = w.get_block(x, h, z);
            assert!(open != AIR || h <= y - 26, "a hole in the slope at {x} {h} {z}");
            below += (open == AIR) as usize;
            lava += (open == LAVA && h <= land::volcano::LAKE) as usize;
        }
        if let Some(find) = w.lines.find(x, z) {
            assert!(v.far(find.at[0], find.at[2]) > foot as f32, "{:?} below a volcano", find.kind);
        }
    }
    assert!(below > 1000 && lava > 100, "{below} {lava}");
}

#[test]
fn bad_air_is_what_somebody_dies_of() {
    for (stuffy, cause) in [(true, survival::Cause::Air), (false, survival::Cause::Drowned)] {
        let mut v = survival::Vitals::new(true);
        v.stuffy = stuffy;
        assert!((0..60_000).any(|_| v.step(20.0, true, false, true)));
        assert_eq!(v.dead, Some(cause));
    }
}

#[test]
fn full_blocks_lie_around_as_small_blocks() {
    // Whatever is a cube in the ground is one in the bag and in the grass.
    for id in [LIMESTONE, FLOWSTONE, MOSS, GUANO, BASALT, OBSIDIAN, WOOLS, CONCRETE] {
        assert!(!is_thing(id) && !is_shaped(id), "{}", name(id));
    }
    assert!(is_thing(GLOWCAP));
}

#[test]
fn the_sun_shines_into_lakes_but_not_into_caves() {
    let mut w = world(42);
    let (x0, z0) = w.start;
    w.ensure_chunks_around(x0, z0, 14);
    let (mut dark, mut bright) = (0, 0);
    for (x, z) in (-200..200).step_by(3).flat_map(|x| (-200..200).step_by(3).map(move |z| (x0 + x, z0 + z))) {
        for y in 8..=SEA_LEVEL {
            if w.get_block(x, y, z) != WATER || w.get_block(x, y + 1, z) == WATER {
                continue;
            }
            let eye = [x as f32 + 0.5, y as f32 + 0.3, z as f32 + 0.5];
            let [surface, open] = w.daylight_below(eye);
            assert_eq!(surface, (y + 1) as f32);
            // Some shafts are open up to the sky.
            let shut = (-3..=3).step_by(3).all(|i| (-3..=3).step_by(3).all(|j| w.top(x + i, z + j) > y + 8));
            if shut {
                assert_eq!(open, 0.0, "{eye:?}");
                dark += 1;
            } else if y == SEA_LEVEL && w.top(x, z) == SEA_LEVEL {
                assert!(open > 0.1, "{eye:?}");
                bright += (open > 0.7) as i32;
            }
        }
    }
    assert!(dark > 10 && bright > 100, "{dark} {bright}");
}
