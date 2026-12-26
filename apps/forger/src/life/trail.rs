//! Prints of a pack across the land: from a village to a den, and further on
//! to a valley without people.

use alloc::vec::Vec;

use super::ground;
use crate::math::*;
use crate::physics::Cell;
use crate::world::World;

/// Places of the trail until the den, and how far they are from each other.
pub const TRAIL: usize = 5;
const LEG: f32 = 70.0;
/// Where they are led to: so many places further on.
pub const AWAY: usize = 4;
const START: f32 = 34.0;
/// How close prints are shown, and how far one step goes.
const SHOWN: f32 = 26.0;
const STEP: f32 = 0.62;

/// Dry places one after another, away from the village.
pub fn way(world: &World, [x, _, z]: Cell) -> Vec<[i32; 2]> {
    let mut random = Random(world.seed ^ (x as u32).wrapping_mul(0x9E37) ^ z as u32 ^ 0x3013);
    let dry = |[x, z]: [i32; 2]| (crate::world::SEA_LEVEL + 2..150).contains(&world.height(x, z));
    let mut best: Vec<[i32; 2]> = Vec::new();
    // The first direction without water in the way.
    for turn in 0..16 {
        let mut angle = random.unit() * 0.8 + turn as f32 * 0.39;
        let mut all = Vec::new();
        let mut at = [x as f32, z as f32];
        for k in 0..TRAIL + AWAY {
            let far = if k == 0 { START + LEG * 0.5 } else { LEG };
            let next = [0.0, 0.4, -0.4, 0.8, -0.8].into_iter().find_map(|bend| {
                let (s, c) = sin_cos(angle + bend + random.around(0.15));
                let to = [at[0] + s * far, at[1] - c * far];
                let walks = (1..=7).all(|i| dry([0, 1].map(|a| floor(at[a] + (to[a] - at[a]) * i as f32 / 7.0))));
                (walks && (k == 0 || world.village(floor(to[0]), floor(to[1])).is_none_or(|v| length([v.pos[0] as f32 - to[0], 0.0, v.pos[2] as f32 - to[1]]) > 60.0))).then_some((to, angle + bend * 0.5))
            });
            let Some((to, turned)) = next else { break };
            all.push(to.map(floor));
            (at, angle) = (to, turned);
        }
        if all.len() > best.len() {
            best = all;
        }
        if best.len() == TRAIL + AWAY {
            break;
        }
    }
    best
}

/// Steps of the pack between two places, those close to somebody.
pub fn steps(from: [i32; 2], to: [i32; 2], world: &World, near: V3) -> Vec<(V3, V3)> {
    let way = [(to[0] - from[0]) as f32, (to[1] - from[1]) as f32];
    let far = sqrt(way[0] * way[0] + way[1] * way[1]).max(1.0);
    let ahead = normalize([way[0], 0.0, way[1]]);
    let at = |s: f32| {
        // Nobody walks as straight as a line.
        let side = sin_cos(s * 0.09).0 * 2.6 * (s / 8.0).min((far - s) / 8.0).clamp(0.0, 1.0);
        [from[0] as f32 + 0.5 + ahead[0] * s - ahead[2] * side, 0.0, from[1] as f32 + 0.5 + ahead[2] * s + ahead[0] * side]
    };
    (0..(far / STEP) as i32)
        .map(|i| i as f32 * STEP)
        .map(|s| (at(s), normalize(sub(at(s + 0.3), at(s)))))
        .filter(|(p, _)| length([p[0] - near[0], 0.0, p[2] - near[2]]) < SHOWN && world.is_loaded(floor(p[0]), floor(p[2])))
        .filter_map(|(p, a)| Some(([p[0], ground(world, floor(p[0]), floor(p[2]))? as f32, p[2]], a)))
        .collect()
}

/// Name of the direction from one place to another.
pub fn heading(from: [i32; 2], to: [i32; 2]) -> &'static str {
    let (x, z) = ((to[0] - from[0]) as f32, (to[1] - from[1]) as f32);
    let eighth = floor((atan2(x, -z) / core::f32::consts::TAU + 1.0) * 8.0 + 0.5) % 8;
    ["to the north", "to the northeast", "to the east", "to the southeast", "to the south", "to the southwest", "to the west", "to the northwest"][eighth as usize]
}
