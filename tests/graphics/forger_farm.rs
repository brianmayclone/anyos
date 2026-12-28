//! Keeping animals: fences, ropes, food, wool, eggs, milk and young.
#![allow(dead_code)]
extern crate alloc;
#[path = "../../libs/libforger/src/block.rs"]
mod block;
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

use life::family::Genes;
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

fn person(x: f32, z: f32, hand: block::Id) -> Person {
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
        c.farm.genes = Genes { female: c.id != b, coat: if c.id == b { [1, 1] } else { [2, 2] } };
    }
    for id in [a, b, lone] {
        assert_eq!(life.care(id, 1, block::HAY), Some((Care::Feed, Some(block::HAY), None)));
        assert_eq!(life.care(id, 1, block::HAY).unwrap().0, Care::NotHungry);
    }
    let mut who = person(0.5, 14.5, 0);
    run(&mut w, &mut life, &mut who, [0.0; 3], false, 20.0);
    // They have met. She carries, he and the lonely one do not.
    let early = of(&life, a).expects();
    assert!(early > 0.0 && of(&life, b).expects() == 0.0 && of(&life, lone).expects() == 0.0);
    assert!(life.creatures.iter().all(|c| c.farm.young <= 0.0));
    run(&mut w, &mut life, &mut who, [0.0; 3], false, 40.0);
    assert!(of(&life, a).expects() > early);
    run(&mut w, &mut life, &mut who, [0.0; 3], false, 50.0);
    let young: Vec<u32> = life.creatures.iter().filter(|c| c.farm.young > 0.0).map(|c| c.id).collect();
    assert!((1..=2).contains(&young.len()) && of(&life, a).expects() == 0.0);
    let child = of(&life, young[0]);
    assert!(child.size().1 < 0.75 && child.species == Species::Woolly && child.farm.mother == a && child.farm.kept);
    // One half of the coat from each, and the stronger one shows.
    assert_eq!((child.farm.genes.coat, child.farm.genes.look()), ([2, 1], 1));
    assert_eq!(life.care(young[0], 1, block::AIR).unwrap().0, Care::TooYoung);
    life.creatures.iter_mut().find(|c| c.id == young[0]).unwrap().farm.young = 0.5;
    run(&mut w, &mut life, &mut who, [0.0; 3], false, 1.0);
    assert!(of(&life, young[0]).size().1 > 1.19);
    assert!(YOUNG > 60.0);
}

#[test]
fn two_females_stay_without_young() {
    let mut w = field();
    let mut life = Life::new(9);
    for x in [0.5, 2.5] {
        let id = keep(&mut life, Species::Woolly, x, 0.5);
        life.creatures.iter_mut().find(|c| c.id == id).unwrap().farm.fond = 60.0;
    }
    run(&mut w, &mut life, &mut person(0.5, 14.5, 0), [0.0; 3], false, 20.0);
    assert!(life.creatures.iter().all(|c| c.expects() == 0.0));
}

#[test]
fn the_young_follow_their_mother() {
    let mut w = field();
    let mut life = Life::new(4);
    let mother = keep(&mut life, Species::Shaggy, 0.5, 0.5);
    let child = keep(&mut life, Species::Shaggy, 16.5, 0.5);
    let c = life.creatures.iter_mut().find(|c| c.id == child).unwrap();
    (c.farm.young, c.farm.mother) = (YOUNG, mother);
    run(&mut w, &mut life, &mut person(0.5, 14.5, 0), [0.0; 3], false, 25.0);
    assert!(length(sub(of(&life, mother).pos, of(&life, child).pos)) < 7.0);
}

#[test]
fn males_give_wool_but_neither_milk_nor_eggs() {
    let mut life = Life::new(4);
    for (species, gives) in [(Species::Woolly, true), (Species::Shaggy, false), (Species::Hen, false)] {
        let id = keep(&mut life, species, 0.5, 0.5);
        let c = life.creatures.iter_mut().find(|c| c.id == id).unwrap();
        assert!(c.gives());
        c.farm.genes.female = false;
        assert_eq!((c.gives(), c.ready()), (gives, gives));
    }
}

#[test]
fn wild_animals_pair_only_in_spring() {
    for spring in [false, true] {
        let mut w = field();
        let mut life = Life::new(12);
        life.spring = spring;
        for i in 0..4 {
            life.add(Species::Deer, [i as f32 * 2.0 - 30.5, 151.0, -30.5]).farm.genes.female = i % 2 == 0;
        }
        // Nobody is close enough to frighten them.
        let mut who = person(10.5, 10.5, 0);
        let mut met = false;
        for _ in 0..20 {
            run(&mut w, &mut life, &mut who, [0.0; 3], false, 10.0);
            met |= life.creatures.iter().any(|c| c.farm.carries > 0.0);
        }
        assert_eq!(met, spring);
    }
}

#[test]
fn genes_survive_a_byte_and_bad_bytes_are_refused() {
    let mut random = Random(5);
    for _ in 0..100 {
        let g = Genes::random(&mut random);
        assert_eq!(Genes::from_u8(g.to_u8()), Some(g));
    }
    assert!(Genes::from_u8(0b110).is_none() && Genes::from_u8(255).is_none());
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

/// A cow on a rope hopped for ever where a fence stood beside it.
#[test]
fn a_tethered_cow_stays_on_the_ground_beside_a_fence() {
    for seed in 1..12u32 {
        let mut w = field();
        for x in -9..=9 {
            w.set_block(x, 151, 6, block::FENCE);
        }
        let mut life = Life::new(seed);
        let id = keep(&mut life, Species::Shaggy, 5.0, 8.4);
        life.creatures[0].farm.tie = Tie::Post([5, 151, 6]);
        let mut strains = 0.0;
        for _ in 0..(60.0 / DT) as usize {
            life.step(&w, &[person(-0.6, 11.6, block::AIR)], false, DT);
            let c = of(&life, id);
            assert!(c.pos[1] < 151.05, "seed {seed}: {:?}", c.pos);
            // The rope is taut while it wants to go on.
            strains += (length(sub(c.neck(), life::farm::post([5, 151, 6]))) > ROPE - 0.02 && !c.mind.rests()) as u8 as f32 * DT;
        }
        assert!(strains < 12.0, "seed {seed}: {strains} s");
    }
}
