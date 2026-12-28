//! A whole nuclear plant, lines with real power, villages with electric
//! light, and what is learnt on the way. Without a window.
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

use block::*;
use physics::Cell;
use reactor::Alarm;
use research::{Deed, Missing, Research, STUDIES};
use sim::{plant, science, Effect, Sim};
use world::World;

const DT: f32 = 1.0 / 20.0;
const Y: i32 = 151;
const CORE_AT: Cell = [0, Y + 1, 0];

fn table(land: u8) -> Sim {
    let mut w = World::new(164);
    w.land = land;
    w.ensure_chunks_around(0, 0, 2);
    for (x, z) in (-14..=14).flat_map(|x| (-14..=14).map(move |z| (x, z))) {
        w.set_block(x, 150, z, BEDROCK);
    }
    Sim::new(w)
}

/// Core in a pool with four pumps, a hull of concrete, turbines outside, a
/// line and something that starts it.
fn build(s: &mut Sim) {
    let w = &mut s.world;
    for (x, z) in (-4i32..=4).flat_map(|x| (-4i32..=4).map(move |z| (x, z))) {
        let edge = x.abs().max(z.abs());
        w.set_block(x, Y, z, CONCRETE);
        for h in 1..=8 {
            let id = match edge {
                4 => CONCRETE,
                _ if h == 8 => CONCRETE,
                3 if h <= 2 => CONCRETE,
                0..=2 if h <= 2 => WATER,
                _ => continue,
            };
            w.set_block(x, Y + h, z, id);
        }
    }
    for x in 5..=8 {
        for z in -3..=3 {
            w.set_block(x, Y + 2, z, CONCRETE);
        }
    }
    w.set_block(0, Y + 1, 0, CORE);
    for (x, z) in [(3, 0), (-3, 0), (0, 3), (0, -3)] {
        w.set_block(x, Y + 2, z, PUMP);
    }
    for (x, z) in (-3i32..=3).flat_map(|x| (-3i32..=3).map(move |z| (x, z))) {
        if x.abs().max(z.abs()) == 3 {
            w.set_block(x, Y + 3, z, CABLE);
        }
    }
    (4..=5).for_each(|x| w.set_block(x, Y + 3, 0, CABLE));
    (-2..=2).for_each(|z| w.set_block(6, Y + 3, z, CABLE));
    for z in [-2, -1, 1, 2] {
        w.set_block(5, Y + 3, z, TURBINE);
    }
    w.set_block(7, Y + 3, 0, fueled(TANK));
    w.set_block(7, Y + 3, 1, BATTERY);
}

fn run(s: &mut Sim, seconds: f32) -> Vec<Effect> {
    (0..(seconds / DT) as usize).flat_map(|_| s.step(&[], false, DT)).collect()
}

fn fill(s: &mut Sim) {
    (0..4).for_each(|_| assert!(s.reactors.load(&s.world, CORE_AT)));
    assert!(!s.reactors.load(&s.world, CORE_AT), "four rods fill it");
}

#[test]
fn a_plant_starts_and_then_feeds_its_own_pumps() {
    let mut s = table(0);
    build(&mut s);
    run(&mut s, 3.0);
    fill(&mut s);
    let u = &s.reactors.units[&CORE_AT];
    assert_eq!((u.pumps, u.turbines), ([4, 4], 4));
    assert!(u.plant.hull > 0.9, "{}", u.plant.hull);
    s.reactors.rods(CORE_AT, 0.0);
    run(&mut s, 90.0);
    let u = &s.reactors.units[&CORE_AT];
    assert!(u.out.power > 600.0 && u.core.alarm() == Alarm::Quiet, "{u:?}");
    assert_eq!(s.world.get_block(0, Y + 1, 0), CORE_ON);
    // The generator goes, the turbines keep the pumps running.
    s.world.set_block(7, Y + 3, 0, AIR);
    run(&mut s, 60.0);
    let u = &s.reactors.units[&CORE_AT];
    assert!(u.pumps == [4, 4] && u.out.power > 600.0, "{u:?}");
}

