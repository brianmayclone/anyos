//! Plants: what they need, how trees get tall, and how grass and woods spread.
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
#[path = "../../libs/libforger/src/archery.rs"]
mod archery;
#[path = "../../libs/libforger/src/life.rs"]
mod life;
#[path = "../../libs/libforger/src/physics.rs"]
mod physics;
#[path = "../../libs/libforger/src/plants.rs"]
mod plants;
#[path = "../../libs/libforger/src/relief.rs"]
mod relief;
#[path = "../../libs/libforger/src/world.rs"]
mod world;

use plants::{Climate, Plants, Sign, SAPLING, WHEAT};
use world::World;

const SUMMER: Climate = Climate { season: 1.5, cold: 0.0, rain: 0.0 };
const Y: i32 = 150;

fn field(id: block::Id) -> World {
    let mut w = World::new(164);
    w.ensure_chunks_around(0, 0, 2);
    for (x, z) in (-24..=24).flat_map(|x| (-24..=24).map(move |z| (x, z))) {
        w.set_block(x, Y, z, id);
    }
    w
}

fn run(p: &mut Plants, w: &mut World, climate: Climate, seconds: f32) -> Vec<Sign> {
    (0..(seconds * 4.0) as usize).flat_map(|_| p.step(w, climate, &[], |_| false, 0.25)).collect()
}

fn count(w: &World, is: impl Fn(block::Id) -> bool) -> usize {
    (-24..=24).flat_map(|x| (-24..=24).flat_map(move |z| (Y..=Y + 14).map(move |y| (x, y, z)))).filter(|&(x, y, z)| is(w.get_block(x, y, z))).count()
}

/// Rows of wheat, at x 0 to 9.
fn sown(p: &mut Plants, w: &mut World) {
    for (x, z) in (0..10).flat_map(|x| (0..6).map(move |z| (x, z))) {
        assert_eq!(p.work(w, [x, Y, z], block::WHEAT), None, "not on grass");
        assert_eq!(p.work(w, [x, Y, z], block::PICKAXE), Some(false));
        assert_eq!(p.work(w, [x, Y, z], block::WHEAT), Some(true));
        assert_eq!(p.work(w, [x, Y, z], block::WHEAT), None, "sown twice");
    }
}

fn stages(w: &World) -> f32 {
    (0..10).flat_map(|x| (0..6).map(move |z| (x, z))).map(|(x, z)| block::wheat(w.get_block(x, Y + 1, z)).unwrap() as f32).sum::<f32>() / 60.0
}

#[test]
fn wheat_wants_water_warmth_and_light() {
    let grown = |climate: Climate, water: bool, roof: bool| {
        let (mut w, mut p) = (field(block::GRASS), Plants::new(5));
        sown(&mut p, &mut w);
        if water {
            for x in 0..10 {
                w.set_block(x, Y, -1, block::WATER);
                w.set_block(x, Y, 6, block::WATER);
            }
        }
        if roof {
            for (x, z) in (-1..11).flat_map(|x| (-2..8).map(move |z| (x, z))) {
                w.set_block(x, Y + 4, z, block::STONE);
            }
        }
        assert!(run(&mut p, &mut w, climate, WHEAT * 4.0).is_empty());
        stages(&w)
    };
    let best = grown(SUMMER, true, false);
    let dry = grown(SUMMER, false, false);
    let rain = grown(Climate { rain: 0.6, ..SUMMER }, false, false);
    let autumn = grown(Climate { season: 2.5, ..SUMMER }, true, false);
    println!("water {best}, dry {dry}, rain {rain}, autumn {autumn}");
    assert!((3.3..4.7).contains(&best) && dry < best * 0.55 && rain > best * 0.8 && autumn < best * 0.8);
    assert_eq!(grown(Climate { season: 3.5, cold: 1.0, rain: 0.0 }, true, false), 0.0);
    assert_eq!(grown(SUMMER, true, true), 0.0, "in the dark");
}

#[test]
fn wheat_ripens_and_stays() {
    let (mut w, mut p) = (field(block::DIRT), Plants::new(6));
    sown(&mut p, &mut w);
    run(&mut p, &mut w, Climate { rain: 0.5, ..SUMMER }, WHEAT * 16.0);
    assert_eq!(stages(&w), block::RIPE as f32);
    // Without its field it falls.
    w.set_block(0, Y, 0, block::DIRT);
    assert_eq!(run(&mut p, &mut w, SUMMER, 3.5), vec![Sign::Withers([0, Y + 1, 0])]);
}

