//! The town at the ford, without a window. `FORGER_MAP=file.ppm` also draws
//! it from above in its five ages.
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


use land::ford::{self, Ford, Role, PLOTS};
use land::city;
use world::{World, SEA_LEVEL};

fn place(seed: u32) -> World {
    let mut world = World::with_land(seed, land::NEWEST);
    world.found_cities(&Vec::new());
    world
}

fn aged(seed: u32, age: f32) -> World {
    let mut world = place(seed);
    let mut town: Ford = (**world.lines.ford.as_ref().unwrap()).clone();
    town.grow(age);
    world.lines.ford = Some(town.into());
    world
}

#[test]
fn every_world_has_one_at_a_good_place() {
    for seed in (1..=24).chain([77_777, 123_456, 0xDEAD_BEEF]) {
        let world = World::with_land(seed, land::NEWEST);
        let mut lines = world.lines;
        lines.cities = city::find(&lines).into_iter().map(Into::into).collect();
        let begin = std::time::Instant::now();
        let town = ford::find(&lines, None, None);
        let took = begin.elapsed();
        let home = land::line::stop(lines.of, 0, 0).pos;
        let town = town.unwrap_or_else(|| panic!("no town in {seed}"));
        let far = [town.pos[0] - home[0], town.pos[2] - home[2]];
        println!("{seed}: {far:?} in {took:?}");
        let lake = lines.cove().unwrap().pos;
        assert!((lake[0] - town.pos[0]).abs().max((lake[2] - town.pos[2]).abs()) >= 900);
    }
}

fn look(world: &mut World, [x, z]: [i32; 2]) -> (i32, block::Id) {
    world.generate_chunk(x >> 4, z >> 4);
    (1..250).rev().map(|y| (y, world.get_block(x, y, z))).find(|(_, id)| *id != block::AIR).unwrap()
}

#[test]
fn the_ford_can_be_waded_and_every_house_entered() {
    for seed in [44, 164, 7] {
        let mut world = aged(seed, 1.0);
        let town = world.lines.ford.clone().unwrap();
        let mut last = None;
        for v in -60..31 {
            let [x, z] = town.world([0, v]);
            world.generate_chunk(x >> 4, z >> 4);
            let y = (1..200).rev().find(|y| block::is_solid(world.get_block(x, *y, z))).unwrap();
            assert!(y >= SEA_LEVEL - 1, "{seed}: {y} at {v}");
            assert!(last.is_none_or(|l: i32| (l - y).abs() <= 1), "{seed}: step at {v}");
            last = Some(y);
        }
        for (n, p) in PLOTS.iter().enumerate().filter(|(n, _)| town.eras[*n] > 0) {
            // The corner with the lowest numbers and the sides tell where its front may be.
            let (from, size) = town.ground(n);
            let doors = (from[0]..from[0] + size[0]).flat_map(|x| (from[1]..from[1] + size[1]).map(move |z| [x, z]));
            let open = doors.filter(|[x, z]| {
                world.generate_chunk(x >> 4, z >> 4);
                let edge = *x == from[0] + 1 || *z == from[1] + 1 || *x == from[0] + size[0] - 2 || *z == from[1] + size[1] - 2;
                edge && (1..=2).all(|up| !block::is_solid(world.get_block(*x, town.pos[1] + up, *z))) && block::is_solid(world.get_block(*x, town.pos[1], *z))
            });
            assert!(open.count() > 0, "{seed}: no way into {n} {:?}", p.role);
        }
    }
}

#[test]
fn houses_keep_their_place_and_never_touch() {
    let world = aged(44, 9.0);
    let town = world.lines.ford.clone().unwrap();
    let all: Vec<_> = (0..PLOTS.len()).map(|n| town.ground(n)).collect();
    for (i, a) in all.iter().enumerate() {
        for (k, b) in all[..i].iter().enumerate() {
            let apart = (0..2).any(|n| a.0[n] + a.1[n] <= b.0[n] + 1 || b.0[n] + b.1[n] <= a.0[n] + 1);
            assert!(apart, "{i} and {k}: {a:?} {b:?}");
        }
    }
    assert!(town.eras.iter().all(|e| *e == ford::LAST));
    assert_eq!(PLOTS[0].role, Role::Hall);
}

