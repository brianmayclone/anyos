// SPDX-License-Identifier: MIT
//! Two aligned TDs between the setup packet and the first receive pipe.
//! The empty queue ends at a dummy TD. Populate it before moving TailP.
pub(super) const FIRST: u32 = 368;
const SECOND: u32 = FIRST + 16;

pub(super) fn pair(tail: u32) -> Option<(u32, u32)> {
    match tail {
        FIRST => Some((FIRST, SECOND)),
        SECOND => Some((SECOND, FIRST)),
        _ => None,
    }
}

pub(super) fn append(head: u32, tail: u32, old_flags: u32, flags: u32) -> bool {
    // The controller owns HeadP, including the toggle carry (bit 1).
    head & !2 == tail && old_flags == flags
}
