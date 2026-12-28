//! Stones that come loose above a steep slope, and sand beside them.

use super::{Demo, Scene};
use crate::block::*;
use crate::math::*;
use crate::state::GameState;

/// How far the slope is looked at.
const LONG: i32 = 14;

/// The steepest even slope near the start: its top and the way down.
fn slope(s: &GameState) -> ([i32; 3], [i32; 2]) {
    let w = &s.sim.world;
    let (x0, z0) = w.start;
    let mut best = (0, [x0, w.height(x0, z0), z0], [0, 1]);
    for (x, z) in (-24..=24).flat_map(|i| (-24..=24).map(move |k| (x0 + i * 16, z0 + k * 16))) {
        for [dx, dz] in [[1, 0], [-1, 0], [0, 1], [0, -1]] {
            let at = |i: i32| w.height(x + dx * i, z + dz * i);
            let even = (0..LONG).all(|i| (0..=2).contains(&(at(i) - at(i + 1))));
            let fall = at(0) - at(LONG);
            if even && at(LONG) > crate::world::SEA_LEVEL + 1 && fall > best.0 {
                best = (fall, [x, at(0), z], [dx, dz]);
            }
        }
    }
    (best.1, best.2)
}

pub fn rolling(s: &mut GameState) -> Demo {
    let ([x, y, z], [dx, dz]) = slope(s);
    s.sim.world.ensure_chunks_around(x, z, 4);
    // From the foot of the slope, a little to the side.
    let eye = [x + dx * (LONG + 5) + dz * 5, z + dz * (LONG + 5) + dx * 5];
    let up = s.sim.world.top(eye[0], eye[1]);
    let from = [eye[0] as f32 + 0.5, up as f32 + 1.0, eye[1] as f32 + 0.5];
    s.player.move_to(from[0], from[1], from[2]);
    let way = sub([x as f32, y as f32 - 5.0, z as f32], from);
    s.player.yaw = atan2(way[0], -way[2]);
    s.player.pitch = -0.12;
    anyos_std::println!("[forger/rolling] slope from {} down to {}", y, s.sim.world.height(x + dx * LONG, z + dz * LONG));
    let (top, way) = ([x, y, z], [dx, dz]);
    // Every three seconds, after the first look.
    Demo::of(Scene::always(move |demo, s, beat| {
        if beat.second >= 4 && beat.second / 3 != demo.stage {
            demo.stage = beat.second / 3;
            release(s, top, way);
        }
    }))
}

/// A few more come down.
pub fn release(s: &mut GameState, [x, _, z]: [i32; 3], [dx, dz]: [i32; 2]) {
    for i in -2..=2 {
        let (px, pz) = (x + dz * i * 2 + dx, z + dx * i * 2 + dz);
        let at = [px, s.sim.world.top(px, pz) + 4, pz];
        let id = if i == 0 { SAND } else { STONE };
        s.sim.world.set_block(at[0], at[1], at[2], id);
        s.sim.changed(at, add(at.map(|k| k as f32), [-dx as f32, 0.0, -dz as f32]));
    }
}
