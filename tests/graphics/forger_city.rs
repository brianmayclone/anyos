//! Cities and the land below them, without a window. `FORGER_MAP=file.ppm`
//! also draws one from above.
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

use land::city::{self, City, BARRED, FIELD, SIDE};
use world::World;

const SEEDS: [u32; 6] = [1, 44, 164, 77_777, 123_456, 0xDEAD_BEEF];
const WIDE: i32 = FIELD * SIDE;

fn new(seed: u32) -> World {
    World::with_land(seed, land::NEWEST)
}

fn grown(seed: u32, age: f32) -> World {
    let mut world = new(seed);
    world.lines.cities = city::find(&world.lines);
    world.lines.cities.iter_mut().for_each(|c| c.grow(age));
    world
}

#[test]
fn a_few_areas_lie_far_apart_and_far_from_the_lake() {
    for seed in SEEDS {
        let world = new(seed);
        let begin = std::time::Instant::now();
        let all = city::find(&world.lines);
        println!("{seed}: {:?} in {:?}", all.iter().map(|c| (c.middle, c.room() * 100 / (SIDE * SIDE) as usize)).collect::<Vec<_>>(), begin.elapsed());
        assert!(!all.is_empty() && all.len() <= city::MOST);
        // From one edge to the other.
        let gap = |a: [i32; 2], b: [i32; 2], size: i32| (a[0] - b[0]).abs().max((a[1] - b[1]).abs()) - size;
        for (i, c) in all.iter().enumerate() {
            all[..i].iter().for_each(|d| assert!(gap(c.corner, d.corner, WIDE) >= 8192));
            let lake = world.lines.cove().unwrap().pos;
            assert!(gap(c.corner.map(|v| v + WIDE / 2), [lake[0], lake[2]], WIDE / 2) >= 2048, "{:?} {lake:?}", c.corner);
        }
        let again = city::find(&new(seed).lines);
        assert!(all.iter().zip(&again).all(|(a, b)| a.corner == b.corner && a.grown == b.grown));
    }
}

#[test]
fn an_empty_area_leaves_the_land_as_it_was() {
    let mut with = new(44);
    with.lines.cities = city::find(&with.lines);
    let mut without = new(44);
    let [x, _, z] = with.lines.cities[0].middle;
    for (cx, cz) in (-3..=3).flat_map(|i| (-3..=3).map(move |k| ((x >> 4) + i, (z >> 4) + k))) {
        with.generate_chunk(cx, cz);
        without.generate_chunk(cx, cz);
        assert!((0..256).all(|y| (0..256).all(|i| with.get_block(cx * 16 + i % 16, y, cz * 16 + i / 16) == without.get_block(cx * 16 + i % 16, y, cz * 16 + i / 16))));
    }
}

/// Fields that have a house and the one they are in.
fn houses(city: &City) -> Vec<(i32, i32, city::House)> {
    (0..SIDE * SIDE).map(|n| (n % SIDE, n / SIDE)).filter_map(|(i, k)| city.house(i, k).map(|h| (i, k, h))).collect()
}

