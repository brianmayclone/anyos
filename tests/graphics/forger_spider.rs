//! Spiders: when they come, how they behave, grow, are tamed, and what their
//! skins are good for.
#![allow(dead_code)]
extern crate alloc;
#[path = "../../libs/libforger/src/tokamak.rs"]
mod tokamak;
#[path = "../../libs/libforger/src/reactor.rs"]
mod reactor;
#[path = "../../libs/libforger/src/research.rs"]
mod research;
#[path = "../../libs/libforger/src/inventory.rs"]
mod inventory;
#[path = "../../libs/libforger/src/diving.rs"]
mod diving;
#[path = "../../libs/libforger/src/survival.rs"]
mod survival;
#[path = "../../libs/libforger/src/lab.rs"]
mod lab;
#[path = "../../libs/libforger/src/archery.rs"]
mod archery;
#[path = "../../libs/libforger/src/angling.rs"]
mod angling;
#[path = "../../libs/libforger/src/fire.rs"]
mod fire;
#[path = "../../libs/libforger/src/hearth.rs"]
mod hearth;
#[path = "../../libs/libforger/src/block.rs"]
mod block;
#[path = "../../libs/libforger/src/circuit.rs"]
mod circuit;
#[path = "../../libs/libforger/src/life.rs"]
mod life;
#[path = "../../libs/libforger/src/math.rs"]
mod math;
#[path = "../../libs/libforger/src/noise.rs"]
mod noise;
#[path = "../../libs/libforger/src/plants.rs"]
mod plants;
#[path = "../../libs/libforger/src/physics.rs"]
mod physics;
#[path = "../../libs/libforger/src/machines.rs"]
mod machines;
#[path = "../../libs/libforger/src/sim.rs"]
mod sim;
#[path = "../../libs/libforger/src/weather.rs"]
mod weather;
#[path = "../../libs/libforger/src/land.rs"]
mod land;
#[path = "../../libs/libforger/src/relief.rs"]
mod relief;
#[path = "../../libs/libforger/src/world.rs"]
mod world;

use angling::{News, State};
use block::*;
use life::farm::Care;
use life::spider::{buried, mark, Nature, CROWD, MOST};
use life::{Order, Person, Species};
use math::*;
use sim::{Effect, Sim};
use world::World;

const DT: f32 = 1.0 / 60.0;
const ME: u32 = 1;

/// A level meadow high above the land.
fn meadow() -> Sim {
    let mut w = World::new(164);
    w.ensure_chunks_around(0, 0, 4);
    for (x, z) in (-60..=60).flat_map(|x| (-60..=60).map(move |z| (x, z))) {
        w.set_block(x, 149, z, BEDROCK);
        w.set_block(x, 150, z, GRASS);
    }
    let mut s = Sim::new(w);
    s.rough = false;
    s
}

/// A wide, dark cave far below the meadow.
fn cave() -> Sim {
    let mut s = meadow();
    for (x, z) in (-36..=36).flat_map(|x| (-36..=36).map(move |z| (x, z))) {
        assert!(s.world.natural(x, z) > 40);
        s.world.set_block(x, 29, z, BEDROCK);
        (30..=32).for_each(|y| s.world.set_block(x, y, z, AIR));
        s.world.set_block(x, 33, z, BEDROCK);
    }
    s
}

fn person(x: f32, z: f32) -> Person {
    Person { id: ME, pos: [x, 151.0, z], ahead: [0.0, 0.0, -1.0], hand: AIR, mortal: true }
}

fn run(s: &mut Sim, who: Person, dark: bool, seconds: f32) -> Vec<Effect> {
    (0..(seconds / DT) as usize).flat_map(|_| s.step(&[who], dark, DT)).collect()
}

/// The same, but nothing except spiders lives there.
fn alone(s: &mut Sim, who: Person, dark: bool, seconds: f32) -> Vec<Effect> {
    let mut out = Vec::new();
    for _ in 0..(seconds / DT) as usize {
        s.life.creatures.retain(|c| c.species == Species::Spider && c.id < 1000);
        s.life.sheds.retain(|_| true);
        out.extend(s.step(&[who], dark, DT));
    }
    out
}

fn wild(s: &Sim) -> usize {
    s.life.creatures.iter().filter(|c| c.is_wild_spider()).count()
}

fn spider(s: &mut Sim, x: f32, z: f32, nature: Nature) -> u32 {
    let c = s.life.add(Species::Spider, [x, 151.0, z]);
    c.nature = nature;
    c.health = c.whole();
    c.id
}

