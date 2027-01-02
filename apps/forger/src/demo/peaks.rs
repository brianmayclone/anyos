//! Distant mountains in every light: at noon, with a low sun from the side,
//! at night, below an approaching storm and in the middle of it.

use super::{Demo, Scene};
use crate::block::AIR;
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

/// In front of a steep wall of rock on bare soil, beside a pane below the sky
/// and one below a roof. The weather stays as it was asked for.
pub fn cliff(s: &mut GameState) -> Demo {
    use crate::block::{DIRT, GLASS, WOOD_PLANKS};
    let (x0, z0) = s.sim.world.start;
    let height = |x: i32, z: i32| s.sim.world.height(x, z);
    let far = (-70i32..=70).flat_map(|i| (-70i32..=70).map(move |k| [x0 + i * 24, z0 + k * 24]));
    let top = far.max_by_key(|c| height(c[0], c[1])).unwrap_or([x0, z0]);
    // Level ground below the steepest wall around the peak.
    let around = (-25i32..=25).flat_map(|i| (-25i32..=25).map(move |k| [top[0] + i * 8, top[1] + k * 8]));
    let rise = |c: [i32; 2], d: [i32; 2]| {
        let at = |far: i32| height(c[0] + d[0] * far, c[1] + d[1] * far);
        at(18) - at(8) - 3 * (at(8) - at(0)).abs() - 2 * (at(0) - at(-5)).abs() - if at(0) < 66 { 90 } else { 0 }
    };
    let ways = [[1, 0], [-1, 0], [0, 1], [0, -1]];
    let all = around.flat_map(|c| ways.map(|d| (c, d)));
    let ([x, z], d) = all.max_by_key(|(c, d)| rise(*c, *d)).unwrap_or((top, [1, 0]));
    s.sim.world.ensure_chunks_around(x, z, 3);
    let w = &mut s.sim.world;
    let y = w.natural(x, z);
    let side = [-d[1], d[0]];
    let spot = |far: i32, off: i32| [x + d[0] * far + side[0] * off, z + d[1] * far + side[1] * off];
    for (far, off) in (-4..9).flat_map(|far| (-7..8).map(move |off| (far, off))) {
        let [px, pz] = spot(far, off);
        w.set_block(px, y, pz, DIRT);
        (y + 1..y + 5).for_each(|up| w.set_block(px, up, pz, AIR));
    }
    for (off, roofed) in [(5, false), (-6, true)] {
        for (up, k) in [(1, 0), (2, 0), (1, 1), (2, 1)] {
            let [px, pz] = spot(4, off + k);
            w.set_block(px, y + up, pz, GLASS);
        }
        for (far, k) in (0..9).flat_map(|far| (-3..4).map(move |k| (far, k))).filter(|_| roofed) {
            let [px, pz] = spot(far, off + k);
            w.set_block(px, y + 3, pz, WOOD_PLANKS);
        }
    }
    let [px, pz] = spot(-9, 0);
    s.player.set_flying(true);
    s.player.move_to(px as f32 + 0.5, s.sim.world.height(px, pz).max(y) as f32 + 3.0, pz as f32 + 0.5);
    (s.player.yaw, s.player.pitch) = (atan2(d[0] as f32, -d[1] as f32), 0.02);
    anyos_std::println!("forger: cliff from {} {} {}, {:?}", x, y, z, d);
    Demo::of(Scene::steps(|_, _| {}))
}
