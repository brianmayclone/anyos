// SPDX-License-Identifier: MIT
//! What functions are translated to before they run.
//!
//! A function works on a frame of 64-bit slots: first its parameters and
//! locals, then the operands. Each instruction names its slots, so reading a
//! local costs nothing. Operations on numbers keep the number they have in
//! the binary format.

use alloc::vec::Vec;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Ins {
    pub op: u16,
    /// Where the result goes.
    pub a: u16,
    pub b: u16,
    pub c: u16,
    pub imm: u64,
}

#[derive(Default)]
pub(crate) struct Code {
    pub ins: Vec<Ins>,
    /// The destinations of all `TABLE` instructions.
    pub targets: Vec<u32>,
    pub params: usize,
    pub results: usize,
    /// Parameters and other locals.
    pub locals: usize,
    /// All slots.
    pub frame: usize,
}

pub(crate) const UNREACHABLE: u16 = 0;
/// Jumps have their destination in the lower half of `imm`.
pub(crate) const JUMP: u16 = 1;
pub(crate) const JUMP_IF: u16 = 2;
pub(crate) const JUMP_UNLESS: u16 = 3;
/// Slot `b` chooses one of the targets from `imm >> 32` on. The lower half is
/// their count, and the last one is for all larger numbers.
pub(crate) const TABLE: u16 = 4;
/// The results are at the start of the frame.
pub(crate) const RETURN: u16 = 5;
/// The only result is in slot `b`.
pub(crate) const RETURN_ONE: u16 = 6;
/// The arguments begin at slot `a`, and so do the results.
pub(crate) const CALL: u16 = 7;
/// Slot `b` has the place in table `c`, `imm` is the type.
pub(crate) const CALL_INDIRECT: u16 = 8;
pub(crate) const COPY: u16 = 9;
pub(crate) const CONST: u16 = 10;
/// Slot `imm` decides between `b` and `c`.
pub(crate) const SELECT: u16 = 11;
pub(crate) const GLOBAL_GET: u16 = 12;
pub(crate) const GLOBAL_SET: u16 = 13;
pub(crate) const TABLE_GET: u16 = 14;
pub(crate) const TABLE_SET: u16 = 15;
pub(crate) const TABLE_SIZE: u16 = 16;
pub(crate) const TABLE_GROW: u16 = 17;
pub(crate) const TABLE_FILL: u16 = 18;
pub(crate) const TABLE_COPY: u16 = 19;
pub(crate) const TABLE_INIT: u16 = 20;
pub(crate) const ELEMENTS_DROP: u16 = 21;
pub(crate) const MEMORY_SIZE: u16 = 22;
pub(crate) const MEMORY_GROW: u16 = 23;
pub(crate) const MEMORY_FILL: u16 = 24;
pub(crate) const MEMORY_COPY: u16 = 25;
pub(crate) const MEMORY_INIT: u16 = 26;
pub(crate) const DATA_DROP: u16 = 27;
pub(crate) const REF_FUNC: u16 = 28;
pub(crate) const REF_IS_NULL: u16 = 29;

/// The saturating conversions follow here.
pub(crate) const SATURATING: u16 = 0x100;
/// Added to an operation whose second operand is `imm`.
pub(crate) const WITH_CONST: u16 = 0x200;
/// Added to a comparison of 32-bit numbers that jumps if it holds.
pub(crate) const AND_JUMP: u16 = 0x300;
/// The same with the second operand in the upper half of `imm`.
pub(crate) const CONST_AND_JUMP: u16 = 0x380;
