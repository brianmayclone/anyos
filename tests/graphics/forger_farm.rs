//! Keeping animals: fences, ropes, food, wool, eggs, milk and young.
#![allow(dead_code)]
extern crate alloc;
#[path = "../../apps/forger/src/block.rs"]
mod block;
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

use life::farm::{Care, Farm, Tie, MEAL, ROPE, YOUNG};
use life::{Deed, Life, Person, Species};
use math::*;
use world::World;

const DT: f32 = 1.0 / 60.0;

fn field() -> World {
    let mut w = World::new(164);
    w.ensure_chunks_around(0, 0, 3);
    for (x, z) in (-40..=40).flat_map(|x| (-40..=40).map(move |z| (x, z))) {
        w.set_block(x, 150, z, block::BEDROCK);
    }
    w
}

fn person(x: f32, z: f32, hand: u8) -> Person {
    Person { id: 1, pos: [x, 151.0, z], ahead: [0.0, 0.0, -1.0], hand, mortal: true }
}

fn keep(life: &mut Life, species: Species, x: f32, z: f32) -> u32 {
    let c = life.add(species, [x, 151.0, z]);
    c.farm = Farm { kept: true, full: MEAL, ..Farm::default() };
    c.id
}

fn run(w: &mut World, life: &mut Life, who: &mut Person, walk: V3, dark: bool, seconds: f32) -> Vec<Deed> {
    let mut all = Vec::new();
    for _ in 0..(seconds / DT) as usize {
        who.pos = add(who.pos, scale(walk, DT));
        for deed in life.step(w, &[*who], dark, DT) {
            if let Deed::Nibble([x, y, z]) = deed {
                w.set_block(x, y, z, block::nibbled(w.get_block(x, y, z)));
            }
            all.push(deed);
        }
    }
    all
}

fn of<'a>(life: &'a Life, id: u32) -> &'a life::Creature {
    life.creatures.iter().find(|c| c.id == id).unwrap()
}

/// A square of fences around the origin with a gate in the south.
fn pasture(w: &mut World, half: i32) {
    for i in -half..=half {
        for (x, z) in [(i, -half), (i, half), (-half, i), (half, i)] {
            w.set_block(x, 151, z, block::FENCE);
        }
    }
    gate(w, half, false);
}

fn gate(w: &mut World, half: i32, open: bool) {
    w.set_block(0, 151, half, block::set_cell(block::Set { item: block::PADDOCK, direction: 0, second: false, open }));
}

#[test]
fn states_of_gates_and_bales_are_known() {
    for direction in 0..4 {
        for open in [false, true] {
            let set = block::Set { item: block::PADDOCK, direction, second: false, open };
            let id = block::set_cell(set);
            assert!(block::known(id) && block::set(id) == Some(set));
            assert_eq!((block::is_solid(id), block::is_barrier(id)), (!open, !open));
        }
    }
    let mut id = block::HAY;
    for left in (1..=4).rev() {
        assert_eq!(block::portions(id), Some(left));
        assert!(block::known(id) && block::item(id) == block::HAY);
        id = block::nibbled(id);
    }
    assert_eq!(id, block::AIR);
    for id in [block::ROPE, block::EGG, block::MILK, block::PICKAXE] {
        assert!(block::is_collectible(id) && !block::known(id));
    }
}

