//! What helpers and night walkers learn, without a window.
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

use life::learn::lesson::{Lesson, Part, Watch};
use life::learn::skill::{Skill, Skills};
use life::learn::tactics::{Tactic, Tactics};
use life::learn::taste::Taste;
use life::learn::{Act, Word};
use life::{path, Deed, Life, Order, Person, Species};
use math::*;
use physics::bodies::Bodies;
use physics::flow::Flow;
use physics::Cell;
use std::collections::BTreeMap;
use world::World;

const DT: f32 = 1.0 / 60.0;

fn field() -> World {
    let mut w = World::new(164);
    w.ensure_chunks_around(0, 0, 3);
    for x in -40..=40 {
        for z in -40..=40 {
            for y in 151..=170 {
                w.set_block(x, y, z, block::AIR);
            }
            w.set_block(x, 150, z, block::BEDROCK);
        }
    }
    w
}

fn person(x: f32, z: f32) -> Person {
    Person { id: 1, pos: [x, 151.0, z], ahead: [0.0, 0.0, -1.0], hand: 0, mortal: true }
}

/// Run for some seconds. Helpers are served from `store`, words are kept.
fn run(w: &mut World, life: &mut Life, who: Person, store: &mut BTreeMap<block::Id, u16>, dark: bool, seconds: f32) -> Vec<Deed> {
    let mut all = Vec::new();
    let mut bodies = Bodies::new(1);
    let mut flow = Flow::default();
    for _ in 0..(seconds / DT) as usize {
        life.litter = bodies.lying().collect();
        for deed in life.step(w, &[who], dark, DT) {
            match deed {
                Deed::Break([x, y, z]) => {
                    let id = w.get_block(x, y, z);
                    w.set_block(x, y, z, block::AIR);
                    bodies.drop_item(id, physics::centre([x, y, z]));
                    bodies.collapse(w, &mut flow, &[[x, y, z]], [1.0, 0.0, 0.0]);
                }
                Deed::Place([x, y, z], id) => w.set_block(x, y, z, id),
                Deed::Copy(p) => {
                    assert!(w.can_place(p.at[0], p.at[1], p.at[2]));
                    w.set_block(p.at[0], p.at[1], p.at[2], p.id);
                    assert!(physics::structure::falling(w, &[p.at]).is_empty(), "{p:?} hangs in the air");
                }
                Deed::Ask { helper, person, id, count } => {
                    assert_eq!(person, 1);
                    let has = store.entry(id).or_default();
                    let gives = count.min(*has);
                    *has -= gives;
                    life.supply(helper, id, gives);
                }
                Deed::Give { id, count, .. } => *store.entry(id).or_default() += count,
                _ => {}
            }
            all.push(deed);
        }
        bodies.step(w, &mut flow, DT);
        let busy: Vec<_> = life.creatures.iter().filter(|c| c.species == Species::Helper && c.order == Order::Gather).map(|c| (c.id, c.pos)).collect();
        for (id, pos) in busy {
            bodies.collect(pos, DT, |thing| life.pick_up(id, thing));
        }
    }
    all
}

fn helper(life: &mut Life) -> &mut life::Creature {
    life.creatures.iter_mut().find(|c| c.species == Species::Helper).unwrap()
}

/// A room of stone with a door, a window and a flat roof.
fn room() -> Vec<(Cell, block::Id)> {
    let mut out = Vec::new();
    for y in 0..3 {
        for (x, z) in (0..5).flat_map(|x| (0..4).map(move |z| (x, z))) {
            let wall = x == 0 || x == 4 || z == 0 || z == 3;
            if wall && !(z == 3 && x == 1 && y < 2) {
                out.push(([x, y, z], if y == 1 && x == 3 { block::GLASS } else { block::BRICK }));
            }
        }
    }
    out.extend((0..5).flat_map(|x| (0..4).map(move |z| ([x, 3, z], block::WOOD_PLANKS))));
    out
}

