// SPDX-License-Identifier: MIT
//! Writes x86-64 machine code and makes it executable. Shared by the
//! compilers of `libjs` and `libwasm`.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

pub mod asm;
pub mod memory;
