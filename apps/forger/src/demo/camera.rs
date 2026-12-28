//! Where the player hovers and looks in a scene.

use crate::math::*;
use crate::state::GameState;

pub(super) fn stand(s: &mut GameState, [x, y, z]: [f32; 3], yaw: f32, pitch: f32) {
    s.sim.world.ensure_chunks_around(x as i32, z as i32, 4);
    s.player.set_flying(true);
    s.player.move_to(x, y, z);
    (s.player.yaw, s.player.pitch) = (yaw, pitch);
}

/// From one place to another.
pub(super) fn look(s: &mut GameState, from: V3, to: V3) {
    let way = sub(to, add(from, [0.0, 1.6, 0.0]));
    stand(s, from, atan2(way[0], -way[2]), atan2(-way[1], length([way[0], 0.0, way[2]])));
}
