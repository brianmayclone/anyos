//! How those on foot get along with each other: they see each other coming
//! and walk past, and who stands is not shoved about.

use alloc::vec::Vec;

use super::{Species, PLAYER};
use crate::math::*;

/// Somebody others walk around.
#[derive(Clone, Copy)]
pub struct Neighbour {
    pub id: u32,
    pub species: Species,
    pub pos: V3,
    pub vel: V3,
}

/// How far ahead people look, and how much room they leave beside others.
const AHEAD: f32 = 2.2;
const BESIDE: f32 = 0.8;
/// Part of the room between two that may be missing before who stands moves.
const SLACK: f32 = 0.3;

fn level(v: V3) -> f32 {
    sqrt(v[0] * v[0] + v[2] * v[2])
}

/// The velocity somebody takes who wants to go with `target`.
pub(super) fn steer(id: u32, species: Species, pos: V3, target: V3, crowd: &[Neighbour]) -> V3 {
    let near: Vec<(&Neighbour, V3, f32)> = crowd
        .iter()
        .filter(|o| o.id != id)
        .map(|o| (o, sub(o.pos, pos)))
        .filter(|(_, way)| way[1].abs() < 1.5)
        .map(|(o, way)| (o, way, level(way)))
        .filter(|(_, _, far)| *far < AHEAD)
        .collect();
    let mut go = target;
    if matches!(species, Species::Villager | Species::Helper) {
        go = around(target, &near);
    }
    let walks = level(target) > 0.05;
    for (o, way, far) in near {
        let room = if o.id == PLAYER { 1.0 } else { species.size().0 + o.species.size().0 };
        // Grows from nothing, so nobody trembles at the edge.
        let missing = 1.0 - far / room;
        let push = match () {
            _ if missing <= 0.0 => continue,
            // Nobody walks through the eyes of a player.
            _ if o.id == PLAYER => missing * 9.0,
            _ if !walks => (missing - SLACK).max(0.0) * 4.0,
            // One of two gives way, so nobody gets stuck in a gate.
            _ if o.id < id => missing * 7.0,
            _ => missing * 1.5,
        };
        go[0] -= way[0] / far.max(0.05) * push;
        go[2] -= way[2] / far.max(0.05) * push;
    }
    go
}

/// Cells close by in which somebody stands.
pub(super) fn standing(id: u32, pos: V3, crowd: &[Neighbour]) -> Vec<crate::physics::Cell> {
    let near = crowd.iter().filter(|o| o.id != id && level(o.vel) < 0.3 && length(sub(o.pos, pos)) < 4.0);
    near.map(|o| [0, 1, 2].map(|i| floor(o.pos[i] + if i == 1 { 0.2 } else { 0.0 }))).collect()
}

/// Turn a little aside for whoever is ahead, and do not run into those who
/// go the same way.
fn around(target: V3, near: &[(&Neighbour, V3, f32)]) -> V3 {
    let speed = level(target);
    if speed < 0.05 {
        return target;
    }
    let d = [target[0] / speed, target[2] / speed];
    let right = [-d[1], d[0]];
    let (mut aside, mut pace) = (0.0f32, speed);
    for (o, way, _) in near {
        let along = way[0] * d[0] + way[2] * d[1];
        let side = way[0] * right[0] + way[2] * right[1];
        if along <= 0.0 || side.abs() >= BESIDE {
            continue;
        }
        let theirs = o.vel[0] * d[0] + o.vel[2] * d[1];
        if speed - theirs < 0.25 {
            // Behind somebody of the same pace.
            if along < 1.0 {
                pace = pace.min(theirs.max(speed * 0.3));
            }
            continue;
        }
        // Both keep to the right where neither side is nearer.
        let to = if side > 0.12 { -1.0 } else { 1.0 };
        aside += to * (1.0 - along / AHEAD) * (1.0 - side.abs() / BESIDE) * 1.6;
    }
    let aside = aside.clamp(-1.2, 1.2);
    let way = [d[0] + right[0] * aside, d[1] + right[1] * aside];
    let k = pace / sqrt(way[0] * way[0] + way[1] * way[1]).max(0.01);
    [way[0] * k, target[1], way[1] * k]
}
