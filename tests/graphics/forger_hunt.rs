//! Hunting: what game notices, how it reacts, and how arrows fly.
#![allow(dead_code)]
extern crate alloc;
#[path = "../../libs/libforger/src/block.rs"]
mod block;
#[path = "../../libs/libforger/src/archery.rs"]
mod archery;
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

use archery::{Archery, Held, Sign, DRAWN};
use life::{wild, Deed, Life, Person, Species};
use math::*;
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

fn person(x: f32, z: f32) -> Person {
    Person { id: 1, pos: [x, 151.0, z], ahead: [0.0, 0.0, -1.0], hand: 0, mortal: true }
}


/// Somebody goes to a grazing deer. Returns how close they get unnoticed.
fn stalk(speed: f32, wind: [f32; 2], rain: f32) -> f32 {
    let w = field();
    let mut l = Life::new(3);
    l.air = wild::Air { wind, rain };
    let id = l.add(Species::Deer, [0.5, 151.0, 0.5]).id;
    // It looks away from who comes from the east.
    let mut x = 34.0;
    loop {
        x -= speed * DT;
        l.creatures.retain(|c| c.id == id);
        let c = &mut l.creatures[0];
        (c.pos, c.ahead, c.nod) = ([0.5, 151.0, 0.5], [-1.0, 0.0, 0.0], 1.0);
        l.step(&w, &[person(x, 0.5)], false, DT);
        if x < 1.5 || l.creatures.iter().any(|c| c.id == id && c.wary.flees > 0.0) {
            return x;
        }
    }
}

#[test]
fn slow_steps_against_the_wind_come_close() {
    // Wind along x: from the east it carries the scent to the deer.
    let (against, with) = ([0.6, 0.0], [-0.6, 0.0]);
    let run = stalk(4.3, against, 0.0);
    let creep = stalk(1.4, against, 0.0);
    let scent = stalk(1.4, with, 0.0);
    let rain = stalk(4.3, against, 1.0);
    println!("run {run:.1}, creep {creep:.1}, creep with the wind {scent:.1}, run in rain {rain:.1}");
    assert!(run > 8.0 && creep < 5.0 && scent > creep + 5.0 && rain < run - 2.0);
}

#[test]
fn a_deer_runs_and_a_boar_strikes_back() {
    let w = field();
    let mut l = Life::new(5);
    let deer = l.add(Species::Deer, [0.5, 151.0, 0.5]).id;
    let boar = l.add(Species::Boar, [0.5, 151.0, 6.5]).id;
    let mut deeds = Vec::new();
    l.hit(deer, 5.0, [3.0, 151.0, 0.5], &mut deeds);
    l.hit(boar, 5.0, [3.0, 151.0, 6.5], &mut deeds);
    let me = person(6.5, 3.5);
    let mut struck = 0;
    let mut far = 0.0f32;
    for _ in 0..(5.0 / DT) as usize {
        struck += l.step(&w, &[me], false, DT).iter().filter(|d| matches!(d, Deed::Strike { person: 1, .. })).count();
        far = far.max(l.creatures.iter().find(|c| c.id == deer).map_or(0.0, |c| length(sub(c.pos, me.pos))));
    }
    assert!(far > 22.0, "only {} away", far);
    assert!((1..6).contains(&struck), "{} strikes", struck);
    // Meat and hide are left.
    let mut deeds = Vec::new();
    l.hit(boar, 99.0, me.pos, &mut deeds);
    assert!(deeds.is_empty() && l.creatures.iter().any(|c| c.is_down()));
    for _ in 0..(4.0 / DT) as usize {
        deeds.extend(l.step(&w, &[me], false, DT));
    }
    assert_eq!(deeds.iter().filter(|d| matches!(d, Deed::Drop(block::MEAT, _))).count(), 4);
}

fn shoot(w: &World, l: &Life, a: &mut Archery, drawn: f32, look: V3, seconds: f32) -> Vec<Sign> {
    let mut random = Random(7);
    let me = [(1, [0.5, 151.0, 20.5])];
    a.draw(1);
    let mut all = Vec::new();
    for _ in 0..(drawn / DT) as usize {
        all.extend(a.step(w, l, &me, &mut random, |_| false, DT));
    }
    a.loose(1, [0.5, 152.62, 20.5], look);
    for _ in 0..(seconds / DT) as usize {
        all.extend(a.step(w, l, &me, &mut random, |p| p[2] < 10.0 && p[2] > 9.0, DT));
    }
    all
}

#[test]
fn arrows_fly_in_an_arc_and_stick() {
    let mut w = field();
    let l = Life::new(1);
    let landed = |signs: &[Sign]| signs.iter().find_map(|s| if let Sign::Lands { pos, burns, .. } = s { Some((20.5 - pos[2], *burns)) } else { None });
    let mut far = |drawn: f32, up: f32| landed(&shoot(&w, &l, &mut Archery::default(), drawn, [0.0, up, -1.0], 6.0)).map_or(99.0, |l| l.0);
    let (half, full, high) = (far(DRAWN * 0.35, 0.0), far(DRAWN * 1.2, 0.0), far(DRAWN * 1.2, 0.12));
    println!("half drawn {half:.1}, full {full:.1}, aimed higher {high:.1}");
    assert!(half > 5.0 && full > half * 1.3 && high > full * 1.4);
    let mut a = Archery::default();
    assert!(shoot(&w, &l, &mut a, 0.05, [0.0, 0.0, -1.0], 1.0).is_empty() && a.arrows.is_empty(), "hardly drawn");
    // Through a fire it burns, and it stays in the wood behind.
    for y in 151..=154 {
        w.set_block(0, y, 4, block::WOOD_PLANKS);
    }
    let signs = shoot(&w, &l, &mut a, 1.0, [0.0, 0.03, -1.0], 2.0);
    assert!(matches!(landed(&signs), Some((_, true))), "{:?}", signs);
    assert!(matches!(a.arrows[0].held, Held::Block([0, _, 4])));
    // Who goes there has it back.
    let found = a.step(&w, &l, &[(1, [0.5, 151.0, 5.5])], &mut Random(1), |_| false, DT);
    assert!(matches!(found[..], [Sign::Found { person: 1 }]) && a.arrows.is_empty());
}

#[test]
fn a_good_shot_brings_down_a_deer() {
    let w = field();
    let mut l = Life::new(1);
    let id = l.add(Species::Deer, [0.5, 151.0, 6.5]).id;
    l.creatures[0].ahead = [1.0, 0.0, 0.0];
    let mut a = Archery::default();
    let signs = shoot(&w, &l, &mut a, 1.0, [0.0, 0.0, -1.0], 1.0);
    let Some(Sign::Hit { creature, damage, from, .. }) = signs.first().copied() else { panic!("{:?}", signs) };
    assert!(creature == id && damage >= Species::Deer.health(), "{}", damage);
    // The arrow goes where the animal goes, and falls when it is gone.
    l.creatures[0].pos[0] += 3.0;
    let (pos, _) = archery::place(&a.arrows[0], &l).unwrap();
    assert!((pos[0] - 3.5).abs() < 0.6, "{:?}", pos);
    l.hit(id, damage, from, &mut Vec::new());
    // It lies on its side with the arrow in it, then the arrow is free.
    (0..60).for_each(|_| l.creatures[0].pose(DT));
    let lies = archery::place(&a.arrows[0], &l).unwrap().0;
    assert!(lies[1] < pos[1] - 0.4, "{:?} {:?}", pos, lies);
    l.creatures.clear();
    assert!(matches!(a.step(&w, &l, &[], &mut Random(1), |_| false, DT)[..], [Sign::Falls(_)]));
}
