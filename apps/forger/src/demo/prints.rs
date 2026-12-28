//! A walk through snow and a look back at the own prints.

use super::{Demo, Scene};
use crate::block::SNOW;
use crate::state::GameState;

/// How far one walks, and how far a place for it is looked for.
const WAY: i32 = 22;
const AROUND: i32 = 60;

/// Even open snow, `WAY` blocks to the north.
fn lane(s: &GameState) -> Option<[f32; 3]> {
    let w = &s.sim.world;
    let (x0, _, z0) = s.player.position();
    let mut best: Option<(i32, [f32; 3])> = None;
    for (dx, dz) in (-AROUND..=AROUND).flat_map(|x| (-AROUND..=AROUND).map(move |z| (x, z))) {
        let (x, z) = (x0 as i32 + dx, z0 as i32 + dz);
        let y = w.height(x, z);
        let even = |i: i32| w.height(x, z - i) == y && w.get_block(x, y, z - i) == SNOW && !w.is_solid(x, y + 1, z - i) && !w.is_solid(x, y + 2, z - i);
        let far = dx.abs() + dz.abs();
        if best.is_none_or(|b| far < b.0) && (0..WAY).all(even) {
            best = Some((far, [x as f32 + 0.5, y as f32 + 1.1, z as f32 + 0.5]));
        }
    }
    best.map(|b| b.1)
}

pub fn prints(s: &mut GameState) -> Demo {
    let place = lane(s);
    anyos_std::println!("[forger/prints] walks at {:?}", place);
    if let Some([x, y, z]) = place {
        s.player.move_to(x, y, z);
    }
    (s.player.yaw, s.player.pitch) = (0.0, 0.3);
    Demo::of(Scene::steps(act))
}

pub fn act(s: &mut GameState, second: u32) {
    match second {
        1 => s.player.forward = true,
        5 => {
            // Around, and look at what was left behind.
            s.player.forward = false;
            (s.player.yaw, s.player.pitch) = (core::f32::consts::PI, 0.75);
        }
        10 => s.player.pitch = 0.3,
        _ => {}
    }
}
