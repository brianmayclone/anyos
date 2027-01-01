//! Where a cave barely breaks through the ground it leaves clefts and holes of
//! a few blocks. The ground closes over them and the cave goes on below, only
//! wide holes stay open as the way in.

use super::{hollow, Origin};

/// How many blocks of ground lie over a cave there.
const LID: i32 = 4;
/// Free cells from the top on that make a way in.
const TALL: i32 = 6;
/// How deep a hollow that leads nowhere may be.
const DEEP: i32 = 9;

/// The lowest land around a column. In a cliff caves come out at its side.
fn foot([x, z]: [i32; 2], height: &dyn Fn(i32, i32) -> i32) -> i32 {
    (0..9).map(|i| height(x + i % 3 - 1, z + i / 3 - 1)).min().unwrap_or(0)
}

/// Whether a cave takes the upper cells of a column away.
fn open(o: Origin, [x, z]: [i32; 2], height: &dyn Fn(i32, i32) -> i32) -> bool {
    let top = height(x, z);
    (top - TALL + 1..=top).all(|y| hollow(o, x, y, z))
}

/// The lowest cell of the ground that closes over narrow holes in this column,
/// `None` in a wide one. `height` tells the height of the land.
pub(super) fn lid(o: Origin, at: [i32; 2], height: &dyn Fn(i32, i32) -> i32) -> Option<i32> {
    let open = |at| open(o, at, height);
    (!open(at) || !wide(at, &open)).then(|| foot(at, height) - LID + 1)
}

/// Whether a wide hole leads nowhere, so the land runs down into it.
pub(super) fn soft(o: Origin, [x, z]: [i32; 2], height: &dyn Fn(i32, i32) -> i32) -> bool {
    let top = height(x, z);
    (top - DEEP..=top).any(|y| !hollow(o, x, y, z)) && closed(o, [x, z], height)
}

/// Whether nobody gets from the bottom of the hole below the land beside it.
fn closed(o: Origin, [x, z]: [i32; 2], height: &dyn Fn(i32, i32) -> i32) -> bool {
    let top = height(x, z);
    let bottom = (top - DEEP..=top).rev().find(|&y| !hollow(o, x, y, z)).unwrap_or(top);
    [[1, 0], [0, 1], [-1, 0], [0, -1]].into_iter().all(|[a, b]| {
        let (x, z) = (x + a, z + b);
        let ceiling = (bottom + 1..=height(x, z)).rev().find(|&y| !hollow(o, x, y, z));
        ceiling.is_none_or(|c| (bottom + 1..c).filter(|&y| hollow(o, x, y, z)).count() < 2)
    })
}

/// Whether a column is part of a hole three blocks wide and long.
fn wide([x, z]: [i32; 2], open: &dyn Fn([i32; 2]) -> bool) -> bool {
    let around: [bool; 25] = core::array::from_fn(|i| open([x + i as i32 % 5 - 2, z + i as i32 / 5 - 2]));
    (0..9).any(|s| (0..9).all(|i| around[(s / 3 + i / 3) * 5 + s % 3 + i % 3]))
}