#[test]
fn saplings_become_trees() {
    for (id, leaf) in [(block::SAPLING, block::LEAVES), (block::PINE_SAPLING, block::NEEDLES)] {
        let (mut w, mut p) = (field(block::GRASS), Plants::new(7));
        w.set_block(4, Y + 1, 4, id);
        run(&mut p, &mut w, SUMMER, SAPLING * 12.0);
        let (logs, leaves) = (count(&w, |i| i == block::WOOD_LOG), count(&w, |i| i == leaf));
        println!("{logs} logs, {leaves} leaves");
        assert!((4..=8).contains(&logs) && leaves > 35);
        assert!(p.trees.shoots.is_empty() && count(&w, block::is_plant) == 0);
        assert_eq!(w.get_block(4, Y + logs as i32 + 1, 4), leaf, "the top is covered");
        assert_eq!(w.get_block(5, Y + 1, 4), block::AIR, "the trunk is bare");
    }
}

#[test]
fn trees_wait_for_people_and_stop_below_a_roof() {
    let (mut w, mut p) = (field(block::GRASS), Plants::new(8));
    assert!(p.fertilize(&mut w, [0, Y, 0]) && !p.fertilize(&mut w, [0, Y, 0]));
    (0..200).for_each(|_| {
        p.step(&mut w, SUMMER, &[], |c| c == [0, Y + 1, 0], 0.1);
    });
    assert_eq!(count(&w, |i| i == block::WOOD_LOG), 0);
    run(&mut p, &mut w, SUMMER, 12.0);
    assert!(count(&w, |i| i == block::WOOD_LOG) >= 4);
    w.set_block(9, Y + 4, 9, block::STONE);
    w.set_block(9, Y + 1, 9, block::YOUNG_OAK);
    assert!(!p.fertilize(&mut w, [9, Y + 1, 9]));
}

#[test]
fn grass_creeps_and_woods_sow_themselves() {
    let (mut w, mut p) = (field(block::DIRT), Plants::new(9));
    w.set_block(0, Y, 0, block::GRASS);
    let walk = |p: &mut Plants, w: &mut World, climate: Climate, minutes: usize| {
        (0..minutes * 20).for_each(|_| {
            p.step(w, climate, &[[0.0, Y as f32, 0.0]], |_| false, 3.0);
        })
    };
    walk(&mut p, &mut w, Climate { season: 3.5, cold: 1.0, rain: 0.0 }, 60);
    assert_eq!(count(&w, |i| i == block::GRASS), 1);
    walk(&mut p, &mut w, SUMMER, 240);
    let grass = count(&w, |i| i == block::GRASS);
    println!("{grass} cells of grass");
    assert!(grass > 40);
    let mut w = field(block::GRASS);
    for (x, z) in [(-9, -9), (9, 9), (-9, 9), (9, -9)] {
        assert!(p.fertilize(&mut w, [x, Y, z]));
    }
    walk(&mut p, &mut w, SUMMER, 40);
    let logs = count(&w, |i| i == block::WOOD_LOG);
    walk(&mut p, &mut w, SUMMER, 240);
    println!("{logs} logs became {}", count(&w, |i| i == block::WOOD_LOG));
    assert!(count(&w, |i| i == block::WOOD_LOG) > logs);
}

#[test]
fn a_closed_house_of_glass_keeps_the_summer() {
    use plants::glass::harvest;
    let winter = Climate { season: 3.5, cold: 1.0, rain: 0.0 };
    // Walls and a roof around the wheat, water inside.
    let grown = |roof: block::Id, gap: bool, water: bool, climate: Climate| {
        let (mut w, mut p) = (field(block::GRASS), Plants::new(5));
        sown(&mut p, &mut w);
        for (x, z) in (-1..11).flat_map(|x| (-2..8).map(move |z| (x, z))) {
            if x == -1 || x == 10 || z == -2 || z == 7 {
                (1..4).for_each(|y| w.set_block(x, Y + y, z, block::BRICK));
            }
            w.set_block(x, Y + 4, z, roof);
        }
        if water {
            (0..10).for_each(|x| [-1, 6].iter().for_each(|z| {
                w.set_block(x, Y - 1, *z, block::STONE);
                w.set_block(x, Y, *z, block::WATER);
            }));
        }
        if gap {
            w.set_block(4, Y + 2, -2, block::AIR);
        }
        run(&mut p, &mut w, climate, WHEAT * 10.0);
        (stages(&w), harvest(&w, [5, Y, 3], 20))
    };
    let (ears, ripe) = grown(block::GLASS, false, true, winter);
    println!("under glass in winter {ears}, ripe {ripe}");
    assert!(ears > 3.5 && ripe > 30);
    assert_eq!(grown(block::GLASS, true, true, winter), (0.0, 0), "the cold comes in");
    assert_eq!(grown(block::STONE, false, true, winter), (0.0, 0), "no sun");
    // Rain stays outside.
    let wet = |glass| grown(glass, false, false, Climate { rain: 0.8, season: 3.5, cold: 0.0 }).0;
    assert!(wet(block::GLASS) < ears * 0.8);
}
