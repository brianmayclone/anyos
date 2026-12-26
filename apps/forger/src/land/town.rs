//! Where a village grows into a town: places for new houses around it, on
//! ground that is nearly level. Always the same ones for a village.

use alloc::vec::Vec;

use super::cabin::Cabin;
use super::{column, dice, places, Lines};
use crate::block;
use crate::world::SEA_LEVEL;

/// New houses of a village.
pub const HOUSES: usize = 12;
/// Between the middles of two houses.
const APART: i32 = 13;
/// How far from the well they stand.
const NEAREST: i32 = 28;
const FURTHEST: i32 = 132;
/// Steps a house reaches into a slope at most.
const STEEP: i32 = 6;

/// The houses and how deep each one is founded.
pub fn houses(lines: &Lines, stop: i32) -> Vec<(Cabin, i32)> {
    let Some([wx, _, wz]) = lines.village(stop) else { return Vec::new() };
    let mut spots: Vec<[i32; 2]> = (-FURTHEST..=FURTHEST).step_by(3).flat_map(|a| (-FURTHEST..=FURTHEST).step_by(3).map(move |b| [a, b])).collect();
    let far = |d: &[i32; 2]| d[0] * d[0] + d[1] * d[1];
    spots.retain(|d| (NEAREST * NEAREST..=FURTHEST * FURTHEST).contains(&far(d)));
    spots.sort_by_key(|d| (far(d), d[0], d[1]));
    let mut found: Vec<(Cabin, i32)> = Vec::new();
    let own = places::near(lines.of, wx, wz);
    for [dx, dz] in spots {
        let (x, z) = (wx + dx, wz + dz);
        if found.iter().any(|(c, _)| (c.middle[0] - x).abs().max((c.middle[2] - z).abs()) < APART) {
            continue;
        }
        let height = |a: i32, b: i32| {
            let (x, z) = (x + a, z + b);
            lines.bed(x, z).is_none().then(|| column(lines.of.seed, x, z, own.as_ref(), None).height)
        };
        let ground: Option<Vec<i32>> = (-6..=6).step_by(3).flat_map(|a| (-6..=6).step_by(3).map(move |b| (a, b))).map(|(a, b)| height(a, b)).collect();
        let Some(ground) = ground else { continue };
        let (low, high) = (ground.iter().min().copied().unwrap_or(0), ground.iter().max().copied().unwrap_or(0));
        let other = || places::near(lines.of, x, z).is_some_and(|s| own.is_none_or(|o| o.pos != s.pos) && s.reach(x, z) > 0.0);
        if high - low > STEEP || low <= SEA_LEVEL + 2 || other() {
            continue;
        }
        let n = dice(lines.of.seed, x, z, 120);
        // The door looks to the well.
        let out = if dx.abs() > dz.abs() { [-dx.signum(), 0] } else { [0, -dz.signum()] };
        let stuff = [[block::BRICK, block::WOOD_PLANKS], [block::WOOD_PLANKS, block::BRICK], [block::CLAY, block::WOOD_PLANKS], [block::BRICK, block::COBBLESTONE]][n as usize % 4];
        let middle = (low + high + 1) / 2;
        found.push((Cabin { middle: [x, middle, z], out, half: [3 + (n >> 4 & 1) as i32, 3], stuff }, middle - low + 2));
        if found.len() == HOUSES {
            break;
        }
    }
    found
}