/// The master builds the room at a place, the helper stands by.
fn show(w: &mut World, life: &mut Life, at: Cell) -> usize {
    let mut words = 0;
    for ([x, y, z], id) in room() {
        let c = [at[0] + x, at[1] + y, at[2] + z];
        w.set_block(c[0], c[1], c[2], id);
        words += life.saw(1, c, Act::Put { id, side: 0, faces: 0 }).is_some() as usize;
    }
    words
}

#[test]
fn a_helper_builds_what_it_has_watched_from_the_masters_supplies() {
    let mut w = field();
    let mut life = Life::new(3);
    life.add(Species::Helper, [2.5, 151.0, 2.5]).master = 1;
    assert_eq!(show(&mut w, &mut life, [-14, 151, -4]), 1, "it says once that it has understood");
    // The master looks to the east now, so the copy is turned.
    let who = Person { ahead: [1.0, 0.0, 0.0], ..person(0.5, 0.5) };
    let mut store = BTreeMap::from([(block::BRICK, 100), (block::GLASS, 5), (block::WOOD_PLANKS, 60)]);
    helper(&mut life).order(Order::Copy);
    let deeds = run(&mut w, &mut life, who, &mut store, false, 150.0);
    assert!(deeds.contains(&Deed::Say(1, Word::Done)), "{:?}", helper(&mut life).order);
    let count = |x0: i32, x1: i32, id: block::Id| (x0..x1).flat_map(|x| (151..160).flat_map(move |y| (-20..20).map(move |z| (x, y, z)))).filter(|c| w.get_block(c.0, c.1, c.2) == id).count();
    for (id, had) in [(block::BRICK, 100), (block::GLASS, 5), (block::WOOD_PLANKS, 60)] {
        let there = room().iter().filter(|p| p.1 == id).count();
        assert_eq!(count(1, 20, id), there, "{id}");
        assert_eq!(count(-20, 0, id), there);
        assert_eq!(store[&id] as usize, had - there, "nothing is made from nothing, nothing is lost");
    }
    // Four deep along the look, five wide.
    let xs: Vec<i32> = (1..20).filter(|x| (-20..20).any(|z| w.get_block(*x, 151, z) != block::AIR)).collect();
    assert_eq!(xs.len(), 4, "{xs:?}");
    assert!(life.lore.of(1).skills.level(Skill::Building) >= 1);
    // The story hears of it: where, and how large.
    let built = life.lore.of(1).built.clone();
    assert!(built.len() == 1 && built[0].1 >= room().len() * 9 / 10, "{built:?}");
}

#[test]
fn it_says_what_is_missing_and_goes_on_when_it_is_there() {
    let mut w = field();
    let mut life = Life::new(3);
    life.add(Species::Helper, [2.5, 151.0, 2.5]).master = 1;
    let who = person(0.5, 0.5);
    let mut store = BTreeMap::new();
    helper(&mut life).order(Order::Copy);
    let deeds = run(&mut w, &mut life, who, &mut store, false, 1.0);
    assert!(deeds.contains(&Deed::Say(1, Word::Nothing)), "it has seen nothing yet");
    show(&mut w, &mut life, [-14, 151, -4]);
    helper(&mut life).order(Order::Copy);
    let deeds = run(&mut w, &mut life, who, &mut store, false, 20.0);
    let lacks: Vec<_> = deeds.iter().filter_map(|d| if let Deed::Say(1, Word::Lacks(id, n)) = d { Some((*id, *n)) } else { None }).collect();
    let bricks = room().iter().filter(|p| p.1 == block::BRICK).count() as u16;
    assert_eq!(lacks, [(block::BRICK, bricks)]);
    assert!(!deeds.iter().any(|d| matches!(d, Deed::Copy(_))));
    store.extend([(block::BRICK, 100), (block::GLASS, 5), (block::WOOD_PLANKS, 60)]);
    let deeds = run(&mut w, &mut life, who, &mut store, false, 150.0);
    assert!(deeds.contains(&Deed::Say(1, Word::Done)));
}

