// SPDX-License-Identifier: MIT
//! Few interrupts and deep idle states while the computer sleeps. The clock
//! runs on the time stamp counter and does not need them.
use crate::arch::x86::{apic, cpuid, pit, smp};
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering};

static QUIET: AtomicBool = AtomicBool::new(false);
static DEEP: AtomicU32 = AtomicU32::new(0);
/// What each timer is set to: 0 normal, 1 quiet
static TIMER: [AtomicU8; smp::MAX_CPUS] = [const { AtomicU8::new(0) }; smp::MAX_CPUS];

/// MWAIT number of the deepest state. The counter must go on in it.
fn deepest() -> u32 {
    let (max, ..) = cpuid::cpuid(0, 0);
    let (extended, ..) = cpuid::cpuid(0x8000_0000, 0);
    if max < 5 || extended < 0x8000_0007 || cpuid::cpuid(0x8000_0007, 0).3 & 1 << 8 == 0 {
        return 0;
    }
    let states = cpuid::cpuid(5, 0).3;
    (2..8).rev().find(|c| states >> (c * 4) & 15 != 0)
        .map_or(0, |c| (c - 1) << 4 | ((states >> (c * 4) & 15) - 1))
}
pub(crate) fn set(on: bool) {
    if on {
        DEEP.store(deepest(), Ordering::Relaxed);
        pit::slow();
    } else {
        pit::init();
    }
    QUIET.store(on, Ordering::Release);
    match_timer();
    smp::resched_others();
}
/// Bring the timer of this CPU in line. Interrupts may be on: a repeated
/// start is harmless.
pub(crate) fn match_timer() {
    let quiet = QUIET.load(Ordering::Acquire);
    let cpu = smp::current_cpu_id() as usize;
    if TIMER[cpu].swap(quiet as u8, Ordering::AcqRel) != quiet as u8 {
        // 20 per second. A wakeup that finds the scheduler busy relies on
        // the next interrupt, so no CPU goes without.
        apic::set_timer(if quiet { 50 } else { 1 });
    }
}
/// Called before every wait of an idle CPU. Returns the state for MWAIT.
#[inline]
pub(crate) fn enter_idle() -> u32 {
    if QUIET.load(Ordering::Relaxed) || TIMER[smp::current_cpu_id() as usize].load(Ordering::Relaxed) != 0 {
        match_timer();
    }
    if QUIET.load(Ordering::Relaxed) { DEEP.load(Ordering::Relaxed) } else { 0 }
}