#[test]
fn it_grows_house_by_house_and_is_kept() {
    let mut world = place(44);
    let town = world.lines.ford.clone().unwrap();
    assert!(town.eras[0] == 1 && town.eras.iter().any(|e| *e == 0));
    let wait = |world: &mut World, people: &[[f32; 3]], seconds: i32| (0..seconds).for_each(|_| world.build_cities(people, 1.0));
    wait(&mut world, &[], 20_000);
    let dark = world.lines.ford.clone().unwrap();
    assert!(dark.eras.iter().all(|e| *e <= 2) && dark.eras.contains(&2), "{:?}", dark.eras);
    // Somebody stands in the inn, and somebody else has changed the smithy.
    let at = |n: usize| {
        let (from, size) = town.ground(n);
        [from[0] + size[0] / 2, from[1] + size[1] / 2]
    };
    world.towns.insert([0; 3], 1.0);
    let [x, z] = at(3);
    world.generate_chunk(x >> 4, z >> 4);
    world.set_block(x, town.pos[1] + 2, z, block::BRICK);
    let guest = [at(2)[0] as f32, town.pos[1] as f32 + 1.0, at(2)[1] as f32];
    wait(&mut world, &[guest], 20_000);
    let bright = world.lines.ford.clone().unwrap();
    for (n, era) in bright.eras.iter().enumerate() {
        assert_eq!(*era, if n == 2 || n == 3 { dark.eras[n] } else { ford::LAST }, "house {n}");
    }
    let rows = world.city_rows();
    let mut again = World::with_land(44, land::NEWEST);
    again.found_cities(&rows);
    let back = again.lines.ford.clone().unwrap();
    assert!(back.eras == bright.eras && (back.age - bright.age).abs() < 0.002);
    // A guest who only hears the news sees the same.
    let mut guest = place(44);
    guest.hear_of_city(&world.sites.news.clone());
    assert_eq!(guest.lines.ford.as_ref().unwrap().eras, bright.eras);
}

#[test]
fn an_older_world_gets_it_where_nobody_is() {
    let first = place(44).lines.ford.clone().unwrap().pos;
    let mut old = World::with_land(44, land::NEWEST);
    let taken = land::clearing::Taken::new(&old.lines, [(first[0] + 200, 70, first[2])].into_iter(), [].into_iter());
    old.found_late(&taken);
    let second = old.lines.ford.clone().unwrap();
    assert!((second.pos[0] - first[0] - 200).abs().max((second.pos[2] - first[2]).abs()) > 400, "{:?} {first:?}", second.pos);
    assert!(old.lines.cities.is_empty());
    // It is at the same place the next time, with nothing in the way, and no city comes up.
    let mut again = World::with_land(44, land::NEWEST);
    again.found_cities(&old.city_rows());
    assert!(again.lines.cities.is_empty());
    let town = again.lines.ford.clone().unwrap();
    assert!(town.pos == second.pos && town.eras == second.eras && town.world([5, 9]) == second.world([5, 9]));
}

#[test]
fn a_map() {
    let Ok(file) = std::env::var("FORGER_MAP") else { return };
    let (wide, high) = (300, 290);
    let mut out = vec![0u8; (wide * 3 * high * 2 * 3) as usize];
    for (n, age) in [1.0, 2.9, 3.9, 4.9, 9.0].into_iter().enumerate() {
        let mut world = aged(std::env::var("SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(44), age);
        let town = world.lines.ford.clone().unwrap();
        for (a, b) in (0..high).flat_map(|b| (0..wide).map(move |a| (a, b))) {
            let (y, id) = look(&mut world, town.world([a - wide / 2, 190 - b]));
            let c = if id == block::WATER { (0.14, 0.27, 0.6) } else { block::block_color(id, true, false) };
            let light = 0.75 + (y - town.pos[1]) as f32 * 0.018;
            let at = (((b + n as i32 / 3 * high) * wide * 3 + a + n as i32 % 3 * wide) * 3) as usize;
            [c.0, c.1, c.2].iter().enumerate().for_each(|(i, v)| out[at + i] = (v * light * 255.0).clamp(0.0, 255.0) as u8);
        }
    }
    let mut all = format!("P6\n{} {}\n255\n", wide * 3, high * 2).into_bytes();
    all.extend(out);
    std::fs::write(file, all).unwrap();
}