#[test]
fn without_its_line_the_core_melts_and_the_guard_prevents_it() {
    for guard in [false, true] {
        let mut s = table(0);
        build(&mut s);
        if guard {
            s.world.set_block(-2, Y + 3, -2, GUARD);
        }
        run(&mut s, 2.0);
        fill(&mut s);
        s.reactors.rods(CORE_AT, 0.0);
        run(&mut s, 60.0);
        s.world.set_block(4, Y + 3, 0, CONCRETE);
        let effects = run(&mut s, 120.0);
        let blasts = effects.iter().filter(|e| matches!(e, Effect::Blast(_))).count();
        let left = s.world.get_block(0, Y + 1, 0);
        if guard {
            assert_eq!((blasts, left == MELT), (0, false), "{:?}", s.reactors.units[&CORE_AT]);
        } else {
            assert_eq!((blasts, left), (1, MELT));
            assert!(s.reactors.rays([3.0, Y as f32, 3.0]) > 0.02);
        }
    }
}

#[test]
fn a_line_that_has_to_give_too_much_goes_dark() {
    let mut s = table(0);
    s.world.set_block(0, Y, 0, BATTERY);
    (1..=6).for_each(|x| s.world.set_block(x, Y, 0, CABLE));
    s.world.set_block(6, Y, 1, LAMP);
    run(&mut s, 1.0);
    assert_eq!(s.world.get_block(6, Y, 1), LAMP_ON);
    s.world.set_block(3, Y, 1, PUMP);
    run(&mut s, 1.0);
    assert_eq!(s.world.get_block(6, Y, 1), LAMP, "a pump is too much for a battery");
    s.world.set_block(4, Y, 1, fueled(TANK));
    run(&mut s, 1.0);
    assert_eq!(s.world.get_block(6, Y, 1), LAMP_ON);
}

#[test]
fn a_village_gets_light_and_loses_it_with_the_line() {
    let mut s = table(3);
    let site = (0..40).flat_map(|x| (0..40).map(move |z| (x * 96, z * 96))).find_map(|(x, z)| s.world.village(x, z)).expect("a village");
    let [x, y, z] = site.pos;
    s.world.ensure_chunks_around(x, z, 4);
    let lanterns = |s: &Sim, id| (-26..=26).flat_map(|dx| (-26..=26).map(move |dz| (dx, dz))).flat_map(|(dx, dz)| (1..=5).map(move |h| [x + dx, y + h, z + dz])).filter(|c| s.world.get_block(c[0], c[1], c[2]) == id && circuit::lantern(&s.world, *c)).count();
    let before = lanterns(&s, TORCH);
    assert!(before > 0);
    // High above the roofs, where nothing is in the way.
    let h = y + 30;
    for (dx, id) in [(0, STATION), (1, CABLE), (2, CABLE), (3, CABLE)] {
        s.world.set_block(x + dx, h, z, id);
    }
    let wish = circuit::town(&s.world, [x, h, z]).unwrap().1;
    for i in 0..(wish / 60.0) as i32 + 1 {
        s.world.set_block(x + 1 + i, h, z + 1, fueled(TANK));
        s.world.set_block(x + 1 + i, h, z, CABLE);
    }
    run(&mut s, 4.0);
    assert_eq!(s.world.get_block(x, h, z), STATION_ON, "{:?}", s.circuit.lines);
    assert_eq!((lanterns(&s, TORCH), lanterns(&s, LAMP_ON)), (0, before));
    run(&mut s, 30.0);
    assert!(s.science.research.deeds[Deed::PowerHours as usize] == 0);
    s.world.set_block(x + 1, h, z, AIR);
    run(&mut s, 4.0);
    assert_eq!((lanterns(&s, LAMP_ON), lanterns(&s, LAMP)), (0, before));
}

#[test]
fn glowing_stone_shows_itself_beside_a_mine() {
    let mut s = table(3);
    let seed = s.world.seed;
    let found: Vec<Cell> = (-30..30).flat_map(|x| (-30..30).flat_map(move |z| (4..24).map(move |y| [x, y, z]))).filter(|c| science::glows(seed, *c)).collect();
    let share = found.len() as f32 / (60.0 * 60.0 * 20.0);
    assert!((0.0005..0.02).contains(&share), "{share}");
    let hidden = |s: &Sim, c: &Cell| s.world.get_block(c[0], c[1], c[2]) == STONE && s.world.get_block(c[0], c[1] + 1, c[2]) == STONE;
    let at = *found.iter().find(|c| hidden(&s, c)).expect("some in the rock");
    let middle = [at[0] as f32, at[1] as f32, at[2] as f32];
    assert!(science::sense(&s.world, middle) > 0.5);
    s.dig([at[0], at[1] + 1, at[2]], middle);
    assert_eq!(s.world.get_block(at[0], at[1], at[2]), PITCH);
}

