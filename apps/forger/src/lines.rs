//! The last lines somebody has said, and what the game has to tell.

use alloc::string::String;
use alloc::vec::Vec;

/// Milliseconds a line stays.
const STAYS: u32 = 9000;
const MOST: usize = 6;

/// A line and when it came.
pub type Line = (String, u32);

/// `told`: by the game itself. The same words twice are of no use, so the line
/// that is still there stays longer.
pub fn put(lines: &mut Vec<Line>, line: String, told: bool, now: u32) {
    if told {
        lines.retain(|(old, _)| *old != line);
    }
    lines.push((line, now));
    if lines.len() > MOST {
        lines.remove(0);
    }
}

pub fn forget(lines: &mut Vec<Line>, now: u32) {
    // A line may be newer than `now`, which was read when the picture began.
    lines.retain(|(_, then)| (now.wrapping_sub(*then) as i32) < STAYS as i32);
}
