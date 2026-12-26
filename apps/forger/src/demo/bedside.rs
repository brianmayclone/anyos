//! A place to try things by hand: a workbench ahead, a bed to the right.

use crate::block;
use crate::state::GameState;

pub fn bedside(s: &mut GameState) {
    let (px, _, pz) = s.player.position();
    let [x, z] = [px as i32, pz as i32];
    let y = s.sim.world.top(x, z) + 3;
    for (dx, dz) in (-3..=4).flat_map(|a| (-4..=3).map(move |b| (a, b))) {
        s.sim.world.set_block(x + dx, y, z + dz, block::WOOD_PLANKS);
        (1..=6).for_each(|h| s.sim.world.set_block(x + dx, y + h, z + dz, block::AIR));
    }
    s.sim.world.set_block(x, y + 1, z - 2, block::WORKBENCH);
    s.sim.world.set_block(x - 2, y + 1, z - 3, block::TORCH);
    let at = [x as f32 + 0.5, y as f32 + 1.0, z as f32 + 0.5];
    s.sim.put([x + 2, y + 1, z], block::BED, at);
    s.player.move_to(at[0], at[1], at[2]);
    (s.player.yaw, s.player.pitch) = (0.0, 0.5);
}
