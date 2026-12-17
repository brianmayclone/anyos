//! Process-local handles used during Win32 runtime initialization.
use super::*;
use alloc::sync::Arc;
use core::sync::atomic::{AtomicBool, Ordering};

pub(super) const CREATE_EVENT: u32 = 0x0270;
pub(super) const SET_EVENT: u32 = 0x0271;
pub(super) const RESET_EVENT: u32 = 0x0272;
pub(super) const DUPLICATE: u32 = 0x0273;
pub(super) const WAIT: u32 = 0x0274;
pub(super) const TLS_ALLOC: u32 = 0x0275;
pub(super) const TLS_FREE: u32 = 0x0276;
pub(super) const TLS_GET: u32 = 0x0277;
pub(super) const TLS_SET: u32 = 0x0278;

// Keep handles distinct from file descriptors and pseudo-handles.
const BASE: u64 = 0x2_0000_0000;
const TIMEOUT: u64 = 258;
const FAILED: u64 = u32::MAX as u64;

#[derive(Clone)]
pub(super) enum Object {
    #[cfg(target_arch = "x86_64")]
    Section(Arc<crate::fs::vfs::shm::Object>),
    #[cfg(target_arch = "x86_64")]
    Worker(Arc<threads::Worker>),
    InitialThread(u32),
    Process,
    Event {
        manual: bool,
        signal: Arc<AtomicBool>,
    },
}

#[derive(Default)]
pub(super) struct Handles {
    slots: Vec<Option<Object>>,
    waiters: Vec<Waiter>,
    // Win32 TlsAlloc indices are independent of the loader's static PE TLS.
    tls: Vec<Option<Vec<(u32, u64)>>>,
}

fn insert<T>(slots: &mut Vec<Option<T>>, value: T, limit: usize) -> Option<usize> {
    if let Some(i) = slots.iter().position(Option::is_none) {
        slots[i] = Some(value);
        Some(i)
    } else if slots.len() < limit {
        slots.push(Some(value));
        Some(slots.len() - 1)
    } else {
        None
    }
}

fn with_handles<T>(f: impl FnOnce(&mut Handles) -> Option<T>) -> Option<T> {
    let pd = current_process_pd()?;
    let mut processes = WXE_PROCESSES.lock();
    f(&mut processes.iter_mut().find(|p| p.pd == pd)?.handles)
}

pub(super) fn open(obj: Object) -> u64 {
    with_handles(|h| insert(&mut h.slots, obj, 4096)).map_or(0, |i| BASE + i as u64)
}

pub(super) fn lookup(handle: u64) -> Option<Object> {
    let idx = handle.checked_sub(BASE)? as usize;
    with_handles(|h| h.slots.get(idx)?.clone())
}

pub(super) fn close(handle: u64) -> bool {
    with_handles(|h| h.slots.get_mut(handle.checked_sub(BASE)? as usize)?.take()).is_some()
}

pub(super) fn duplicate(regs: &SyscallRegs, src: u64, obj: u64, dst: u64, out: u64) -> u64 {
    if src != NT_CURRENT_PROCESS || dst != NT_CURRENT_PROCESS {
        return 0;
    }
    let Some(flags) = stack_arg(regs, 7) else {
        return 0;
    };
    let copy = match obj {
        NT_CURRENT_THREAD => {
            #[cfg(target_arch = "x86_64")]
            if let Some(worker) = threads::current() {
                Object::Worker(worker)
            } else {
                Object::InitialThread(crate::task::scheduler::current_tid())
            }
            #[cfg(not(target_arch = "x86_64"))]
            Object::InitialThread(crate::task::scheduler::current_tid())
        }
        NT_CURRENT_PROCESS => Object::Process,
        _ => match lookup(obj) {
            Some(object) => object,
            None => return 0,
        },
    };
    if flags & 1 != 0 {
        close(obj);
    }
    let handle = open(copy);
    if handle == 0 || !write_user_u64(out, handle) {
        close(handle);
        return 0;
    }
    1
}

pub(super) fn create_event(manual: u64, initial: u64, name: u64) -> u64 {
    if name != 0 {
        return 0; // No named object namespace yet.
    }
    open(Object::Event {
        manual: manual as u32 != 0,
        signal: Arc::new(AtomicBool::new(initial as u32 != 0)),
    })
}

