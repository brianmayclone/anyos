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
const WALK_TALL: i32 = 9;
const WIDE: i32 = FIELD * SIDE;

fn new(seed: u32) -> World {
    World::with_land(seed, land::NEWEST)
}

fn grown(seed: u32, age: f32) -> World {
    let mut world = new(seed);
    let mut all = city::find(&world.lines);
    all.iter_mut().for_each(|c| c.grow(age));
    world.lines.cities = all.into_iter().map(Into::into).collect();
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
    with.lines.cities = city::find(&with.lines).into_iter().map(Into::into).collect();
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
            // Nor does a tree stand on the walk before it.
            let wood = |id| id == block::WOOD_LOG || block::is_leaves(id);
            assert!((1..WALK_TALL).all(|up| (0..4).all(|d| !wood(world.get_block(x + 16, lot + up - 2, z + d)))), "tree before {i} {k}");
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
    let city = std::sync::Arc::make_mut(&mut world.lines.cities[0]);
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
        let side = 1300;
        world = grown(44, std::env::var("FORGER_AGE").ok().and_then(|a| a.parse().ok()).unwrap_or(8.0));
        let c = world.lines.cities[0].middle;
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

/// A world where time passes, with somebody far away unless told otherwise.
fn wait(world: &mut World, lit: bool, people: &[[f32; 3]], seconds: i32) {
    let sites: Vec<_> = world.lines.cities.iter().map(|c| c.middle).collect();
    world.towns = sites.into_iter().map(|m| (m, lit as u8 as f32)).collect();
    (0..seconds).for_each(|_| world.build_cities(people, 1.0));
}

fn founded(seed: u32) -> World {
    let mut world = new(seed);
    world.found_cities(&Vec::new());
    world
}

#[test]
fn a_hamlet_waits_for_electricity_and_then_becomes_a_city() {
    let mut world = founded(44);
    wait(&mut world, false, &[], 9000);
    let dark = world.lines.cities[0].clone();
    println!("dark: age {} houses {}", dark.age, dark.houses());
    assert!(dark.houses() > 4 && dark.grown.iter().all(|g| *g < 4 || *g >= BARRED));
    wait(&mut world, true, &[], 4000);
    let lit = world.lines.cities[0].clone();
    println!("lit: age {} houses {} wants {:?} kW", lit.age, lit.houses(), world.cities.get(&lit.middle));
    assert!(lit.houses() > dark.houses() * 3 && lit.grown.iter().any(|g| (4..BARRED).contains(g)));
    assert!(world.cities[&lit.middle] > 100.0);
}

#[test]
fn what_is_kept_and_sent_makes_the_same_city() {
    let (mut host, mut guest) = (founded(44), founded(44));
    let [x, _, z] = host.lines.cities[0].middle;
    for w in [&mut host, &mut guest] {
        w.ensure_chunks_around(x + 64, z + 64, 5);
    }
    wait(&mut host, true, &[], 3000);
    guest.hear_of_city(&std::mem::take(&mut host.sites.news));
    (0..400).for_each(|_| guest.build_cities_as_guest(&[]));
    (0..400).for_each(|_| host.build_cities_as_guest(&[]));
    assert!(host.cities_settled() && guest.cities_settled());
    let mut later = new(44);
    later.found_cities(&host.city_rows());
    later.ensure_chunks_around(x + 64, z + 64, 5);
    for (a, b) in host.lines.cities.iter().zip(&guest.lines.cities).chain(host.lines.cities.iter().zip(&later.lines.cities)) {
        assert_eq!(a.grown, b.grown);
        assert_eq!(a.reach(), b.reach());
    }
    for other in [&guest, &later] {
        for (dx, dz) in (-64..64).flat_map(|a| (-64..64).map(move |b| (x + 64 + a, z + 64 + b))) {
            let y = (0..250).find(|y| host.get_block(dx, *y, dz) != other.get_block(dx, *y, dz));
            assert_eq!(y, None, "at {dx} {dz}");
        }
    }
    // Nonsense from the wire changes nothing.
    let before = guest.city_rows();
    guest.hear_of_city(&vec![[99, 1 << 12, 3], [0, 4095 | 9 << 12, 3], [0, 1 << 12, 77], [-99, 5, 5], [0, -1, 2]]);
    assert_eq!(guest.city_rows(), before);
}

#[test]
fn what_people_have_built_stays_and_nobody_is_walled_in() {
    let mut world = founded(44);
    let (corner, field) = {
        let c = &world.lines.cities[0];
        (c.corner, c.wanting(6.0).next().unwrap().0)
    };
    let (x, z) = (corner[0] + field[0] * FIELD + 16, corner[1] + field[1] * FIELD + 16);
    world.ensure_chunks_around(x, z, 3);
    let y = world.height(x, z) + 1;
    world.set_block(x, y, z, block::WOOD_PLANKS);
    let other = world.lines.cities[0].wanting(6.0).map(|f| f.0).find(|f| (f[0] - field[0]).abs() > 5).unwrap();
    let me = [(corner[0] + other[0] * FIELD + 16) as f32, 70.0, (corner[1] + other[1] * FIELD + 16) as f32];
    wait(&mut world, true, &[me], 6500);
    let city = &world.lines.cities[0];
    let stage = |f: [i32; 2]| city.grown[(f[1] * SIDE + f[0]) as usize];
    assert!(city.houses() > 100);
    assert_eq!((stage(field), stage(other)), (0, 0));
    assert_eq!(world.get_block(x, y, z), block::WOOD_PLANKS);
}

#[test]
fn lifts_of_towers_are_known_while_their_land_is_loaded() {
    let mut world = grown(44, 8.0);
    let (x, lot, z, house) = {
        let c = &world.lines.cities[0];
        let (i, k, h) = houses(c).into_iter().max_by_key(|h| h.2.storeys).unwrap();
        (c.corner[0] + i * FIELD + 16, c.lot(i, k), c.corner[1] + k * FIELD + 16, h)
    };
    world.stream_around(&[(x, z, 3)], 999, |_, _| ());
    for [u, up, v] in house.lifts() {
        let all = (0..4).map(|i| [x + u + i % 2, lot + up, z + v + i / 2]);
        all.for_each(|c| assert!(world.machines.contains(&c) && world.get_block(c[0], c[1], c[2]) == block::LIFT, "{c:?}"));
    }
    assert!(!house.lifts().is_empty() && !house.beds().is_empty());
    world.stream_around(&[(x + 4000, z, 1)], 999, |_, _| ());
    world.stream_around(&[(x + 4000, z, 2)], 999, |_, _| ());
    assert!(!world.machines.iter().any(|c| (c[0] - x).abs() < 100));
}

/// A lane past small houses is narrower than a street and has no walk a trunk
/// could stand on. Half of its trees used to hang in the air.
#[test]
fn no_crown_hangs_in_the_air() {
    for (seed, age) in [(164, 4.0), (164, 8.0), (44, 6.0)] {
        let mut world = grown(seed, age);
        let city = world.lines.cities[0].clone();
        let [cx, cz] = city.corner.map(|v| v >> 4);
        // Every ninth field and the chunks around it.
        for (i, k) in (4..SIDE - 4).step_by(9).flat_map(|i| (4..SIDE - 4).step_by(5).map(move |k| (i * 2, k * 2))) {
            for (x, z) in (-1..=1).flat_map(|x| (-1..=1).map(move |z| (x, z))) {
                world.generate_chunk(cx + i + x, cz + k + z);
            }
            let (x0, z0) = ((cx + i) * 16, (cz + k) * 16);
            for (x, z) in (0..256).map(|n| (x0 + n % 16, z0 + n / 16)) {
                for y in (2..250).filter(|y| world.get_block(x, *y, z) == block::LEAVES) {
                    let wood = (0..49).any(|n| (-4..=3).any(|up| world.get_block(x + n % 7 - 3, y + up, z + n / 7 - 3) == block::WOOD_LOG));
                    // Hedges stand on the ground of a roof.
                    let hedge = world.get_block(x, y - 1, z) == block::GRASS;
                    assert!(wood || hedge, "{seed} at {age}: leaves at {:?}", [x, y, z]);
                }
            }
        }
    }
}
