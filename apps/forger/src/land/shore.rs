//! The lower houses: three huts on a level yard right at the water, close to
//! a village. High water reaches them unless there is a dam.

use alloc::vec::Vec;

use super::cabin::Cabin;
use super::{places, wild, Lines};
use crate::block::{self, Id};
use crate::world::SEA_LEVEL;

type Cell = [i32; 3];

pub const YARDS: usize = 3;
/// Size of a yard along the water and away from it.
pub const LONG: i32 = 27;
pub const DEEP: i32 = 10;
/// Middle of the huts along the water, and how far they stand from it.
const HUTS: [i32; 3] = [5, 13, 21];
const BACK: i32 = 5;
/// How far from the well one is looked for.
const FAR: i32 = 252;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Yard {
    /// The stop of its village.
    pub stop: i32,
    /// First column at the water.
    from: [i32; 2],
    /// Towards the water.
    out: [i32; 2],
}

impl Yard {
    pub fn at(&self, along: i32, back: i32, y: i32) -> Cell {
        let ([x, z], [ox, oz]) = (self.from, self.out);
        [x - oz * along - ox * back, y, z + ox * along - oz * back]
    }

    pub fn middle(&self) -> Cell {
        self.at(LONG / 2, DEEP / 2, SEA_LEVEL + 1)
    }

    /// Where water comes from.
    pub fn out(&self) -> [i32; 2] {
        self.out
    }

    pub fn huts(&self) -> [Cabin; 3] {
const STUFF: [[Id; 2]; 3] = [[block::WOOD_PLANKS, block::BRICK], [block::CLAY, block::COBBLESTONE], [block::WOOD_PLANKS, block::COBBLESTONE]];
        [0, 1, 2].map(|i| Cabin { middle: self.at(HUTS[i], BACK, SEA_LEVEL), out: self.out, half: [2, 2], stuff: STUFF[i] })
    }

    /// Level ground, the huts and two lanterns.
    pub fn cells(&self) -> Vec<(Cell, Id)> {
        let mut all = Vec::new();
        for (a, b) in (0..LONG).flat_map(|a| (0..DEEP).map(move |b| (a, b))) {
            (SEA_LEVEL - 4..SEA_LEVEL).for_each(|y| all.push((self.at(a, b, y), block::DIRT)));
            all.push((self.at(a, b, SEA_LEVEL), if b == 0 { block::WOOD_PLANKS } else { block::GRAVEL }));
            (SEA_LEVEL + 1..SEA_LEVEL + 12).for_each(|y| all.push((self.at(a, b, y), block::AIR)));
        }
        let huts: Vec<_> = self.huts().iter().flat_map(|h| h.cells(1)).collect();
        let taken: alloc::collections::BTreeSet<Cell> = huts.iter().map(|c| c.0).collect();
        all.retain(|c| !taken.contains(&c.0));
        all.extend(huts);
        for a in [9, 17] {
            let post = [(1, block::FENCE), (2, block::FENCE), (3, block::TORCH)];
            for (up, id) in post {
                let c = self.at(a, 2, SEA_LEVEL + up);
                all.retain(|o| o.0 != c);
                all.push((c, id));
            }
        }
        all
    }
}

/// How well a yard fits: what water there is before it, less what has to be
/// dug. Nothing where it cannot be.
fn fits(seed: u32, y: &Yard) -> Option<i32> {
    let height = |a: i32, b: i32| {
        let [x, _, z] = y.at(a, b, 0);
        wild(seed, x, z).height
    };
    let wet = |back: i32| (0..LONG).step_by(2).filter(|a| height(*a, back) < SEA_LEVEL).count() as i32;
    let near = wet(-2);
    // Most of its side lies at the water.
    if near < 9 {
        return None;
    }
    let mut score = near * 6 + wet(-5) * 2;
    for (a, b) in (-1..=LONG).step_by(4).flat_map(|a| (0..=DEEP).step_by(3).map(move |b| (a, b))) {
        let off = height(a, b) - SEA_LEVEL;
        if !(-4..=9).contains(&off) {
            return None;
        }
        score -= off.abs();
    }
    (score >= 60).then_some(score)
}

/// Whether another place or a railway is there already.
fn taken(lines: &Lines, y: &Yard) -> bool {
    let corners = [-2, LONG / 2, LONG + 1].into_iter().flat_map(|a| [0, DEEP + 1].map(|b| y.at(a, b, 0)));
    corners.into_iter().any(|[x, _, z]| places::near(lines.of, x, z).is_some_and(|s| s.reach(x, z) > 0.0) || lines.bed(x, z).is_some())
}

/// The lower houses of the first villages down the line.
pub fn yards(lines: &Lines) -> Vec<Yard> {
    (1..12).filter_map(|k| yard(lines, k)).take(YARDS).collect()
}

fn yard(lines: &Lines, stop: i32) -> Option<Yard> {
    let [wx, _, wz] = lines.village(stop)?;
    let mut found: Vec<(i32, Yard)> = Vec::new();
    for (dx, dz) in (-FAR..=FAR).step_by(6).flat_map(|a| (-FAR..=FAR).step_by(6).map(move |b| (a, b))) {
        let (x, z) = (wx + dx, wz + dz);
        if !(SEA_LEVEL..=SEA_LEVEL + 2).contains(&wild(lines.of.seed, x, z).height) {
            continue;
        }
        for out in [[1, 0], [-1, 0], [0, 1], [0, -1]] {
            if wild(lines.of.seed, x + out[0] * 6, z + out[1] * 6).height >= SEA_LEVEL {
                continue;
            }
            for near in 0..5 {
                // The place found is the middle of the side at the water.
                let half = LONG / 2;
                let yard = Yard { stop, from: [x + out[1] * half + out[0] * near, z - out[0] * half + out[1] * near], out };
                let score = fits(lines.of.seed, &yard).map(|s| s - dx.abs().max(dz.abs()) / 12);
                found.extend(score.map(|s| (s, yard)));
            }
        }
    }
    found.sort_by_key(|f| -f.0);
    found.into_iter().map(|f| f.1).find(|y| !taken(lines, y))
}
