//! Flowers, bees and the small insects over them, without a window.
#![allow(dead_code)]
extern crate alloc;
#[path = "../../libs/libforger/src/tokamak.rs"]
mod tokamak;
#[path = "../../libs/libforger/src/reactor.rs"]
mod reactor;
#[path = "../../libs/libforger/src/research.rs"]
mod research;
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
#[path = "../../libs/libforger/src/inventory.rs"]
mod inventory;
#[path = "../../libs/libforger/src/life.rs"]
mod life;
#[path = "../../libs/libforger/src/land.rs"]
mod land;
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
#[path = "../../libs/libforger/src/relief.rs"]
mod relief;
#[path = "../../libs/libforger/src/world.rs"]
mod world;

use block::*;
use land::flora;
use physics::bodies::Kind as Body;
use plants::{bees, swarm};
use sim::{Effect, Sim};
use swarm::{Kind, Mood};
use world::World;

const DT: f32 = 1.0 / 20.0;
const Y: i32 = 151;
const SPRING: f32 = 0.6;
const SUMMER: f32 = 1.4;

fn chunks(seed: u32, r: i32) -> World {
    let mut w = World::with_land(seed, land::NEWEST);
    w.ensure_chunks_around(0, 0, r);
    w
}

/// A lawn high above everything, in fine weather.
fn lawn() -> Sim {
    let mut w = World::new(164);
    w.ensure_chunks_around(0, 0, 3);
    for (x, z) in (-24..=24).flat_map(|x| (-24..=24).map(move |z| (x, z))) {
        w.set_block(x, Y - 2, z, BEDROCK);
        w.set_block(x, Y - 1, z, GRASS);
    }
    let mut s = Sim::new(w);
    s.rough = false;
    fine(&mut s, SPRING);
    s
}

fn fine(s: &mut Sim, season: f32) {
    (s.weather.season, s.weather.fall, s.weather.cloud) = (season, 0.0, 0.0);
}

fn run(s: &mut Sim, people: &[life::Person], season: f32, dark: bool, seconds: f32) -> Vec<Effect> {
    let mut out = Vec::new();
    for _ in 0..(seconds / DT) as usize {
        fine(s, season);
        out.extend(s.step(people, dark, DT));
    }
    out
}

fn bed(s: &mut Sim, x: i32, z: i32, n: i32) {
    for i in 0..n {
        s.world.set_block(x + i % 5, Y, z + i / 5, POPPY);
    }
}

fn lying(s: &Sim, id: block::Id) -> usize {
    s.bodies.cubes.iter().filter(|c| c.kind == Body::Item && c.id == id).count()
}

fn person(x: f32, z: f32) -> life::Person {
    life::Person { id: 1, pos: [x, Y as f32, z], ahead: [1.0, 0.0, 0.0], hand: AIR, mortal: true }
}

fn hive(s: &Sim, at: [i32; 3]) -> Option<u8> {
    combs(s.world.get_block(at[0], at[1], at[2]))
}

#[test]
fn flowers_grow_on_free_ground_and_every_kind_somewhere() {
    let mut seen = std::collections::BTreeMap::new();
    let (mut places, mut nests) = (0, 0);
    for seed in [42, 7, 164] {
        let w = chunks(seed, 9);
        for (x, z) in (-140..140).flat_map(|x| (-140..140).map(move |z| (x, z))) {
            let y = w.top(x, z);
            assert!(!is_flower(w.get_block(x, y, z)));
            places += (w.get_block(x, y, z) == GRASS) as usize;
            let id = w.get_block(x, y + 1, z);
            if is_flower(id) {
                *seen.entry(id).or_insert(0) += 1;
                assert!(plants::holds(id, w.get_block(x, y, z)));
            }
        }
        for at in &w.hives {
            nests += 1;
            assert_eq!(item(w.get_block(at[0], at[1], at[2])), item(NEST));
            assert!([[1, 0], [-1, 0], [0, 1], [0, -1]].iter().any(|s| w.get_block(at[0] + s[0], at[1], at[2] + s[1]) == WOOD_LOG));
        }
    }
    let all: usize = seen.values().sum();
    println!("{all} flowers on {places} blocks of grass, {nests} nests, {seen:?}");
    assert!((0.01..0.08).contains(&(all as f32 / places as f32)));
    assert!(seen.len() >= 8 && nests > 2);
    // Regions that are not near the middle have their own.
    let mut kinds = std::collections::BTreeSet::new();
    for region in [land::Region::Meadow, land::Region::Forest, land::Region::Desert, land::Region::Mountains, land::Region::North] {
        for h in [65, 75, 95] {
            kinds.extend((0..90).map(|i| flora::kind(3, i * 11, i * 7, region, h)));
        }
    }
    assert_eq!(kinds.len(), FLOWER_KINDS as usize);
}