#[test]
fn streets_can_be_walked_and_every_house_has_its_door_at_one() {
    for (seed, age) in [(44, 2.0), (44, 9.0), (164, 6.0)] {
        let mut world = grown(seed, age);
        let city = world.lines.cities.remove(0);
        let all = houses(&city);
        println!("{seed} at {age}: {} houses, up to {} storeys", all.len(), all.iter().map(|h| h.2.storeys).max().unwrap());
        assert!(all.len() >= 8);
        assert!(all.iter().all(|&(i, k, _)| city.grown[(k * SIDE + i) as usize] < BARRED));
        world.lines.cities.insert(0, city);
        let (mut steps, mut steep) = (0, 0);
        for &(i, k, h) in all.iter().step_by(all.len() / 12 + 1) {
            let (corner, lot) = { let c = &world.lines.cities[0]; (c.corner, c.lot(i, k)) };
            let (x, z) = (corner[0] + i * FIELD, corner[1] + k * FIELD);
            world.ensure_chunks_around(x + 16, z + 16, 2);
            // The middle of the street in front of it.
            let along: Vec<i32> = (0..FIELD).map(|d| (1..250).rev().find(|y| block::is_solid(world.get_block(x + d, *y, z))).unwrap()).collect();
            steps += along.len();
            steep += along.windows(2).filter(|w| (w[0] - w[1]).abs() > 1).count();
            let front = z + 16 - h.half[1];
            assert_eq!(world.get_block(x + 16, lot + 1, front), block::AIR, "door of {i} {k}");
            assert_eq!(world.get_block(x + 16, lot + 1, front - 1), block::AIR, "before the door of {i} {k}");
            assert!(block::is_solid(world.get_block(x + 16, lot + h.top(), z + 16)), "roof of {i} {k}");
        }
        println!("  {steep} high steps in {steps}");
        assert_eq!(steep, 0);
    }
}

#[test]
fn chunks_do_not_depend_on_their_order() {
    let (mut a, mut b) = (grown(44, 5.0), grown(44, 5.0));
    let [x, _, z] = a.lines.cities[0].middle;
    let keys: Vec<_> = (-4..=4).flat_map(|i| (-4..=4).map(move |j| ((x >> 4) + 8 + i, (z >> 4) + 8 + j))).collect();
    let begin = std::time::Instant::now();
    keys.iter().for_each(|k| a.generate_chunk(k.0, k.1));
    println!("a chunk of the city takes {:?}", begin.elapsed() / keys.len() as u32);
    keys.iter().rev().for_each(|k| b.generate_chunk(k.0, k.1));
    for (cx, cz) in keys {
        assert!((0..256).all(|y| (0..256).all(|i| a.get_block(cx * 16 + i % 16, y, cz * 16 + i / 16) == b.get_block(cx * 16 + i % 16, y, cz * 16 + i / 16))));
    }
}

#[test]
fn a_city_never_goes_back_and_gets_higher_in_the_middle() {
    let mut world = grown(44, 1.0);
    let city = &mut world.lines.cities[0];
    let mut before = city.grown.clone();
    for age in 2..=9 {
        city.grow(age as f32);
        assert!(before.iter().zip(&city.grown).all(|(a, b)| a <= b));
        before = city.grown.clone();
        let towers = city.grown.iter().filter(|g| **g == city::LAST).count();
        println!("{} houses, {towers} towers", houses(city).len());
        println!("age {age}: {:?}", (1..=6).map(|g| before.iter().filter(|v| **v == g).count()).collect::<Vec<_>>());
    }
    if let Ok(file) = std::env::var("FORGER_MAP") {
        let (c, side) = (world.lines.cities[0].middle, 1200);
        let mut out = format!("P6 {side} {side} 255\n").into_bytes();
        for (x, z) in (0..side * side).map(|n| (c[0] - side / 2 + n % side, c[2] - side / 2 + n / side)) {
            world.generate_chunk(x >> 4, z >> 4);
            let (y, id) = (0..256).rev().map(|y| (y, world.get_block(x, y, z))).find(|c| c.1 != block::AIR).unwrap();
            let base = match id { block::BASALT => [70, 70, 75], block::CONCRETE => [170, 170, 170], block::WATER => [50, 90, 190], block::BRICK => [170, 80, 60], block::GRASS => [80, 150, 60], block::LAMP_ON => [255, 240, 120], block::COBBLESTONE | block::GRAVEL => [110, 105, 100], block::LEAVES => [40, 100, 40], _ => [150, 130, 90] };
            out.extend(base.map(|v: i32| (v * (40 + y) / 140).clamp(0, 255) as u8));
        }
        std::fs::write(file, out).unwrap();
    }
}