#[test]
fn everything_that_is_asked_for_can_be_done() {
    // Substances that some reaction gives.
    let made = lab::REACTIONS.iter().flat_map(|r| r.gives).filter(|g| (0..KINDS as Id).any(|id| lab::Stuff::of(id) == Some(g.0))).map(|g| g.0 as u32).fold(0u32, |m, s| m | 1 << s);
    let mut known = Research::default();
    for _ in 0..STUDIES.len() {
        for s in &STUDIES {
            for &(id, n) in s.samples {
                assert!(inventory::MATERIALS.contains(&id), "{} asks for {}", s.name, name(id));
                assert!(n <= 999);
                // Nothing needs what only comes after it.
                let recipe = inventory::RECIPES.iter().filter(|r| r.product == id).collect::<Vec<_>>();
                assert!(recipe.is_empty() || recipe.iter().any(|r| r.topic.is_none_or(|t| (t as u8) < s.topic as u8)));
            }
            for &(d, n) in s.deeds {
                assert!(d != Deed::Substances || n <= made.count_ones(), "{} of {}", n, made.count_ones());
                known.reach(d, n);
            }
            known.finish(s.topic, &|_| u16::MAX);
        }
    }
    assert_eq!(known.known, research::ALL);
    let none = Research::default();
    assert!(none.missing(&STUDIES[15], &|_| 0).any(|m| matches!(m, Missing::Topic(_))));
}

#[test]
fn cores_far_away_stay_as_they_are_built() {
    let mut s = table(0);
    build(&mut s);
    run(&mut s, 2.0);
    fill(&mut s);
    let unit = s.reactors.units[&CORE_AT].clone();
    let mut again = Sim::new(core::mem::replace(&mut s.world, World::new(1)));
    again.reactors.units.insert(CORE_AT, plant::Unit::new(unit.core));
    run(&mut again, 2.0);
    let now = &again.reactors.units[&CORE_AT];
    assert_eq!((now.core.fuel, now.pumps), (1.0, [4, 4]));
}

/// The core of the old plant makes ill, and a suit keeps nearly all away.
#[test]
fn a_suit_keeps_the_radiation_of_the_ruin_away() {
    let harm = |suit: bool, off: f32| {
        let mut s = table(0);
        s.world.lay(&[(CORE_AT, MELT)]);
        s.shielded.extend(suit.then_some(1));
        let who = life::Person { id: 1, pos: [CORE_AT[0] as f32 + off, Y as f32, 0.5], ahead: [0.0, 0.0, 1.0], hand: 0, mortal: true };
        let mut sum = 0.0;
        for _ in 0..600 {
            for e in s.step(&[who], false, 1.0 / 60.0) {
                if let sim::Effect::Strike { damage, .. } = e {
                    sum += damage;
                }
            }
        }
        sum / 10.0
    };
    let (near, far, suited) = (harm(false, 5.0), harm(false, 40.0), harm(true, 5.0));
    println!("a second: {near} near, {far} at the fence, {suited} in a suit");
    assert!(near > 1.0 && far < 0.1 && suited < 0.12, "{near} {far} {suited}");
}

/// Three blocks of concrete on every way out, and nothing less.
#[test]
fn a_molten_core_needs_a_thick_shell() {
    let mut s = table(0);
    let [x, y, z] = CORE_AT;
    s.world.lay(&[(CORE_AT, MELT)]);
    let mut wall = |r: std::ops::RangeInclusive<i32>, id: Id| {
        for (dx, dy, dz) in (-7..=7).flat_map(|a| (0..=7).flat_map(move |b| (-7..=7).map(move |c| (a, b, c)))) {
            if r.contains(&(dx as i32).abs().max(dy).max((dz as i32).abs())) {
                s.world.set_block(x + dx, y + dy, z + dz, id);
            }
        }
        sim::shell::closed(&s.world, CORE_AT)
    };
    assert_eq!(wall(3..=3, CONCRETE), 0.0);
    let two = wall(4..=4, CONCRETE);
    let three = wall(5..=5, CONCRETE);
    assert!(two < 0.6 && three >= 0.95, "{two} {three}");
    assert!(wall(5..=5, STONE) < 0.6, "stone is not enough");
}

/// Slag in the ground can be heard with a counter, and makes ill close by.
#[test]
fn slag_is_heard_from_afar() {
    let mut s = table(0);
    s.reactors.slag = vec![[0, Y - 3, 0]];
    let at = |d: f32| s.reactors.rays([d, Y as f32, 0.5]);
    assert!(at(0.5) > 0.15 && at(20.0) > 0.01 && at(20.0) < at(10.0) && at(60.0) == 0.0, "{} {} {}", at(0.5), at(20.0), at(60.0));
}
