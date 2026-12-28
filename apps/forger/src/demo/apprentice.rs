//! Somebody builds a small watchtower, the helper looks on and builds it
//! once more beside it.

use alloc::vec::Vec;

use super::{Demo, Scene};
use crate::block::*;
use crate::life::{Order, Species};
use crate::net::server::HOST;
use crate::state::GameState;

/// The tower in the order it is built, seen from its door.
fn tower() -> Vec<([i32; 3], crate::block::Id)> {
    let ring = |r: i32| (-r..=r).flat_map(move |x| (-r..=r).map(move |z| (x, z))).filter(move |(x, z)| x.abs().max(z.abs()) == r);
    let mut out = Vec::new();
    for y in 0..5 {
        for (x, z) in ring(1) {
            let door = z == 1 && x == 0 && y < 2;
            let window = y == 3 && (x == 0 || z == 0);
            if !door {
                out.push(([x, y, z], if window { GLASS } else if y == 0 { COBBLESTONE } else if x != 0 && z != 0 { WOOD_LOG } else { BRICK }));
            }
        }
    }
    out.extend((-1..=1).flat_map(|x| (-1..=1).map(move |z| ([x, 5, z], WOOD_PLANKS))));
    out.extend(ring(2).filter(|(x, z)| x.abs() + z.abs() < 4).map(|(x, z)| ([x, 5, z], WOOD_PLANKS)));
    out.push(([0, 6, 0], TORCH));
    out
}

pub fn apprentice(s: &mut GameState) -> Demo {
    let at = clearing(s);
    Demo::of(Scene::steps(move |s, second| act(s, at, second)))
}

/// The place, with the helper beside the player.
pub fn clearing(s: &mut GameState) -> [i32; 3] {
    let (x, _, z) = s.sim.world.spawn();
    let (x, z) = (x as i32, z as i32);
    let y = s.sim.world.top(x, z) + 1;
    s.sim.world.ensure_chunks_around(x, z, 3);
    // A level clearing.
    for (i, k) in (-16..=16).flat_map(|i| (-18..=8).map(move |k| (i, k))) {
        (0..24).for_each(|h| s.sim.world.set_block(x + i, y + h, z + k, AIR));
        (1..5).for_each(|d| s.sim.world.set_block(x + i, y - d, z + k, if d == 1 { GRASS } else { DIRT }));
    }
    s.player.move_to(x as f32 + 0.5, y as f32, z as f32 + 6.5);
    (s.player.yaw, s.player.pitch) = (0.0, 0.06);
    let helper = s.sim.life.add(Species::Helper, [x as f32 - 1.5, y as f32, z as f32 + 3.5]);
    helper.master = HOST;
    for id in [COBBLESTONE, BRICK, WOOD_LOG, GLASS, WOOD_PLANKS, TORCH] {
        (0..70).for_each(|_| {
            s.inventory.add_block(id);
        });
    }
    [x, y, z]
}

pub fn act(s: &mut GameState, [x, y, z]: [i32; 3], second: u32) {
    let plan = tower();
    let ahead = [0.0, 0.0, -1.0];
    let by = [x as f32 + 0.5, y as f32, z as f32 + 6.5];
    // Six blocks in a second.
    let from = (second.saturating_sub(2) * 6) as usize;
    if second >= 2 {
        for &([dx, dy, dz], id) in plan.iter().skip(from).take(6) {
            if s.sim.put_as(HOST, [x - 6 + dx, y + dy, z - 7 + dz], id, by, ahead) {
                s.inventory.spend(id);
            }
        }
    }
    if from >= plan.len() && from < plan.len() + 6 {
        crate::session::order(s, Order::Copy);
    }
    // Walkers of an earlier night have left something as well.
    if second == 3 {
        s.sim.life.lore.tactics.learn(crate::life::learn::tactics::Tactic::Stalk, 3);
        s.sim.life.lore.of(HOST).taste.saw(CLAY);
    }
    s.orders |= second == 30;
    let known = s.sim.life.lore.of(HOST).skills.0;
    let load = s.sim.life.creatures.iter().find(|c| c.species == Species::Helper).map(|c| (c.order, c.load, c.pos.map(|v| v as i32)));
    anyos_std::println!("[forger/apprentice] second {} helper {:?} practice {:?}", second, load, known.map(|v| v as i32));
}
