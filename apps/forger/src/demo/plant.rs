//! A small nuclear plant in a hall of concrete: it starts, gives power, and
//! at the end nobody looks after its pumps.

use super::{plant_yard, Demo, Scene};
use crate::block::*;
use crate::math::*;
use crate::physics::Cell;
use crate::state::GameState;

fn place(s: &GameState) -> Cell {
    let (x, _, z) = s.sim.world.spawn();
    let (x, z) = (x as i32, z as i32 - 16);
    [x, s.sim.world.height(x, z).max(66), z]
}

pub fn plant(s: &mut GameState) -> Demo {
    let [x, y, z] = place(s);
    plant_yard::build(&mut s.sim.world, [x, y, z]);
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
    Demo::of(Scene::steps(act))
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
