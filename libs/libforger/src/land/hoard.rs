//! What lies in old chests, and charts that lead from one place to another.

use alloc::vec::Vec;

use super::{dice, mix, near, Kind, Origin};
use crate::block;
type Cell = [i32; 3];

/// A place somebody has heard of.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Chart {
    pub at: Cell,
    pub kind: Kind,
    /// Somebody has been there.
    pub seen: bool,
}

/// What comes out of a chest.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Found {
    pub goods: Vec<(block::Id, u16)>,
    pub chart: Option<Chart>,
}

/// More charts than this nobody keeps.
pub const MOST: usize = 24;
const SQUARE: i32 = super::places::SQUARE;
/// Squares somebody looks around for the next place.
const REACH: i32 = 12;

/// What people of old gave the dead on their way, and hid behind the water.
pub fn buried(seed: u32, at: Cell) -> Vec<(block::Id, u16)> {
    draw(seed, at, &[
        (block::GOLD, 4, 100),
        (block::DIAMOND_ORE, 3, 55),
        (block::HIDE, 4, 60),
        (block::ARROW, 12, 50),
        (block::SALT, 6, 45),
        (block::BOW, 1, 30),
        (block::AMBER_GLASS, 5, 35),
    ])
}

/// Always the same for a chest.
pub fn goods(seed: u32, at: Cell, kind: Kind) -> Vec<(block::Id, u16)> {
    // Material, most of it, and how often in a hundred.
    let lists: &[(block::Id, u16, u32)] = match kind {
        Kind::Temple => &[
            (block::GOLD_ORE, 5, 100),
            (block::DIAMOND_ORE, 2, 45),
            (block::AMBER_GLASS, 8, 60),
            (block::SALT, 6, 50),
            (block::ROPE, 4, 50),
            (block::LAMP, 3, 35),
            (block::SULFUR, 5, 40),
        ],
        _ => &[
            (block::IRON, 5, 100),
            (block::ARROW, 16, 60),
            (block::GOLD, 3, 45),
            (block::CHARGE, 3, 50),
            (block::RAIL, 24, 40),
            (block::BREAD, 4, 50),
            (block::BATTERY, 2, 35),
            (block::GEAR, 1, 12),
        ],
    };
    draw(seed, at, lists)
}

fn draw(seed: u32, at: Cell, lists: &[(block::Id, u16, u32)]) -> Vec<(block::Id, u16)> {
    let mut n = dice(seed ^ at[1] as u32, at[0], at[2], 60);
    let mut out = Vec::new();
    for &(id, most, often) in lists {
        n = mix(n.wrapping_add(id as u32));
        if n % 100 < often {
            out.push((id, 1 + (n >> 8) as u16 % most));
        }
    }
    out.truncate(5);
    out
}

/// One of the next old places around `from` that is not known yet.
pub fn next(o: Origin, from: Cell, known: &[Chart], n: u32) -> Option<Chart> {
    let (rx, rz) = super::places::square(from[0], from[2]);
    let mut all: Vec<Chart> = Vec::new();
    for r in 1..=REACH {
        for i in -r..=r {
            // The four sides of a ring without counting corners twice.
            let sides = [(i, -r), (i, r), (-r, i), (r, i)];
            for (dx, dz) in &sides[..if i.abs() == r { 2 } else { 4 }] {
                let Some(site) = near(o, (rx + dx) * SQUARE, (rz + dz) * SQUARE) else { continue };
                if site.kind != Kind::Village && !known.iter().any(|c| c.at == site.pos) {
                    all.push(Chart { at: site.pos, kind: site.kind, seen: false });
                }
            }
        }
        if all.len() >= 3 {
            break;
        }
    }
    (!all.is_empty()).then(|| all[n as usize % all.len()])
}

pub fn kind(n: u8) -> Option<Kind> {
    [Kind::Village, Kind::Tower, Kind::Temple].get(n as usize).copied()
}

pub fn name(kind: Kind) -> &'static str {
    match kind {
        Kind::Village => "Village",
        Kind::Tower => "Old tower",
        Kind::Temple => "Temple",
    }
}
