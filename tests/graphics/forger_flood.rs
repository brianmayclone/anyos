//! The lower houses, their dams and the towns of the seventh chapter.
//! Run: sh tests/graphics/forger_host.sh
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
#[path = "../../libs/libforger/src/life/homes.rs"]
mod homes;

use block::{AIR, CONCRETE, DIRT, FENCE, SAND, SANDBAG, STONE};
use land::shore::{self, Yard, DEEP, LONG};
use land::town;
use world::flood::{Sheet, REACH};
use world::{dam, World, SEA_LEVEL};

const SEEDS: [u32; 5] = [1, 43, 164, 2024, 77_777];

fn world(seed: u32) -> World {
    let of = land::for_story(seed);
    World::with_land(of.seed, of.land)
}

fn laid(seed: u32, which: usize) -> (World, Yard) {
    let mut w = world(seed);
    let yard = shore::yards(&w.lines)[which];
    let [x, _, z] = yard.middle();
    w.ensure_chunks_around(x, z, 4);
    w.lay(&yard.cells());
    (w, yard)
}

fn way(w: &World, yard: &Yard) -> Option<Vec<[i32; 2]>> {
    let (a, b) = (yard.at(-14, -14, 0), yard.at(LONG + 14, DEEP + 14, 0));
    let from = [a[0].min(b[0]), a[2].min(b[2])];
    let goals: Vec<_> = yard.huts().iter().flat_map(|h| h.ring().collect::<Vec<_>>()).collect();
    dam::weakest(&|c| w.get_block(c[0], c[1], c[2]), from, [(a[0] - b[0]).abs() + 1, (a[2] - b[2]).abs() + 1], &goals)
}

/// Close the way of the water again and again, like somebody who follows the
/// pointer. How many blocks it took comes out.
fn close(w: &mut World, yard: &Yard, id: block::Id) -> usize {
    let huts: std::collections::BTreeSet<[i32; 2]> = yard.huts().iter().flat_map(|h| h.ring().collect::<Vec<_>>()).collect();
    // Two rows around everything, two blocks high.
    let mut n = 0;
    for (a, b) in (-1..=LONG).flat_map(|a| (0..=DEEP + 1).map(move |b| (a, b))) {
        let rim = a <= 0 || a >= LONG - 1 || b <= 1 || b >= DEEP;
        let c = yard.at(a, b, 0);
        if rim && !huts.contains(&[c[0], c[2]]) {
            for y in [SEA_LEVEL + 1, SEA_LEVEL + 2] {
                if w.get_block(c[0], y, c[2]) != id {
                    w.set_block(c[0], y, c[2], id);
                    n += 1;
                }
            }
        }
    }
    n
}

#[test]
fn three_villages_have_houses_the_river_reaches() {
    for seed in SEEDS {
        let w = world(seed);
        let yards = shore::yards(&w.lines);
        assert_eq!(yards.len(), shore::YARDS, "{seed}");
        for (i, y) in yards.iter().enumerate() {
            let (w, yard) = laid(seed, i);
            assert_eq!(*y, yard);
            let wet = |a, b| {
                let c = yard.at(a, b, SEA_LEVEL);
                w.get_block(c[0], c[1], c[2]) == block::WATER
            };
            let water = (0..LONG).filter(|a| wet(*a, -2)).count();
            let steps: Vec<_> = yard.huts().iter().map(|h| h.at(0, -3, 0)).collect();
            let sheet = Sheet::new(&w, [yard.middle()[0] - 24, yard.middle()[2] - 24], [49; 2]);
            let reached = steps.iter().filter(|c| sheet.corners(c[0], c[2]).is_some()).count();
            println!("{seed} stop {} at {:?} water {water} reached {reached}", yard.stop, yard.middle());
            assert!(water >= 16 && reached == 3, "{seed} {i}: {water} {reached}");
            assert!(way(&w, &yard).is_some());
            let (rooms, lacks) = homes::around(&w, yard.middle(), 44, &[]);
            assert_eq!((rooms.len(), lacks.len()), (3, 0), "{lacks:?}");
        }
    }
}

