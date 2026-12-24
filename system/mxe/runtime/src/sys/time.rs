//! Clocks.
use super::{errno, get, put};
use std::ffi::{c_int, c_void};

/// The microseconds are 32 bits wide, the upper half is padding.
pub unsafe fn timeval(p: *const u8) -> libc::timeval {
    libc::timeval { tv_sec: get(p, 0), tv_usec: get::<i32>(p, 8) as i64 }
}
pub unsafe fn put_timeval(p: *mut u8, t: &libc::timeval) {
    put(p, 0, t.tv_sec);
    put(p, 8, t.tv_usec);
}

fn clock(mac: c_int) -> Option<libc::clockid_t> {
    Some(match mac {
        0 => libc::CLOCK_REALTIME,
        4 => libc::CLOCK_MONOTONIC_RAW,
        5 => libc::CLOCK_MONOTONIC_COARSE,
        // These count while the machine sleeps on macOS, CLOCK_UPTIME does not.
        6 => libc::CLOCK_BOOTTIME,
        8 | 9 => libc::CLOCK_MONOTONIC,
        12 => libc::CLOCK_PROCESS_CPUTIME_ID,
        16 => libc::CLOCK_THREAD_CPUTIME_ID,
        _ => return None,
    })
}

pub unsafe extern "C" fn clock_gettime(id: c_int, out: *mut libc::timespec) -> c_int {
    clock(id).map_or_else(|| errno::fail(libc::EINVAL), |c| libc::clock_gettime(c, out))
}
pub unsafe extern "C" fn clock_getres(id: c_int, out: *mut libc::timespec) -> c_int {
    clock(id).map_or_else(|| errno::fail(libc::EINVAL), |c| libc::clock_getres(c, out))
}
pub unsafe extern "C" fn clock_gettime_nsec_np(id: c_int) -> u64 {
    let mut t = std::mem::zeroed();
    if clock_gettime(id, &mut t) == 0 { nanoseconds(&t) } else { 0 }
}

fn nanoseconds(t: &libc::timespec) -> u64 {
    t.tv_sec as u64 * 1_000_000_000 + t.tv_nsec as u64
}

fn now(clock: libc::clockid_t) -> u64 {
    let mut t = unsafe { std::mem::zeroed() };
    unsafe { libc::clock_gettime(clock, &mut t) };
    nanoseconds(&t)
}

/// One tick is one nanosecond, see `mach_timebase_info`.
pub extern "C" fn mach_absolute_time() -> u64 {
    now(libc::CLOCK_MONOTONIC)
}
pub extern "C" fn mach_continuous_time() -> u64 {
    now(libc::CLOCK_BOOTTIME)
}
pub unsafe extern "C" fn mach_timebase_info(out: *mut u32) -> c_int {
    *out = 1;
    *out.add(1) = 1;
    0
}
pub unsafe extern "C" fn mach_wait_until(deadline: u64) -> c_int {
    let t = libc::timespec { tv_sec: (deadline / 1_000_000_000) as i64, tv_nsec: (deadline % 1_000_000_000) as i64 };
    while libc::clock_nanosleep(libc::CLOCK_MONOTONIC, libc::TIMER_ABSTIME, &t, std::ptr::null_mut()) == libc::EINTR {}
    0
}

pub unsafe extern "C" fn gettimeofday(out: *mut u8, zone: *mut c_void) -> c_int {
    if !zone.is_null() {
        std::ptr::write_bytes(zone as *mut u8, 0, 8);
    }
    if !out.is_null() {
        let mut t = std::mem::zeroed();
        libc::gettimeofday(&mut t, std::ptr::null_mut());
        put_timeval(out, &t);
    }
    0
}

pub unsafe extern "C" fn setitimer(which: c_int, new: *const u8, old: *mut u8) -> c_int {
    extern "C" {
        fn setitimer(which: c_int, new: *const libc::itimerval, old: *mut libc::itimerval) -> c_int;
    }
    let value = libc::itimerval { it_interval: timeval(new), it_value: timeval(new.add(16)) };
    let mut previous = std::mem::zeroed::<libc::itimerval>();
    let r = setitimer(which, &value, &mut previous);
    if r == 0 && !old.is_null() {
        put_timeval(old, &previous.it_interval);
        put_timeval(old.add(16), &previous.it_value);
    }
    r
}

pub unsafe extern "C" fn getitimer(which: c_int, out: *mut u8) -> c_int {
    extern "C" {
        fn getitimer(which: c_int, old: *mut libc::itimerval) -> c_int;
    }
    let mut now = std::mem::zeroed::<libc::itimerval>();
    let r = getitimer(which, &mut now);
    if r == 0 {
        put_timeval(out, &now.it_interval);
        put_timeval(out.add(16), &now.it_value);
    }
    r
}

pub unsafe extern "C" fn select(n: c_int, r: *mut libc::fd_set, w: *mut libc::fd_set, e: *mut libc::fd_set, t: *const u8) -> c_int {
    // Linux would write the remaining time back. macOS does not.
    let mut time = if t.is_null() { std::mem::zeroed() } else { timeval(t) };
    libc::select(n, r, w, e, if t.is_null() { std::ptr::null_mut() } else { &mut time })
}
pub unsafe extern "C" fn pselect(n: c_int, r: *mut libc::fd_set, w: *mut libc::fd_set, e: *mut libc::fd_set, t: *const libc::timespec, mask: *const u32) -> c_int {
    let set = (!mask.is_null()).then(|| super::signal::set_to_linux(*mask));
    libc::pselect(n, r, w, e, t, set.as_ref().map_or(std::ptr::null(), |s| s))
}
