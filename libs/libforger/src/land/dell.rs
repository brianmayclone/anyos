//! Where a cave barely breaks through the ground it leaves a cleft or a hole
//! of a few blocks that leads nowhere for anybody. The land runs down into it
//! as into any other hollow, only wider holes stay open as the way into a cave.

use super::karst;

/// Columns of the widest hole that is a hollow of the land, and how deep one
/// may be.
const MOST: usize = 6;
const DEEP: i32 = 9;
/// Less deep ones are hollows anyway.
const FLAT: i32 = 2;

/// Whether the hole in a column belongs to the land. `height` tells the
/// height of the land in columns nearby.
pub(super) fn soft(seed: u32, [x, z]: [i32; 2], height: &dyn Fn(i32, i32) -> i32) -> bool {
    let down = |[x, z]: [i32; 2], deep: i32| {
        let top = height(x, z);
        (top - deep..=top).rev().all(|y| karst::hollow(seed, x, y, z))
    };
    if down([x, z], DEEP) {
        return false;
    }
    let open = |at| down(at, FLAT);
    // What is left between smooth ones alone is no way in either.
    let entrance = |at| open(at) && !cleft(at, &open) && !closed(seed, at, height);
    let alone = || ![[1, 0], [0, 1], [-1, 0], [0, -1]].into_iter().any(|[a, b]| entrance([x + a, z + b]));
    !entrance([x, z]) || alone() || small([x, z], &open, &|at| down(at, DEEP))
}

/// Whether nobody gets from the bottom of the hole below the land beside it.
fn closed(seed: u32, [x, z]: [i32; 2], height: &dyn Fn(i32, i32) -> i32) -> bool {
    let top = height(x, z);
    let bottom = (top - DEEP..=top).rev().find(|&y| !karst::hollow(seed, x, y, z)).unwrap_or(top);
    [[1, 0], [0, 1], [-1, 0], [0, -1]].into_iter().all(|[a, b]| {
        let (x, z) = (x + a, z + b);
        let ceiling = (bottom + 1..=height(x, z)).rev().find(|&y| !karst::hollow(seed, x, y, z));
        ceiling.is_none_or(|c| (bottom + 1..c).filter(|&y| karst::hollow(seed, x, y, z)).count() < 2)
    })
}

/// Nowhere two blocks wide.
fn cleft([x, z]: [i32; 2], open: &dyn Fn([i32; 2]) -> bool) -> bool {
    let sides = [[1, 0], [0, 1], [-1, 0], [0, -1]].map(|[a, b]| open([x + a, z + b]));
    let across = [[1, 1], [-1, 1], [-1, -1], [1, -1]];
    !(0..4).any(|i| sides[i] && sides[(i + 1) % 4] && open([x + across[i][0], z + across[i][1]]))
}

/// A hole of a few columns, none of them deep.
fn small(at: [i32; 2], open: &dyn Fn([i32; 2]) -> bool, deep: &dyn Fn([i32; 2]) -> bool) -> bool {
    let mut hole = [at; MOST];
    let (mut known, mut next) = (1, 0);
    while next < known {
        let [x, z] = hole[next];
        next += 1;
        if deep([x, z]) {
            return false;
        }
        for i in (0..9).filter(|i| *i != 4) {
            let side = [x + i % 3 - 1, z + i / 3 - 1];
            if hole[..known].contains(&side) || !open(side) {
                continue;
            }
            if known == MOST {
                return false;
            }
            hole[known] = side;
            known += 1;
        }
    }
    true
}
