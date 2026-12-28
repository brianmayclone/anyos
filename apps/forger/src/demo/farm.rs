//! A pasture with everything that lives on a farm, and one on a rope.

use alloc::vec::Vec;

use super::{Demo, Scene, Stop};
use crate::block::*;
use crate::life::family::Genes;
use crate::life::farm::{Tie, YOUNG};
use crate::life::{Order, Species};
use crate::math::*;
use crate::net::server::HOST;
use crate::state::GameState;

pub fn farm(s: &mut GameState) -> Demo {
    let (x0, z0) = s.sim.world.start;
    let z0 = z0 - 14;
    for x in [x0 - 20, x0 + 20] {
        s.sim.world.ensure_chunks_around(x, z0, 3);
    }
    let y0 = s.sim.world.top(x0, z0).max(crate::world::SEA_LEVEL + 3);
    let w = &mut s.sim.world;
    for (x, z) in (-20..=20i32).flat_map(|x| (-14..=16i32).map(move |z| (x, z))) {
        for deep in (1..y0).rev().take(16) {
            if !w.is_solid(x0 + x, deep, z0 + z) {
                w.set_block(x0 + x, deep, z0 + z, DIRT);
            }
        }
        for up in 0..24 {
            let id = if up == 0 { GRASS } else { AIR };
            if w.get_block(x0 + x, y0 + up, z0 + z) != id {
                w.set_block(x0 + x, y0 + up, z0 + z, id);
            }
        }
    }
    let mut put = |x: i32, up: i32, z: i32, id: crate::block::Id, look: V3| {
        let at = [x0 + x, y0 + up, z0 + z];
        if !s.sim.put(at, id, sub(crate::sim::middle(at), look)) {
            anyos_std::println!("[forger/farm] no room for {} at {},{},{}", id, x, up, z);
        }
    };
    let north = [0.0, 0.0, -1.0];
    for x in -9..=9 {
        put(x, 1, -8, FENCE, north);
        put(x, 1, 6, if x == 2 { PADDOCK } else { FENCE }, north);
    }
    for z in -7..=5 {
        put(-9, 1, z, FENCE, north);
        put(9, 1, z, FENCE, north);
    }
    // An open shed with hay at the far side.
    for (x, z) in [(3, -7), (8, -7), (3, -4), (8, -4)] {
        for up in 1..=3 {
            put(x, up, z, WOOD_LOG, north);
        }
    }
    for (x, z) in (2..=9).flat_map(|x| (-8..=-3).map(move |z| (x, z))) {
        let at = [x0 + x, y0 + 4, z0 + z];
        s.sim.world.set_block(at[0], at[1], at[2], WOOD_PLANKS);
    }
    let mut put = |x: i32, up: i32, z: i32, id: crate::block::Id| {
        let at = [x0 + x, y0 + up, z0 + z];
        s.sim.world.set_block(at[0], at[1], at[2], id);
    };
    for (x, up, z) in [(5, 1, -7), (6, 1, -7), (7, 1, -7), (6, 2, -7), (7, 1, -6), (-4, 1, 0)] {
        put(x, up, z, HAY);
    }
    put(4, 1, -7, TORCH);
    let mut out = Vec::new();
    for (species, x, z, young, shorn) in [
        (Species::Shaggy, -2.0, -3.0, 0.0, false),
        (Species::Shaggy, -5.5, -4.5, 0.0, false),
        (Species::Shaggy, -3.6, -4.2, YOUNG * 0.9, false),
        (Species::Woolly, 1.5, 0.5, 0.0, false),
        (Species::Woolly, 3.4, 1.6, 0.0, true),
        (Species::Woolly, 2.6, -0.8, YOUNG, false),
        (Species::Hen, -1.0, 3.0, 0.0, false),
        (Species::Hen, 0.2, 3.8, 0.0, false),
        (Species::Hen, 0.6, 2.8, YOUNG, false),
        (Species::Hopper, 5.5, 3.5, 0.0, false),
        (Species::Woolly, -3.0, 9.5, 0.0, false),
        (Species::Shaggy, 5.0, 8.4, 0.0, false),
    ] {
        let c = s.sim.life.add(species, [x0 as f32 + x, y0 as f32 + 1.0, z0 as f32 + z]);
        c.farm.kept = true;
        c.farm.young = young;
        c.farm.full = 100.0;
        c.farm.wares = if shorn { 200.0 } else { 0.0 };
        // Every coat, and one male of each kind.
        let n = out.len();
        c.farm.genes = Genes { female: !matches!(n, 1 | 3 | 7), coat: [[0, 0], [1, 1], [0, 2], [0, 1], [1, 2], [2, 2], [2, 2], [0, 1], [1, 2]].get(n).copied().unwrap_or(if n == 10 { [2, 2] } else { [0, 0] }) };
        c.farm.fond = if matches!(n, 0 | 1 | 3 | 4) { 60.0 } else { 0.0 };
        c.farm.carries = if n == 11 { 20.0 } else { 0.0 };
        out.push(c.id);
    }
    let tie = |s: &mut GameState, id: u32, tie: Tie| {
        if let Some(c) = s.sim.life.creatures.iter_mut().find(|c| c.id == id) {
            c.farm.tie = tie;
        }
    };
    tie(s, out[10], Tie::Hand(HOST));
    tie(s, out[11], Tie::Post([x0 + 5, y0 + 1, z0 + 6]));
    let at = |x: f32, up: f32, z: f32| [x0 as f32 + x, y0 as f32 + up, z0 as f32 + z];
    let stops: Vec<Stop> = alloc::vec![
        Stop { from: at(-1.5, 1.6, 12.6), to: at(1.0, 1.6, 0.0) },
        Stop { from: at(9.5, 0.9, 10.8), to: at(5.0, 1.8, 7.0) },
        Stop { from: at(-6.5, 1.0, 5.0), to: at(-0.5, 1.8, 0.0) },
        Stop { from: at(-3.0, 1.0, 4.6), to: at(0.5, 1.3, 2.6) },
        Stop { from: at(7.5, 0.8, 4.8), to: at(2.0, 1.6, 0.0) },
        Stop { from: at(3.6, 1.0, -2.2), to: at(6.6, 1.0, -6.6) },
    ];
    Demo { arrive: Some((arrive, [x0, y0, z0])), ..Demo::of(Scene::Tour(stops)) }
}

