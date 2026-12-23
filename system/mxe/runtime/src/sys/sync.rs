//! Locks and semaphores that are not part of pthreads.
use std::ffi::{c_int, c_void};
use std::sync::atomic::{AtomicI64, AtomicU32, Ordering::*};

unsafe fn futex_wait(word: &AtomicU32, value: u32, timeout: Option<libc::timespec>) -> c_int {
    let t = timeout.as_ref().map_or(std::ptr::null(), |t| t as *const _);
    libc::syscall(libc::SYS_futex, word, libc::FUTEX_WAIT | libc::FUTEX_PRIVATE_FLAG, value, t) as c_int
}
unsafe fn futex_wake(word: &AtomicU32, count: c_int) {
    libc::syscall(libc::SYS_futex, word, libc::FUTEX_WAKE | libc::FUTEX_PRIVATE_FLAG, count);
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

fn after(nanoseconds: i64) -> libc::timespec {
    let n = nanoseconds.max(0);
    libc::timespec { tv_sec: n / 1_000_000_000, tv_nsec: n % 1_000_000_000 }
}

/// Semaphore of libdispatch. `generation` changes with every signal, so a
/// signal between check and sleep is never lost.
pub struct Semaphore {
    references: AtomicU32,
    value: AtomicI64,
    generation: AtomicU32,
}
pub extern "C" fn dispatch_semaphore_create(value: isize) -> *mut Semaphore {
    if value < 0 {
        return std::ptr::null_mut();
    }
    Box::into_raw(Box::new(Semaphore {
        references: AtomicU32::new(1),
        value: AtomicI64::new(value as i64),
        generation: AtomicU32::new(0),
    }))
}
pub unsafe extern "C" fn dispatch_semaphore_signal(s: &Semaphore) -> isize {
    s.value.fetch_add(1, Release);
    s.generation.fetch_add(1, Release);
    futex_wake(&s.generation, 1);
    1
}
pub unsafe extern "C" fn dispatch_semaphore_wait(s: &Semaphore, deadline: u64) -> isize {
    loop {
        let generation = s.generation.load(Acquire);
        if s.value.try_update(AcqRel, Acquire, |v| (v > 0).then(|| v - 1)).is_ok() {
            return 0;
        }
        let left = match deadline {
            u64::MAX => None,
            d => {
                let left = remaining(d);
                if left <= 0 {
                    return 49;
                }
                Some(after(left))
            }
        };
        futex_wait(&s.generation, generation, left);
    }
}
pub unsafe extern "C" fn dispatch_retain(s: &Semaphore) {
    s.references.fetch_add(1, Relaxed);
}
pub unsafe extern "C" fn dispatch_release(s: *mut Semaphore) {
    if (*s).references.fetch_sub(1, AcqRel) == 1 {
        drop(Box::from_raw(s));
    }
}

// Times are monotonic ticks. Wall clock times have the top bit set and are
// stored negated.
fn wall() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as i64)
}
fn remaining(time: u64) -> i64 {
    if time >> 63 != 0 {
        (time as i64).wrapping_neg().saturating_sub(wall())
    } else {
        (time as i64).saturating_sub(super::time::mach_absolute_time() as i64)
    }
}
pub extern "C" fn dispatch_time(base: u64, delta: i64) -> u64 {
    if base == u64::MAX {
        return base;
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
    let invoke = *(block as *const extern "C" fn(*mut c_void)).add(2);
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
pub unsafe extern "C" fn ulock_wake(operation: u32, address: *const c_void, _value: u64) -> c_int {
    const ALL: u32 = 0x100;
    futex_wake(&*(address as *const AtomicU32), if operation & ALL != 0 { c_int::MAX } else { 1 });
    0
}
