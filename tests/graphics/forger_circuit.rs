//! Cables, switches, gates and explosives, without a window.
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
use sim::{Effect, Sim};
use world::World;

const DT: f32 = 1.0 / 60.0;
const Y: i32 = 151;

/// Even ground at height 150.
fn table() -> Sim {
    let mut w = World::new(164);
    w.ensure_chunks_around(0, 0, 2);
    for x in -14..=14 {
        for z in -14..=14 {
            w.set_block(x, 150, z, BEDROCK);
        }
    }
    Sim::new(w)
}

fn run(s: &mut Sim, seconds: f32) -> Vec<Effect> {
    (0..(seconds / DT) as usize).flat_map(|_| s.step(&[], false, DT)).collect()
}

fn at(s: &Sim, x: i32, z: i32) -> block::Id {
    s.world.get_block(x, Y, z)
}

#[test]
fn a_switch_lights_a_lamp_through_a_cable_over_a_step() {
    let mut s = table();
    s.world.set_block(0, Y, 0, BATTERY);
    s.world.set_block(1, Y, 0, SWITCH);
    s.world.set_block(2, Y, 0, CABLE);
    // Up one step and down again.
    s.world.set_block(3, Y, 0, STONE);
    s.world.set_block(3, Y + 1, 0, CABLE);
    s.world.set_block(4, Y, 0, CABLE);
    s.world.set_block(5, Y, 0, LAMP);
    run(&mut s, 0.5);
    assert_eq!((at(&s, 2, 0), at(&s, 5, 0)), (CABLE, LAMP));
    assert!(s.touch([1, Y, 0]));
    run(&mut s, 0.5);
    assert_eq!((at(&s, 1, 0), at(&s, 4, 0), at(&s, 5, 0)), (SWITCH_LIVE, CABLE_ON, LAMP_ON));
    // Cut the cable.
    s.world.set_block(3, Y + 1, 0, AIR);
    run(&mut s, 0.5);
    assert_eq!((at(&s, 2, 0), at(&s, 4, 0), at(&s, 5, 0)), (CABLE_ON, CABLE, LAMP));
    s.world.set_block(3, Y + 1, 0, CABLE);
    run(&mut s, 0.5);
    assert_eq!(at(&s, 5, 0), LAMP_ON);
    s.touch([1, Y, 0]);
    run(&mut s, 0.5);
    assert_eq!((at(&s, 1, 0), at(&s, 5, 0)), (SWITCH, LAMP));
    assert!(s.world.sparks.is_empty(), "nothing goes on when all is quiet");
}

#[test]
fn gates_compute_in_every_direction() {
    for d in 0..4u8 {
        for (kind, table_of) in [(GATE_AND, 0b1000), (GATE_OR, 0b1110), (GATE_XOR, 0b0110), (GATE_NOT, 0b01)] {
            let ports: &[u8] = if kind == GATE_NOT { &[2] } else { &[1, 3] };
            for inputs in 0..1 << ports.len() {
                let mut s = table();
                s.world.set_block(0, Y, 0, gate_cell(kind, d, false));
                let [ox, _, oz] = circuit::AHEAD[d as usize];
                s.world.set_block(ox, Y, oz, LAMP);
                for (bit, port) in ports.iter().enumerate() {
                    let [x, _, z] = circuit::AHEAD[(d + port) as usize % 4];
                    s.world.set_block(x, Y, z, CABLE);
                    if inputs >> bit & 1 == 1 {
                        s.world.set_block(x * 2, Y, z * 2, BATTERY);
                    }
                }
                run(&mut s, 0.6);
                let lit = at(&s, ox, oz) == LAMP_ON;
                assert_eq!(lit, table_of >> inputs & 1 == 1, "gate {kind} direction {d} inputs {inputs:b}");
            }
        }
    }
}

#[test]
fn a_gate_fed_by_itself_blinks() {
    let mut s = table();
    // Looks east, the cable leads around to its back.
    s.world.set_block(0, Y, 0, gate_cell(GATE_NOT, 1, false));
    for (x, z) in [(1, 0), (1, 1), (0, 1), (-1, 1), (-1, 0)] {
        s.world.set_block(x, Y, z, CABLE);
    }
    let mut turns = 0;
    let mut last = at(&s, 1, 0);
    for _ in 0..120 {
        run(&mut s, DT * 1.5);
        let now = at(&s, 1, 0);
        turns += (now != last) as u32;
        last = now;
    }
    assert!((4..=20).contains(&turns), "{turns}");
}

#[test]
fn current_sets_off_a_charge_and_that_the_next() {
    let mut s = table();
    s.world.set_block(-3, Y, 0, BATTERY);
    s.world.set_block(-2, Y, 0, SWITCH);
    s.world.set_block(-1, Y, 0, CABLE);
    s.world.set_block(0, Y, 0, CHARGE);
    s.world.set_block(2, Y, 0, CHARGE);
    run(&mut s, 1.0);
    assert_eq!(at(&s, 0, 0), CHARGE);
    s.touch([-2, Y, 0]);
    let effects = run(&mut s, 2.0);
    assert_eq!(effects.iter().filter(|e| matches!(e, Effect::Blast(_))).count(), 2);
    assert_eq!((at(&s, 0, 0), at(&s, 2, 0)), (AIR, AIR));
    assert_eq!(s.world.get_block(0, 150, 0), BEDROCK);
}