/// The gate swings open for the picture in front of it.
pub fn arrive(s: &mut GameState, [x0, y0, z0]: [i32; 3], stage: u32) {
    if stage == 0 {
        s.sim.touch([x0 + 2, y0 + 1, z0 + 6]);
    }
}

/// A helper among the animals, whose master waits outside of the fence.
pub fn gate(s: &mut GameState) -> Demo {
    let Some((_, place)) = farm(s).arrive else { return Demo::of(Scene::Look) };
    let at = |x: f32, up: f32, z: f32| [place[0] as f32 + x, place[1] as f32 + up, place[2] as f32 + z];
    let helper = s.sim.life.add(Species::Helper, at(0.5, 1.0, 1.5));
    helper.master = HOST;
    helper.order(Order::Stay);
    let (from, to) = (at(-0.6, 1.0, 11.6), at(2.3, 1.6, 5.0));
    s.player.move_to(from[0], from[1], from[2]);
    let way = sub(to, add(from, [0.0, 1.6, 0.0]));
    s.player.yaw = atan2(way[0], -way[2]);
    s.player.pitch = atan2(-way[1], length([way[0], 0.0, way[2]]));
    Demo::of(Scene::steps(move |s, second| call(s, place, second)))
}

/// It is called after a while, and has to come through the gate.
pub fn call(s: &mut GameState, [x0, y0, z0]: [i32; 3], second: u32) {
    if second == 6 {
        crate::session::order(s, Order::Follow);
    }
    let open = set(s.sim.world.get_block(x0 + 2, y0 + 1, z0 + 6)).is_some_and(|d| d.open);
    let at = s.sim.life.creatures.iter().find(|c| c.species == Species::Helper).map(|c| sub(c.pos, [x0 as f32, y0 as f32, z0 as f32]));
    anyos_std::println!("[forger/gate] second {} open {} helper {:?}", second, open, at);
}
