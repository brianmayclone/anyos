//! Sunflowers lead from the first village to the still lake.

extern crate std;
use alloc::vec::Vec;

use crate::block;
use crate::land::kept::Kept;
use crate::land::wayside::trace;
use crate::land::{for_story, Lines};
use crate::math::sqrt;
use crate::world::SEA_LEVEL;
use crate::snapshot::fresh_world;
use crate::world::World;

fn world(seed: u32, land: u8) -> World {
    let mut save = fresh_world(seed, land, true);
    save.summary.id = "new".into();
    save.world()
}

/// Columns with a sunflower in the chunks around a place.
fn flowers(world: &mut World, [x, z]: [i32; 2], chunks: i32) -> Vec<[i32; 3]> {
    let mut all = Vec::new();
    for (cx, cz) in (-chunks..=chunks).flat_map(|a| (-chunks..=chunks).map(move |b| ((x >> 4) + a, (z >> 4) + b))) {
        world.generate_chunk(cx, cz);
        let cells = (0..256).map(|i| (cx * 16 + i % 16, cz * 16 + i / 16));
        all.extend(cells.flat_map(|(x, z)| (60..140).map(move |y| [x, y, z])).filter(|c| world.get_block(c[0], c[1], c[2]) == block::SUNFLOWER));
    }
    all
}

#[test]
fn it_leads_from_the_first_village_to_the_lake() {
    for seed in [42, 7, 900, 1234, 5000, 77] {
        let of = for_story(seed);
        let world = world(of.seed, of.land);
        let home = world.lines.home().unwrap();
        let began = std::time::Instant::now();
        let to = world.lines.cove().unwrap().field();
        let way = trace(&world.lines).unwrap();
        let took = began.elapsed();
        let far = |a: [f32; 2], b: [f32; 2]| sqrt((a[0] - b[0]) * (a[0] - b[0]) + (a[1] - b[1]) * (a[1] - b[1]));
        let long: f32 = way.windows(2).map(|p| far(p[0], p[1])).sum();
        let straight = far([home[0], home[2]].map(|v| v as f32), to.map(|v| v as f32));
        let wet = way.iter().filter(|p| world.lines.height(p[0] as i32, p[1] as i32) <= SEA_LEVEL).count();
        std::println!("{seed}: {straight:.0} straight, {long:.0} long, wet {wet} of {} in {took:?}", way.len());
        assert!(long < straight * 2.2 + 200.0);
        assert!(wet * 4 < way.len(), "{seed}: {wet} of {}", way.len());
    }
}

#[test]
fn from_group_to_group_one_sees_the_next() {
    for seed in (0..8).map(|i| i * 37 + 3) {
        let of = for_story(seed);
        let mut world = world(of.seed, of.land);
        let way = trace(&world.lines).unwrap();
        let (mut last, mut gone, mut worst, mut all) = (0.0, 0.0, 0.0f32, Vec::new());
        for p in way.windows(2) {
            gone += sqrt((p[1][0] - p[0][0]) * (p[1][0] - p[0][0]) + (p[1][1] - p[0][1]) * (p[1][1] - p[0][1]));
            let at = p[1].map(|v| v as i32);
            let near = flowers(&mut world, at, 0).len();
            all.push(near);
            if near >= 3 {
                worst = worst.max(gone - last);
                last = gone;
            }
            world.chunks.clear();
        }
        let third = all.len() / 3;
        let [first, end] = [&all[..third], &all[all.len() - third..]].map(|a| a.iter().sum::<usize>() as f32 / third as f32);
        std::println!("{seed}: widest gap {worst:.0} of {gone:.0}, {first:.1} in a chunk at first and {end:.1} at the end");
        assert!(end > first * 2.0 && worst < 110.0);
    }
}

#[test]
fn nothing_comes_up_where_somebody_has_changed_something() {
    let of = for_story(42);
    let mut old = fresh_world(of.seed, of.land, true);
    old.summary.id = "old".into();
    let mut world = old.world();
    let to = world.lines.cove().unwrap().field();
    let at = [to[0] + 100, to[1] - 100];
    let before = flowers(&mut world, at, 6);
    let one = *before.iter().find(|c| !world.lines.cove().unwrap().firm(c[0], c[2])).expect("some grow here");
    old.trodden = None;
    old.modifications.insert((one[0], 200, one[2]), block::BRICK);
    let mut world = old.world();
    let after = flowers(&mut world, at, 6);
    let near = |c: &[i32; 3]| (c[0] >> 4) - (one[0] >> 4) == 0 && (c[2] >> 4) - (one[2] >> 4) == 0;
    assert!(after.len() < before.len() && after.iter().filter(|c| near(c)).count() < before.iter().filter(|c| near(c)).count());
    // What somebody does later changes nothing of it.
    let rows = old.trodden.clone().unwrap();
    old.modifications.insert((one[0] + 64, 200, one[2]), block::BRICK);
    let mut later = old.world();
    assert_eq!(old.trodden, Some(rows));
    assert_eq!(flowers(&mut later, at, 6), after);
}

