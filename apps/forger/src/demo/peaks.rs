//! Distant mountains in every light: at noon, with a low sun from the side,
//! at night, below an approaching storm and in the middle of it.

use super::{Demo, Scene};
use crate::math::*;
use crate::state::GameState;
use crate::weather::Kind;

/// Seconds for each light.
const LASTS: u32 = 8;

pub fn peaks(s: &mut GameState) -> Demo {
    let (x0, z0) = s.sim.world.start;
    let height = |x: i32, z: i32| s.sim.world.height(x, z);
    // Mountains to the east or west have the low sun beside them.
    let far = (-70i32..=70).flat_map(|i| (-70i32..=70).map(move |k| [x0 + i * 24, z0 + k * 24]));
    let top = far.max_by_key(|c| height(c[0], c[1])).unwrap_or([x0, z0]);
    let seat = (-6i32..=6).flat_map(|k| [-1, 1].map(|side| [top[0] + side * 290, top[1] + k * 16]));
    let [x, z] = seat.min_by_key(|c| height(c[0], c[1])).unwrap_or(top);
    let y = height(x, z).max(66) as f32 + 24.0;
    let high = height(top[0], top[1]);
    s.sim.world.ensure_chunks_around(x, z, 3);
    s.player.set_flying(true);
    s.player.move_to(x as f32 + 0.5, y, z as f32 + 0.5);
    let way = [(top[0] - x) as f32, (top[1] - z) as f32];
    (s.player.yaw, s.player.pitch) = (atan2(way[0], -way[1]), 0.05);
    anyos_std::println!("forger: peak of {} at {:?} seen from {} {}", high, top, x, z);
    Demo::of(Scene::steps(act))
}

/// The next light every few seconds.
pub fn act(s: &mut GameState, second: u32) {
    if second % LASTS != 0 {
        return;
    }
    let part = second / LASTS % 6;
    let hour = [12.0, 17.2, 6.8, 23.5, 12.0, 12.0][part as usize];
    crate::clock::set_day(86400, hour);
    let w = &mut s.sim.weather;
    let front = [0.0, 0.0, 0.0, 0.0, 0.32, 1.0][part as usize];
    w.set(w.season, if front > 0.0 { Kind::Storm } else { Kind::Clear }, 0.0, 0.0);
    w.settle();
    w.front = front;
    // The front stands behind the mountains.
    w.from = [sin_cos(s.player.yaw).0, -sin_cos(s.player.yaw).1];
    if front > 0.0 && front < 1.0 {
        (w.cloud, w.fall) = (0.35, 0.0);
    }
}