pub(super) fn set_event(handle: u64, state: bool) -> u64 {
    let Some(Object::Event { signal, .. }) = lookup(handle) else {
        return 0;
    };
    signal.store(state, Ordering::Release);
    1
}

pub(super) fn wait(handle: u64, ms: u32) -> u64 {
    use crate::syscall::handlers::{sys_sleep, sys_uptime_ms};
    let Some(object) = lookup(handle) else {
        return FAILED;
    };
    #[cfg(target_arch = "x86_64")]
    if matches!(object, Object::Section(_)) {
        return FAILED;
    }
    let start = sys_uptime_ms();
    loop {
        #[cfg(target_arch = "x86_64")]
        if let Object::Worker(worker) = &object {
            if !crate::task::scheduler::thread_exists(worker.tid) {
                return 0;
            }
        }
        if let Object::Event { manual, signal } = &object {
            let signaled = if *manual {
                signal.load(Ordering::Acquire)
            } else {
                signal.swap(false, Ordering::AcqRel)
            };
            if signaled {
                return 0;
            }
        }
        if ms != u32::MAX && sys_uptime_ms().wrapping_sub(start) >= ms {
            return TIMEOUT;
        }
        sys_sleep(1);
    }
}

pub(super) fn tls(op: u32, index: u32, value: u64) -> u64 {
    let tid = crate::task::scheduler::current_tid();
    let result = with_handles(|h| {
        if op == TLS_ALLOC {
            return insert(&mut h.tls, Vec::new(), 1088).map(|i| i as u64);
        }
        let slot = h.tls.get_mut(index as usize)?;
        match op {
            TLS_GET => Some(
                slot.as_ref()?
                    .iter()
                    .find(|p| p.0 == tid)
                    .map_or(0, |p| p.1),
            ),
            TLS_FREE => slot.take().map(|_| 1),
            TLS_SET => {
                let values = slot.as_mut()?;
                values.retain(|p| p.0 != tid);
                if value != 0 {
                    values.push((tid, value));
                }
                Some(1)
            }
            _ => None,
        }
    });
    if op == TLS_GET || result.is_none() {
        write_user_u32(
            current_process_teb_base() + 0x68,
            if result.is_some() { 0 } else { 87 },
        );
    }
    result.unwrap_or(if op == TLS_ALLOC { FAILED } else { 0 })
}

#[cfg(target_arch = "x86_64")]
pub(super) fn remove_tls(tid: u32) {
    with_handles(|h| {
        for values in h.tls.iter_mut().flatten() {
            values.retain(|p| p.0 != tid);
        }
        Some(())
    });
}

// Register under the associated user lock. A wake between unlocking and
// entering WAIT_CONDITION is retained by this individual waiter.
pub(super) const QUEUE_CONDITION: u32 = 0x0280;
pub(super) const WAIT_CONDITION: u32 = 0x0281;
pub(super) const WAKE_CONDITION: u32 = 0x0282;
pub(super) const WAKE_ALL: u32 = 0x0283;

struct Waiter {
    condition: u64,
    tid: u32,
    ready: Arc<AtomicBool>,
}

pub(super) fn condition(op: u32, address: u64, timeout: u32) -> u64 {
    use crate::syscall::handlers::{sys_sleep, sys_uptime_ms};
    let tid = crate::task::scheduler::current_tid();
    if op == QUEUE_CONDITION {
        if !crate::syscall::handlers::helpers::is_user_range_writable(address, 8) {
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
        with_handles(|h| {
            for w in &h.waiters {
                if w.condition == address
                    && !w.ready.swap(true, Ordering::AcqRel)
                    && op == WAKE_CONDITION
                {
                    break;
                }
            }
            Some(())
        });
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
    while !ready.load(Ordering::Acquire)
        && (timeout == u32::MAX || sys_uptime_ms().wrapping_sub(start) < timeout)
    {
        sys_sleep(1);
    }
    with_handles(|h| {
        h.waiters.retain(|w| w.tid != tid);
        Some(())
    });
    if ready.load(Ordering::Acquire) {
        1
    } else {
        write_user_u32(current_process_teb_base() + 0x68, 1460); // ERROR_TIMEOUT
        0
    }
}