/// Only this one stays, whoever comes along is sent away.
fn only(s: &mut Sim, id: u32, who: Person, dark: bool, seconds: f32) -> Vec<Effect> {
    let mut out = Vec::new();
    for _ in 0..(seconds / DT) as usize {
        s.life.creatures.retain(|c| c.id == id);
        out.extend(s.step(&[who], dark, DT));
    }
    out
}

fn get(s: &Sim, id: u32) -> &life::Creature {
    s.life.creatures.iter().find(|c| c.id == id).expect("it is still there")
}

fn bites(out: &[Effect]) -> Vec<f32> {
    out.iter().filter_map(|e| if let Effect::Strike { damage, .. } = e { Some(*damage) } else { None }).collect()
}

fn calm() -> Nature {
    // One that does not shed its skin soon.
    Nature { until: 9999.0, ..Nature::default() }
}

fn angry(stage: u8) -> Nature {
    Nature { stage, angry: true, ..calm() }
}

#[test]
fn they_come_at_night_and_leave_with_the_sun() {
    let mut s = meadow();
    let me = person(0.5, 0.5);
    run(&mut s, me, false, 120.0);
    assert_eq!(wild(&s), 0, "none by day");
    let mut most = 0;
    for _ in 0..30 {
        run(&mut s, me, true, 10.0);
        most = most.max(wild(&s));
    }
    assert!((1..=CROWD).contains(&most), "{most} at night");
    run(&mut s, me, false, 90.0);
    assert_eq!(wild(&s), 0, "gone in the morning");
    assert!(!s.world.modifications.values().any(|id| *id == COBBLESTONE));
    s.life.winter = true;
    s.weather.season = 3.2;
    run(&mut s, me, true, 120.0);
    assert_eq!(wild(&s), 0, "none in the snow");
}

#[test]
fn caves_have_them_at_any_hour() {
    let mut s = cave();
    let me = Person { pos: [0.5, 30.0, 0.5], ..person(0.5, 0.5) };
    assert!(buried(&s.world, me.pos) && !buried(&s.world, [0.5, 151.0, 0.5]));
    let mut most = 0;
    for _ in 0..18 {
        run(&mut s, me, false, 10.0);
        most = most.max(wild(&s));
    }
    assert!((1..=CROWD).contains(&most), "{most} in the cave by day");
    assert!(s.life.creatures.iter().filter(|c| c.is_wild_spider()).all(|c| c.pos[1] < 34.0), "all of them down there");
    let ids: Vec<u32> = s.life.creatures.iter().filter(|c| c.is_wild_spider()).map(|c| c.id).collect();
    run(&mut s, me, false, 100.0);
    assert!(ids.iter().any(|id| s.life.creatures.iter().any(|c| c.id == *id)), "the sun does not reach them");
}

#[test]
fn a_shy_one_warns_before_it_bites_and_an_angry_one_does_not_ask() {
    let mut s = meadow();
    let me = person(0.5, 0.5);
    let id = spider(&mut s, 3.2, 0.5, calm());
    let out = only(&mut s, id, me, true, 4.0);
    assert!(get(&s, id).nature.rears && bites(&out).is_empty(), "front legs up, but no bite");
    let close = person(2.2, 0.5);
    let out = only(&mut s, id, close, true, 3.0);
    assert_eq!(bites(&out).len(), 1, "one bite for who comes closer, then it runs");
    let mut s = meadow();
    let id = spider(&mut s, 9.5, 0.5, angry(0));
    let small = bites(&only(&mut s, id, me, true, 9.0));
    let mut s = meadow();
    let id = spider(&mut s, 9.5, 0.5, angry(3));
    let large = bites(&only(&mut s, id, me, true, 9.0));
    assert!(small.len() > 2 && large.len() > 2 && large[0] > small[0] * 2.0, "{small:?} {large:?}");
}

#[test]
fn light_keeps_them_away_but_not_one_that_was_struck() {
    let mut s = meadow();
    s.world.set_block(0, 151, 0, TORCH);
    let me = person(1.5, 0.5);
    let id = spider(&mut s, 14.5, 0.5, angry(1));
    let out = only(&mut s, id, me, true, 20.0);
    assert!(bites(&out).is_empty() && get(&s, id).pos[0] > 6.0, "{:?}", get(&s, id).pos);
    s.slap(id, 1.0, me.pos);
    assert!(!bites(&only(&mut s, id, me, true, 15.0)).is_empty(), "rage is stronger than light");
}

