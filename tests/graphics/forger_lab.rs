//! The laboratory: what reacts with what, how hot it gets, and what acid
//! and fertilizer do outside.
#![allow(dead_code)]
extern crate alloc;
#[path = "../../apps/forger/src/block.rs"]
mod block;
#[path = "../../apps/forger/src/archery.rs"]
mod archery;
#[path = "../../apps/forger/src/lab.rs"]
mod lab;
#[path = "../../apps/forger/src/life.rs"]
mod life;
#[path = "../../apps/forger/src/math.rs"]
mod math;
#[path = "../../apps/forger/src/noise.rs"]
mod noise;
#[path = "../../apps/forger/src/physics.rs"]
mod physics;
#[path = "../../apps/forger/src/land.rs"]
mod land;
#[path = "../../apps/forger/src/world.rs"]
mod world;

use lab::{uses::{self, Uses}, Labs, Sign, Stuff::*, Vessel};
use world::World;

const DT: f32 = 1.0 / 60.0;

/// A level field high above the land.
fn field() -> World {
    let mut w = World::new(164);
    w.ensure_chunks_around(0, 0, 3);
    for x in -40..=40 {
        for z in -40..=40 {
            w.set_block(x, 150, z, block::DIRT);
        }
    }
    w
}


/// A flask with this, heated for some seconds.
fn cook(stuff: &[(lab::Stuff, i32)], burner: u8, seconds: f32) -> (Vessel, usize, f32) {
    let mut v = Vessel { burner, ..Vessel::default() };
    stuff.iter().for_each(|&(s, n)| (0..n).for_each(|_| assert!(v.add(s))));
    let (mut spills, mut hottest) = (0, 0.0f32);
    for _ in 0..(seconds / DT) as usize {
        spills += v.step(DT) as usize;
        hottest = hottest.max(v.heat);
    }
    (v, spills, hottest)
}

fn got(v: &mut Vessel, id: u8) -> u16 {
    v.take().into_iter().find(|t| t.0 == id).map_or(0, |t| t.1)
}

#[test]
fn from_ore_to_acid_to_gold() {
    // Cold ore stays ore, the strong flame parts it.
    assert_eq!(got(&mut cook(&[(Ore, 4)], 1, 60.0).0, block::IRON), 0);
    let (mut v, ..) = cook(&[(Ore, 4)], 2, 45.0);
    assert_eq!((v.amount(Iron).round(), got(&mut v, block::SULFUR)), (4.0, 4));
    // Sulphur and water need warmth, not more.
    assert_eq!(got(&mut cook(&[(Sulfur, 4), (Water, 6)], 0, 60.0).0, block::ACID), 0);
    let (mut v, spills, _) = cook(&[(Sulfur, 4), (Water, 6)], 1, 75.0);
    assert!(v.ph().unwrap() < 3.0 && spills == 0);
    assert_eq!(got(&mut v, block::ACID), 4);
    // Gold stays, iron does not.
    let (mut v, ..) = cook(&[(GoldOre, 2), (Iron, 1), (Acid, 3)], 1, 60.0);
    assert_eq!((v.amount(Iron), got(&mut v, block::GOLD)), (0.0, 2));
}

#[test]
fn acid_and_lye_become_neutral_and_hot() {
    let (v, spills, hottest) = cook(&[(Water, 6), (Acid, 2), (Lye, 2)], 0, 20.0);
    println!("{:.0} degrees, pH {:.1}", hottest, v.ph().unwrap());
    assert!(spills == 0 && hottest > 27.0 && (v.ph().unwrap() - 7.0).abs() < 0.6 && v.amount(Salt) > 1.9);
    let (v, ..) = cook(&[(Water, 6), (Lye, 2)], 0, 1.0);
    assert!(v.ph().unwrap() > 10.0);
    // Too much at once without water boils over.
    assert!(cook(&[(Acid, 9), (Lye, 9)], 0, 10.0).1 > 0);
    assert!(cook(&[(Lime, 8), (Water, 8)], 0, 10.0).1 > 0);
    assert_eq!(cook(&[(Lime, 2), (Water, 8)], 0, 20.0).1, 0);
}

