// SPDX-License-Identifier: MIT
//! Few interrupts and deep idle states: for CPUs that have been without work
//! for a while, and for all of them while the computer sleeps. The clock runs
//! on the time stamp counter and does not need them.
//!
//! The first CPU keeps its timer. It wakes sleeping threads on time, and it
//! calls a resting CPU when work waits behind a busy one.
use crate::arch::x86::{cpuid, local_timer, pit, smp};
use crate::task::scheduler;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicU8, Ordering};

static QUIET: AtomicBool = AtomicBool::new(false);
static DEEP: AtomicU32 = AtomicU32::new(0);
/// What each timer is set to: 0 normal, 1 quiet
static TIMER: [AtomicU8; smp::MAX_CPUS] = [const { AtomicU8::new(0) }; smp::MAX_CPUS];
/// Timer interrupts in a row without work
static IDLE: [AtomicU8; smp::MAX_CPUS] = [const { AtomicU8::new(0) }; smp::MAX_CPUS];
/// Tick up to which the idle time of a CPU with a quiet timer is counted
static COUNTED: [AtomicU32; smp::MAX_CPUS] = [const { AtomicU32::new(0) }; smp::MAX_CPUS];
/// CPUs with a quiet timer because they have no work
static RESTING: AtomicU64 = AtomicU64::new(0);
/// MWAIT number for these, plus one. 0 is not known yet.
static REST_STATE: AtomicU32 = AtomicU32::new(0);

/// Short pauses are not worth a change of the timer.
const REST_AFTER: u8 = 3;
/// Deeper states only pay when the whole processor rests, and wake up slowly.
const REST_LIMIT: u32 = 3;

/// MWAIT number of the deepest state up to C`limit`. The counter must go on
/// in it.
fn deepest(limit: u32) -> u32 {
    let (max, ..) = cpuid::cpuid(0, 0);
    let (extended, ..) = cpuid::cpuid(0x8000_0000, 0);
    if max < 5 || extended < 0x8000_0007 || cpuid::cpuid(0x8000_0007, 0).3 & 1 << 8 == 0 {
        return 0;
    }
    let states = cpuid::cpuid(5, 0).3;
    (2..=limit).rev().find(|c| states >> (c * 4) & 15 != 0)
        .map_or(0, |c| (c - 1) << 4 | ((states >> (c * 4) & 15) - 1))
}
pub(crate) fn set(on: bool) {
    if on {
        DEEP.store(deepest(7), Ordering::Relaxed);
        pit::slow();
    } else {
        pit::init();
    }
    QUIET.store(on, Ordering::Release);
    match_timer();
    smp::resched_others();
}
/// Bring the timer of this CPU in line. It must not change CPUs meanwhile.
pub(crate) fn match_timer() {
    let saved = crate::arch::hal::save_and_disable_interrupts();
    let cpu = smp::current_cpu_id() as usize;
    let rest = cpu != 0 && cpu < 64 && IDLE[cpu].load(Ordering::Relaxed) >= REST_AFTER;
    set_timer(cpu, rest, QUIET.load(Ordering::Acquire) || rest);
    crate::arch::hal::restore_interrupt_state(saved);
}

/// With interrupts disabled
fn set_timer(cpu: usize, rest: bool, quiet: bool) {
    if cpu < 64 && rest != resting(cpu) {
        RESTING.fetch_xor(1 << cpu, Ordering::Relaxed);
    }
    if TIMER[cpu].swap(quiet as u8, Ordering::AcqRel) != quiet as u8 {
        COUNTED[cpu].store(crate::arch::hal::timer_current_ticks(), Ordering::Relaxed);
        // 20 per second. A wakeup that finds the scheduler busy relies on
        // the next interrupt, so no CPU goes without.
        local_timer::start(if quiet { 50 } else { 1 });
    }
}

#[inline]
pub(crate) fn any_resting() -> bool {
    RESTING.load(Ordering::Relaxed) != 0
}

#[inline]
pub(crate) fn resting(cpu: usize) -> bool {
    cpu < 64 && RESTING.load(Ordering::Relaxed) & 1 << cpu != 0
}

/// Count the idle time since the last look, without the interrupt that the
/// scheduler counts itself.
fn count_idle(cpu: usize, own: u32) {
    let now = crate::arch::hal::timer_current_ticks();
    let passed = now.wrapping_sub(COUNTED[cpu].swap(now, Ordering::Relaxed));
    // The computer may have slept.
    scheduler::account_idle(cpu, passed.min(100).saturating_sub(own));
}

/// The timer interrupt, before the scheduler
pub(crate) fn tick() {
    let cpu = smp::current_cpu_id() as usize;
    if !scheduler::cpu_idle(cpu) {
        return;
    }
    if TIMER[cpu].load(Ordering::Relaxed) != 0 {
        count_idle(cpu, 1);
    }
    let ticks = IDLE[cpu].load(Ordering::Relaxed);
    if ticks < REST_AFTER {
        IDLE[cpu].store(ticks + 1, Ordering::Relaxed);
    }
}

/// This CPU gets a thread. Interrupts are disabled.
#[inline]
pub(crate) fn busy(cpu: usize) {
    if IDLE[cpu].load(Ordering::Relaxed) == 0 {
        return;
    }
    IDLE[cpu].store(0, Ordering::Relaxed);
    if resting(cpu) {
        count_idle(cpu, 0);
        set_timer(cpu, false, QUIET.load(Ordering::Acquire));
    }
}

/// MWAIT number of the state for resting CPUs, 0 without a deeper one than HLT.
/// The local timer must go on as well when a program uses the computer.
pub(super) fn rest_state() -> u32 {
    match REST_STATE.load(Ordering::Relaxed) {
        0 => {
            let always = cpuid::cpuid(0, 0).0 >= 6 && cpuid::cpuid(6, 0).0 & 1 << 2 != 0;
            let state = if always { deepest(REST_LIMIT) } else { 0 };
            REST_STATE.store(state + 1, Ordering::Relaxed);
            state
        }
        state => state - 1,
    }
}

/// Called before every wait of an idle CPU. Returns the state for MWAIT.
#[inline]
pub(crate) fn enter_idle() -> u32 {
    let cpu = smp::current_cpu_id() as usize;
    if QUIET.load(Ordering::Relaxed) {
        match_timer();
        return DEEP.load(Ordering::Relaxed);
    }
    if IDLE[cpu].load(Ordering::Relaxed) >= REST_AFTER || TIMER[cpu].load(Ordering::Relaxed) != 0 {
        match_timer();
    }
    if resting(cpu) { rest_state() } else { 0 }
}