#[test]
fn a_fence_holds_animals_and_an_open_gate_lets_them_out() {
    let mut w = field();
    pasture(&mut w, 4);
    let mut life = Life::new(5);
    let herd: Vec<u32> = [Species::Woolly, Species::Shaggy, Species::Hen, Species::Hopper].iter().enumerate().map(|(i, s)| keep(&mut life, *s, i as f32 - 1.5, 0.5)).collect();
    // Hay outside, they want to get there and must not jump.
    for id in &herd {
        life.creatures.iter_mut().find(|c| c.id == *id).unwrap().farm.full = 0.0;
    }
    let mut who = person(0.5, 9.5, block::HAY);
    run(&mut w, &mut life, &mut who, [0.0; 3], false, 40.0);
    for id in &herd {
        let p = of(&life, *id).pos;
        assert!(p[0].abs() < 4.6 && p[2].abs() < 4.6 && p[1] < 151.9, "{:?} at {p:?}", of(&life, *id).species);
    }
    gate(&mut w, 4, true);
    // Within sight of all of them.
    who.pos[2] = 6.5;
    run(&mut w, &mut life, &mut who, [0.0; 3], false, 25.0);
    let out = herd.iter().filter(|id| of(&life, **id).pos[2] > 4.0).count();
    let places: Vec<_> = life.creatures.iter().map(|c| (c.species, c.pos)).collect();
    assert!(out >= 3, "{out} came: {places:?}");
}

#[test]
fn a_rope_pulls_and_never_stretches_far() {
    let mut w = field();
    let mut life = Life::new(5);
    let id = life.add(Species::Shaggy, [0.5, 151.0, 2.5]).id;
    assert_eq!(life.care(id, 1, block::ROPE), Some((Care::Rope, Some(block::ROPE), None)));
    let mut who = person(0.5, 0.5, block::AIR);
    for _ in 0..8 {
        // Faster than it walks by itself.
        run(&mut w, &mut life, &mut who, [0.0, 0.0, -3.4], false, 1.0);
        let c = of(&life, id);
        let far = length(sub(c.neck(), life::farm::hand(who.pos, who.ahead)));
        assert!(far < ROPE + 1.2, "{far}");
    }
    assert!(of(&life, id).pos[2] < -20.0);
    // To a post, where it stays.
    let post = [0, 151, who.pos[2] as i32 + 1];
    w.set_block(post[0], post[1], post[2], block::FENCE);
    assert!(life.moor(1, post) && !life.moor(1, post));
    run(&mut w, &mut life, &mut who, [1.0, 0.0, 0.0], false, 30.0);
    assert!(length(sub(of(&life, id).neck(), life::farm::post(post))) < ROPE + 0.6);
    // Without the post the rope is free and lies there.
    w.set_block(post[0], post[1], post[2], block::AIR);
    let deeds = run(&mut w, &mut life, &mut who, [0.0; 3], false, 0.1);
    assert!(deeds.iter().any(|d| matches!(d, Deed::Drop(block::ROPE, _))));
    assert_eq!(of(&life, id).farm.tie, Tie::Free);
}

#[test]
fn a_roped_animal_hangs_over_an_edge() {
    let mut w = field();
    w.set_block(0, 160, 0, block::FENCE);
    let mut life = Life::new(5);
    let id = life.add(Species::Woolly, [1.6, 160.0, 0.5]).id;
    life.creatures[0].farm = Farm { kept: true, tie: Tie::Post([0, 160, 0]), ..Farm::default() };
    run(&mut w, &mut life, &mut person(8.5, 8.5, 0), [0.0; 3], false, 4.0);
    let c = of(&life, id);
    assert!(c.pos[1] > 153.0, "{:?}", c.pos);
    assert!(length(sub(c.neck(), life::farm::post([0, 160, 0]))) < ROPE + 0.5);
}

#[test]
fn food_makes_wool_milk_and_eggs() {
    let mut w = field();
    let mut life = Life::new(9);
    let (sheep, cow, hen) = (keep(&mut life, Species::Woolly, 0.5, 0.5), keep(&mut life, Species::Shaggy, 4.5, 0.5), keep(&mut life, Species::Hen, -3.5, 0.5));
    assert_eq!(life.care(sheep, 1, block::AIR), Some((Care::Take(block::WOOL, 3), None, Some((block::WOOL, 3)))));
    assert_eq!(life.care(sheep, 1, block::AIR), Some((Care::NotReady, None, None)));
    assert_eq!(life.care(cow, 1, block::AIR), Some((Care::Take(block::MILK, 1), None, Some((block::MILK, 1)))));
    let deeds = run(&mut w, &mut life, &mut person(0.5, 8.5, 0), [0.0; 3], false, 130.0);
    let eggs = deeds.iter().filter(|d| matches!(d, Deed::Drop(block::EGG, _))).count();
    assert_eq!(eggs, 2);
    assert_eq!(life.care(hen, 1, block::AIR).unwrap().0, Care::NotReady);
    // Hungry animals give nothing, however long somebody waits.
    for c in &mut life.creatures {
        c.farm.full = 0.0;
    }
    let before = of(&life, sheep).farm.wares;
    run(&mut w, &mut life, &mut person(0.5, 8.5, 0), [0.0; 3], false, 20.0);
    assert_eq!(of(&life, sheep).farm.wares, before);
}

