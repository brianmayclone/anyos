//! A furnished house with light from a generator far away, and a mine.

use alloc::vec::Vec;

use super::{Demo, Scene, Stop};
use crate::block::*;
use crate::math::*;
use crate::state::GameState;

const NORTH: V3 = [0.0, 0.0, -1.0];
const SOUTH: V3 = [0.0, 0.0, 1.0];
const EAST: V3 = [1.0, 0.0, 0.0];
const WEST: V3 = [-1.0, 0.0, 0.0];
/// Depth of the mine.
const DEEP: i32 = 22;

pub fn home(s: &mut GameState) -> Demo {
    let (x0, z0) = s.sim.world.start;
    let z0 = z0 - 12;
    for x in [x0 - 16, x0 + 16, x0 + 40] {
        s.sim.world.ensure_chunks_around(x, z0, 3);
    }
    let y0 = s.sim.world.top(x0, z0).max(crate::world::SEA_LEVEL + 3);
    let w = &mut s.sim.world;
    for (x, z) in (-24..=50).flat_map(|x| (-14..=17).map(move |z| (x, z))) {
        for deep in (1..y0).rev().take(20) {
            if !w.is_solid(x0 + x, deep, z0 + z) {
                w.set_block(x0 + x, deep, z0 + z, DIRT);
            }
        }
        for up in 0..26 {
            let id = if up == 0 { GRASS } else { AIR };
            if w.get_block(x0 + x, y0 + up, z0 + z) != id {
                w.set_block(x0 + x, y0 + up, z0 + z, id);
            }
        }
    }
    house(s, [x0, y0, z0]);
    let mut put = |x: i32, up: i32, z: i32, id: crate::block::Id, look: V3| {
        let at = [x0 + x, y0 + up, z0 + z];
        if !s.sim.put(at, id, sub(crate::sim::middle(at), look)) {
            anyos_std::println!("[forger/home] no room for {} at {},{},{}", id, x, up, z);
        }
    };
    put(0, 1, 4, DOOR, NORTH);
    put(-4, 1, -2, BED, NORTH);
    for x in [-1, 0, 1] {
        put(x, 1, -3, SHELF, NORTH);
    }
    put(-2, 1, -3, SHELF, NORTH);
    put(2, 1, 0, TABLE, NORTH);
    put(3, 1, 0, TABLE, NORTH);
    put(1, 1, 0, CHAIR, EAST);
    put(2, 1, 1, CHAIR, NORTH);
    put(3, 1, -1, CHAIR, SOUTH);
    put(4, 1, -3, WORKBENCH, NORTH);
    put(-4, 1, 3, TORCH, NORTH);
    // From the mast through the wall to a switch, and on to the lamps.
    for x in [7, 6, 5] {
        put(x, 1, 2, CABLE, EAST);
    }
    put(4, 1, 2, SWITCH, NORTH);
    for x in [4, 3, 2] {
        put(x, 1, 3, CABLE, NORTH);
    }
    put(4, 1, 1, LAMP, NORTH);
    for x in [8, 27, 45] {
        put(x, 1, 2, POLE, NORTH);
    }
    put(46, 1, 2, GENERATOR, NORTH);
    mine(s, [x0, y0, z0]);
    s.sim.stoke([x0 + 46, y0 + 1, z0 + 2], 8);
    s.sim.touch([x0 + 4, y0 + 1, z0 + 2]);
    let at = |x: f32, up: f32, z: f32| [x0 as f32 + x, y0 as f32 + up, z0 as f32 + z];
    let low = 1.0 - DEEP as f32;
    let stops: Vec<Stop> = alloc::vec![
        Stop { from: at(-6.0, 3.4, 13.0), to: at(3.0, 2.4, 2.0) },
        Stop { from: at(-3.4, 1.4, 2.6), to: at(1.6, 1.6, -1.6) },
        Stop { from: at(4.2, 1.6, -1.6), to: at(-3.5, 1.4, -0.6) },
        Stop { from: at(42.5, 1.9, 6.0), to: at(46.2, 1.4, 2.4) },
        Stop { from: at(-10.5, 2.6, 4.8), to: at(-14.5, 0.4, 1.5) },
        Stop { from: at(-11.0, low + 0.1, 3.6), to: at(-4.5, low + 1.1, 2.2) },
        Stop { from: at(-9.0, low + 0.3, 2.5), to: at(-15.0, low + 1.6, 1.6) },
        Stop { from: at(3.6, low + 0.3, 2.5), to: at(9.0, low + 1.1, 2.5) },
        Stop { from: at(3.6, low + 0.3, 2.4), to: at(9.0, low + 1.1, 2.4) },
    ];
    Demo { home: Some([x0, y0, z0]), ..Demo::of(Scene::Tour(stops)) }
}

/// The door opens for a visitor, and somebody takes the props of the mine.
pub fn arrive(s: &mut GameState, [x0, y0, z0]: [i32; 3], stage: u32) {
    if stage == 0 {
        s.sim.touch([x0, y0 + 1, z0 + 4]);
    }
    if stage == 7 {
        for (x, z) in PROPS {
            for up in 1..=3 {
                let at = [x0 + x, y0 - DEEP + up, z0 + z];
                s.sim.dig(at, crate::sim::middle(at));
            }
        }
    }
}