#[test]
fn every_blow_makes_it_larger_until_it_dies() {
    let mut s = meadow();
    let me = person(0.5, 0.5);
    let id = spider(&mut s, 2.5, 0.5, calm());
    let before = get(&s, id).size();
    s.slap(id, 9.0, me.pos);
    let from = get(&s, id).pos;
    only(&mut s, id, me, true, 0.3);
    let c = get(&s, id);
    assert!(c.nature.stage == 0 && c.nature.angry && c.pos[1] > from[1] + 0.3, "first it flies");
    while get(&s, id).nature.stage == 0 {
        only(&mut s, id, me, true, DT);
        assert!(length(sub(get(&s, id).pos, from)) < 8.0);
    }
    let c = get(&s, id);
    let far = c.pos[0] - from[0];
    assert!((4.3..5.7).contains(&far) && c.pos[1] < 151.1, "{far} blocks back");
    assert!(c.nature.stage == 1 && c.nature.angry && c.nature.soft > 0.0 && c.size().0 > before.0 * 1.3);
    let skins = s.world.modifications.values().filter(|id| shed(**id).is_some()).count();
    assert_eq!(skins, 1, "the old skin lies there");
    let mut blows = 1;
    while !get(&s, id).is_down() {
        s.slap(id, 9.0, me.pos);
        only(&mut s, id, me, true, 1.0);
        blows += 1;
        assert!(blows < 20 && get(&s, id).nature.stage <= MOST);
    }
    assert!((5..12).contains(&blows), "{blows} blows");
    only(&mut s, id, me, true, 4.0);
    assert!(s.bodies.cubes.iter().any(|c| c.id == ROPE), "a rope is left");
}

#[test]
fn a_wall_stops_one_that_is_thrown_and_it_grows_there() {
    for wall in [true, false] {
        let mut s = meadow();
        let me = person(0.5, 0.5);
        for (x, z) in (5..=30).flat_map(|x| (-9..=9).map(move |z| (x, z))) {
            if wall {
                (151..=156).for_each(|y| s.world.set_block(x, y, z, BEDROCK));
            } else {
                // The edge of a deep pit.
                (130..=150).for_each(|y| s.world.set_block(x, y, z, if y == 130 { BEDROCK } else { AIR }));
            }
        }
        let id = spider(&mut s, 2.5, 0.5, calm());
        s.slap(id, 1.0, me.pos);
        only(&mut s, id, me, true, 3.2);
        let c = get(&s, id);
        assert_eq!(c.nature.stage, 1, "wall {wall}: {:?}", c.pos);
        assert!(if wall { c.pos[0] < 5.0 } else { c.pos[1] < 132.0 }, "wall {wall}: {:?}", c.pos);
    }
    // The largest is thrown as well, but keeps its size.
    let mut s = meadow();
    let me = person(0.5, 0.5);
    let id = spider(&mut s, 2.5, 0.5, angry(MOST));
    s.slap(id, 1.0, me.pos);
    only(&mut s, id, me, true, 0.45);
    assert!(get(&s, id).pos[0] > 6.0 && get(&s, id).nature.stage == MOST);
}

#[test]
fn an_arrow_kills_the_largest() {
    let mut s = meadow();
    let me = Person { hand: BOW, ..person(0.5, 0.5) };
    let id = spider(&mut s, 0.5, -7.5, angry(3));
    s.archery.arrows.clear();
    let other = spider(&mut s, 0.5, 30.5, calm());
    s.archery.arrows.push(archery::Arrow::shown(1, [0.5, 151.5, -3.0], [0.0, 0.0, -30.0], archery::Held::Flies, false));
    for _ in 0..60 {
        s.step(&[me], true, DT);
    }
    assert!(s.life.creatures.iter().find(|c| c.id == id).is_none_or(|c| c.is_down()), "dead at once");
    assert!(!get(&s, other).is_down());
}

#[test]
fn large_ones_neither_float_nor_get_stuck_at_a_wall() {
    let mut s = meadow();
    for z in -12..=12 {
        (151..=153).for_each(|y| s.world.set_block(5, y, z, if z == 0 { AIR } else { BEDROCK }));
    }
    let me = person(0.5, 0.5);
    let id = spider(&mut s, 9.5, 4.5, angry(3));
    let out = only(&mut s, id, me, true, 25.0);
    let c = get(&s, id);
    assert!(c.pos[1] < 151.6, "{:?}", c.pos);
    assert!(!bites(&out).is_empty(), "through the gap of one block: {:?}", c.pos);
}

