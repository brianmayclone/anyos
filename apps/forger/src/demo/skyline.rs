//! A city that has grown up at once: from afar and from its street, each by
//! day, in the evening and at night.

use super::{Demo, Scene};
use crate::land::city::{self, FIELD};
use crate::math::*;
use crate::state::GameState;
use crate::weather::Kind;

/// Seconds for each light.
const LASTS: u32 = 9;

pub fn skyline(s: &mut GameState, age: f32) -> Demo {
    let mut all = city::find(&s.sim.world.lines);
    anyos_std::println!("forger: {} cities", all.len());
    all.iter_mut().for_each(|c| c.grow(age));
    s.sim.world.lines.cities = all.into_iter().map(alloc::sync::Arc::new).collect();
    s.player.set_flying(true);
    look(s, 0);
    Demo::of(Scene::steps(act))
}

fn look(s: &mut GameState, view: u32) {
    let Some(city) = s.sim.world.lines.cities.first() else { return };
    let [mx, my, mz] = city.middle;
    // The street with the highest houses on both of its sides.
    let high = |i: i32, k: i32| city.house(i, k).map_or(0, |h| h.storeys.min(16) + 4);
    let lined = |&(i, k): &(i32, i32)| (0..7).map(|n| high(i - 1, k + n).min(high(i, k + n))).sum::<i32>();
    let all = (1..city::SIDE).flat_map(|i| (0..city::SIDE - 7).map(move |k| (i, k)));
    let (i, k) = all.max_by_key(lined).unwrap_or((32, 32));
    let cross = [city.corner[0] + i * FIELD, city.corner[1] + k * FIELD];
    let (at, aim) = match view {
        0 => ([mx as f32 - 470.0, my as f32 + 62.0, mz as f32 - 330.0], [mx as f32, my as f32 + 10.0, mz as f32]),
        // The edge, where a road leads out.
        2 => {
            let out = (city.reach() + 7.0) * FIELD as f32;
            ([mx as f32 - 26.0, my as f32 + 40.0, mz as f32 - out], [mx as f32, my as f32 - 8.0, mz as f32 - out + 150.0])
        }
        _ => ([cross[0] as f32 + 0.5, 0.0, cross[1] as f32 + 6.5], [cross[0] as f32 + 0.5, 0.0, cross[1] as f32 + 200.0]),
    };
    let (x, z) = (at[0] as i32, at[2] as i32);
    s.sim.world.ensure_chunks_around(x, z, 3);
    let ground = s.sim.world.height(x, z) as f32;
    let y = if view != 1 { at[1].max(ground + if view == 0 { 45.0 } else { 26.0 }) } else { ground + 1.2 };
    s.player.move_to(at[0], y, at[2]);
    let way = [aim[0] - at[0], aim[2] - at[2]];
    let far = sqrt(way[0] * way[0] + way[1] * way[1]);
    let rise = if view != 1 { (y - aim[1]) / far } else { 0.16 };
    (s.player.yaw, s.player.pitch) = (atan2(way[0], -way[1]), rise);
    anyos_std::println!("forger: city seen from {:?}", [at[0], y, at[2]]);
}

/// The town at the ford in one of its ages, seen from the bridge, from the
/// square and from above.
pub fn town(s: &mut GameState, age: f32) -> Demo {
    if let Some(mut town) = crate::land::ford::find(&s.sim.world.lines, None, None) {
        town.grow(age);
        s.sim.world.lines.ford = Some(alloc::sync::Arc::new(town));
    }
    s.player.set_flying(true);
    Demo::of(Scene::steps(walk))
}

fn walk(s: &mut GameState, second: u32) {
    if second % LASTS != 0 {
        return;
    }
    let part = (second / LASTS % 6) as usize;
    crate::clock::set_day(86400, [10.5, 21.0][part / 3]);
    let w = &mut s.sim.weather;
    w.set(w.season, Kind::Clear, 0.0, 0.0);
    w.settle();
    let Some(town) = s.sim.world.lines.ford.clone() else { return };
    let (from, up, to, high) = [([2, -34], 9.0, [0, 100], 7.0), ([7, 34], 4.5, [-8, 110], 8.0), ([-95, -45], 62.0, [0, 80], 0.0)][part % 3];
    let (at, aim) = (town.world(from), town.world(to));
    s.sim.world.ensure_chunks_around(at[0], at[1], 3);
    let y = town.pos[1] as f32 + up;
    s.player.move_to(at[0] as f32 + 0.5, y, at[1] as f32 + 0.5);
    let way = [(aim[0] - at[0]) as f32, (aim[1] - at[1]) as f32];
    let far = sqrt(way[0] * way[0] + way[1] * way[1]);
    (s.player.yaw, s.player.pitch) = (atan2(way[0], -way[1]), (up - high) / far);
    anyos_std::println!("forger: town seen from {:?}", [at[0], y as i32, at[1]]);
}

/// The next light every few seconds.
pub fn act(s: &mut GameState, second: u32) {
    if second % LASTS != 0 {
        return;
    }
    let part = second / LASTS % 9;
    crate::clock::set_day(86400, [11.0, 18.3, 22.5][part as usize % 3]);
    let w = &mut s.sim.weather;
    w.set(w.season, Kind::Clear, 0.0, 0.0);
    w.settle();
    if part % 3 == 0 {
        look(s, part / 3);
    }
}