#[test]
fn older_lands_stay_as_they_are_and_get_flowers_with_time() {
    let mut w = World::with_land(42, 3);
    w.ensure_chunks_around(0, 0, 4);
    let count = |w: &World| (-60..60).flat_map(|x| (-60..60).map(move |z| (x, z))).filter(|(x, z)| is_flower(w.get_block(*x, w.top(*x, *z) + 1, *z))).count();
    assert_eq!(count(&w), 0);
    let mut p = plants::Plants::new(3);
    let climate = plants::Climate { season: 1.2, cold: 0.0, rain: 0.0 };
    for _ in 0..1200 {
        p.step(&mut w, climate, &[[0.0, 70.0, 0.0]], |_| false, 3.0);
    }
    let n = count(&w);
    println!("{n} flowers after an hour");
    assert!((10..400).contains(&n));
}

#[test]
fn flowers_can_be_picked_planted_and_turned_into_dye() {
    let mut s = lawn();
    assert!(s.put([0, Y, 0], TULIP, [0.0, Y as f32, 3.0]));
    s.world.set_block(3, Y - 1, 0, STONE);
    assert!(!s.put([3, Y, 0], TULIP, [0.0, Y as f32, 3.0]));
    // Without ground it falls.
    s.dig([0, Y - 1, 0], [0.0, Y as f32, 3.0]);
    run(&mut s, &[], SPRING, false, 0.2);
    assert_eq!((s.world.get_block(0, Y, 0), lying(&s, TULIP)), (AIR, 1));
    for id in FLOWERS..FLOWERS + FLOWER_KINDS {
        assert!(is_flower(id) && flower_dye(id) < DYE_KINDS, "{}", name(id));
        assert!(inventory::RECIPES.iter().any(|r| dye(r.product).is_some() && r.needs.iter().any(|i| i.0 == id)), "{}", name(id));
    }
    for id in WOOLS..WOOLS + DYE_KINDS {
        assert!(inventory::RECIPES.iter().any(|r| r.product == id), "{}", name(id));
    }
    // Food for a flower brings more of them.
    s.world.set_block(9, Y, 9, IRIS);
    assert_eq!(s.tend([9, Y, 9], FERTILIZER), Some(true));
    let around = (5..14).flat_map(|x| (5..14).map(move |z| (x, z))).filter(|(x, z)| s.world.get_block(*x, Y, *z) == IRIS).count();
    assert!((2..=4).contains(&around));
}

#[test]
fn bees_need_flowers_warmth_and_light() {
    let after = |flowers: i32, season: f32, dark: bool| {
        let mut s = lawn();
        s.world.set_block(0, Y, 0, HIVE);
        assert!(bees::Bees::settle(&mut s.world, [0, Y, 0]));
        bed(&mut s, 2, 2, flowers);
        run(&mut s, &[], season, dark, 600.0);
        hive(&s, [0, Y, 0]).unwrap()
    };
    assert_eq!(after(14, SUMMER, false), COMBS);
    assert_eq!((after(0, SUMMER, false), after(14, 3.5, false), after(14, SUMMER, true)), (0, 0, 0));
}

#[test]
fn a_strong_colony_divides_into_a_free_hive() {
    let mut s = lawn();
    s.world.set_block(0, Y, 0, HIVES + COMBS as block::Id);
    s.world.set_block(6, Y, 0, HIVE);
    s.world.set_block(22, Y, 22, HIVE);
    run(&mut s, &[], SPRING, false, 1200.0);
    assert!(hive(&s, [6, Y, 0]).is_some() && hive(&s, [0, Y, 0]).unwrap() < COMBS);
    assert_eq!(hive(&s, [22, Y, 22]), None);
    // Not in autumn.
    let mut s = lawn();
    s.world.set_block(0, Y, 0, HIVES + COMBS as block::Id);
    s.world.set_block(6, Y, 0, HIVE);
    run(&mut s, &[], 2.4, false, 600.0);
    assert_eq!(hive(&s, [6, Y, 0]), None);
}

