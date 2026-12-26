//! Linux programs that go on in the background, such as a database server.
//!
//! Under Linux a program that left its terminal with setsid outlives the
//! command that started it. Here the native starter decides. After a call of
//! `sys_detach(0)` it gets the processes that its Linux program leaves behind,
//! and each further call releases those that have a session of their own. The
//! others end together with the starter, which can give them a moment before.
use super::{Scheduler, SCHEDULER};
use crate::ipc::signal::{SignalInfo, SIGCONT, SIGTERM, SIG_IGN};
use crate::task::abi::AbiPersonality;
use crate::task::thread::{Thread, ThreadState};

/// The leader of a Linux process that has not ended.
fn runs(t: &Thread) -> bool {
    matches!(t.abi, AbiPersonality::LinuxX86_64 | AbiPersonality::LinuxI386) && !t.pd_shared
        && t.state != ThreadState::Terminated && !t.linux_retire_requested
}

fn namespace(t: &Thread) -> Option<*const crate::task::linux_identity::PidNamespace> {
    t.linux_identity.pids.as_deref().map(core::ptr::from_ref)
}

impl Scheduler {
    /// Hand what this ending Linux process leaves behind to its native starter.
    /// A container ends with its first process, so its members stay.
    pub(super) fn hand_over_services(&mut self, ending: usize) {
        let me = &self.threads[ending];
        let (tid, scope) = (me.tid, namespace(me));
        if !runs(me) || me.linux_identity.is_init(tid) {
            return;
        }
        let Some(starter) = self.find_idx(me.parent_tid).map(|i| &self.threads[i]) else { return };
        if !starter.keeps_services || starter.state == ThreadState::Terminated {
            return;
        }
        let starter = starter.tid;
        for child in &mut self.threads {
            if child.parent_tid == tid && runs(child) && namespace(child) == scope {
                child.parent_tid = starter;
                child.unwatched_helper = true;
                if child.exit_waiter_tid == Some(tid) {
                    child.exit_waiter_tid = None;
                }
            }
        }
    }

    /// Let the services that `starter` was given go on without it. Returns how
    /// many other processes it has from its ended program.
    pub(super) fn release_services(&mut self, starter: u32) -> u32 {
        if let Some(idx) = self.find_idx(starter) {
            self.threads[idx].keeps_services = true;
        }
        let mut left = 0;
        for t in &mut self.threads {
            if t.parent_tid != starter || !t.unwatched_helper || !runs(t) {
                continue;
            }
            if t.linux_job.detached {
                t.parent_tid = 0;
            } else {
                left += 1;
            }
        }
        left
    }
}

pub fn release_services(starter: u32) -> u32 {
    SCHEDULER.lock().as_mut().map_or(0, |sched| sched.release_services(starter))
}

/// Before the computer switches off: ask all Linux programs to end, so that a
/// database can close its files, and wait for them, but not for ever. Services
/// get three times as long, as a large one has much to write. Only the
/// first process of each is asked. It ends its helpers in the right order and
/// would start them again if they ended by themselves.
pub fn end_linux_programs(patience_ms: u32) {
    let first = |sched: &Scheduler, t: &Thread| {
        runs(t) && !sched.find_idx(t.parent_tid).is_some_and(|i| sched.threads[i].abi.is_linux())
    };
    let mut asked = 0;
    let mut last = 0;
    loop {
        let mut guard = SCHEDULER.lock();
        let Some(sched) = guard.as_mut() else { return };
        // Walking by TID needs no allocation under the lock.
        let next = sched.threads.iter().filter(|t| t.tid > last && first(sched, t)).map(|t| t.tid).min();
        let Some(tid) = next else { break };
        last = tid;
        asked += 1;
        for sig in [SIGTERM, SIGCONT] {
            sched.deliver_thread_signal(tid, sig, SignalInfo::empty());
        }
    }
    if asked == 0 {
        return;
    }
    let start = crate::arch::hal::timer_current_ticks();
    let patience = (patience_ms as u64 * crate::arch::hal::timer_frequency_hz() as u64 / 1000) as u32;
    let left = loop {
        // Whoever ignores the request, such as a shell, is not waited for.
        let (left, services) = SCHEDULER.lock().as_ref().map_or((0, 0), |sched| {
            let left = || sched.threads.iter()
                .filter(|t| first(sched, t) && t.signals.get_handler(SIGTERM) != SIG_IGN);
            (left().count(), left().filter(|t| t.linux_job.detached && t.parent_tid == 0).count())
        });
        let now = crate::arch::hal::timer_current_ticks();
        let waited = now.wrapping_sub(start);
        if left == 0 || waited >= patience && services == 0 || waited >= patience.saturating_mul(3) {
            break left;
        }
        super::sleep_until(now.wrapping_add((patience / 200).max(1)));
    };
    crate::serial_println!("kernel: asked {} Linux programs to end, {} did not", asked, left);
}
