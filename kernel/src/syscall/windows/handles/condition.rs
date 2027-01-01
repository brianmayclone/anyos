// SPDX-License-Identifier: MIT
//! Condition variables of a process.
use super::*;

// Register under the associated user lock. A wake between unlocking and
// entering WAIT_CONDITION is retained by this individual waiter.
pub(in super::super) const QUEUE_CONDITION: u32 = 0x0280;
pub(in super::super) const WAIT_CONDITION: u32 = 0x0281;
pub(in super::super) const WAKE_CONDITION: u32 = 0x0282;
pub(in super::super) const WAKE_ALL: u32 = 0x0283;

pub(super) struct Waiter {
    condition: u64,
    tid: u32,
    ready: Arc<AtomicBool>,
}

pub(in super::super) fn condition(op: u32, address: u64, timeout: u32) -> u64 {
    use crate::syscall::handlers::sys_uptime_ms;
    let tid = crate::task::scheduler::current_tid();
    let compat = crate::task::scheduler::current_thread_abi()
        == crate::task::abi::AbiPersonality::WindowsI386;
    if op == QUEUE_CONDITION {
        let size = if compat { 4 } else { 8 };
        if !crate::syscall::handlers::helpers::is_user_range_writable(address, size) {
            return 0;
        }
        let ready = Arc::new(AtomicBool::new(false));
        return with_handles(|h| {
            if h.waiters.len() >= 4096 || h.waiters.iter().any(|w| w.tid == tid) {
                return None;
            }
            h.waiters.push(Waiter {
                condition: address,
                tid,
                ready,
            });
            Some(1)
        })
        .unwrap_or(0);
    }
    if op != WAIT_CONDITION {
        let mut woken = Vec::new();
        with_handles(|h| {
            for w in &h.waiters {
                if w.condition == address && !w.ready.swap(true, Ordering::AcqRel) {
                    woken.push(Arc::as_ptr(&w.ready) as usize);
                    if op == WAKE_CONDITION {
                        break;
                    }
                }
            }
            Some(())
        });
        woken.into_iter().for_each(super::super::waits::wake);
        return 0;
    }
    let Some(ready) = with_handles(|h| {
        h.waiters
            .iter()
            .find(|w| w.condition == address && w.tid == tid)
            .map(|w| w.ready.clone())
    }) else {
        return 0;
    };
    let start = sys_uptime_ms();
    let places = [Arc::as_ptr(&ready) as usize];
    let sleeper = super::super::waits::Sleeper::new(&places);
    while !ready.load(Ordering::Acquire) && !crate::task::scheduler::user_retirement_requested() {
        let Some(left) = super::super::waits::pause(start, timeout) else { break };
        sleeper.sleep(left, |_| ready.load(Ordering::Acquire));
    }
    drop(sleeper);
    with_handles(|h| {
        h.waiters.retain(|w| w.tid != tid);
        Some(())
    });
    if ready.load(Ordering::Acquire) {
        1
    } else {
        write_user_u32(current_process_teb_base() + if compat { 0x34 } else { 0x68 }, 1460);
        0
    }
}