#[test]
fn a_charge_lit_by_hand_waits_and_strikes_who_is_near() {
    let mut s = table();
    s.world.set_block(0, Y, 0, CHARGE);
    assert!(s.touch([0, Y, 0]));
    let person = |id, x| life::Person { id, pos: [x, Y as f32, 0.5], ahead: [0.0, 0.0, 1.0], hand: 0, mortal: true };
    let people = [person(1, 3.0), person(2, 30.0)];
    let mut strikes = Vec::new();
    for i in 0..(4.0 / DT) as usize {
        for e in s.step(&people, false, DT) {
            if let Effect::Strike { person, damage, .. } = e {
                assert!(i as f32 * DT > 2.9, "too early");
                strikes.push((person, damage));
            }
        }
    }
    assert_eq!(strikes.len(), 1);
    assert!(strikes[0].0 == 1 && strikes[0].1 > 30.0);
}

#[test]
fn a_thick_wall_shields_what_is_behind_it() {
    let mut s = table();
    for y in Y..Y + 4 {
        for z in -5..=5 {
            for x in 1..=3 {
                s.world.set_block(x, y, z, STONE);
            }
            s.world.set_block(4, y, z, GLASS);
            s.world.set_block(-4, y, z, GLASS);
        }
    }
    s.world.set_block(0, Y, 0, CHARGE);
    s.touch([0, Y, 0]);
    run(&mut s, 3.2);
    assert_eq!(at(&s, 4, 0), GLASS);
    assert_ne!(at(&s, -4, 0), GLASS);
    assert_eq!(at(&s, 1, 0), AIR);
}

#[test]
fn every_state_belongs_to_a_material() {
    for id in 0..=u16::MAX {
        if known(id) {
            assert!(!name(item(id)).is_empty());
            assert_eq!(is_slim(id), is_slim(item(id)));
        }
    }
    assert!(!known(PICKAXE) && known(159));
}

#[test]
fn small_parts_need_ground_and_gates_look_away() {
    let mut s = table();
    assert!(!s.put([0, Y + 3, 0], CABLE, [0.0, Y as f32, 3.0]));
    assert!(s.put([0, Y, 0], GATE_AND, [0.5, Y as f32, 4.0]));
    assert_eq!(gate(at(&s, 0, 0)), Some((GATE_AND, 0, false)));
}

#[test]
fn a_year_passes_with_snow_only_in_the_cold() {
    let mut w = weather::Weather::new(5);
    let (mut rained, mut snowed, mut flashes) = (0, 0, 0);
    for i in 0..(4.0 * weather::SEASON) as usize {
        for _ in 0..10 {
            w.step(0.1, false);
        }
        for v in [w.cloud, w.fall, w.flakes, w.wet, w.snow] {
            assert!((0.0..=1.0).contains(&v), "{i} {w:?}", w = (w.season, v));
        }
        rained += (w.wet > 0.8) as u32;
        snowed += (w.snow > 0.8) as u32;
        flashes += (w.flash > 0.6) as u32;
        if (0.5..2.7).contains(&w.season) {
            assert_eq!(w.snow, 0.0, "snow in season {}", w.season);
        }
        if (3.4..3.9).contains(&w.season) {
            assert!(w.snow > 0.2);
        }
        assert!(w.tones().iter().flatten().all(|v| (0.0..3.0).contains(v)));
    }
    assert!(rained > 200 && snowed > 60 && flashes > 5, "{rained} {snowed} {flashes}");
}

#[test]
fn the_wind_veers_and_blows_up_with_a_storm() {
    let mut w = weather::Weather::new(1);
    let mut at = |season: f32, kind| {
        w.set(season, kind, 0.0, 0.0);
        w.settle();
        w.wind()
    };
    let force = |[x, z]: [f32; 2]| math::length([x, 0.0, z]);
    let (mut north, mut south) = (0, 0);
    for i in 0..400 {
        let season = i as f32 * 0.01;
        let (calm, storm) = (at(season, weather::Kind::Clear), at(season, weather::Kind::Storm));
        assert!((0.2..0.5).contains(&force(calm)) && (0.65..1.2).contains(&force(storm)), "{calm:?} {storm:?}");
        assert!(calm[0] > 0.0, "mostly from the west");
        north += (calm[1] < -0.1) as i32;
        south += (calm[1] > 0.1) as i32;
        // No jumps, also not into the new year.
        let next = at((season + 0.0004) % 4.0, weather::Kind::Clear);
        assert!(math::length([next[0] - calm[0], 0.0, next[1] - calm[1]]) < 0.06);
    }
    assert!(north > 60 && south > 60, "{north} {south}");
}
