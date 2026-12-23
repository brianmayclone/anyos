//! Stopping and continuing Linux processes. A stop holds for all threads. As
//! with suspended threads, each one halts where it holds nothing of the
//! kernel, so a waiting call goes on waiting and needs no restart.
use super::*;
use crate::ipc::signal::{SignalInfo, SIGCHLD, SIGCONT, SIGSTOP, SIG_DFL};

/// What a parent has not yet collected with WUNTRACED or WCONTINUED.
pub(crate) const CONTINUED: u32 = 0xffff;

impl Scheduler {
    /// A stop signal with its default action, or SIGCONT.
    pub(super) fn linux_job_signal(&mut self, idx: usize, sig: u32) -> bool {
        let signals = &mut self.threads[idx].signals;
        if sig == SIGCONT {
            signals.clear_pending(STOP_SIGNALS);
            self.linux_set_stopped(idx, None);
            return false; // a handler still runs
        }
        let blocked = signals.blocked & crate::ipc::signal::signal_bit(sig) != 0;
        if !crate::ipc::signal::SignalState::default_is_stop(sig)
            || signals.get_handler(sig) != SIG_DFL || (blocked && sig != SIGSTOP)
        {
            return false;
        }
        signals.clear_pending(1 << SIGCONT);
        self.linux_set_stopped(idx, Some(sig));
        true
    }

    /// Stop the process of this thread with a signal, or continue it.
    pub(super) fn linux_set_stopped(&mut self, idx: usize, stop: Option<u32>) {
        const CLD_STOPPED: i32 = 5;
        const CLD_CONTINUED: i32 = 6;
        const SA_NOCLDSTOP: u64 = 1;
        let Some(pd) = self.threads[idx].page_directory else { return };
        let mut changed = false;
        let mut leader = None;
        for i in 0..self.threads.len() {
            let t = &mut self.threads[i];
            if t.page_directory != Some(pd) || t.state == ThreadState::Terminated {
                continue;
            }
            if !t.pd_shared {
                leader = Some(i);
            }
            if t.linux_stopped != stop.is_some() {
                t.linux_stopped = stop.is_some();
                changed = true;
                if stop.is_none() {
                    self.requeue_resumed(i);
                }
            }
        }
        if !changed {
            return;
        }
        self.publish_suspended();
        let Some(leader) = leader else { return };
        let child = &mut self.threads[leader];
        child.linux_job_event = stop.unwrap_or(CONTINUED);
        let info = SignalInfo {
            code: if stop.is_some() { CLD_STOPPED } else { CLD_CONTINUED },
            pid: child.tid,
            uid: child.linux_real_uid as u32,
            status: stop.unwrap_or(SIGCONT),
            value: 0,
        };
        let (parent, waiter) = (child.parent_tid, child.exit_waiter_tid);
        if let Some(parent) = self.find_idx(parent).filter(|&i| self.threads[i].abi.is_linux()) {
            let parent = &mut self.threads[parent];
            if parent.signals.get_action(SIGCHLD).1 & SA_NOCLDSTOP == 0 {
                signals::queue_signal(parent, SIGCHLD, info);
            }
        }
        if let Some(waiter) = waiter {
            self.wake_thread_inner(waiter);
        }
    }
}

const STOP_SIGNALS: u64 = 1 << SIGSTOP | 1 << crate::ipc::signal::SIGTSTP
    | 1 << crate::ipc::signal::SIGTTIN | 1 << crate::ipc::signal::SIGTTOU;
