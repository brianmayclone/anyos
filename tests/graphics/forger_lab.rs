//! The laboratory: what reacts with what, how hot it gets, and what acid
//! does outside.
#![allow(dead_code)]
extern crate alloc;
#[path = "../../libs/libforger/src/block.rs"]
mod block;
#[path = "../../libs/libforger/src/archery.rs"]
mod archery;
#[path = "../../libs/libforger/src/lab.rs"]
mod lab;
#[path = "../../libs/libforger/src/life.rs"]
mod life;
#[path = "../../libs/libforger/src/math.rs"]
mod math;
#[path = "../../libs/libforger/src/noise.rs"]
mod noise;
#[path = "../../libs/libforger/src/physics.rs"]
mod physics;
#[path = "../../libs/libforger/src/land.rs"]
mod land;
#[path = "../../libs/libforger/src/relief.rs"]
mod relief;
#[path = "../../libs/libforger/src/world.rs"]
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

fn got(v: &mut Vessel, id: block::Id) -> u16 {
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
fn acid_eats_stone() {
    let mut w = field();
    let mut u = Uses::default();
    for (x, id) in [(0, block::STONE), (1, block::GLASS), (2, block::GOLD_ORE), (3, block::WOOD_PLANKS)] {
        w.set_block(x, 151, 0, id);
        assert_eq!(u.acid(&w, [x, 151, 0]), x % 2 == 0);
    }
    assert!(!u.acid(&w, [0, 151, 0]), "twice");
    let mut signs = Vec::new();
    for _ in 0..(uses::EATS * 1.1 / DT) as usize {
        signs.extend(u.step(&w, DT));
    }
    assert_eq!(signs, vec![uses::Sign::Eaten([0, 151, 0], None), uses::Sign::Eaten([2, 151, 0], Some(block::GOLD))]);
}

#[test]
fn cement_and_coloured_glass_come_out_of_the_strong_flame() {
    let (mut v, spills, _) = cook(&[(Lime, 4), (Clay, 4)], 2, 90.0);
    assert_eq!((got(&mut v, block::CEMENT), spills), (8, 0));
    for (with, id) in [(Gold, block::RED_GLASS), (Iron, block::GREEN_GLASS), (Sulfur, block::AMBER_GLASS)] {
        let (mut v, ..) = cook(&[(Glass, 8), (with, 2)], 2, 90.0);
        assert_eq!(got(&mut v, id), 8, "{with:?}");
        let (mut v, ..) = cook(&[(Glass, 8), (with, 2)], 1, 60.0);
        assert_eq!(got(&mut v, id), 0, "too cold");
    }
    // Everything the flask knows survives a save.
    for (n, s) in lab::Stuff::ALL.into_iter().enumerate() {
        assert_eq!((lab::Stuff::from_u8(n as u8), s as usize), (Some(s), n));
        assert!(s.item().is_none_or(|id| lab::Stuff::of(id) == Some(s)), "{s:?}");
    }
}

#[test]
fn concrete_sets_later_in_the_cold_and_carries_far() {
    use lab::concrete::{Casts, SETS};
    let time = |cold: f32| {
        let (mut w, mut casts, mut t) = (field(), Casts::default(), 0.0);
        w.set_block(0, 151, 0, block::CONCRETE_WET);
        while casts.step(&w, cold, DT).is_empty() {
            t += DT;
            assert!(t < 1000.0);
        }
        t
    };
    assert!((time(0.0) - SETS).abs() < 0.5);
    assert!(time(1.0) > SETS * 3.0);
    // Broken before it is hard, a new one begins from the start.
    let (mut w, mut casts) = (field(), Casts::default());
    for _ in 0..2 {
        w.set_block(0, 151, 0, block::CONCRETE_WET);
        assert!((0..(SETS * 0.8 / DT) as usize).all(|_| casts.step(&w, 0.0, DT).is_empty()));
        w.set_block(0, 151, 0, block::AIR);
        casts.step(&w, 0.0, DT);
    }
    // An arm of concrete holds where one of stone breaks, a wet one never.
    let falls = |id: block::Id, long: i32| {
        // A field is too large to be looked at, so on natural ground.
        let mut w = World::new(164);
        w.ensure_chunks_around(0, 0, 3);
        let h = w.top(0, 0);
        let up = h + 40;
        (h + 1..=up).for_each(|y| w.set_block(0, y, 0, block::CONCRETE));
        (1..=long).for_each(|x| w.set_block(x, up, 0, id));
        !physics::structure::falling(&w, &[[long, up, 0]]).is_empty()
    };
    assert!(!falls(block::CONCRETE, 9) && falls(block::CONCRETE, 14));
    assert!(falls(block::STONE, 9) && falls(block::CONCRETE_WET, 1));
}
