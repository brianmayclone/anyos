//! Where the old plant leaks: pockets of glowing slag below the ground, on
//! the way of the water from the ruin to the last village. Nothing on the
//! surface tells of them, a counter does.

use alloc::vec::Vec;

use super::{dice, places, ruin::Ruin, unit, wild, Lines};
use crate::block::{self, Id};
use crate::world::SEA_LEVEL;

/// Blocks from one to the next at least.
const APART: i32 = 18;

type Cell = [i32; 3];

pub const POCKETS: usize = 8;
/// Earth above a pocket.
const COVER: i32 = 3;
/// How far beside the way they lie.
const ASIDE: f32 = 55.0;

/// The middle of the upper layer of every pocket.
pub fn pockets(lines: &Lines, ruin: &Ruin) -> Vec<Cell> {
    let Some(north) = lines.north() else { return Vec::new() };
    let ([ax, _, az], [bx, _, bz]) = (ruin.middle, north.pos);
    let mut found: Vec<Cell> = Vec::new();
    for i in 0..POCKETS as i32 {
        let next = (0..60).find_map(|k| {
            let luck = |n: u32| unit(dice(lines.of.seed, i, k, 90 + n));
            // From below the fence up to the first houses.
            let along = 0.12 + 0.70 * (i as f32 + 0.2 + 0.6 * luck(0)) / POCKETS as f32;
            let to = |a: i32, b: i32, n: u32| a + ((b - a) as f32 * along + (luck(n) - 0.5) * 2.0 * ASIDE) as i32;
            let (x, z) = (to(ax, bx, 1), to(az, bz, 2));
            let h = wild(lines.of.seed, x, z).height;
            let taken = places::near(lines.of, x, z).is_some_and(|s| s.reach(x, z) > 0.0);
            let lonely = found.iter().all(|f| (f[0] - x).abs().max((f[2] - z).abs()) >= APART);
            // Dry ground, away from the plant and from the last station.
            let fits = h > SEA_LEVEL + 3 && !taken && lonely && (az - z).abs() > 44 && (bz - z).abs() > 60;
            fits.then_some([x, h - COVER, z])
        });
        found.extend(next);
    }
    found
}

/// All cells of a pocket, two layers of nine.
pub fn cells([x, y, z]: Cell) -> impl Iterator<Item = Cell> {
    (0..18).map(move |i| [x - 1 + i % 3, y - i / 9, z - 1 + i / 3 % 3])
}

pub fn slag(pockets: &[Cell]) -> Vec<(Cell, Id)> {
    pockets.iter().flat_map(|p| cells(*p)).map(|c| (c, block::SLAG)).collect()
}

/// Closed for good: concrete where the slag was.
pub fn closed(at: &dyn Fn(Cell) -> Id, pocket: Cell) -> bool {
    cells(pocket).all(|c| at(c) == block::CONCRETE)
}