/// Props of the chamber at the end of the mine.
const PROPS: [(i32, i32); 4] = [(6, 0), (6, 4), (10, 0), (10, 4)];

fn house(s: &mut GameState, [x0, y0, z0]: [i32; 3]) {
    let w = &mut s.sim.world;
    for (x, z) in (-5..=5i32).flat_map(|x| (-4..=4i32).map(move |z| (x, z))) {
        let edge = x.abs() == 5 || z.abs() == 4;
        let corner = x.abs() == 5 && z.abs() == 4;
        w.set_block(x0 + x, y0, z0 + z, WOOD_PLANKS);
        for up in 1..=4 {
            let window = (2..=3).contains(&up) && (z.abs() == 4 && matches!(x.abs(), 2 | 3) || x.abs() == 5 && matches!(z, -1 | 0));
            let id = match up {
                _ if corner => WOOD_LOG,
                1 | 2 if x == 0 && z == 4 => continue,
                1 if (x, z) == (2, 4) => LAMP,
                1 if (x, z) == (5, 2) => continue,
                _ if window => GLASS,
                1 => COBBLESTONE,
                _ => BRICK,
            };
            if edge {
                w.set_block(x0 + x, y0 + up, z0 + z, id);
            }
        }
        w.set_block(x0 + x, y0 + 5, z0 + z, WOOD_PLANKS);
    }
    for k in 0..=5 {
        for x in -6..=6 {
            for z in [k - 5, 5 - k] {
                w.set_block(x0 + x, y0 + 5 + k, z0 + z, WOOD_PLANKS);
            }
            // The gable.
            if x == -5 || x == 5 {
                for z in k - 4..=4 - k {
                    w.set_block(x0 + x, y0 + 5 + k, z0 + z, BRICK);
                }
            }
        }
    }
}

fn mine(s: &mut GameState, [x0, y0, z0]: [i32; 3]) {
    let floor = y0 - DEEP;
    let w = &mut s.sim.world;
    // Whole rock around it, without caves.
    for (x, z, up) in (-18..=15).flat_map(|x| (-5..=9).flat_map(move |z| (-1..=5).map(move |up| (x, z, up)))) {
        let n = ((x0 + x).wrapping_mul(73_856_093) ^ (floor + up).wrapping_mul(19_349_663) ^ (z0 + z).wrapping_mul(83_492_791)) as u32 >> 5;
        let id = match n % 23 {
            0 | 1 => COAL_ORE,
            2 | 3 => IRON_ORE,
            4 => GOLD_ORE,
            _ => STONE,
        };
        w.set_block(x0 + x, floor + up, z0 + z, id);
    }
    for up in 1..=DEEP {
        for z in 0..=3 {
            for x in -16..=-14 {
                let inside = x == -15 && (1..=2).contains(&z);
                let old = w.get_block(x0 + x, floor + up, z0 + z);
                if inside {
                    w.set_block(x0 + x, floor + up, z0 + z, AIR);
                } else if up == DEEP {
                    w.set_block(x0 + x, floor + up, z0 + z, COBBLESTONE);
                } else if !is_solid(old) {
                    w.set_block(x0 + x, floor + up, z0 + z, STONE);
                }
            }
        }
    }
    for (x, z, up) in (-14..=2).flat_map(|x| (0..=4).flat_map(move |z| (1..=3).map(move |up| (x, z, up)))) {
        w.set_block(x0 + x, floor + up, z0 + z, AIR);
    }
    for x in [-12, -8, -4, 0] {
        for up in 1..=2 {
            w.set_block(x0 + x, floor + up, z0, WOOD_LOG);
            w.set_block(x0 + x, floor + up, z0 + 4, WOOD_LOG);
        }
        for z in 0..=4 {
            w.set_block(x0 + x, floor + 3, z0 + z, WOOD_PLANKS);
        }
    }
    for (x, z, up) in (3..=13).flat_map(|x| (-2..=6).flat_map(move |z| (1..=3).map(move |up| (x, z, up)))) {
        let id = if PROPS.contains(&(x, z)) { WOOD_LOG } else { AIR };
        w.set_block(x0 + x, floor + up, z0 + z, id);
    }
    let mut put = |x: i32, up: i32, z: i32, id: crate::block::Id, look: V3| {
        let at = [x0 + x, floor + up, z0 + z];
        s.sim.put(at, id, sub(crate::sim::middle(at), look));
    };
    for up in 1..=DEEP {
        put(-15, up, 1, LADDER, NORTH);
    }
    for x in -13..=2 {
        put(x, 1, 2, RAIL, EAST);
    }
    put(-5, 1, 2, HOPPER, EAST);
    for x in [-11, -7, -3, 1] {
        put(x, 1, 0, TORCH, EAST);
    }
    for z in [-2, 6] {
        put(12, 1, z, TORCH, EAST);
        put(4, 1, z, TORCH, EAST);
    }
    // The rock counts as grown, not as built, so it comes down like any other.
    let rock = |id: crate::block::Id| matches!(id, STONE | COAL_ORE | IRON_ORE | GOLD_ORE);
    s.sim.world.modifications.retain(|&(_, y, _), id| y > floor + 5 || y < floor || !rock(*id));
}