#[test]
fn a_lesson_turns_and_a_new_place_begins_a_new_one() {
    let mut works = Watch::default();
    for (n, x) in [(0, 0), (1, 1), (2, 2), (3, 3), (4, 4), (5, 5), (6, 6)] {
        assert_eq!(works.put(Part { at: [x, 60, 0], id: block::RAIL, side: 1 }, 0), n == 5);
    }
    works.dug([6, 60, 0]);
    let row = works.lesson().unwrap().clone();
    assert_eq!(row.parts.len(), 6);
    let turned = row.facing(1);
    assert!(turned.parts.iter().all(|p| p.at[0] == turned.parts[0].at[0] && p.at[1] == 0 && p.side == 2));
    // Four quarters are the same again.
    let again = (0..4).fold(row.facing(0), |l: Lesson, n| l.facing((n + 1) % 4));
    assert_eq!(again.parts.len(), 6);
    assert!(again.parts.iter().all(|p| p.side == 1 && p.at[2] == again.parts[0].at[2]));
    // Two blocks elsewhere do not make it forget.
    works.put(Part { at: [90, 60, 0], id: block::STONE, side: 0 }, 0);
    works.put(Part { at: [91, 60, 0], id: block::STONE, side: 0 }, 0);
    assert_eq!(works.lesson().unwrap().parts.len(), 6);
}

#[test]
fn practice_makes_faster_but_never_endlessly() {
    let mut s = Skills::default();
    let mut steps = Vec::new();
    let mut before = s.pace(Skill::Building);
    assert_eq!(before, 1.0);
    for _ in 0..3000 {
        steps.extend(s.practise(Skill::Building));
        let now = s.pace(Skill::Building);
        assert!(now >= before && now < 2.5);
        before = now;
    }
    assert_eq!(steps, [1, 2, 3, 4, 5]);
    assert_eq!(s.level(Skill::Fighting), 0);
}

#[test]
fn it_brings_what_the_master_digs_for() {
    let mut taste = Taste::default();
    assert!(taste.of(block::WOOD_LOG) > 0.0 && taste.of(block::CLAY) == 0.0);
    (0..5).for_each(|_| taste.saw(block::CLAY));
    assert!(taste.of(block::CLAY) == 1.0 && taste.of(block::WOOD_LOG) == 0.0);
    (0..40).for_each(|_| taste.saw(block::SAND));
    assert!(taste.of(block::SAND) == 1.0 && taste.of(block::CLAY) == 0.0, "old habits fade");

    let mut w = field();
    // A bed of clay and one of gravel in the ground, and a wall somebody built.
    let mut chunk = |x: i32, z: i32, id: block::Id| {
        w.set_block(x, 150, z, id);
        w.set_block(x, 149, z, block::BEDROCK);
        w.modifications.remove(&(x, 150, z));
    };
    for (i, k) in (0..4).flat_map(|i| (0..4).map(move |k| (i, k))) {
        chunk(8 + i, 6 + k, block::CLAY);
        chunk(-8 - i, 6 + k, block::GRAVEL);
    }
    (0..4).for_each(|i| w.set_block(3 + i, 151, -5, block::CLAY));
    let mut life = Life::new(3);
    life.add(Species::Helper, [2.5, 151.0, 2.5]).master = 1;
    for _ in 0..4 {
        life.saw(1, [1, 151, 1], Act::Dug(block::CLAY));
    }
    helper(&mut life).order(Order::Gather);
    let mut store = BTreeMap::new();
    run(&mut w, &mut life, person(0.5, 0.5), &mut store, false, 70.0);
    println!("{store:?}");
    assert!(store.get(&block::CLAY).is_some_and(|n| *n >= 8), "{store:?}");
    assert!(!store.contains_key(&block::GRAVEL));
    assert!((0..4).all(|i| w.get_block(3 + i, 151, -5) == block::CLAY), "what somebody built stays");
}

#[test]
fn ways_lead_around_a_place_that_hurt() {
    let w = field();
    let mut life = Life::new(3);
    let c = life.add(Species::Helper, [0.5, 151.0, 0.5]);
    c.master = 1;
    let id = c.id;
    life.hit(id, 5.0, [1.5, 151.0, 0.5], &mut Vec::new());
    let shuns = life.lore.of(1).fears.cells();
    assert_eq!(shuns, [[0, 151, 0]]);
    let price = |at: Cell| life::learn::places::price(&shuns, at);
    let straight = path::find(&w, [-8, 151, 0], [8, 151, 0], 0, 2);
    let around = path::find_around(&w, [-8, 151, 0], [8, 151, 0], 0, 2, &price);
    assert!(straight.iter().any(|c| price(*c) > 0));
    assert_eq!(around.last(), Some(&[8, 151, 0]));
    assert!(around.iter().all(|c| price(*c) == 0), "{around:?}");
    life.lore.of(1).fears.fade(1300.0);
    assert!(life.lore.of(1).fears.list.is_empty());
}

