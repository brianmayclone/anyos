//! A city that has grown up at once: from afar and from its street, each by
//! day, in the evening and at night.

use super::{Demo, Scene};
use crate::land::city::{self, FIELD};
use crate::math::*;
use crate::state::GameState;
use crate::weather::Kind;

/// Seconds for each light.
const LASTS: u32 = 10;

pub fn skyline(s: &mut GameState, age: f32) -> Demo {
    let mut all = city::find(&s.sim.world.lines);
    anyos_std::println!("forger: {} cities", all.len());
    all.iter_mut().for_each(|c| c.grow(age));
    s.sim.world.lines.cities = all;
    s.player.set_flying(true);
    look(s, 0);
    Demo::of(Scene::steps(act))
}

fn look(s: &mut GameState, view: u32) {
    let Some(city) = s.sim.world.lines.cities.first() else { return };
    let [mx, my, mz] = city.middle;
    // A crossing two fields from the middle, and a place outside.
    let cross = [0, 1].map(|n| city.corner[n] + ([mx, mz][n] - city.corner[n]).div_euclid(FIELD) * FIELD);
    let (at, aim) = match view {
        0 => ([mx as f32 - 330.0, my as f32 + 62.0, mz as f32 - 210.0], [mx as f32, my as f32 + 34.0, mz as f32]),
        _ => ([cross[0] as f32 + 0.5, 0.0, (cross[1] - 5 * FIELD) as f32 + 6.5], [cross[0] as f32 + 1.5, 0.0, cross[1] as f32]),
    };
    let (x, z) = (at[0] as i32, at[2] as i32);
    s.sim.world.ensure_chunks_around(x, z, 3);
    let ground = s.sim.world.height(x, z) as f32;
    let y = if view == 0 { at[1].max(ground + 12.0) } else { ground + 1.2 };
    s.player.move_to(at[0], y, at[2]);
    let way = [aim[0] - at[0], aim[2] - at[2]];
    let far = sqrt(way[0] * way[0] + way[1] * way[1]);
    let rise = if view == 0 { (aim[1] - y) / far } else { 0.16 };
    (s.player.yaw, s.player.pitch) = (atan2(way[0], -way[1]), rise);
    anyos_std::println!("forger: city seen from {:?}", [at[0], y, at[2]]);
}

/// The next light every few seconds.
pub fn act(s: &mut GameState, second: u32) {
    if second % LASTS != 0 {
        return;
    }
    let part = second / LASTS % 6;
    crate::clock::set_day(86400, [11.0, 18.3, 22.5][part as usize % 3]);
    let w = &mut s.sim.weather;
    w.set(w.season, Kind::Clear, 0.0, 0.0);
    w.settle();
    if part % 3 == 0 {
        look(s, part / 3);
    }
}
