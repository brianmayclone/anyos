// SPDX-License-Identifier: MIT
//! personality(2). A thread hands its value to its children and keeps it in
//! execve. Only what has an effect here can be set.
use super::*;
use crate::task::scheduler;
use core::sync::atomic::{AtomicBool, Ordering};

/// PER_LINUX32: uname says i686.
const LINUX32: u32 = 8;
const NO_RANDOMIZE: u32 = 0x4_0000;
/// Memory that can be read can also be executed.
const READ_IMPLIES_EXEC: u32 = 0x40_0000;
const QUERY: u32 = u32::MAX;

/// Most systems never see such a program. They need no look at the thread.
static USED: AtomicBool = AtomicBool::new(false);

fn current() -> u32 {
    if !USED.load(Ordering::Acquire) {
        return 0;
    }
    scheduler::current_linux_personality(None)
}

pub(super) fn syscall(value: u64) -> u64 {
    let value = value as u32;
    if value == QUERY {
        return current() as u64;
    }
    if !matches!(value & !(NO_RANDOMIZE | READ_IMPLIES_EXEC), 0 | LINUX32) {
        return linux_err(EINVAL);
    }
    USED.store(true, Ordering::Release);
    scheduler::current_linux_personality(Some(value)) as u64
}

pub(super) fn machine() -> &'static [u8] {
    if current() & 0xff == LINUX32 { b"i686" } else { b"x86_64" }
}

/// The rights that mmap and mprotect really give.
pub(super) fn protection(prot: u64) -> u64 {
    let implied = prot & LINUX_PROT_READ != 0 && current() & READ_IMPLIES_EXEC != 0;
    if implied { prot | LINUX_PROT_EXEC } else { prot }
}

/// Whether a new program image goes to random addresses.
pub(crate) fn randomizes() -> bool {
    current() & NO_RANDOMIZE == 0
}

/// A new 64-bit program decides itself about executable memory.
pub(crate) fn after_exec() {
    let value = current();
    if value & READ_IMPLIES_EXEC != 0 {
        scheduler::current_linux_personality(Some(value & !READ_IMPLIES_EXEC));
    }
}
