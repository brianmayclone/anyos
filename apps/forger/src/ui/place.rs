//! Where the bar with the slots and the introduction stand in the picture.
//! What draws them and what finds a finger on them ask here, so both always
//! mean the same. Needs neither a window nor a canvas.

use crate::inventory::HOTBAR_SLOTS;

pub const SLOT: (i32, i32) = (48, 44);
const GAP: i32 = 4;
/// Below the slots, and what a finger may miss them by above.
const FOOT: i32 = 14;
const REACH: i32 = 6;

/// Width of the introduction, and of its lines.
pub const WIDE: i32 = 400;
pub const LINE: i32 = 18;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

#[cfg_attr(not(target_family = "wasm"), allow(dead_code))]
impl Place {
    pub fn contains(&self, x: i32, y: i32) -> bool {
        (self.x..self.x + self.w).contains(&x) && (self.y..self.y + self.h).contains(&y)
    }
}

/// Leave the map centred when possible. On narrow screens the task panel
/// returns when the map closes. The gap also covers the shadow of the paper.
pub fn map_left(width: i32, size: i32, tasks: Option<i32>) -> (i32, bool) {
    let centre = (width - size) / 2;
    if let Some(left) = tasks {
        let beside = left - 14 - size;
        if beside >= 14 {
            return (centre.min(beside), true);
        }
    }
    (centre, false)
}

pub fn bar_width() -> i32 {
    HOTBAR_SLOTS as i32 * (SLOT.0 + GAP) - GAP
}

/// One slot in a picture of `w` by `h`.
pub fn slot(w: i32, h: i32, number: usize) -> Place {
    Place { x: (w - bar_width()) / 2 + number as i32 * (SLOT.0 + GAP), y: h - SLOT.1 - FOOT, w: SLOT.0, h: SLOT.1 }
}

/// The slot that a finger means. Fingers are wide, so the gap belongs to the
/// slot before it and everything below counts, too.
#[cfg_attr(not(target_family = "wasm"), allow(dead_code))]
pub fn slot_at(w: i32, h: i32, x: i32, y: i32) -> Option<usize> {
    (0..HOTBAR_SLOTS).find(|n| {
        let s = slot(w, h, *n);
        let gap = if n + 1 < HOTBAR_SLOTS { GAP } else { 0 };
        Place { y: s.y - REACH, w: s.w + gap, h: h - s.y + REACH, ..s }.contains(x, y)
    })
}

/// The introduction with so many lines of text. `buttons`: how far the page
/// has its own from the left and from above, if there are any.
pub fn lesson(w: i32, lines: usize, buttons: Option<(i32, i32)>) -> Place {
    let x = (w - WIDE) / 2;
    let y = buttons.filter(|(right, _)| x < *right).map_or(14, |(_, below)| below);
    Place { x, y, w: WIDE, h: 92 + lines as i32 * LINE }
}
