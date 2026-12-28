//! Roofs of mines. Rock over a dug room holds a short way from a wall or a
//! prop. Further away it crumbles first, then it comes down.

use alloc::collections::{BTreeSet, VecDeque};
use alloc::vec::Vec;

use super::{centre, step, Cell, SIDES};
use crate::block;
use crate::math::*;
use crate::world::World;

/// Seconds of crumbling before a roof comes down.
const WARNING: f32 = 2.2;
/// Cells looked at around a new hole, sideways.
const WIDEST: i32 = 7;

pub struct Crumb {
    pub cell: Cell,
    left: f32,
    dust: f32,
}

#[derive(Default)]
pub struct Roofs {
    pub crumbs: Vec<Crumb>,
}

/// What happens to a roof in one step.
pub enum Sign {
    Dust(Cell),
    Falls(Vec<Cell>),
}

fn at(world: &World, [x, y, z]: Cell) -> block::Id {
    world.get_block(x, y, z)
}

/// Blocks a roof of this material reaches from its hold.
fn span(id: block::Id) -> Option<i32> {
    match id {
        block::GRASS | block::DIRT | block::CLAY | block::SNOW => Some(1),
        block::STONE | block::LIMESTONE | block::FLOWSTONE | block::COAL_ORE | block::IRON_ORE | block::GOLD_ORE | block::DIAMOND_ORE | block::SANDSTONE | block::BASALT => Some(2),
        _ => None,
    }
}

/// A cell of the land as it was made, over a room somebody dug.
fn roof(world: &World, cell: Cell) -> Option<i32> {
    let [x, y, z] = cell;
    let below = [x, y - 1, z];
    let dug = |c: Cell| world.modifications.get(&(c[0], c[1], c[2])).is_some_and(|&id| !block::is_solid(id) && !matches!(id, block::WATER | block::LAVA));
    if world.modifications.contains_key(&(x, y, z)) || !dug(below) {
        return None;
    }
    span(at(world, cell))
}

/// Cells of roofs around `hole` that are too far from any hold.
pub fn loose(world: &World, hole: Cell) -> Vec<Cell> {
    let mut found = BTreeSet::new();
    // The cell above, and roofs a removed prop may have carried.
    let starts = [step(hole, SIDES[1]), hole];
    let starts = starts.into_iter().flat_map(|c| [c, step(c, SIDES[2]), step(c, SIDES[3]), step(c, SIDES[4]), step(c, SIDES[5])]);
    for start in starts {
        if found.contains(&start) || roof(world, start).is_none() {
            continue;
        }
        // The whole roof first, then the way of each cell to its edge.
        let mut area = BTreeSet::from([start]);
        let mut open = VecDeque::from([start]);
        while let Some(c) = open.pop_front() {
            for side in &SIDES[2..] {
                let next = step(c, *side);
                let near = (next[0] - hole[0]).abs().max((next[2] - hole[2]).abs()) <= WIDEST;
                if near && roof(world, next).is_some() && area.insert(next) {
                    open.push_back(next);
                }
            }
        }
        let mut held = BTreeSet::new();
        let mut edge: Vec<Cell> = area.iter().filter(|c| SIDES[2..].iter().any(|s| !area.contains(&step(**c, *s)))).copied().collect();
        let mut way = 1;
        while !edge.is_empty() {
            held.extend(edge.iter().copied().filter(|c| span(at(world, *c)).is_some_and(|most| way <= most)));
            let mut seen: BTreeSet<Cell> = edge.iter().copied().collect();
            area.retain(|c| !seen.contains(c));
            let next: Vec<Cell> = edge.iter().flat_map(|c| SIDES[2..].iter().map(move |s| step(*c, *s))).filter(|c| area.contains(c) && seen.insert(*c)).collect();
            for c in edge.iter().filter(|c| !held.contains(*c)) {
                found.insert(*c);
            }
            edge = next;
            way += 1;
        }
    }
    found.into_iter().collect()
}

impl Roofs {
    /// Somebody dug here or took a prop away.
    pub fn look(&mut self, world: &World, hole: Cell) {
        for cell in loose(world, hole) {
            if !self.crumbs.iter().any(|c| c.cell == cell) {
                self.crumbs.push(Crumb { cell, left: WARNING, dust: 0.0 });
            }
        }
    }

    pub fn step(&mut self, world: &World, dt: f32) -> Vec<Sign> {
        let mut out = Vec::new();
        let mut down = Vec::new();
        let mut saved = Vec::new();
        for c in &mut self.crumbs {
            c.left -= dt;
            c.dust -= dt;
            if c.dust <= 0.0 {
                // A prop in time holds the roof.
                if !loose(world, step(c.cell, SIDES[0])).contains(&c.cell) {
                    saved.push(c.cell);
                    continue;
                }
                c.dust = 0.45;
                out.push(Sign::Dust(c.cell));
            }
            if c.left <= 0.0 {
                down.push(c.cell);
            }
        }
        self.crumbs.retain(|c| c.left > 0.0 && !saved.contains(&c.cell));
        if !down.is_empty() {
            out.push(Sign::Falls(down));
        }
        out
    }
}

/// Whether falling rock hits somebody who stands at `pos`.
pub fn below(cell: Cell, pos: V3) -> bool {
    let d = sub(centre(cell), pos);
    d[0].abs() < 0.8 && d[2].abs() < 0.8 && (0.0..7.0).contains(&d[1])
}
