//! Linux non-PI robust futex lists. The head and links are task-owned
//! pointers, with a signed offset from each embedded link to its futex.
use super::{compat32, futex_wake_addr, handlers::helpers, linux_err, EFAULT, EINVAL, EPERM, ESRCH};
use crate::task::scheduler::{self, RobustList};
use core::sync::atomic::{AtomicU32, Ordering};

const WAITERS: u32 = 0x8000_0000;
const OWNER_DIED: u32 = 0x4000_0000;
const TID_MASK: u32 = 0x3fff_ffff;
const LIMIT: usize = 2048;

fn width() -> u64 {
    if compat32() { 4 } else { 8 }
}

pub(super) fn set(head: u64, len: u64) -> u64 {
    if len != width() * 3 {
        return linux_err(EINVAL);
    }
    // Linux permits registration before the user initializes the head.
    scheduler::swap_linux_robust_list(head);
    0
}

pub(super) fn get(tid: u32, headp: u64, lenp: u64) -> u64 {
    let tid = if tid == 0 {
        scheduler::current_tid()
    } else {
        let Some(tid) = scheduler::linux_pid_native(tid) else { return linux_err(ESRCH) };
        tid
    };
    let head = match scheduler::linux_robust_list(tid) {
        RobustList::Head(head) => head,
        RobustList::Missing => return linux_err(ESRCH),
        RobustList::Denied => return linux_err(EPERM),
    };
    let w = width();
    let len = w * 3;
    if !helpers::is_user_range_writable(headp, w) || !helpers::is_user_range_writable(lenp, w)
        || !helpers::copy_to_user_bytes(lenp, &len.to_le_bytes()[..w as usize], 8)
        || !helpers::copy_to_user_bytes(headp, &head.to_le_bytes()[..w as usize], 8)
    {
        return linux_err(EFAULT);
    }
    0
}

fn word(ptr: u64, w: u64) -> Option<u64> {
    if !helpers::is_user_range_accessible(ptr, w) {
        return None;
    }
    Some(unsafe {
        if w == 4 {
            (ptr as *const u32).read_unaligned() as u64
        } else {
            (ptr as *const u64).read_unaligned()
        }
    })
}

fn release(link: u64, offset: i64, tid: u32, w: u64, pending: bool) {
    // Bit zero marks a priority-inheritance lock, whose owner and queue
    // must not be manipulated using ordinary non-PI futex operations.
    if link == 0 || link & 1 != 0 {
        return;
    }
    let Some(addr) = link.checked_add_signed(offset) else { return };
    if addr & 3 != 0 || (w == 4 && addr > u32::MAX as u64)
        || !helpers::is_user_range_writable(addr, 4)
    {
        return;
    }
    let lock = unsafe { AtomicU32::from_ptr(addr as *mut u32) };
    let mut old = lock.load(Ordering::Acquire);
    // Another waiter may set WAITERS as the owner exits. Only replace
    // a matching owner, never a lock that has already changed hands.
    for _ in 0..8 {
        if pending && old & TID_MASK == 0 {
            // The thread may have cleared the owner just before waking.
            futex_wake_addr(addr, 1);
            return;
        }
        if old & TID_MASK != tid {
            return;
        }
        let new = (old & WAITERS) | OWNER_DIED;
        match lock.compare_exchange(old, new, Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => {
                if old & WAITERS != 0 {
                    futex_wake_addr(addr, 1);
                }
                return;
            }
            Err(value) => old = value,
        }
    }
}

/// Called while the old user mappings and ABI are still current, before
/// clearing the join word. Bound malformed or cyclic lists on every exit.
pub(crate) fn release_current() {
    let head = scheduler::swap_linux_robust_list(0);
    if head == 0 {
        return;
    }
    let w = width();
    if !helpers::is_user_range_accessible(head, w * 3) {
        return;
    }
    let Some(mut link) = word(head, w) else { return };
    let Some(raw) = word(head + w, w) else { return };
    let Some(pending) = word(head + w * 2, w) else { return };
    if link == head && pending == 0 {
        return;
    }
    let offset = if w == 4 { raw as i32 as i64 } else { raw as i64 };
    let tid = scheduler::linux_pid_visible(scheduler::current_tid());
    if tid == 0 || tid > TID_MASK {
        return;
    }
    for _ in 0..LIMIT {
        let node = link & !1;
        if node == 0 || node == head {
            break;
        }
        let Some(next) = word(node, w) else { break };
        if node != pending & !1 {
            release(link, offset, tid, w, false);
        }
        if node == next & !1 {
            break;
        }
        link = next;
    }
    if pending & !1 != head {
        release(pending, offset, tid, w, true);
    }
}
