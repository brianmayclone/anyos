//! What a dam is worth when the high water stands before it for a night.
//! Water looks for the weakest way: through a gap it runs freely, through
//! earth it soaks. Rules only.

use alloc::vec::Vec;

use super::SEA_LEVEL;
use crate::block::{self, Id, MaterialKind};

type Cell = [i32; 3];

/// What water has to soak through until a dam counts as tight: two rows of
/// stone two blocks high, or one of concrete.
const TIGHT: u8 = 12;

/// How long a block withstands.
fn holds(id: Id) -> u8 {
    match id {
        // Water runs around posts, rails and furniture.
        _ if !block::is_solid(id) || block::is_shaped(id) => 0,
        block::CONCRETE => 6,
        block::SANDBAG => 4,
        _ => match block::material_kind(id) {
            MaterialKind::Stone | MaterialKind::Metal | MaterialKind::Unbreakable => 3,
            _ if matches!(id, block::DIRT | block::GRASS | block::CLAY) => 2,
            // Sand and gravel wash out, water runs between boards.
            _ => 1,
        },
    }
}

/// A column against water at the level of the banks. The upper block keeps
/// the waves out and weighs on the lower one.
fn column(get: &dyn Fn(Cell) -> Id, x: i32, z: i32) -> u8 {
    match holds(get([x, SEA_LEVEL + 1, z])) {
        0 => 0,
        low => low + holds(get([x, SEA_LEVEL + 2, z])),
    }
}

/// The weakest way of the water to one of the `goals`, within `wide` columns
/// from `from` on. Nothing if all of them stay dry.
pub fn weakest(get: &dyn Fn(Cell) -> Id, from: [i32; 2], wide: [i32; 2], goals: &[[i32; 2]]) -> Option<Vec<[i32; 2]>> {
    let size = (wide[0] * wide[1]) as usize;
    let place = |i: usize| [from[0] + i as i32 % wide[0], from[1] + i as i32 / wide[0]];
    let index = |[x, z]: [i32; 2]| {
        let (x, z) = (x - from[0], z - from[1]);
        ((0..wide[0]).contains(&x) && (0..wide[1]).contains(&z)).then(|| (z * wide[0] + x) as usize)
    };
    let mut cost = alloc::vec![TIGHT; size];
    let mut back = alloc::vec![usize::MAX; size];
    let mut next: [Vec<usize>; TIGHT as usize] = Default::default();
    for i in 0..size {
        let [x, z] = place(i);
        if get([x, SEA_LEVEL, z]) == block::WATER && !block::is_solid(get([x, SEA_LEVEL + 1, z])) {
            cost[i] = 0;
            next[0].push(i);
        }
    }
    for now in 0..TIGHT {
        while let Some(i) = next[now as usize].pop() {
            if cost[i] != now {
                continue;
            }
            let [x, z] = place(i);
            for side in [[x + 1, z], [x - 1, z], [x, z + 1], [x, z - 1]] {
                let Some(n) = index(side) else { continue };
                let there = now + column(get, side[0], side[1]);
                if there < cost[n] {
                    (cost[n], back[n]) = (there, i);
                    next[there as usize].push(n);
                }
            }
        }
    }
    let mut i = goals.iter().filter_map(|g| index(*g)).filter(|i| cost[*i] < TIGHT).min_by_key(|i| cost[*i])?;
    let mut way = alloc::vec![place(i)];
    while back[i] != usize::MAX {
        i = back[i];
        way.push(place(i));
    }
    way.reverse();
    Some(way)
}

/// Where somebody has to work: the thinnest piece of the way, or the
/// narrowest gap. On open land the first column that is dry.
pub fn gap(get: &dyn Fn(Cell) -> Id, way: &[[i32; 2]]) -> Option<[i32; 2]> {
    let worth = |&[x, z]: &[i32; 2]| {
        let beside = [[x + 1, z], [x - 1, z], [x, z + 1], [x, z - 1]].iter().filter(|c| column(get, c[0], c[1]) > 0).count();
        beside + if column(get, x, z) > 0 { 10 } else { 0 }
    };
    // The first of the best ones.
    way.iter().copied().filter(|&[x, z]| get([x, SEA_LEVEL, z]) != block::WATER).rev().max_by_key(worth)
}