#[test]
fn a_net_catches_a_swarm_for_a_new_hive() {
    let mut s = lawn();
    s.world.set_block(0, Y, 0, HIVES + 1);
    s.world.set_block(4, Y, 0, HIVE);
    assert_eq!(s.tend([0, Y, 0], NET), Some(false));
    assert_eq!((lying(&s, SWARM), hive(&s, [0, Y, 0])), (0, Some(1)));
    s.world.set_block(0, Y, 0, HIVES + COMBS as block::Id);
    assert_eq!(s.tend([0, Y, 0], NET), Some(false));
    assert_eq!((lying(&s, SWARM), hive(&s, [0, Y, 0])), (1, Some(1)));
    assert_eq!(s.tend([4, Y, 0], SWARM), Some(true));
    assert_eq!(hive(&s, [4, Y, 0]), Some(0));
    // There is somebody in it already.
    assert_eq!(s.tend([4, Y, 0], SWARM), None);
    // A hive can be moved with them.
    s.dig([4, Y, 0], [0.0, Y as f32, 3.0]);
    assert_eq!((lying(&s, HIVE), lying(&s, SWARM)), (1, 2));
}

#[test]
fn honey_without_smoke_hurts() {
    let stings = |smoke: bool, gear: bool| {
        let mut s = lawn();
        s.world.set_block(0, Y, 0, HIVES + COMBS as block::Id);
        if smoke {
            s.world.set_block(2, Y, 0, CAMPFIRE);
            assert_eq!(s.tend([2, Y, 0], LIGHTER), Some(false));
        }
        if gear {
            s.armoured.push(1);
        }
        assert!(s.touch([0, Y, 0]) && !s.touch([0, Y, 0]));
        assert_eq!((lying(&s, HONEY), lying(&s, WAX), hive(&s, [0, Y, 0])), (3, 1, Some(0)));
        run(&mut s, &[person(1.5, 1.5)], SUMMER, false, 12.0).iter().filter(|e| matches!(e, Effect::Strike { damage, .. } if *damage == 4.0)).count()
    };
    let bare = stings(false, false);
    assert!((3..=6).contains(&bare), "{bare}");
    assert_eq!((stings(true, false), stings(false, true)), (0, 0));
}

#[test]
fn bees_help_wheat() {
    let ripe = |bees: bool| {
        let mut n = 0;
        let mut s = lawn();
        if bees {
            s.world.set_block(0, Y, 0, HIVES);
        }
        for (x, z) in (-9..=9).flat_map(|x| (2..9).map(move |z| (x, z))) {
            s.world.set_block(x, Y - 1, z, WET_FIELD);
            s.world.set_block(x, Y, z, wheat_cell(0));
        }
        // Water keeps the field wet.
        for x in -9..=9 { s.world.set_block(x, Y - 1, 5, WATER); s.world.set_block(x, Y, 5, AIR); }
        run(&mut s, &[], SUMMER, false, 150.0);
        for (x, z) in (-9..=9).flat_map(|x| (2..9).map(move |z| (x, z))) {
            n += wheat(s.world.get_block(x, Y, z)).unwrap_or(0) as usize;
        }
        n
    };
    let (with, without) = (ripe(true), ripe(false));
    println!("stages {with} with bees, {without} without");
    assert!(with as f32 > without as f32 * 1.1);
}

fn mood(hour: f32, season: f32) -> Mood {
    Mood { hour, season, cold: 0.0, fall: 0.0, wind: 0.35 }
}

#[test]
fn every_kind_has_its_time() {
    let (noon, night) = (mood(12.0, SUMMER), mood(23.5, SUMMER));
    assert!(noon.share(Kind::Butterflies) > 0.9 && noon.share(Kind::Bees) > 0.9 && noon.share(Kind::Dragonflies) > 0.9);
    assert!(noon.share(Kind::Fireflies) == 0.0 && noon.share(Kind::Moths) == 0.0);
    assert!(night.share(Kind::Fireflies) > 0.9 && night.share(Kind::Moths) > 0.9);
    assert!(night.share(Kind::Butterflies) == 0.0 && night.share(Kind::Bees) == 0.0);
    assert!(mood(1.0, SUMMER).share(Kind::Fireflies) > 0.9 && mood(19.0, SUMMER).share(Kind::Midges) > 0.9);
    for kind in [Kind::Butterflies, Kind::Dragonflies, Kind::Midges, Kind::Fireflies, Kind::Moths, Kind::Bees] {
        for hour in 0..24 {
            let m = mood(hour as f32, SUMMER);
            for bad in [Mood { fall: 0.6, ..m }, Mood { wind: 0.95, ..m }, Mood { season: 3.5, cold: 1.0, ..m }] {
                assert!(bad.share(kind) < 0.001, "{kind:?} {bad:?}");
            }
        }
    }
}

