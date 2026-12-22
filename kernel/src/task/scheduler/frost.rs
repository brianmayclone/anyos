// SPDX-License-Identifier: MIT
//! Applications stand still while the computer sleeps. A thread stops where it
//! holds nothing of the kernel: interrupted in its own code, or waiting for a
//! timer. One in the middle of a call finishes that call first, because it may
//! hold a lock that others need.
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
pub(crate) fn active() -> bool {
    STAGE.load(Ordering::Relaxed) != 0
}
#[inline]
pub(super) fn timers_wait() -> bool {
    STAGE.load(Ordering::Relaxed) == 2
}
/// Does a thread of an application have work and has not stopped yet?
pub(crate) fn moving() -> bool {
    SCHEDULER.lock().as_ref().is_some_and(|s| {
        s.threads.iter().any(|t| {
            t.is_user && !t.is_idle && !held(t)
                && (t.state == ThreadState::Ready || t.state == ThreadState::Running)
        })
    })
}
/// The timer found this thread, or it is about to leave the kernel. Does it have to leave the CPU?
pub(super) fn stops(thread: &mut Thread, cpu: usize, source: ScheduleSource) -> bool {
    let outside = source == ScheduleSource::Affinity
        || source == ScheduleSource::Timer && timer_from_user(cpu);
    if active() && thread.is_user && outside {
        thread.frozen = true;
    }
    held(thread)
}
/// Does a waiting thread have to stay in its queue?
#[inline]
pub(super) fn held(thread: &Thread) -> bool {
    thread.frozen && active()
}
