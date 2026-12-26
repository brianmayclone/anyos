//! What the campaign begins with: rails that end behind the platform, a
//! broken viaduct and a buried tunnel.

use super::{Demo, Scene, Stop};
use crate::state::GameState;

pub fn last_rail(s: &mut GameState) -> Demo {
    let lines = &s.sim.world.lines;
    let mut stops = alloc::vec::Vec::new();
    let mut see = |[x, y, z]: [i32; 3], from: [f32; 3], to: [f32; 3]| {
        let at = |p: [f32; 3]| [x as f32 + p[0], y as f32 + p[1], z as f32 + p[2]];
        stops.push(Stop { from: at(from), to: at(to) });
    };
    if let Some(home) = lines.home() {
        see(home, [6.0, 4.0, 7.0], [30.0, 0.0, 0.0]);
        see(home, [34.0, 2.0, 1.5], [4.0, 1.0, 0.0]);
    }
    if let Some((gap, [before, fall])) = lines.wounds() {
        see(gap, [-14.0, 9.0, 24.0], [2.0, -5.0, 0.0]);
        see(gap, [-20.0, 1.2, 0.0], [10.0, -1.0, 0.0]);
        let to = [0, 1, 2].map(|i| (fall[i] - before[i]) as f32);
        see(before, [0.5, 0.4, 0.5], [to[0] + 0.5, to[1] + 1.0, to[2] + 0.5]);
    }
    s.player.set_flying(true);
    Demo::of(Scene::Tour(stops))
}