#[test]
fn in_peace_it_sheds_its_skin_and_stays_peaceful() {
    let mut s = meadow();
    let far = person(0.5, 20.5);
    let id = spider(&mut s, 0.5, 0.5, Nature { until: 0.5, ..calm() });
    only(&mut s, id, far, true, 5.0);
    assert!(get(&s, id).nature.molt > 0.0 && get(&s, id).nature.turned > 0.9, "on its back");
    only(&mut s, id, far, true, 18.0);
    let c = get(&s, id);
    assert!(c.nature.stage == 1 && !c.nature.angry);
    // Whoever disturbs it is sorry.
    let mut s = meadow();
    let id = spider(&mut s, 0.5, 0.5, Nature { until: 0.5, ..calm() });
    only(&mut s, id, far, true, 3.0);
    only(&mut s, id, person(1.3, 0.5), true, 0.2);
    assert!(get(&s, id).nature.angry);
}

fn fish(s: &mut Sim, id: u32, patient: bool) -> Vec<News> {
    let me = Person { hand: ROD, ..person(0.5, 0.5) };
    let mut news = Vec::new();
    let mut casts = 0usize;
    for _ in 0..(120.0 / DT) as usize {
        s.life.creatures.retain(|c| c.id == id);
        if s.angling.line(ME).is_none() {
            casts += 1;
            let to = sub(get(s, id).pos, me.pos);
            let level = normalize([to[0], 0.0, to[2]]);
            let look = normalize([level[0], [-0.3, -0.2, -0.4][casts % 3], level[2]]);
            s.angling.cast(&s.world, ME, me.pos, look);
        }
        if let Some(l) = s.angling.line(ME).filter(|l| l.state == State::Beast) {
            let on = !patient || l.strain < 0.6 && !l.runs;
            s.angling.reel(ME, on);
        }
        for e in s.step(&[me], true, DT) {
            if let Effect::Angled { news: n, .. } = e {
                news.push(n);
                if matches!(n, News::Tamed | News::Silk | News::Enraged | News::Off) {
                    return news;
                }
            }
        }
    }
    news
}

#[test]
fn a_line_tames_a_small_one_and_takes_silk_from_a_large_one() {
    let mut s = meadow();
    let id = spider(&mut s, 0.5, -8.5, calm());
    let news = fish(&mut s, id, true);
    assert_eq!(news, [News::Grips, News::Tamed]);
    let c = get(&s, id);
    assert!(c.is_tame() && c.master == ME && c.farm.kept && c.nature.joy > 0.0);
    // It comes along, by day as well, and nobody has to fear it.
    let away = person(18.5, 0.5);
    let out = only(&mut s, id, away, false, 25.0);
    assert!(bites(&out).is_empty() && length(sub(get(&s, id).pos, away.pos)) < 4.0);
    let mut s = meadow();
    let id = spider(&mut s, 0.5, -8.5, angry(2));
    let news = fish(&mut s, id, true);
    assert_eq!(news, [News::Grips, News::Silk]);
    assert!(get(&s, id).nature.stage == 1 && !get(&s, id).is_tame());
    assert!(s.bodies.cubes.iter().any(|c| c.id == ROPE));
}

#[test]
fn a_torn_line_makes_it_furious() {
    let mut s = meadow();
    let id = spider(&mut s, 0.5, -8.5, calm());
    assert_eq!(fish(&mut s, id, false), [News::Grips, News::Enraged]);
    let n = get(&s, id).nature;
    assert!(n.angry && !n.tame && n.stage == 1);
}

#[test]
fn a_tame_one_fights_eats_and_listens_to_its_owner_only() {
    let mut s = meadow();
    let me = person(0.5, 0.5);
    let id = spider(&mut s, 2.5, 0.5, Nature { tame: true, ..calm() });
    s.life.creatures[0].master = ME;
    s.life.creatures[0].farm.kept = true;
    assert_eq!(s.life.care(id, 7, MEAT), Some((Care::Stranger, None, None)));
    assert_eq!(s.life.care(id, ME, MEAT), Some((Care::Meat(MEAT), Some(MEAT), None)));
    assert_eq!(s.life.care(id, ME, MEAT).map(|c| c.0), Some(Care::NotHungry));
    assert_eq!(s.life.care(id, ME, CHITIN), Some((Care::Plates, Some(CHITIN), None)));
    assert_eq!(s.life.care(id, ME, AIR).map(|c| c.0), Some(Care::Wait));
    assert_eq!(get(&s, id).order, Order::Stay);
    assert_eq!(s.life.care(id, ME, AIR).map(|c| c.0), Some(Care::Come));
    let foe = spider(&mut s, 7.5, 0.5, angry(0));
    let whole = get(&s, foe).health;
    for _ in 0..900 {
        s.life.creatures.retain(|c| c.id == id || c.id == foe);
        s.step(&[me], true, DT);
    }
    assert!(s.life.creatures.iter().find(|c| c.id == foe).is_none_or(|c| c.health < whole - 10.0), "it defends its owner");
    // Meals and nights later it grows, and wears what it has eaten.
    let c = s.life.creatures.iter_mut().find(|c| c.id == id).unwrap();
    (c.nature.meals, c.nature.nights, c.health) = (3, 2, c.whole());
    s.life.creatures.retain(|c| c.id == id);
    only(&mut s, id, me, false, 24.0);
    let n = get(&s, id).nature;
    assert!(n.stage == 1 && n.plates == 2 && n.tame && !n.angry, "{n:?}");
}