#[test]
fn free_worlds_have_more_of_them_the_nearer_the_lake_is() {
    for (seed, land) in [(3, 0), (5, 5), (9, 9), (21, 9)] {
        let mut world = world(seed, land);
        let to = world.lines.cove().unwrap().field();
        let ring = |world: &mut World, far: f32| (0..16).map(|i| {
            let (s, c) = crate::math::sin_cos(i as f32 * 0.3927);
            flowers(world, [to[0] + (s * far) as i32, to[1] + (c * far) as i32], 1).len()
        }).sum::<usize>();
        let all = [170.0, 330.0, 560.0, 900.0].map(|far| ring(&mut world, far));
        std::println!("{seed} of land {land}: {all:?}");
        assert!(all[0] > all[1] && all[0] + all[1] > (all[2] + all[3]) * 3 / 2, "{seed} of land {land}: {all:?}");
    }
}

#[test]
fn the_lake_is_on_both_maps() {
    use crate::land::{atlas::Atlas, Map};
    for (seed, land) in [(7, 0), (42, 4), (42, 8), (9, 9)] {
        let world = world(seed, land);
        let [x, _, z] = world.lake().unwrap();
        let middle = [x, z + 33];
        let water = |lake| Map::new(world.lines.of, lake).outlook(middle[0], middle[1]).kind == 1.0;
        assert!(water(world.lake()) && !water(None), "land {land}");
        let side = 32;
        let color = |lines: &Lines| {
            let mut atlas = Atlas::new(lines, middle, 64, side);
            while atlas.row() {}
            let c = atlas.colors()[(side / 2 * side + side / 2) as usize];
            [c >> 16 & 255, c >> 8 & 255, c & 255]
        };
        let [with, without] = [color(&world.lines), color(&Lines::with_lake(world.lines.of, None))];
        assert!(with[2] > with[0] + 40 && with != without, "land {land}: {with:?} {without:?}");
    }
}

/// The far land keeps chunks from region to region as long as this stays.
#[test]
fn land_with_and_without_flowers_is_never_taken_for_the_same() {
    let of = for_story(42);
    let mut fresh = fresh_world(of.seed, of.land, true);
    fresh.summary.id = "new".into();
    let mut with = fresh.world();
    let to = with.lines.cove().unwrap().field();
    let at = [to[0] + 100, to[1] - 100];
    let [x, _, z] = *flowers(&mut with, at, 6).iter().find(|c| !with.lines.cove().unwrap().firm(c[0], c[2])).unwrap();
    let mut old = fresh_world(of.seed, of.land, true);
    old.summary.id = "old".into();
    (old.lake, old.trodden) = (with.lake(), Some([[x >> 4, z >> 4, 1]].into()));
    let without = old.world();
    assert_ne!(with.made(), without.made());
    assert_eq!(without.made(), old.world().made());
    for order in [[&with, &without], [&without, &with]] {
        let [first, second] = order.map(|world| {
            let mut far = world.made().again();
            far.lines.trodden = Kept::of(&world.lines.trodden.within([(x >> 4) - 1, (z >> 4) - 1], 3));
            flowers(&mut far, [x, z], 0).len()
        });
        assert_eq!(first > second, core::ptr::eq(order[0], &with), "{first} {second}");
    }
}

#[test]
fn a_lake_beyond_all_reach_has_flowers_but_no_way() {
    let of = for_story(42);
    let mut save = fresh_world(of.seed, of.land, true);
    save.summary.id = "odd".into();
    save.lake = Some([i32::MAX / 4, SEA_LEVEL + 1, i32::MIN / 4]);
    let mut world = save.world();
    assert!(trace(&world.lines).is_none());
    let to = world.lines.cove().unwrap().field();
    flowers(&mut world, to, 1);
}

#[test]
fn the_town_of_an_older_world_stays_where_it_was_found() {
    let of = Origin { seed: 44, land: crate::land::NEWEST };
    let first = { let mut w = World::with_land(of.seed, of.land); w.found_cities(&Default::default()); w.lines.ford.clone().expect("a town").pos };
    let mut old = fresh_world(of.seed, of.land, true);
    old.summary.id = "old".into();
    old.cities = None;
    old.modifications.insert((first[0] + 200, 70, first[2]), block::BRICK);
    let found = old.world().lines.ford.clone().expect("a place for it").pos;
    assert_ne!(found, first);
    // The changes have gone over to the world by now.
    assert!(old.modifications.is_empty());
    assert_eq!(old.world().lines.ford.clone().expect("still there").pos, found);
}
