//! Locks and semaphores that are not part of pthreads.
use std::ffi::{c_int, c_void};
use std::sync::atomic::{AtomicI64, AtomicU32, Ordering::*};

pub unsafe fn futex_wait(word: &AtomicU32, value: u32, timeout: Option<libc::timespec>) -> c_int {
    let t = timeout.as_ref().map_or(std::ptr::null(), |t| t as *const _);
    libc::syscall(libc::SYS_futex, word, libc::FUTEX_WAIT | libc::FUTEX_PRIVATE_FLAG, value, t) as c_int
}
pub unsafe fn futex_wake(word: &AtomicU32, count: c_int) {
    libc::syscall(libc::SYS_futex, word, libc::FUTEX_WAKE | libc::FUTEX_PRIVATE_FLAG, count);
}

pub fn after(nanoseconds: i64) -> libc::timespec {
    let n = nanoseconds.max(0);
    libc::timespec { tv_sec: n / 1_000_000_000, tv_nsec: n % 1_000_000_000 }
}

/// 0 free, 1 locked, 2 locked with waiters.
pub unsafe extern "C" fn os_unfair_lock_lock(lock: &AtomicU32) {
    if lock.compare_exchange(0, 1, Acquire, Relaxed).is_ok() {
        return;
    }
    while lock.swap(2, Acquire) != 0 {
        futex_wait(lock, 2, None);
    }
}
pub extern "C" fn os_unfair_lock_trylock(lock: &AtomicU32) -> bool {
    lock.compare_exchange(0, 1, Acquire, Relaxed).is_ok()
}
pub unsafe extern "C" fn os_unfair_lock_unlock(lock: &AtomicU32) {
    if lock.swap(0, Release) == 2 {
        futex_wake(lock, 1);
    }
}

/// A lock that its owner may take again. The word holds the port of that thread; the top bit
/// says that others wait.
#[repr(C)]
pub struct RecursiveLock {
    owner: AtomicU32,
    again: AtomicU32,
}
const WAITED_FOR: u32 = 1 << 31;
pub unsafe extern "C" fn os_unfair_recursive_lock_trylock(lock: &RecursiveLock) -> bool {
    let me = super::pthread::port();
    match lock.owner.compare_exchange(0, me, Acquire, Relaxed) {
        Ok(_) => true,
        Err(now) if now & !WAITED_FOR == me => {
            lock.again.fetch_add(1, Relaxed);
            true
        }
        Err(_) => false,
    }
}
pub unsafe extern "C" fn os_unfair_recursive_lock_lock(lock: &RecursiveLock, _options: u32) {
    if os_unfair_recursive_lock_trylock(lock) {
        return;
    }
    let me = super::pthread::port();
    loop {
        let now = lock.owner.load(Relaxed);
        if now == 0 {
            // Others may wait as well, so the next owner must wake them.
            if lock.owner.compare_exchange(0, me | WAITED_FOR, Acquire, Relaxed).is_ok() {
                return;
            }
        } else if now & WAITED_FOR != 0 || lock.owner.compare_exchange(now, now | WAITED_FOR, Relaxed, Relaxed).is_ok() {
            futex_wait(&lock.owner, now | WAITED_FOR, None);
        }
    }
}
pub unsafe extern "C" fn os_unfair_recursive_lock_unlock(lock: &RecursiveLock) {
    if lock.again.load(Relaxed) != 0 {
        lock.again.fetch_sub(1, Relaxed);
    } else if lock.owner.swap(0, Release) & WAITED_FOR != 0 {
        futex_wake(&lock.owner, 1);
    }
}

