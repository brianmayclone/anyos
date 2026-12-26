//! A small nuclear plant in a hall of concrete: it starts, gives power, and
//! at the end nobody looks after its pumps.

use super::{Demo, Scene};
use crate::block::*;
use crate::math::*;
use crate::physics::Cell;
use crate::state::GameState;

/// Half the width of the hall, and its height.
const HALL: i32 = 4;
const HIGH: i32 = 8;

fn place(s: &GameState) -> Cell {
    let (x, _, z) = s.sim.world.spawn();
    let (x, z) = (x as i32, z as i32 - 16);
    [x, s.sim.world.height(x, z).max(66), z]
}

pub fn plant(s: &mut GameState) -> Demo {
    let [x, y, z] = place(s);
    build(&mut s.sim.world, [x, y, z]);
    for _ in 0..4 {
        s.sim.reactors.load(&s.sim.world, [x, y + 1, z]);
    }
    s.sim.science.research.known = 0b11_1111_1111;
    s.sim.science.research.deeds = [9, 14, 9, 52, 6, 4, 0];
    for (id, n) in [(GATE_AND, 8), (WHEEL, 10), (GOLD, 16), (COUNTER, 1)] {
        (0..n).for_each(|_| {
            s.inventory.add_block(id);
        });
    }
    s.player.set_flying(true);
    look(s, [7.5, 6.0, 9.5], [4.5, 3.0, 0.0]);
    Demo::of(Scene::Plant)
}

/// The core stands in a pool, a gangway leads around it. Turbines, generator
/// and battery stand outside in the open.
pub fn build(w: &mut crate::world::World, [x, y, z]: Cell) {
    let mut set = |c: Cell, id| w.set_block(x + c[0], y + c[1], z + c[2], id);
    for (i, k) in (-9..=12).flat_map(|i| (-9..=12).map(move |k| (i, k))) {
        (1..=16).for_each(|h| set([i, h, k], AIR));
        set([i, 0, k], CONCRETE);
        let edge = i.abs().max(k.abs());
        for h in 1..=HIGH {
            let id = if edge == HALL || h == HIGH && edge < HALL || edge == HALL - 1 && h <= 2 { CONCRETE } else if edge < HALL - 1 && h <= 2 { WATER } else { continue };
            set([i, h, k], id);
        }
        if (5..=8).contains(&i) && k.abs() <= 4 {
            (1..=2).for_each(|h| set([i, h, k], CONCRETE));
        }
    }
    set([0, 1, 0], CORE);
    for (i, k) in [(3, 0), (-3, 0), (0, 3), (0, -3)] {
        set([i, 2, k], PUMP);
    }
    // A cable around the gangway, but not in the corner of the panel.
    for (i, k) in (-3i32..=3).flat_map(|i| (-3i32..=3).map(move |k| (i, k))) {
        if i.abs().max(k.abs()) == 3 && !(i < -1 && k < -1) {
            set([i, 3, k], CABLE);
        }
    }
    set([-3, 3, -3], PANEL);
    set([-2, 3, -2], AIR);
    set([-2, 3, -3], GUARD);
    for i in 4..=5 {
        set([i, 3, 0], CABLE);
    }
    (-3..=4).for_each(|k| set([6, 3, k], CABLE));
    for k in [-2, -1, 1, 2] {
        set([5, 3, k], TURBINE);
    }
    set([7, 3, 0], fueled(TANK));
    set([7, 3, 2], BATTERY);
    for k in [-3, 4] {
        set([7, 3, k], LAMP);
    }
    // Light in the hall.
    set([-1, 3, 2], AIR);
}

/// Look from one place of the yard to another.
fn look(s: &mut GameState, from: V3, to: V3) {
    let [x, y, z] = place(s).map(|v| v as f32);
    let at = |p: V3| [x + 0.5 + p[0], y + p[1], z + 0.5 + p[2]];
    let (from, to) = (at(from), at(to));
    s.player.move_to(from[0], from[1], from[2]);
    let way = sub(to, add(from, [0.0, 1.6, 0.0]));
    s.player.yaw = atan2(way[0], -way[2]);
    s.player.pitch = atan2(-way[1], length([way[0], 0.0, way[2]]));
}

pub fn act(s: &mut GameState, second: u32) {
    let [x, y, z] = place(s);
    let core = [x, y + 1, z];
    let page = |s: &mut GameState, open: Option<Cell>| (s.backpack, s.lab) = (open.is_some(), open);
    match second {
        3 => s.sim.reactors.rods(core, 0.0),
        8 => look(s, [-2.6, 3.9, 2.4], [0.4, 1.6, -0.4]),
        16 => look(s, [2.4, 3.6, 2.6], [-3.0, 3.0, -3.0]),
        24 => page(s, Some([x - 3, y + 3, z - 3])),
        36 => {
            page(s, None);
            look(s, [9.5, 4.0, 6.0], [5.0, 3.2, 0.0]);
        }
        46 => {
            s.sim.world.set_block(x + 1, y + 3, z + 7, DESK);
            s.topic = 10;
            page(s, Some([x + 1, y + 3, z + 7]));
        }
        54 => {
            // Nobody has built what stops it, and the line breaks.
            page(s, None);
            look(s, [12.0, 7.0, 11.0], [0.0, 4.0, 0.0]);
            s.sim.world.set_block(x - 2, y + 3, z - 3, AIR);
            s.sim.world.set_block(x + 4, y + 3, z, CONCRETE);
        }
        50 => {
            page(s, None);
            (s.backpack, s.page) = (true, 2);
        }
        94 => {
            if let Some(u) = s.sim.reactors.units.get_mut(&core) {
                // The rest would take another minute.
                u.core.heat = u.core.heat.max(1900.0);
            }
        }
        112 => look(s, [-2.6, 5.2, 2.6], [0.4, 1.0, -0.4]),
        88 => look(s, [-1.6, 5.2, 2.6], [0.4, 1.0, -0.4]),
        _ => {}
    }
    if second % 3 == 0 {
        let Some(u) = s.sim.reactors.units.get(&core) else { return };
        anyos_std::println!("forger: plant {}s {:?} flux={} heat={} power={} rays={} pumps={:?} turbines={} hull={}", second, u.core.alarm(), u.core.flux, u.core.heat, u.out.power, u.out.rays, u.pumps, u.turbines, u.plant.hull);
    }
}
