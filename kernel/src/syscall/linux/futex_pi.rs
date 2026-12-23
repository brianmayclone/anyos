//! Futexes with priority inheritance. The word names the owner, so an unlock
//! hands the lock to the longest waiter. The scheduler has no priorities that
//! the owner could inherit, everything else follows Linux.
use super::process::{
    futex_add_waiter_locked, futex_deadline, futex_key, futex_remove_tid_locked, FutexKey,
    LinuxFutexQueue, LINUX_FUTEX_QUEUES,
};
use super::{handlers::helpers, linux_err, EAGAIN, EFAULT, EINVAL, EPERM, ERESTARTNOINTR, ESRCH, ETIMEDOUT};
use crate::{arch::hal, task::scheduler};
use core::sync::atomic::{AtomicU32, Ordering};

const WAITERS: u32 = 0x8000_0000;
const OWNER_DIED: u32 = 0x4000_0000;
const TID_MASK: u32 = 0x3fff_ffff;
const EDEADLK: i32 = 35;

/// Valid as long as the futex lock is held and [`writable`] was checked.
fn word<'a>(uaddr: u64) -> &'a AtomicU32 {
    unsafe { AtomicU32::from_ptr(uaddr as *mut u32) }
}

fn writable(uaddr: u64) -> bool {
    helpers::is_user_range_writable(uaddr, 4)
}

fn swap(uaddr: u64, old: u32, new: u32) -> bool {
    word(uaddr).compare_exchange(old, new, Ordering::AcqRel, Ordering::Acquire).is_ok()
}

/// Waiting threads with their number as the program sees it, which is stored
/// in place of the bitset of an ordinary waiter.
fn waiters(queues: &[LinuxFutexQueue], key: FutexKey) -> impl Iterator<Item = (u32, u32)> + '_ {
    queues.iter().filter(move |q| q.key == key).flat_map(|q| q.waiters.iter().copied())
        .filter(|&(_, visible)| visible <= TID_MASK)
}

pub(super) fn lock(uaddr: u64, timeout: u64, realtime: bool, private: bool, time32: bool, only_try: bool) -> u64 {
    if uaddr & 3 != 0 {
        return linux_err(EINVAL);
    }
    // Also brings in a page that is not present yet, before the lock is held.
    if !writable(uaddr) {
        return linux_err(EFAULT);
    }
    let deadline = match futex_deadline(if only_try { 0 } else { timeout }, true, realtime, time32) {
        Ok(deadline) => deadline,
        // A free lock is taken even after the time limit.
        Err(ETIMEDOUT) => Some(hal::timer_current_ticks()),
        Err(errno) => return linux_err(errno),
    };
    let key = futex_key(uaddr, private);
    let tid = scheduler::current_tid();
    let me = scheduler::linux_pid_visible(tid) & TID_MASK;
    let mut waited = false;
    'retry: loop {
        {
            let mut queues = LINUX_FUTEX_QUEUES.lock();
            let result = 'done: {
                if !writable(uaddr) {
                    break 'done linux_err(EFAULT);
                }
                let old = word(uaddr).load(Ordering::Acquire);
                let owner = old & TID_MASK;
                if owner == me {
                    // The previous owner has passed the lock on.
                    break 'done if waited { 0 } else { linux_err(EDEADLK) };
                }
                let gone = owner != 0 && scheduler::linux_pid_native(owner).is_none();
                if owner == 0 || (gone && waited) {
                    let mut new = me | old & OWNER_DIED;
                    if gone {
                        new |= OWNER_DIED;
                    }
                    if waiters(&queues, key).any(|(other, _)| other != tid) {
                        new |= WAITERS;
                    }
                    if !swap(uaddr, old, new) {
                        continue 'retry;
                    }
                    break 'done 0;
                }
                if only_try {
                    break 'done linux_err(EAGAIN);
                }
                if gone {
                    break 'done linux_err(ESRCH);
                }
                let now = hal::timer_current_ticks();
                if deadline.is_some_and(|end| now.wrapping_sub(end) as i32 >= 0) {
                    break 'done linux_err(ETIMEDOUT);
                }
                // From now on the owner has to enter the kernel to unlock.
                if old & WAITERS == 0 && !swap(uaddr, old, old | WAITERS) {
                    continue 'retry;
                }
                futex_add_waiter_locked(&mut queues, key, tid, me);
                // Look again from time to time, the owner may end meanwhile.
                let check = (hal::timer_frequency_hz() / 10).max(1) as u32;
                let wait = deadline.map_or(check, |end| end.wrapping_sub(now).min(check));
                if scheduler::arm_signal_sleep(Some(now.wrapping_add(wait))) {
                    break 'done linux_err(ERESTARTNOINTR);
                }
                u64::MAX
            };
            if result != u64::MAX {
                futex_remove_tid_locked(&mut queues, tid);
                return result;
            }
        }
        scheduler::schedule();
        scheduler::arm_signal_sleep(None);
        waited = true;
    }
}

pub(super) fn unlock(uaddr: u64, private: bool) -> u64 {
    if uaddr & 3 != 0 {
        return linux_err(EINVAL);
    }
    if !writable(uaddr) {
        return linux_err(EFAULT);
    }
    let key = futex_key(uaddr, private);
    let me = scheduler::linux_pid_visible(scheduler::current_tid()) & TID_MASK;
    let next = {
        let mut queues = LINUX_FUTEX_QUEUES.lock();
        loop {
            if !writable(uaddr) {
                return linux_err(EFAULT);
            }
            let old = word(uaddr).load(Ordering::Acquire);
            if old & TID_MASK != me {
                return linux_err(EPERM);
            }
            let (next, new) = {
                let mut waiting = waiters(&queues, key);
                match waiting.next() {
                    Some((tid, visible)) => {
                        (Some(tid), visible | if waiting.next().is_some() { WAITERS } else { 0 })
                    }
                    None => (None, 0),
                }
            };
            if swap(uaddr, old, new) {
                if let Some(tid) = next {
                    futex_remove_tid_locked(&mut queues, tid);
                }
                break next;
            }
        }
    };
    if let Some(tid) = next {
        scheduler::wake_thread(tid);
    }
    0
}