// Times are monotonic ticks. Those with only the topmost bit set are ticks of
// the clock that goes on during sleep, those with both top bits negated times
// of day.
fn wall() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as i64)
}
pub extern "C" fn dispatch_time(base: u64, delta: i64) -> u64 {
    if base == u64::MAX {
        return base;
    }
    if base >> 62 == 2 {
        const CONTINUOUS: u64 = 1 << 63;
        return ((base & !CONTINUOUS) as i64).saturating_add(delta).clamp(1, (1 << 62) - 1) as u64 | CONTINUOUS;
    }
    if base >> 63 != 0 {
        return (base as i64).saturating_sub(delta).min(-2) as u64;
    }
    let base = if base == 0 { super::time::mach_absolute_time() } else { base };
    match (base as i64).checked_add(delta) {
        Some(t) => t.max(1) as u64,
        None => u64::MAX,
    }
}
pub unsafe extern "C" fn dispatch_walltime(time: *const libc::timespec, delta: i64) -> u64 {
    let base = if time.is_null() { wall() } else { (*time).tv_sec * 1_000_000_000 + (*time).tv_nsec };
    base.saturating_add(delta).max(2).wrapping_neg() as u64
}

/// `dispatch_once_t`: 0 new, all ones done, anything else running.
pub unsafe extern "C" fn dispatch_once_f(predicate: &AtomicI64, context: *mut c_void, f: extern "C" fn(*mut c_void)) {
    if predicate.load(Acquire) == -1 {
        return;
    }
    let word = &*(predicate as *const AtomicI64 as *const AtomicU32);
    match predicate.compare_exchange(0, 1, Acquire, Acquire) {
        Ok(_) => {
            f(context);
            predicate.store(-1, Release);
            futex_wake(word, c_int::MAX);
        }
        Err(_) => {
            while predicate.load(Acquire) != -1 {
                futex_wait(word, 1, None);
            }
        }
    }
}
/// The function pointer of a block is its third word.
pub unsafe extern "C" fn dispatch_once(predicate: &AtomicI64, block: *mut c_void) {
    let invoke = std::mem::transmute::<usize, extern "C" fn(*mut c_void)>(crate::arm64::callable(*(block as *const usize).add(2)));
    dispatch_once_f(predicate, block, invoke)
}

const ULOCK_64: u32 = 5;
const ULOCK_64_SHARED: u32 = 6;
const ULOCK_NO_ERRNO: u32 = 0x100_0000;

unsafe fn ulock_result(operation: u32, error: c_int) -> c_int {
    if error == 0 {
        0
    } else if operation & ULOCK_NO_ERRNO != 0 {
        -super::errno::to_mac(error)
    } else {
        super::errno::fail(error)
    }
}

/// `__ulock_wait(operation, address, value, microseconds)`: sleeps while the
/// address holds the value. Callers check it again after every return.
pub unsafe extern "C" fn ulock_wait(operation: u32, address: *const c_void, value: u64, timeout: u32) -> c_int {
    let mut time = (timeout != 0).then(|| libc::timespec {
        tv_sec: (timeout / 1_000_000) as i64,
        tv_nsec: (timeout % 1_000_000) as i64 * 1000,
    });
    if matches!(operation & 0xff, ULOCK_64 | ULOCK_64_SHARED) {
        if (*(address as *const std::sync::atomic::AtomicU64)).load(SeqCst) != value {
            return 0;
        }
        // The kernel compares 32 bits. A change of the upper half between
        // the check and the sleep is noticed after a short time.
        const SLICE: u32 = 20_000;
        if timeout == 0 || timeout > SLICE {
            time = Some(libc::timespec { tv_sec: 0, tv_nsec: SLICE as i64 * 1000 });
            futex_wait(&*(address as *const AtomicU32), value as u32, time);
            return 0;
        }
    }
    if futex_wait(&*(address as *const AtomicU32), value as u32, time) == 0 {
        return 0;
    }
    match *libc::__errno_location() {
        libc::EAGAIN => 0,
        e => ulock_result(operation, e),
    }
}
/// The same with nanoseconds. The second value is for the kernel of macOS.
pub unsafe extern "C" fn ulock_wait2(operation: u32, address: *const c_void, value: u64, nanoseconds: u64, _second: u64) -> c_int {
    let time = nanoseconds.div_ceil(1000).min(u32::MAX as u64) as u32;
    ulock_wait(operation, address, value, time)
}
pub unsafe extern "C" fn ulock_wake(operation: u32, address: *const c_void, _value: u64) -> c_int {
    const ALL: u32 = 0x100;
    futex_wake(&*(address as *const AtomicU32), if operation & ALL != 0 { c_int::MAX } else { 1 });
    0
}
