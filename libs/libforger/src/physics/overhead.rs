//! The overhead line: masts beside the track carry a wire over its middle,
//! from one to the next. What hangs together is a section, and substations
//! beside it feed it. See `sim/traction.rs` for where the power comes from.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::vec::Vec;

use super::rail::{self, AHEAD};
use super::{step, Cell};
use crate::block::{self, AIR};
use crate::math::*;
use crate::world::World;

/// Blocks a mast is high, and the furthest way to the next one.
pub const MAST: i32 = 4;
pub const SPAN: i32 = crate::block::WIRE_SPAN;
/// The wagon sets one after so many blocks.
const APART: f32 = 20.0;
/// Beside a curve they stand closer, or the wire would cut the corner.
const CLOSE: f32 = 1.2;
/// The wire over the ground of the rails.
pub const HIGH: f32 = 2.75;
/// A substation reaches masts this near.
const REACH: i32 = 8;
/// How far the wire may be beside the middle of a train, and above or below
/// where it should be. Between two masts the track may go down a step late.
const BESIDE: f32 = 1.1;
const GIVES: f32 = 1.3;

/// The rail a foot in `at` would stand beside: its side, and the rail.
pub fn track(world: &World, at: Cell) -> Option<(usize, Cell)> {
    let near = (1..=2).flat_map(|far| [0, -1, 1].into_iter().flat_map(move |up| (0..4).map(move |d| (far, up, d))));
    near.map(|(far, up, d)| (d, step(at, [AHEAD[d][0] * far, up, AHEAD[d][2] * far]))).find(|(d, c)| {
        // The arm goes across the rails.
        rail::shape(world, *c).is_some_and(|s| rail::ends(s).iter().any(|e| e.0 % 2 != d % 2))
    })
}

/// Where the wire hangs at the mast with this head.
pub fn hanger(world: &World, head: Cell) -> Option<V3> {
    let d = *world.gantries.get(&head)? as usize & 3;
    let foot = step(head, [0, 1 - MAST, 0]);
    let near = (1..=2).flat_map(|far| [0, -1, 1].map(|up| step(foot, [AHEAD[d][0] * far, up, AHEAD[d][2] * far])));
    let [x, y, z] = near.into_iter().find(|c| rail::shape(world, *c).is_some())?;
    Some([x as f32 + 0.5, y as f32 + HIGH, z as f32 + 0.5])
}

fn around(world: &World, x: i32, far: i32) -> impl Iterator<Item = Cell> + '_ {
    world.gantries.range([x - far, i32::MIN, i32::MIN]..=[x + far, i32::MAX, i32::MAX]).map(|(c, _)| *c)
}

fn level(d: V3) -> f32 {
    sqrt(d[0] * d[0] + d[2] * d[2])
}

/// The next mast on both sides along the track.
fn next(world: &World, head: Cell) -> Vec<(Cell, V3)> {
    let Some(own) = hanger(world, head) else { return Vec::new() };
    let d = world.gantries[&head] as usize & 3;
    let (arm, along) = (AHEAD[d].map(|v| v as f32), AHEAD[(d + 1) % 4].map(|v| v as f32));
    let mut best: [Option<(f32, Cell, V3)>; 2] = [None; 2];
    for c in around(world, head[0], SPAN).filter(|c| *c != head && (c[2] - head[2]).abs() <= SPAN) {
        let Some(p) = hanger(world, c) else { continue };
        let way = sub(p, own);
        let far = level(way);
        if far < 1.0 || far > SPAN as f32 || way[1].abs() > far * 0.6 || dot(way, arm).abs() > far * 0.75 {
            continue;
        }
        let side = &mut best[(dot(way, along) > 0.0) as usize];
        if side.is_none_or(|b| far < b.0) {
            *side = Some((far, c, p));
        }
    }
    best.into_iter().flatten().map(|b| (b.1, b.2)).collect()
}

/// Masts the wire of this one goes to, and where it hangs there. Both sides
/// find the same ones.
pub fn links(world: &World, head: Cell) -> Vec<(Cell, V3)> {
    let mut out = next(world, head);
    let own = hanger(world, head);
    for c in around(world, head[0], SPAN).filter(|c| *c != head && (c[2] - head[2]).abs() <= SPAN) {
        if out.iter().all(|o| o.0 != c) && own.is_some() && next(world, c).iter().any(|n| n.0 == head) {
            out.extend(hanger(world, c).map(|p| (c, p)));
        }
    }
    out
}

/// Whether a mast can stand in `at` and its three cells above.
pub fn fits(world: &World, at: Cell) -> bool {
    let get = |up: i32| world.get_block(at[0], at[1] + up, at[2]);
    block::is_solid(get(-1)) && (0..MAST).all(|up| get(up) == AIR)
}

/// The cells of a mast whose arm goes to side `d`.
pub fn mast(at: Cell, d: usize) -> impl Iterator<Item = (Cell, block::Id)> {
    (0..MAST).map(move |up| (step(at, [0, up, 0]), if up + 1 == MAST { block::GANTRY_HEAD + d as block::Id } else { block::GANTRY }))
}

