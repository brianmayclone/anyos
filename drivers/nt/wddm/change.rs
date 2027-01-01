// SPDX-License-Identifier: MIT
//! What a program changes about its addresses on a card. Only data: `ranges.rs` reads it
//! from the program, and `engine/changes.rs` does it.

/// All addresses and sizes are in bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// `size` bytes of the allocation from `offset` on, as often as they fit in there
    Map { at: u64, bytes: u64, allocation: u32, offset: u64, size: u64, write: bool, execute: bool, protection: u64 },
    /// No memory any more. Reads give zero, or nobody may go there.
    Clear { at: u64, bytes: u64, zero: bool },
    /// The same memory as at `from`, also where there is none
    Copy { from: u64, at: u64, bytes: u64 },
}
