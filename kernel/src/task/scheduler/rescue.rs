// SPDX-License-Identifier: MIT
//! A CPU without work must not sleep while work waits in its queue. A call to
//! wake up can get lost, and its timer or an interrupt handler can hang. The
//! first CPU looks at the others with every timer interrupt: it calls again,
//! and then lets waiting threads go on elsewhere.
use super::{frost, record_pending_kick, Scheduler, ThreadState, MAX_CPUS};
use core::sync::atomic::{AtomicU32, AtomicU8, Ordering};

/// Timer interrupts in a row that found work beside an idle CPU
static WAITED: [AtomicU8; MAX_CPUS] = [const { AtomicU8::new(0) }; MAX_CPUS];
/// Threads that had to move, and the CPUs they left, for the record
pub(super) static MOVED: AtomicU32 = AtomicU32::new(0);
pub(super) static LEFT: AtomicU32 = AtomicU32::new(0);
/// Longest wait in ticks, and the last thread that moved
pub(super) static LONGEST: AtomicU32 = AtomicU32::new(0);
pub(super) static WHO: AtomicU32 = AtomicU32::new(0);

/// Scheduler passes of each CPU while work waited: done, and given up because
/// somebody else held the scheduler
pub(super) static PASSES: [[AtomicU32; 2]; MAX_CPUS] =
    [const { [const { AtomicU32::new(0) }; 2] }; MAX_CPUS];
pub(super) static LAST: [[AtomicU32; 2]; MAX_CPUS] =
    [const { [const { AtomicU32::new(0) }; 2] }; MAX_CPUS];
#[inline]
pub(super) fn passed(cpu: usize, busy: bool) {
    if WAITED[cpu].load(Ordering::Relaxed) != 0 {
        PASSES[cpu][busy as usize].fetch_add(1, Ordering::Relaxed);
    }
}

const CALL_AFTER: u8 = 2;
const MOVE_AFTER: u8 = 10;
/// Ticks that a thread waits behind a busy CPU before another one takes it
const BUSY_PATIENCE: i32 = 100;
/// Timer interrupts between two looks at the busy CPUs
const BUSY_LOOK: u32 = 16;
static LOOKS: AtomicU32 = AtomicU32::new(0);

impl Scheduler {
    /// On the first CPU, with the scheduler held
    pub(super) fn rescue(&mut self) {
        self.call_resting_cpu();
        if LOOKS.fetch_add(1, Ordering::Relaxed) % BUSY_LOOK == 0 {
            self.relieve();
        }
        for cpu in 1..self.num_cpus() {
            if self.per_cpu[cpu].run_queue.is_empty() || self.running_work(cpu) {
                WAITED[cpu].store(0, Ordering::Relaxed);
                continue;
            }
            let waited = WAITED[cpu].load(Ordering::Relaxed).saturating_add(1);
            if waited == 1 {
                PASSES[cpu].iter().for_each(|p| p.store(0, Ordering::Relaxed));
            }
            // Look for threads to move at every tenth interrupt only.
            WAITED[cpu].store(if waited >= 2 * MOVE_AFTER { MOVE_AFTER } else { waited }, Ordering::Relaxed);
            if waited >= CALL_AFTER {
                record_pending_kick(0, Some(cpu));
            }
            if waited % MOVE_AFTER == 0 {
                self.evacuate(cpu, i32::from(MOVE_AFTER), false);
            }
        }
    }

    /// Threads that went to sleep inside the kernel wake up on their old CPU,
    /// and others do not steal them. If urgent work keeps that CPU busy, they
    /// go on where there is less to do.
    fn relieve(&mut self) {
        let n = self.num_cpus();
        let least = (0..n).map(|c| self.effective_cpu_load(c)).min().unwrap_or(0);
        for cpu in 0..n {
            if self.running_work(cpu) && self.effective_cpu_load(cpu) > least + 1 {
                self.evacuate(cpu, BUSY_PATIENCE, true);
            }
        }
    }

    /// An idle CPU takes waiting threads from the others when it looks for
    /// work. One with a slow timer rarely does so by itself.
    fn call_resting_cpu(&self) {
        #[cfg(target_arch = "x86_64")]
        {
            use crate::arch::x86::power::quiet;
            let n = self.num_cpus();
            if !quiet::any_resting()
                || !(0..n).any(|c| !self.per_cpu[c].run_queue.is_empty() && self.running_work(c))
            {
                return;
            }
            let resting = (1..n).filter(|c| quiet::resting(*c) && self.effective_cpu_load(*c) == 0);
            if let Some(cpu) = resting.min_by_key(|c| self.core_shared(*c)) {
                record_pending_kick(0, Some(cpu));
            }
        }
    }

    /// Move the threads that may go on anywhere away from a CPU, if they
    /// have waited for `patience` ticks. New work can arrive just before each
    /// look. With `lighter` only CPUs with less work take them.
    pub(super) fn evacuate(&mut self, cpu: usize, patience: i32, lighter: bool) {
        let now = crate::arch::hal::timer_current_ticks();
        for idx in 0..self.threads.len() {
            let t = &self.threads[idx];
            let waited = t.woken_at.map_or(0, |at| now.wrapping_sub(at) as i32);
            if waited < patience || t.last_cpu != cpu && t.affinity_cpu != cpu
                || t.state != ThreadState::Ready || t.is_idle || !self.context_saved(idx)
                || !self.per_cpu[cpu].run_queue.contains(t.tid)
                || frost::held(t)
                || t.linux_identity.devices.as_ref().is_some_and(|m| m.cpu.group.throttled(0))
            {
                continue;
            }
            let (tid, priority, mask) = (t.tid, t.priority, t.cpu_mask);
            let target = (0..self.num_cpus())
                .filter(|c| *c != cpu && mask & (1 << c) != 0)
                .filter(|c| WAITED[*c].load(Ordering::Relaxed) < CALL_AFTER)
                .min_by_key(|c| self.effective_cpu_load(*c));
            let Some(target) = target else { continue };
            if lighter && self.effective_cpu_load(target) + 1 >= self.effective_cpu_load(cpu) {
                continue;
            }
            self.per_cpu[cpu].run_queue.remove(tid);
            let t = &mut self.threads[idx];
            t.last_cpu = target;
            t.affinity_cpu = target;
            self.per_cpu[target].run_queue.enqueue(tid, priority);
            record_pending_kick(0, Some(target));
            if lighter {
                continue; // Nothing is wrong with the CPU that it left.
            }
            MOVED.fetch_add(1, Ordering::Relaxed);
            LONGEST.fetch_max(waited as u32, Ordering::Relaxed);
            WHO.store(tid, Ordering::Relaxed);
            LEFT.fetch_or(1 << (cpu & 31), Ordering::Relaxed);
            for i in 0..2 {
                LAST[cpu][i].store(PASSES[cpu][i].load(Ordering::Relaxed), Ordering::Relaxed);
            }
        }
    }
}
