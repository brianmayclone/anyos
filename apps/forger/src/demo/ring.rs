//! A Tokamak from the first cold to a burning ring that feeds itself.

use super::{ring_yard, Demo, Scene};
use crate::block::*;
use crate::math::*;
use crate::physics::Cell;
use crate::state::GameState;
use crate::tokamak::Wish;

fn place(s: &GameState) -> Cell {
    let (x, _, z) = s.sim.world.spawn();
    let (x, z) = (x as i32, z as i32 - 20);
    [x, s.sim.world.height(x, z).max(66), z]
}

pub fn ring(s: &mut GameState) -> Demo {
    let [x, y, z] = place(s);
    let half = ring_yard::HALF + 2;
    for (i, k) in (-half..=half).flat_map(|i| (-half..=half).map(move |k| (i, k))) {
        (0..=16).for_each(|h| s.sim.world.set_block(x + i, y + h, z + k, AIR));
        s.sim.world.set_block(x + i, y - 1, z + k, CONCRETE);
    }
    ring_yard::build(&mut s.sim.world, [x, y, z]);
    let heart = [x, y + 2, z];
    for _ in 0..8 {
        s.sim.rings.load(&s.sim.world, heart, DROPS);
    }
    // The scene need not wait minutes for the cold.
    if let Some(u) = s.sim.rings.units.get_mut(&heart) {
        u.ring.cold = 19.0;
    }
    s.sim.science.research.known = crate::research::ALL;
    for (id, n) in [(HEART, 1), (VESSEL, 16), (COIL, 8), (COOLER, 4), (HEATER, 4), (STILL, 1), (CONSOLE, 1), (DROPS, 8)] {
        (0..n).for_each(|_| {
            s.inventory.add_block(id);
        });
    }
    s.player.set_flying(true);
    look(s, [8.0, 6.5, 10.0], [0.0, 2.0, 0.0]);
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
    let heart = [x, y + 2, z];
    let page = |s: &mut GameState, open: Option<Cell>| (s.backpack, s.lab) = (open.is_some(), open);
    let ask = |s: &mut GameState, field, gas, heating| s.sim.rings.ask(heart, Wish { field, gas, heating });
    match second {
        3 => ask(s, 1.0, 0.0, 0.0),
        8 => look(s, [4.6, 2.6, 4.6], [0.0, 2.2, 0.0]),
        18 => look(s, [-9.0, 2.2, -1.0], [-6.0, 1.6, 2.0]),
        30 => {
            ask(s, 1.0, 0.8, 0.75);
            look(s, [5.4, 3.4, 3.4], [0.0, 2.2, -0.6]);
        }
        44 => page(s, Some([x - 5, y + 1, z + 5])),
        56 => {
            page(s, None);
            (s.backpack, s.page) = (true, 2);
        }
        62 => {
            page(s, None);
            look(s, [8.0, 6.5, 10.0], [0.0, 2.0, 0.0]);
        }
        74 => look(s, [1.4, 4.4, 5.2], [0.4, 2.0, 0.0]),
        // Too much gas ends it.
        84 => {
            ask(s, 1.0, 1.0, 0.6);
            look(s, [6.5, 4.0, 6.5], [0.0, 2.0, 0.0]);
        }
        _ => {}
    }
    let Some(u) = s.sim.rings.units.get(&heart) else { return };
    // A careful hand at the panel.
    if second < 84 && u.ring.lit() && u.wish.heating > 0.0 {
        s.sim.rings.ask(heart, Wish { heating: 0.0, ..u.wish });
    } else if second % 3 == 0 {
        anyos_std::println!("forger: ring {}s cold={} field={} gas={} heat={} power={} strain={} wear={} news={} {}", second, u.ring.cold, u.ring.field, u.ring.gas, u.ring.heat, u.out.power, u.out.strain, u.ring.wear, u.news.0, crate::ui::ring::told(u.news.1));
    }
}