#[test]
fn useful_things_come_out() {
    assert_eq!(got(&mut cook(&[(Stone, 3)], 2, 60.0).0, block::LIME), 3);
    assert_eq!(got(&mut cook(&[(Ash, 3), (Water, 5)], 1, 60.0).0, block::LYE), 3);
    assert_eq!(got(&mut cook(&[(Lye, 2), (Fat, 2), (Water, 3)], 1, 75.0).0, block::SOAP), 4);
    assert_eq!(got(&mut cook(&[(Ash, 2), (Acid, 2)], 0, 30.0).0, block::FERTILIZER), 4);
    assert_eq!(got(&mut cook(&[(Sand, 6), (Ash, 2), (Lime, 2)], 2, 90.0).0, block::GLASS), 10);
    // Water boils away in the end, and never gets hotter than that.
    let (v, _, hottest) = cook(&[(Water, 5)], 2, 8.0);
    assert!(hottest <= 100.0 && v.amount(Water) > 0.5, "{} {}", hottest, v.amount(Water));
    assert!(cook(&[(Water, 5)], 2, 60.0).0.full() == 0.0);
}

#[test]
fn nothing_comes_from_nothing() {
    for r in &lab::REACTIONS {
        let sum = |l: &[(lab::Stuff, f32)]| l.iter().map(|s| s.1).sum::<f32>();
        assert!(sum(r.gives) <= sum(r.needs) + 1.0);
    }
    let mut v = Vessel::default();
    let filled = (0..30).filter(|_| v.add(Water)).count();
    assert_eq!(filled, lab::ROOM as usize);
}

#[test]
fn a_bench_that_breaks_loses_its_flask() {
    let mut w = field();
    w.set_block(0, 151, 0, block::LAB);
    let mut l = Labs::default();
    assert_eq!(l.work(&w, [1, 151, 0], lab::Deed::Water), None);
    assert!(l.work(&w, [0, 151, 0], lab::Deed::Add(block::ACID)).is_some());
    assert!(l.work(&w, [0, 151, 0], lab::Deed::Add(block::GRASS)).is_none());
    assert!(l.step(&w, DT).is_empty());
    w.set_block(0, 151, 0, block::AIR);
    assert_eq!(l.step(&w, DT), vec![Sign::Lost([0, 151, 0])]);
    assert!(l.vessels.is_empty());
}

#[test]
fn acid_eats_stone_and_a_tree_shoots_up() {
    let mut w = field();
    let mut u = Uses::default();
    for (x, id) in [(0, block::STONE), (1, block::GLASS), (2, block::GOLD_ORE), (3, block::WOOD_PLANKS)] {
        w.set_block(x, 151, 0, id);
        assert_eq!(u.acid(&w, [x, 151, 0]), x % 2 == 0);
    }
    assert!(!u.acid(&w, [0, 151, 0]), "twice");
    let mut signs = Vec::new();
    for _ in 0..(uses::EATS * 1.1 / DT) as usize {
        signs.extend(u.step(&mut w, |_| false, DT));
    }
    assert_eq!(signs, vec![uses::Sign::Eaten([0, 151, 0], None), uses::Sign::Eaten([2, 151, 0], Some(block::GOLD))]);
    assert!(!u.fertilize(&w, [0, 150, 0]) && u.fertilize(&w, [8, 150, 8]));
    for _ in 0..(8.0 / DT) as usize {
        u.step(&mut w, |_| false, DT);
    }
    let count = |id| (3..=13).flat_map(|x| (3..=13).flat_map(move |z| (151..=160).map(move |y| (x, y, z)))).filter(|&(x, y, z)| w.get_block(x, y, z) == id).count();
    println!("{} logs, {} leaves", count(block::WOOD_LOG), count(block::LEAVES));
    assert!(count(block::WOOD_LOG) == 5 && count(block::LEAVES) > 40);
    assert_eq!(w.get_block(9, 152, 8), block::AIR, "the trunk is bare");
}