#[test]
fn swarms_are_few_and_the_same_for_everybody() {
    let mut most = 0;
    for seed in [42, 7, 164] {
        let w = chunks(seed, 6);
        for (hour, kinds) in [(12.0, [Kind::Butterflies, Kind::Dragonflies]), (19.0, [Kind::Midges, Kind::Midges]), (23.0, [Kind::Fireflies, Kind::Fireflies])] {
            let m = mood(hour, SUMMER);
            let mut seen = 0;
            for (x, z) in [(0.0, 0.0), (30.0, -20.0), (-40.0, 35.0)] {
                let eye = [x, w.height(x as i32, z as i32) as f32 + 1.6, z];
                let all = swarm::around(&w, eye, 34.0, &m);
                seen += all.iter().filter(|s| kinds.contains(&s.kind)).count();
                most = most.max(all.iter().map(|s| s.count).sum::<u32>());
                // A step aside they are the same ones.
                let beside = swarm::around(&w, math::add(eye, [2.0, 0.0, 0.0]), 34.0, &m);
                assert!(all.iter().filter(|s| (s.pos[0] - eye[0]).abs() < 30.0 && s.kind != Kind::Bees).all(|s| beside.contains(s)));
            }
            println!("{seed} at {hour}: {seen}");
        }
    }
    println!("at most {most} insects");
    assert!((5..240).contains(&most));
}

#[test]
fn insects_stay_with_their_swarm_and_move_smoothly() {
    let far = [900.0, 0.0, 0.0];
    for kind in [Kind::Butterflies, Kind::Dragonflies, Kind::Midges, Kind::Fireflies, Kind::Moths, Kind::Bees] {
        let s = swarm::Swarm { kind, pos: [5.0, 70.0, 5.0], to: [if kind == Kind::Bees { 9.0 } else { 5.0 }, 70.0, 5.0], count: 6, seed: 99 };
        for i in 0..6 {
            let mut last = s.insect(i, 5000.0, far).pos;
            for t in 1..3000 {
                let one = s.insect(i, 5000.0 + t as f32 * 0.02, far);
                assert!(math::length(math::sub(one.pos, s.pos)) < 9.0, "{kind:?}");
                assert!(math::length(math::sub(one.pos, last)) < 0.35, "{kind:?} jumps");
                assert!((0.0..=1.0).contains(&one.glow) && one.wings.abs() <= 1.0);
                last = one.pos;
            }
        }
    }
    // Butterflies keep away from people.
    let s = swarm::Swarm { kind: Kind::Butterflies, pos: [5.0, 70.0, 5.0], to: [5.0, 70.0, 5.0], count: 6, seed: 99 };
    for t in 0..500 {
        let one = s.insect(t % 6, t as f32 * 0.37, s.pos);
        assert!(math::length(math::sub(one.pos, s.pos)) > 1.0);
    }
}

#[test]
fn fireflies_go_into_a_net_but_not_endlessly() {
    let mut s = lawn();
    for x in -24..=24 {
        (0..4).for_each(|i| { s.world.set_block(x, Y + 2, -10 + i, LEAVES); });
    }
    fine(&mut s, SUMMER);
    s.hour = 23.5;
    let m = s.mood();
    let all = swarm::around(&s.world, [0.0, Y as f32, 0.0], 22.0, &m);
    let one = all.iter().find(|s| s.kind == Kind::Fireflies).expect("fireflies at the edge of a wood");
    let at = math::cell([one.pos[0], Y as f32 - 0.5, one.pos[2]]);
    for _ in 0..12 {
        assert_eq!(s.tend(at, NET), Some(false));
    }
    let n = lying(&s, GLOWWORM);
    assert!((1..=3).contains(&n), "{n}");
    s.hour = 12.0;
    assert_eq!(s.tend(at, NET), None);
}
