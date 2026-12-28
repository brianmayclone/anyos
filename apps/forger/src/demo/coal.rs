//! A coal power station: it is lit, its chimneys smoke, a belt feeds it.

use super::{coal_yard, Demo, Scene};
use crate::block::*;
use crate::math::*;
use crate::physics::Cell;
use crate::state::GameState;

fn place(s: &GameState) -> Cell {
    let (x, _, z) = s.sim.world.spawn();
    let (x, z) = (x as i32, z as i32 - 18);
    [x, s.sim.world.height(x, z).max(66), z]
}

pub fn coal(s: &mut GameState) -> Demo {
    let at = place(s);
    coal_yard::build(&mut s.sim.world, at);
    (0..64).for_each(|_| {
        s.inventory.add_block(COAL_ORE);
    });
    s.player.set_flying(true);
    look(s, [13.0, 7.0, 17.0], [2.0, 7.0, 0.0]);
    Demo::of(Scene::steps(act))
}

fn look(s: &mut GameState, from: V3, to: V3) {
    let at = place(s).map(|v| v as f32);
    let there = |p: V3| [at[0] + 0.5 + p[0], at[1] + p[1], at[2] + 0.5 + p[2]];
    super::errands::look(s, there(from), there(to));
}

pub fn act(s: &mut GameState, second: u32) {
    let [x, y, z] = place(s);
    let cell = |c: Cell| [x + c[0], y + c[1], z + c[2]];
    match second {
        2 => coal_yard::BOILERS.iter().for_each(|b| {
            s.sim.stoke(cell(*b), 40);
            s.sim.tend(cell(*b), LIGHTER);
        }),
        24 => look(s, [3.0, 2.4, 9.0], [2.6, 1.6, 0.0]),
        32 => look(s, [-3.0, 1.0, 4.0], [0.4, 1.0, 0.2]),
        40 => look(s, [30.0, 14.0, 30.0], [2.0, 14.0, 0.0]),
        48 => look(s, [-7.5, 2.2, 6.0], [0.0, 1.0, 0.0]),
        _ => {}
    }
    if (4..60).contains(&second) {
        let [bx, by, bz] = cell(coal_yard::BELT_FROM).map(|v| v as f32 + 0.5);
        s.sim.bodies.drop_item(COAL_ORE, [bx, by + 0.75, bz]);
    }
    if second % 6 == 0 {
        for (at, u) in &s.sim.boilers.units {
            anyos_std::println!("forger: coal {}s {:?} {:?} power={}", second, at, u.fire, u.power);
        }
    }
}
