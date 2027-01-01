// SPDX-License-Identifier: MIT
//! Timers run with the single periodic tick of the kernel. A request can neither shorten
//! it nor restore a coarser interval. The tick count of a driver is coarser, as in
//! Windows. All three APIs use 100 ns units.
use super::{memory, pit};

fn step() -> u32 {
    10_000_000 / pit::TICK_HZ
}

pub(super) extern "win64" fn increment() -> u32 {
    memory::TICK
}

pub(super) unsafe extern "win64" fn query(longest: *mut u32, shortest: *mut u32, current: *mut u32) {
    for out in [longest, shortest, current] {
        if !out.is_null() {
            out.write_unaligned(step());
        }
    }
}

pub(super) extern "win64" fn request(_desired: u32, _set: u8) -> u32 {
    step()
}
