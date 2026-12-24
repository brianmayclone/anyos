//! Semaphores of the kernel.
use super::super::{sync, time::mach_absolute_time};
use super::{codes::*, space};
use std::ffi::c_int;
use std::sync::atomic::{AtomicU32, Ordering::*};
use std::sync::{Arc, Mutex};

pub struct Semaphore {
    value: Mutex<(i64, bool)>,
    bell: AtomicU32,
}
pub unsafe extern "C" fn semaphore_create(_task: u32, out: *mut u32, _policy: c_int, value: c_int) -> c_int {
    if value < 0 {
        return INVALID_ARGUMENT;
    }
    let mut s = space();
    *out = s.name();
    s.semaphores.insert(*out, Arc::new(Semaphore { value: Mutex::new((value as i64, true)), bell: AtomicU32::new(0) }));
    SUCCESS
}
fn change(name: u32, f: impl FnOnce(&mut (i64, bool)), wake: c_int) -> c_int {
    let Some(m) = space().semaphores.get(&name).cloned() else { return INVALID_NAME };
    f(&mut m.value.lock().unwrap());
    m.bell.fetch_add(1, Release);
    unsafe { sync::futex_wake(&m.bell, wake) };
    SUCCESS
}
pub extern "C" fn semaphore_destroy(_task: u32, name: u32) -> c_int {
    let r = change(name, |v| v.1 = false, c_int::MAX);
    space().semaphores.remove(&name);
    r
}
pub extern "C" fn semaphore_signal(name: u32) -> c_int {
    change(name, |v| v.0 += 1, 1)
}
fn wait(name: u32, until: Option<u64>) -> c_int {
    let Some(m) = space().semaphores.get(&name).cloned() else { return INVALID_NAME };
    loop {
        let seen = m.bell.load(Acquire);
        {
            let mut v = m.value.lock().unwrap();
            if !v.1 {
                return TERMINATED;
            }
            if v.0 > 0 {
                v.0 -= 1;
                return SUCCESS;
            }
        }
        let now = mach_absolute_time();
        if until.is_some_and(|u| u <= now) {
            return TIMED_OUT;
        }
        unsafe { sync::futex_wait(&m.bell, seen, until.map(|u| sync::after((u - now) as i64))) };
    }
}
pub extern "C" fn semaphore_wait(name: u32) -> c_int {
    wait(name, None)
}
/// `mach_timespec_t` fits into one register: seconds, then nanoseconds.
pub extern "C" fn semaphore_timedwait(name: u32, time: u64) -> c_int {
    wait(name, Some(mach_absolute_time() + (time & 0xffff_ffff) * 1_000_000_000 + (time >> 32)))
}
