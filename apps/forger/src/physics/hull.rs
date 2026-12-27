//! Vehicles are solid for people on foot: whoever stands beside one cannot
//! walk through it, a moving one pushes them aside, and its roof or load is
//! a floor that takes them along.

use alloc::vec::Vec;

use super::craft::footing;
use super::train::{size, Seen, LOAD};
use super::Cell;
use crate::block::{COACH, HOPPER, LAYER, LOCO};
use crate::math::*;
use crate::world::World;

/// Half the width of a vehicle and of a person, and how tall people are.
const WIDE: f32 = 0.5;
const BODY: f32 = 0.3;
const TALL: f32 = 1.8;
/// Feet that are lower than this below the top still get up.
const RISE: f32 = 0.35;
/// The fastest somebody is pushed.
const PUSH: f32 = 8.0;
/// A slower vehicle counts as standing.
const REST: f32 = 0.3;
/// Whoever is deeper in a standing vehicle walks out by themselves.
const DEEP: f32 = 0.45;

/// What the vehicles around do to somebody.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Contact {
    /// Velocity out of a vehicle.
    pub shove: V3,
    /// Height of the top below the feet, and how it moves.
    pub floor: Option<(f32, V3)>,
}

/// Top of a vehicle above the rails, at a place along it.
fn high(car: &Seen, z: f32) -> f32 {
    match car.kind {
        HOPPER => 0.51 + 0.55 * (car.load.1 as f32 / LOAD as f32).min(1.0),
        LOCO if z < 0.2 => 1.18,
        COACH => 1.94,
        LAYER => 1.86,
        _ => 1.9,
    }
}

/// Feet as the vehicle sees them, and half its length.
fn within(car: &Seen, feet: V3) -> (V3, f32) {
    let d = sub(feet, car.pos);
    let (half, over) = size(car.kind);
    (car.turn.0.map(|axis| dot(d, axis)), half + over)
}

pub fn meet(cars: &[Seen], feet: V3, dt: f32) -> Contact {
    let mut out = Contact::default();
    for car in cars {
        let ([x, y, z], long) = within(car, feet);
        let (side, end) = (WIDE + BODY - x.abs(), long + BODY - z.abs());
        let top = high(car, z);
        if side <= 0.0 || end <= 0.0 || y + TALL < 0.1 || y > top + 1.0 {
            continue;
        }
        let [right, _, back] = car.turn.0;
        if y >= top - RISE {
            let floor = car.point([x, top, z])[1];
            if out.floor.is_none_or(|(f, _)| f < floor) {
                out.floor = Some((floor, scale(back, -car.speed)));
            }
            continue;
        }
        let rests = car.speed.abs() < REST;
        if rests && side.min(end) > DEEP {
            continue;
        }
        // A moving one throws people aside, it does not drive them ahead.
        let way = if side <= end || !rests { scale(right, side * if x < 0.0 { -1.0 } else { 1.0 }) } else { scale(back, end * if z < 0.0 { -1.0 } else { 1.0 }) };
        let far = length(way).max(0.0001);
        let push = scale(way, (far / dt).min(PUSH) / far);
        out.shove = add(out.shove, [push[0], 0.0, push[2]]);
    }
    out
}

/// Cells people cannot walk through because of vehicles near a place.
pub fn cells(cars: &[Seen], at: V3) -> Vec<Cell> {
    const NEAR: f32 = 24.0;
    let mut out = Vec::new();
    for car in cars.iter().filter(|c| length(sub(c.pos, at)) < NEAR) {
        let (half, over) = size(car.kind);
        let long = half + over + BODY;
        let steps = (long * 4.0) as i32;
        for (i, x) in (-steps..=steps).flat_map(|i| [-0.4, 0.0, 0.4].map(|x| (i, x))) {
            let c = cell(car.point([x, 0.3, i as f32 * 0.25]));
            if !out.contains(&c) {
                out.push(c);
            }
        }
    }
    out
}

/// Where somebody stands who got off at `at`: on a platform, else on the
/// ground beside the vehicle, and on its top where there is neither.
pub fn alight(world: &World, cars: &[Seen], at: V3) -> V3 {
    let inside = cars.iter().map(|c| (c, within(c, at))).find(|(_, ([x, y, z], long))| x.abs() < WIDE && z.abs() < *long && (-0.5..2.0).contains(y));
    let Some((car, ([_, _, z], long))) = inside else { return footing(world, at) };
    let (side, end) = (WIDE + BODY + 0.05, long + BODY + 0.05);
    let spots = [[side, 0.0, z], [-side, 0.0, z], [0.0, 0.0, end], [0.0, 0.0, -end]].map(|p| {
        let level = car.point(p);
        let stand = footing(world, level);
        let up = stand[1] - level[1];
        let below = (0..=2).any(|i| {
            let [x, y, z] = cell(add(stand, [0.0, -0.3 - i as f32, 0.0]));
            world.is_solid(x, y, z)
        });
        let clear = meet(cars, stand, 1.0).shove == [0.0; 3];
        (up < 1.7 && below && clear).then_some((stand, up > 0.4))
    });
    let platform = spots.iter().flatten().find(|s| s.1);
    platform.or(spots.iter().flatten().next()).map_or_else(|| footing(world, car.point([0.0, high(car, z) + 0.02, z])), |s| s.0)
}