#[test]
fn night_walkers_find_out_what_works_and_unlearn_it() {
    let mut random = Random(77);
    let mut t = Tactics::default();
    let mut nights = |t: &mut Tactics, open: Tactic| {
        let mut used = [0; 4];
        for n in 0..300 {
            let way = t.choose(&mut random);
            t.learn(way, if way == open { 3 } else { 0 });
            if n >= 100 {
                used[way as usize] += 1;
            }
        }
        used
    };
    let first = nights(&mut t, Tactic::Flank);
    assert!(first[1] > 150, "{first:?}");
    // The players watch their backs from now on.
    let then = nights(&mut t, Tactic::Pack);
    println!("{first:?} then {then:?}");
    assert!(then[3] > 130 && then[1] < 40, "{then:?}");
}

fn walker(life: &mut Life, tactic: Tactic, x: f32, z: f32) {
    life.add(Species::Husk, [x, 151.0, z]).mind.tactic = tactic;
}

fn husk(life: &Life) -> V3 {
    life.creatures.iter().find(|c| c.species == Species::Husk).unwrap().pos
}

#[test]
fn a_stalker_stands_still_while_it_is_seen() {
    let mut w = field();
    let mut life = Life::new(3);
    walker(&mut life, Tactic::Stalk, 0.5, -12.5);
    let mut store = BTreeMap::new();
    let seen = person(0.5, 0.5);
    let deeds = run(&mut w, &mut life, seen, &mut store, true, 6.0);
    assert!(length(sub(husk(&life), [0.5, 151.0, -12.5])) < 1.0, "{:?}", husk(&life));
    assert!(!deeds.iter().any(|d| matches!(d, Deed::Strike { .. })));
    let turned = Person { ahead: [0.0, 0.0, 1.0], ..seen };
    let deeds = run(&mut w, &mut life, turned, &mut store, true, 6.0);
    assert!(deeds.iter().any(|d| matches!(d, Deed::Strike { .. })));
}

#[test]
fn one_that_goes_around_strikes_from_behind() {
    let mut w = field();
    let mut life = Life::new(3);
    walker(&mut life, Tactic::Flank, 0.5, -14.5);
    let deeds = run(&mut w, &mut life, person(0.5, 0.5), &mut BTreeMap::new(), true, 20.0);
    let from = deeds.iter().find_map(|d| if let Deed::Strike { from, .. } = d { Some(*from) } else { None }).expect("a strike");
    assert!(from[2] > 0.5, "struck from {from:?}");
}

#[test]
fn a_dead_or_vanished_walker_leaves_its_experience() {
    let mut w = field();
    let mut life = Life::new(3);
    walker(&mut life, Tactic::Charge, 0.5, -3.5);
    run(&mut w, &mut life, person(0.5, 0.5), &mut BTreeMap::new(), true, 8.0);
    let id = life.creatures.iter().find(|c| c.species == Species::Husk).unwrap().id;
    life.hit(id, 999.0, [0.0, 151.0, 0.0], &mut Vec::new());
    assert!(life.lore.tactics.worth[0] > 0.5, "{:?}", life.lore.tactics);
    walker(&mut life, Tactic::Pack, 0.5, -10.5);
    run(&mut w, &mut life, person(0.5, 0.5), &mut BTreeMap::new(), true, 1.0);
    let id = life.creatures.iter().find(|c| c.mind.tactic == Tactic::Pack && c.species == Species::Husk).unwrap().id;
    life.hit(id, 999.0, [0.0, 151.0, 0.0], &mut Vec::new());
    assert!(life.lore.tactics.worth[3] < 0.5, "{:?}", life.lore.tactics);
}
