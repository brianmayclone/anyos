// SPDX-License-Identifier: MIT
//! Applications stand still while the computer sleeps. A thread stops where it
//! holds nothing of the kernel: interrupted in its own code, or waiting for a
//! timer. One in the middle of a call finishes that call first, because it may
//! hold a lock that others need.
//!
//! Suspending a single thread or a whole process works the same way.
use super::*;
use crate::memory::address::PhysAddr;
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
    if (active() || suspended(thread)) && thread.is_user && outside {
        thread.frozen = true;
    }
    held(thread)
}
/// Does a waiting thread have to stay in its queue?
#[inline]
pub(super) fn held(thread: &Thread) -> bool {
    thread.frozen && (active() || suspended(thread))
}
/// An exiting thread runs on, so that it can give back what it holds.
#[inline]
pub(super) fn suspended(thread: &Thread) -> bool {
    (thread.suspends != 0 || thread.linux_stopped) && !thread.retirement_requested()
}

#[derive(Clone, Copy)]
pub(crate) enum Scope {
    Thread(u32),
    /// All threads of the address space
    Process(PhysAddr),
}

const MAX_SUSPENDS: u32 = 127;

impl Scheduler {
    /// Returns the previous count of the last thread and the CPUs to notify.
    pub(super) fn suspend(&mut self, scope: Scope, on: bool) -> (Option<u32>, u64) {
        let mut previous = None;
        let mut kicks = 0u64;
        for i in 0..self.threads.len() {
            let t = &mut self.threads[i];
            let meant = match scope {
                Scope::Thread(tid) => t.tid == tid,
                Scope::Process(pd) => t.page_directory == Some(pd),
            };
            if !meant || !t.is_user || t.is_idle || t.state == ThreadState::Terminated {
                continue;
            }
            // CREATE_SUSPENDED counts once, but starts through its own path.
            let before = t.suspends + t.worker_start.waits() as u32;
            if on {
                if before >= MAX_SUSPENDS {
                    continue;
                }
                t.suspends += 1;
            } else if t.suspends != 0 {
                t.suspends -= 1;
                if let Some(cpu) = self.requeue_resumed(i) {
                    kicks |= 1 << cpu;
                }
            } else if let Some(cpu) = self.start_suspended(i) {
                kicks |= 1 << cpu;
            }
            previous = Some(before);
        }
        let running = self.publish_suspended();
        (previous, if on { kicks | running } else { kicks })
    }

    /// Queue a resumed thread again: an idle CPU has stopped looking.
    pub(super) fn requeue_resumed(&mut self, i: usize) -> Option<usize> {
        let t = &self.threads[i];
        if suspended(t) || t.state != ThreadState::Ready {
            return None;
        }
        let (tid, priority) = (t.tid, t.priority);
        self.remove_from_all_queues(tid);
        let cpu = if self.migration_pinned(i) {
            self.continuation_cpu(i)
        } else {
            self.ready_cpu_for_thread(i)
        };
        self.threads[i].affinity_cpu = cpu;
        self.per_cpu[cpu].run_queue.enqueue(tid, priority);
        Some(cpu)
    }

    /// Let running threads halt at the end of their call. Returns the CPUs
    /// that run a suspended one.
    pub(super) fn publish_suspended(&self) -> u64 {
        let mut running = 0;
        for cpu in 0..self.num_cpus() {
            if let Some(i) = self.current_idx(cpu) {
                let t = &self.threads[i];
                running |= (suspended(t) as u64) << cpu;
                affinity::publish(cpu, Some(t));
            }
        }
        running
    }
}

/// Suspend or resume threads. Returns the previous count of the last one, or
/// None if there is no such thread or its count is exhausted. A thread that
/// suspends itself stops on its way back to user mode.
pub(crate) fn suspend(scope: Scope, on: bool) -> Option<u32> {
    let (previous, kicks) = SCHEDULER.lock().as_mut()?.suspend(scope, on);
    for cpu in 0..MAX_CPUS {
        if kicks & 1 << cpu != 0 {
            super::lifecycle::kick_resched_cpu(cpu);
        }
    }
    previous
}
