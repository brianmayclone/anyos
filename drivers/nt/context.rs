// SPDX-License-Identifier: MIT
//! Threads that execute driver code. One thread runs all routines of one
//! adapter, one after the other, so its locks are never contended.
use crate::{sync::spinlock::Spinlock, task::scheduler};
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU8, Ordering};

pub(super) struct Context {
    irql: AtomicU8,
}
static THREADS: Spinlock<Vec<(u32, &'static Context)>> = Spinlock::new(Vec::new());

pub(super) fn enter(context: &'static Context) {
    let tid = scheduler::current_tid();
    THREADS.lock().push((tid, context));
}
/// Later routines of this thread belong to its adapter.
pub(super) fn replace(context: &'static Context) {
    let tid = scheduler::current_tid();
    let mut threads = THREADS.lock();
    threads.retain(|(t, _)| *t != tid);
    threads.push((tid, context));
}
pub(super) fn leave() {
    let tid = scheduler::current_tid();
    THREADS.lock().retain(|(t, _)| *t != tid);
}
fn current() -> Option<&'static Context> {
    let tid = scheduler::current_tid();
    THREADS.lock().iter().find(|(t, _)| *t == tid).map(|(_, c)| *c)
}

impl Context {
    pub(super) const fn new() -> Self {
        Self { irql: AtomicU8::new(0) }
    }
    /// Run a routine at the interrupt level its documentation promises.
    pub(super) fn at<T>(&self, level: u8, f: impl FnOnce() -> T) -> T {
        let old = self.irql.swap(level, Ordering::Relaxed);
        let result = f();
        self.irql.store(old, Ordering::Relaxed);
        result
    }
    pub(super) fn raise(&self, level: u8) -> u8 {
        self.irql.fetch_max(level, Ordering::Relaxed)
    }
    pub(super) fn lower(&self, level: u8) {
        self.irql.store(level, Ordering::Relaxed);
    }
}
pub(super) fn irql() -> u8 {
    current().map_or(0, |c| c.irql.load(Ordering::Relaxed))
}

/// The driver's state is unknown from here on. Its thread never returns to
/// it, and requests to the device fail.
pub(super) fn abandon(why: &str) -> ! {
    crate::serial_println!("NT driver: {}, device stopped", why);
    super::storport::quarantine();
    super::release();
    scheduler::exit_current(1);
    loop {
        scheduler::sleep_until(crate::arch::hal::timer_current_ticks().wrapping_add(60_000));
    }
}

extern "C" fn crashed() -> ! {
    abandon("exception in driver code")
}

/// Called for an exception in kernel mode. Continues on a safe path when
/// driver code on a driver thread caused it.
pub(crate) fn intercept(rip: &mut u64, rsp: &mut u64, vector: u64, error: u64) -> bool {
    if !super::memory::in_image(*rip) || current().is_none() {
        return false;
    }
    crate::serial_println!("NT driver: exception {} (error {:#x}) at {:#x}", vector, error, *rip);
    *rip = crashed as *const () as u64;
    // As after a call: the return address slot is misaligned by eight.
    *rsp = ((*rsp - 256) & !15) - 8;
    true
}
/// Driver code may use SSE registers. The rest of the kernel never does.
pub(crate) fn uses_fpu(rip: u64) -> bool {
    super::memory::in_image(rip)
}