/// Whether a curve begins at one of the ends of this rail.
pub fn bends(world: &World, at: Cell) -> bool {
    let curved = |c: Cell| rail::shape(world, c).is_some_and(|s| (2..6).contains(&s));
    let Some(shape) = rail::shape(world, at) else { return false };
    rail::ends(shape).into_iter().any(|e| rail::beyond(world, at, e).is_some_and(|b| curved(b.0)))
}

/// Set a mast beside this rail if the last one is far enough away. False if
/// there is none to set or no room for it.
pub fn plant(world: &mut World, rail: Cell) -> bool {
    let Some(shape) = rail::shape(world, rail).filter(|s| !(2..6).contains(s)) else { return false };
    let least = if bends(world, rail) { CLOSE } else { APART };
    let over = [rail[0] as f32 + 0.5, rail[1] as f32 + HIGH, rail[2] as f32 + 0.5];
    if around(world, rail[0], SPAN).any(|c| hanger(world, c).is_some_and(|p| length(sub(p, over)) < least)) {
        return false;
    }
    let right = (rail::ends(shape)[0].0 + 1) % 4;
    let spots = [1, 2].into_iter().flat_map(|far| [right, (right + 2) % 4].map(|d| (far, d)));
    for (far, d) in spots {
        for up in [0, -1, 1] {
            let foot = step(rail, [AHEAD[d][0] * far, up, AHEAD[d][2] * far]);
            if fits(world, foot) {
                for ([x, y, z], id) in mast(foot, (d + 2) % 4) {
                    world.set_block(x, y, z, id);
                }
                return true;
            }
        }
    }
    false
}

/// All wires as trains and substations need them.
#[derive(Default)]
pub struct Overhead {
    wires: BTreeMap<Cell, (usize, V3, Vec<V3>)>,
    /// Substations of every section.
    pub posts: Vec<Vec<Cell>>,
    /// The share of what trains want that a section gives, and kilowatts
    /// they want.
    pub share: Vec<f32>,
    pub wish: Vec<f32>,
}

impl Overhead {
    /// Look at all masts again.
    pub fn renew(&mut self, world: &World) {
        let old = core::mem::take(&mut self.wires);
        let (shares, count) = (core::mem::take(&mut self.share), world.gantries.len());
        let mut joined: BTreeMap<Cell, Vec<(Cell, V3)>> = world.gantries.keys().map(|c| (*c, next(world, *c))).collect();
        for (c, to) in joined.iter().flat_map(|(c, l)| l.iter().map(|l| (*c, l.0))).collect::<Vec<_>>() {
            let Some(own) = hanger(world, c) else { continue };
            if let Some(there) = joined.get_mut(&to).filter(|l| l.iter().all(|o| o.0 != c)) {
                there.push((c, own));
            }
        }
        self.posts.clear();
        let mut seen = BTreeSet::new();
        for &first in world.gantries.keys() {
            if !seen.insert(first) || hanger(world, first).is_none() {
                continue;
            }
            let number = self.posts.len();
            let mut open = alloc::vec![first];
            let mut posts = BTreeSet::new();
            let mut share = 0.0f32;
            while let Some(c) = open.pop() {
                let Some(own) = hanger(world, c) else { continue };
                share = share.max(old.get(&c).and_then(|w| shares.get(w.0)).copied().unwrap_or(0.0));
                let near = world.feeders.range([c[0] - REACH, i32::MIN, i32::MIN]..=[c[0] + REACH, i32::MAX, i32::MAX]);
                posts.extend(near.filter(|p| (p[1] - c[1]).abs() <= REACH && (p[2] - c[2]).abs() <= REACH));
                open.extend(joined[&c].iter().map(|l| l.0).filter(|n| seen.insert(*n)));
                self.wires.insert(c, (number, own, joined[&c].iter().map(|l| l.1).collect()));
            }
            self.posts.push(posts.into_iter().collect());
            self.share.push(share);
        }
        debug_assert!(self.wires.len() <= count);
        self.wish = alloc::vec![0.0; self.posts.len()];
    }

    /// The section over a vehicle on the rails there.
    pub fn over(&self, at: V3) -> Option<usize> {
        let x = floor(at[0]);
        let near = self.wires.range([x - SPAN - 1, i32::MIN, i32::MIN]..=[x + SPAN + 1, i32::MAX, i32::MAX]);
        let on = |a: V3, b: V3| {
            let way = sub(b, a);
            let long = way[0] * way[0] + way[2] * way[2];
            let t = (((at[0] - a[0]) * way[0] + (at[2] - a[2]) * way[2]) / long.max(0.01)).clamp(0.0, 1.0);
            let p = add(a, scale(way, t));
            level(sub(p, at)) < BESIDE && (p[1] - at[1] - HIGH).abs() < GIVES
        };
        near.map(|(_, w)| w).find(|w| w.2.iter().any(|to| on(w.1, *to))).map(|w| w.0)
    }

    pub fn is_empty(&self) -> bool {
        self.wires.is_empty()
    }
}