#[test]
fn a_dam_of_two_rows_holds_and_one_gap_is_enough() {
    for seed in SEEDS {
        let (mut w, yard) = laid(seed, 0);
        let n = close(&mut w, &yard, SANDBAG);
        println!("{seed}: {n} sandbags");
        assert!(way(&w, &yard).is_none(), "{seed}: {:?}", way(&w, &yard));
        for b in 0..=1 {
            let c = yard.at(9, b, 0);
            w.set_block(c[0], SEA_LEVEL + 1, c[2], AIR);
        }
        let through = way(&w, &yard).unwrap();
        let gap = dam::gap(&|c| w.get_block(c[0], c[1], c[2]), &through).unwrap();
        assert!((0..=1).any(|b| gap == [yard.at(9, b, 0)[0], yard.at(9, b, 0)[2]]), "{gap:?}");
    }
}

#[test]
fn material_and_thickness_count() {
    // Water west of x = 0, dry land to the east.
    let through = |id: block::Id, thick: i32, high: i32| {
        let get = |[x, y, _]: [i32; 3]| match () {
            _ if y <= SEA_LEVEL => if x < 0 { block::WATER } else { DIRT },
            _ if (0..thick).contains(&x) && y <= SEA_LEVEL + high => id,
            _ => AIR,
        };
        dam::weakest(&get, [-3, 0], [24, 3], &[[18, 1]]).is_some()
    };
    assert!(through(AIR, 0, 0) && through(DIRT, 2, 2) && !through(DIRT, 3, 2) && through(SAND, 5, 2));
    assert!(through(STONE, 1, 2) && !through(STONE, 2, 2) && through(STONE, 3, 1));
    assert!(through(SANDBAG, 1, 2) && !through(SANDBAG, 2, 2) && !through(SANDBAG, 3, 1));
    assert!(through(FENCE, 9, 2), "water runs between posts");
    assert!(!through(CONCRETE, 1, 2) && through(CONCRETE, 1, 1));
}

#[test]
fn two_villages_have_room_to_grow() {
    for seed in SEEDS {
        for stop in [1, 2] {
            let mut w = world(seed);
            let houses = town::houses(&w.lines, stop);
            let [x, _, z] = w.lines.village(stop).unwrap();
            println!("{seed} stop {stop}: {} houses", houses.len());
            assert_eq!(houses.len(), town::HOUSES, "{seed} {stop}");
            w.ensure_chunks_around(x, z, 9);
            for (h, deep) in &houses {
                w.lay(&h.clear());
                w.lay(&h.cells(*deep));
                assert!(h.ring().all(|[x, z]| w.lines.bed(x, z).is_none()), "on the rails");
            }
            let (rooms, lacks) = homes::around(&w, [x, h_of(&houses), z], 140, &[]);
            assert_eq!((rooms.len(), lacks.len()), (town::HOUSES, 0), "{seed} {stop} {lacks:?}");
        }
    }
}

fn h_of(houses: &[(land::cabin::Cabin, i32)]) -> i32 {
    houses.iter().map(|h| h.0.middle[1]).sum::<i32>() / houses.len() as i32
}

#[test]
fn the_river_takes_a_bridge_and_leaves_the_banks() {
    for seed in SEEDS {
        let w = world(seed);
        let gone = w.lines.washed(2);
        assert_eq!(gone.len(), 18 * 5 * 4, "{seed}");
        let rails = gone.iter().filter(|c| w.lines.planned(**c).is_some()).count();
        assert_eq!(rails, 18, "{seed}: the rails lie on it");
    }
}

#[test]
fn what_is_swept_is_gone_even_if_players_built_it() {
    let mut w = World::new(164);
    w.ensure_chunks_around(0, 0, 1);
    w.set_block(2, 90, 2, STONE);
    w.lay(&[([2, 90, 2], AIR)]);
    assert_eq!(w.get_block(2, 90, 2), STONE);
    w.sweep(&[([2, 90, 2], AIR)]);
    assert_eq!(w.get_block(2, 90, 2), AIR);
}
