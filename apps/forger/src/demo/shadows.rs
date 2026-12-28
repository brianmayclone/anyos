//! One view with every size of the shadow map in turn, or with one of them.

use super::{Demo, Scene};
use crate::state::GameState;

const SIZES: [u32; 4] = [1024, 2048, 4096, 1024];

pub fn shadows(s: &mut GameState, one: bool) -> Demo {
    let (x, _, z) = s.sim.world.spawn();
    let (x, z) = (x as i32, z as i32);
    s.sim.world.ensure_chunks_around(x, z, 3);
    let y = s.sim.world.top(x, z) + 14;
    s.player.set_flying(true);
    s.player.move_to(x as f32 + 0.5, y as f32, z as f32 + 0.5);
    (s.player.yaw, s.player.pitch) = (0.6, 0.3);
    Demo::of(Scene::fresh(move |s, second, new| work(s, second, new, one)))
}

pub(super) fn work(s: &mut GameState, second: u32, new: bool, one: bool) {
    if !new {
        return;
    }
    s.player.yaw = if second / 14 % 2 == 0 { 2.2 } else { 3.9 };
    if !one {
        s.renderer.shadow_map = SIZES[second as usize / 6 % SIZES.len()];
    }
    anyos_std::println!("forger: shadows {}s wish {} is {}", second, s.renderer.shadow_map, libgl_client::shadow_get_map_size());
}
