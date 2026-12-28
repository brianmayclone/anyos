//! Prints of a pack across the land: from a village to a den, and further on
//! to a valley without people.

use alloc::vec::Vec;
use core::cmp::Reverse;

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

/// Blocks between two looks at the ground, how much it may rise between them
/// for somebody on four legs, and what no way may go over. In steep land the
/// higher limits are taken.
const LOOK: f32 = 3.5;
const EASY: i32 = 3;
const WALLS: [i32; 3] = [6, 9, 14];

/// Rises along a straight line that are too much for paws. None through
/// water or over a wall.
fn hardship(world: &World, from: [f32; 2], to: [f32; 2], wall: i32) -> Option<i32> {
    let far = length([to[0] - from[0], 0.0, to[1] - from[1]]);
    let looks = (far / LOOK) as i32 + 1;
    let height = |i: i32| {
        let at = [0, 1].map(|a| floor(from[a] + (to[a] - from[a]) * i as f32 / looks as f32));
        world.height(at[0], at[1])
    };
    let (mut before, mut hard) = (height(0), 0);
    for i in 1..=looks {
        let here = height(i);
        let rise = (here - before).abs();
        if !(crate::world::SEA_LEVEL + 2..150).contains(&here) || rise > wall {
            return None;
        }
        hard += (rise - EASY).max(0);
        before = here;
    }
    Some(hard)
}

/// Legs that are looked at before a search turns to another side.
const EFFORT: usize = 260;

/// A place on the way, where it came from, and the ways on from there with
/// the easiest last.
struct Place {
    at: [f32; 2],
    on: Vec<(i32, [f32; 2], f32)>,
}

/// Dry places one after another, away from the village, over ground that
/// wolves and people can walk on.
pub fn way(world: &World, village: Cell) -> Vec<[i32; 2]> {
    let mut best = Vec::new();
    for wall in WALLS {
        let found = search(world, village, wall);
        if found.len() > best.len() {
            best = found;
        }
        if best.len() == TRAIL + AWAY {
            break;
        }
    }
    best
}

fn search(world: &World, [x, _, z]: Cell, wall: i32) -> Vec<[i32; 2]> {
    let mut random = Random(world.seed ^ (x as u32).wrapping_mul(0x9E37) ^ z as u32 ^ 0x3013);
    let begin = random.unit() * core::f32::consts::TAU;
    let home = [x as f32, z as f32];
    let from_home = |[a, b]: [f32; 2]| length([a - home[0], 0.0, b - home[1]]);
    let lonely = |[x, z]: [f32; 2]| world.village(floor(x), floor(z)).is_none_or(|v| length([v.pos[0] as f32 - x, 0.0, v.pos[2] as f32 - z]) > 60.0);
    let mut looked = 0;
    // The ways on from a place: all around the village, later mostly ahead.
    let mut ways = |at: [f32; 2], angle: f32, first: bool| {
        let bends: &[f32] = if first { &[0.0, 0.5, 1.0, 1.5, 2.0, 2.5, 3.0, 3.5, 4.0, 4.5, 5.0, 5.5, 6.0] } else { &[0.0, 0.3, -0.3, 0.6, -0.6, 0.9, -0.9, 1.3, -1.3] };
        let far = if first { START + LEG * 0.5 } else { LEG };
        let mut on: Vec<(i32, [f32; 2], f32)> = bends.iter().filter_map(|bend| {
            looked += 1;
            let (s, c) = sin_cos(angle + bend);
            let to = [at[0] + s * far, at[1] - c * far];
            // Always further away, so that it never turns in a circle.
            let good = first || lonely(to) && from_home(to) > from_home(at) + 15.0;
            good.then(|| hardship(world, at, to, wall)).flatten().map(|h| (h, to, angle + if first { *bend } else { bend * 0.6 }))
        }).collect();
        on.sort_by_key(|o| Reverse(o.0));
        (Place { at, on }, looked)
    };
    let mut open = Vec::from([ways(home, begin, true).0]);
    let mut best: Vec<[i32; 2]> = Vec::new();
    let mut begun = 0;
    while let Some(last) = open.last_mut() {
        let Some((_, to, angle)) = last.on.pop() else {
            open.pop();
            continue;
        };
        let (place, looked) = ways(to, angle, false);
        open.push(place);
        if open.len() - 1 > best.len() {
            best = open[1..].iter().map(|p| p.at.map(floor)).collect();
        }
        if best.len() == TRAIL + AWAY {
            break;
        }
        if looked - begun > EFFORT {
            begun = looked;
            open.truncate(1);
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
