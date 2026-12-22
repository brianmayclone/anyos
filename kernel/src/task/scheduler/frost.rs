// SPDX-License-Identifier: MIT
//! Applications stand still while the computer sleeps. A thread stops where it
//! holds nothing of the kernel: interrupted in its own code, or waiting for a
//! timer. One in the middle of a call finishes that call first.
use super::*;
use core::sync::atomic::AtomicU8;

/// 0 running, 1 stop threads found in their own code, 2 also let timers of
/// applications wait
static STAGE: AtomicU8 = AtomicU8::new(0);

pub(crate) fn freeze(stage: u8) {
    STAGE.store(stage, Ordering::Release);
    if stage == 0 {
        // Timers that ran out in the meantime are due at once.
        publish_next_sleeper_deadline(Some(crate::arch::hal::timer_current_ticks()));
    }
    #[cfg(target_arch = "x86_64")]
    crate::arch::x86::smp::resched_others();
}
#[inline]
pub(super) fn active() -> bool {
    STAGE.load(Ordering::Relaxed) != 0
}
#[inline]
pub(super) fn timers_wait() -> bool {
    STAGE.load(Ordering::Relaxed) == 2
}
/// The timer found this thread. Does it have to leave the CPU?
pub(super) fn stops(thread: &mut Thread, cpu: usize, source: ScheduleSource) -> bool {
    if active() && thread.is_user && source == ScheduleSource::Timer && timer_from_user(cpu) {
        thread.frozen = true;
    }
    held(thread)
}
/// Does a waiting thread have to stay in its queue?
#[inline]
pub(super) fn held(thread: &Thread) -> bool {
    thread.frozen && active()
}
