// SPDX-License-Identifier: MIT
//! Where a driver of a graphics card calls anyOS. The timer ends the turn of a thread
//! only in code of the driver (see `turns`). A thread that does little but call
//! functions is hardly ever found there, and the others would wait for it until it is
//! done. So its turn also ends here, before the function begins: nothing is half
//! changed yet, and the level is that of the caller.
//!
//! Every function has a small entry of its own. It costs a comparison while nobody
//! stands at a gate.
use super::turns::WAITING;
use crate::sync::spinlock::Spinlock;
use core::sync::atomic::{AtomicU64, Ordering};

const ENTRIES: usize = 2048;
static TARGETS: [AtomicU64; ENTRIES] = [const { AtomicU64::new(0) }; ENTRIES];
static USED: Spinlock<usize> = Spinlock::new(0);

core::arch::global_asm!(
    ".balign 32",
    "nt_border_entries:",
    ".set nt_border_number, 0",
    ".rept {entries}",
    ".balign 32",
    "cmp dword ptr [rip + {waiting}], 0",
    "lea r11, [rip + {targets} + 8 * nt_border_number]",
    "jne nt_border_wait",
    "jmp qword ptr [r11]",
    ".set nt_border_number, nt_border_number + 1",
    ".endr",
    ".balign 16",
    // All arguments stay as they are. The kernel does not use the floating point
    // registers, and the scheduler keeps them for each thread.
    "nt_border_wait:",
    "push r11",
    "push r9",
    "push r8",
    "push rdx",
    "push rcx",
    "sub rsp, 32",
    "call {share}",
    "add rsp, 32",
    "pop rcx",
    "pop rdx",
    "pop r8",
    "pop r9",
    "pop r11",
    "jmp qword ptr [r11]",
    entries = const ENTRIES,
    waiting = sym WAITING,
    targets = sym TARGETS,
    share = sym share,
);
extern "C" {
    static nt_border_entries: u8;
    static __text_end: u8;
}
/// A driver may have turned the interrupts off itself, which does not show in its level.
/// It relies on nobody else running until it turns them on again.
extern "win64" fn share() {
    if crate::arch::hal::interrupts_enabled() {
        super::context::share();
    }
}

/// The entry for a function that a driver of a graphics card calls. Variables stay as
/// they are, and so do functions with an underscore: some leave the code of their
/// caller or take their argument in another register.
pub(super) fn through(name: &str, target: u64) -> u64 {
    if name.starts_with('_') || target >= &raw const __text_end as u64 {
        return target;
    }
    let mut used = USED.lock();
    // A driver that starts again asks for the same ones.
    let known = TARGETS[..*used].iter().position(|t| t.load(Ordering::Relaxed) == target);
    let Some(i) = known.or((*used < ENTRIES).then_some(*used)) else {
        crate::serial_println!("NT driver: no entry left for {}", name);
        return target;
    };
    TARGETS[i].store(target, Ordering::Release);
    *used = (*used).max(i + 1);
    &raw const nt_border_entries as u64 + i as u64 * 32
}
/// The same for a function that a running driver looks up by its name
pub(super) fn through_found(name: &str, target: u64) -> u64 {
    let apart = super::context::domain().is_some_and(|d| d.apart.load(Ordering::Relaxed));
    if apart { through(name, target) } else { target }
}