#[test]
fn hungry_animals_go_to_a_bale() {
    let mut w = field();
    let mut life = Life::new(9);
    let id = keep(&mut life, Species::Woolly, 0.5, 0.5);
    life.creatures[0].farm.full = 0.0;
    w.set_block(5, 151, 2, block::HAY);
    let deeds = run(&mut w, &mut life, &mut person(0.5, 20.5, 0), [0.0; 3], false, 25.0);
    assert_eq!(deeds.iter().filter(|d| matches!(d, Deed::Nibble([5, 151, 2]))).count(), 1);
    assert_eq!(block::portions(w.get_block(5, 151, 2)), Some(3));
    assert!(of(&life, id).farm.full > 200.0);
}

#[test]
fn two_that_are_fed_get_young_that_grow() {
    let mut w = field();
    let mut life = Life::new(9);
    let (a, b) = (keep(&mut life, Species::Woolly, 0.5, 0.5), keep(&mut life, Species::Woolly, 6.5, 0.5));
    let lone = keep(&mut life, Species::Shaggy, 3.5, 2.5);
    for c in &mut life.creatures {
        c.farm.full = 0.0;
    }
    for id in [a, b, lone] {
        assert_eq!(life.care(id, 1, block::HAY), Some((Care::Feed, Some(block::HAY), None)));
        assert_eq!(life.care(id, 1, block::HAY).unwrap().0, Care::NotHungry);
    }
    let mut who = person(0.5, 14.5, 0);
    run(&mut w, &mut life, &mut who, [0.0; 3], false, 15.0);
    let young: Vec<u32> = life.creatures.iter().filter(|c| c.farm.young > 0.0).map(|c| c.id).collect();
    assert_eq!(young.len(), 1);
    let small = of(&life, young[0]).size().1;
    assert!(small < 0.7 && of(&life, young[0]).species == Species::Woolly);
    assert_eq!(life.care(young[0], 1, block::AIR).unwrap().0, Care::TooYoung);
    life.creatures.iter_mut().find(|c| c.id == young[0]).unwrap().farm.young = 0.5;
    run(&mut w, &mut life, &mut who, [0.0; 3], false, 1.0);
    assert!(of(&life, young[0]).size().1 > 1.19);
    assert!(YOUNG > 60.0);
}

#[test]
fn a_farm_waits_while_nobody_is_there() {
    let mut w = field();
    let mut life = Life::new(9);
    let id = keep(&mut life, Species::Woolly, 0.5, 0.5);
    let wild = life.add(Species::Woolly, [3.5, 151.0, 0.5]).id;
    let place = of(&life, id).pos;
    run(&mut w, &mut life, &mut person(900.5, 0.5, 0), [0.0; 3], false, 5.0);
    assert_eq!(of(&life, id).pos, place);
    assert!(life.creatures.iter().all(|c| c.id != wild));
}

#[test]
fn they_lie_down_at_night() {
    let mut w = field();
    let mut life = Life::new(9);
    let id = keep(&mut life, Species::Shaggy, 0.5, 0.5);
    let mut who = person(0.5, 14.5, 0);
    who.mortal = false;
    run(&mut w, &mut life, &mut who, [0.0; 3], true, 12.0);
    assert!(of(&life, id).farm.lying);
    run(&mut w, &mut life, &mut who, [0.0; 3], false, 1.0);
    assert!(!of(&life, id).farm.lying);
}
