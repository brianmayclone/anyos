//! The mark in the middle of the picture: light arms with a dark seam, so it
//! can be seen before snow as well as in a mine.

use crate::paint::Painter;

/// Where an arm begins and how long it is.
const GAP: i32 = 4;
const LONG: i32 = 7;
const LIGHT: u32 = 0xF4FFFFFF;
const SEAM: u32 = 0xB4000000;
const SOFT: u32 = 0x40000000;

/// Arms and the dot between them, two pixels wide: x, y, width, height.
pub fn parts(cx: i32, cy: i32) -> [[i32; 4]; 5] {
    [
        [cx - GAP - LONG, cy - 1, LONG, 2],
        [cx + GAP, cy - 1, LONG, 2],
        [cx - 1, cy - GAP - LONG, 2, LONG],
        [cx - 1, cy + GAP, 2, LONG],
        [cx - 1, cy - 1, 2, 2],
    ]
}

pub fn draw(p: &Painter, cx: i32, cy: i32) {
    let parts = parts(cx, cy);
    // All seams first, no arm is darkened by the next one.
    for (wide, color) in [(2, SOFT), (1, SEAM), (0, LIGHT)] {
        for [x, y, w, h] in parts {
            p.fill(x - wide, y - wide, w + 2 * wide, h + 2 * wide, wide, color);
        }
    }
}