#[test]
fn friends_of_guests_wait_for_them() {
    let mut s = meadow();
    let id = spider(&mut s, 2.5, 0.5, Nature { tame: true, ..calm() });
    s.life.meet(5, "Ida");
    s.life.creatures[0].master = 5;
    assert_eq!(s.life.owner(get(&s, id)), mark("Ida"));
    s.life.part(|_| false);
    s.life.meet(6, "Ole");
    assert_ne!(get(&s, id).master, 6);
    s.life.meet(9, "Ida");
    assert_eq!(get(&s, id).master, 9);
}

#[test]
fn an_empty_skin_is_a_bait_until_it_crumbles() {
    let mut s = meadow();
    let me = person(0.5, 0.5);
    assert!(s.put([5, 151, 0], SHED, me.pos));
    let id = spider(&mut s, 11.5, 0.5, angry(1));
    let mut first = 0.0;
    while shed(s.world.get_block(5, 151, 0)).is_some() {
        assert!(bites(&only(&mut s, id, me, true, 0.5)).is_empty(), "it is busy with the skin");
        first += 0.5;
        assert!(first < 30.0);
    }
    assert!(first > 3.0);
    assert!(!bites(&only(&mut s, id, me, true, 10.0)).is_empty(), "then it remembers");
}

#[test]
fn skins_become_gel_and_armour() {
    let mut v = lab::Vessel::default();
    assert_eq!(lab::Stuff::of(SHED_HUGE), Some(lab::Stuff::Skin));
    v.add(lab::Stuff::Skin);
    v.add(lab::Stuff::Lye);
    (0..300).for_each(|_| assert!(!v.step(DT * 4.0)));
    assert_eq!(v.amount(lab::Stuff::Chitin), 0.0, "cold, nothing happens");
    v.burner = 1;
    (0..2400).for_each(|_| assert!(!v.step(DT * 4.0)));
    assert!(v.amount(lab::Stuff::Chitin) > 0.95, "{v:?}");
    assert_eq!(v.take(), [(CHITIN, 1)]);
    let mut v = lab::Vessel { burner: 1, ..Default::default() };
    v.add(lab::Stuff::Water);
    v.add(lab::Stuff::Chitin);
    v.add(lab::Stuff::Acid);
    (0..1200).for_each(|_| assert!(!v.step(DT * 4.0)));
    assert!(v.take().contains(&(GEL, 2)));
    // The largest skin has three times as much in it.
    let mut s = meadow();
    s.world.set_block(3, 151, 3, LAB);
    s.labs.work(&s.world, [3, 151, 3], lab::Deed::Add(SHED_HUGE));
    assert_eq!(s.labs.vessels[&[3, 151, 3]].amount(lab::Stuff::Skin), 3.0);
    let before = s.science.research;
    s.science.took(&[(CHITIN, 3), (GEL, 4)]);
    assert!(s.science.research == before, "no way around the minerals");
}

#[test]
fn chitin_halves_what_gets_through() {
    let me = person(0.5, 0.5);
    let mut hurt = [0.0; 2];
    for (i, h) in hurt.iter_mut().enumerate() {
        let mut s = meadow();
        if i == 1 {
            s.armoured.push(ME);
        }
        let id = spider(&mut s, 4.5, 0.5, angry(1));
        *h = bites(&only(&mut s, id, me, true, 5.0))[0];
    }
    assert!((hurt[1] - hurt[0] * survival::DENTS).abs() < 0.01, "{hurt:?}");
}

#[test]
fn what_others_see_survives_the_way_over_the_net() {
    let n = Nature { stage: 2, angry: true, plates: 1, soft: 1.0, rears: true, ..Default::default() };
    assert_eq!(Nature::from_u16(n.to_u16()), Some(n));
    assert_eq!(Nature::from_u16(0x400), None);
    assert_eq!(Nature::from_u16(3 << 2), None);
}
