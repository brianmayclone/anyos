//! Linux timer file descriptions. The native monotonic and wall clocks
//! advance deadlines without a kernel worker per descriptor. A read or a
//! readiness check accounts for all elapsed periods in one operation.

use super::*;
use core::sync::atomic::AtomicBool;

const SECOND: u128 = 1_000_000_000;
const ABSTIME: u32 = 1;
const CANCEL_ON_SET: u32 = 2;

pub(super) struct Timer {
    clock: u32,
    pub(super) nonblock: AtomicBool,
    state: Spinlock<State>,
}

#[derive(Default)]
struct State {
    // Relative realtime timers, like relative sleeps, use elapsed time.
    wall: bool,
    deadline: u128,
    interval: u128,
    pending: u64,
    sequence: u64,
}

fn now(wall: bool) -> u128 {
    if wall {
        crate::time::wall_clock_unix_ns() as u128
    } else {
        linux_monotonic_ns()
    }
}

impl State {
    fn update(&mut self, time: u128) {
        if self.deadline == 0 || time < self.deadline {
            return;
        }
        let count = if self.interval == 0 {
            self.deadline = 0;
            1
        } else {
            // Advance from the old deadline to avoid drift on late reads.
            let elapsed = 1 + (time - self.deadline) / self.interval;
            self.deadline += elapsed * self.interval;
            elapsed.min(u64::MAX as u128) as u64
        };
        if self.pending == 0 {
            self.sequence = self.sequence.wrapping_add(1);
        }
        self.pending = self.pending.saturating_add(count);
    }

    fn snapshot(&mut self) -> [u128; 2] {
        let time = now(self.wall);
        self.update(time);
        [self.interval, self.deadline.saturating_sub(time)]
    }
}

impl Timer {
    pub(super) fn ready(&self, events: i16) -> (i16, u64) {
        let mut state = self.state.lock();
        let time = now(state.wall);
        state.update(time);
        (
            if state.pending != 0 { events & 1 } else { 0 },
            state.sequence,
        )
    }

    /// Ticks until the end, at least one. None if it is not set.
    pub(super) fn ticks_left(&self) -> Option<u32> {
        let state = self.state.lock();
        if state.pending != 0 {
            return Some(1);
        }
        if state.deadline == 0 {
            return None;
        }
        // Setting the clock moves the end. The caller's limit covers that.
        let left = state.deadline.saturating_sub(now(state.wall)).min(SECOND) as u64;
        let end = crate::arch::hal::timer_tick_after_ns(left) as u32;
        Some((end.wrapping_sub(crate::arch::hal::timer_current_ticks()) as i32).max(1) as u32)
    }

    pub(super) fn read(&self, id: u32, ptr: u64, len: u64) -> u64 {
        if len < 8 {
            return linux_err(EINVAL);
        }
        if !handlers::helpers::is_user_range_writable(ptr, 8) {
            return linux_err(EFAULT);
        }
        let mut waiter = Waiter::default();
        let registered = !self.nonblock.load(Ordering::Acquire) && waiter.add(Source::Event(id));
        loop {
            let count = {
                let mut state = self.state.lock();
                let time = now(state.wall);
                state.update(time);
                core::mem::take(&mut state.pending)
            };
            if count != 0 {
                return if copy_to_user_bytes(ptr, &count.to_le_bytes(), 8) {
                    8
                } else {
                    linux_err(EFAULT)
                };
            }
            if self.nonblock.load(Ordering::Acquire) {
                return linux_err(EAGAIN);
            }
            if scheduler::current_signal_interrupts_io() {
                return linux_err(EINTR);
            }
            // Another thread can rearm the timer, which wakes this one.
            data_wait::sleep_for(&waiter, registered, self.ticks_left());
        }
    }
}

pub(in crate::syscall::linux) fn create(clock: u32, flags: u32) -> u64 {
    if flags & !(CLOEXEC | NONBLOCK) != 0 {
        return linux_err(EINVAL);
    }
    match clock {
        0 | 1 | 7 => {}                   // REALTIME, MONOTONIC, BOOTTIME
        8 | 9 => return linux_err(EPERM), // wake alarms require CAP_WAKE_ALARM
        _ => return linux_err(EINVAL),
    }
    install(
        Arc::new(Object::Timer(Timer {
            clock,
            nonblock: AtomicBool::new(flags & NONBLOCK != 0),
            state: Spinlock::new(State::default()),
        })),
        flags,
    )
}

fn get(fd: u32) -> Result<Arc<Object>, i32> {
    let FdKind::LinuxEvent { id } = scheduler::current_fd_get(fd).ok_or(EBADF)?.kind else {
        return Err(EINVAL);
    };
    lookup(id).ok_or(EBADF)
}

pub(in crate::syscall::linux) fn fields(ptr: u64, short: bool) -> Result<[u128; 2], i32> {
    let mut result = [0; 2];
    let step = if short { 8 } else { 16 };
    for (i, total) in result.iter_mut().enumerate() {
        let pos = ptr.checked_add(i as u64 * step).ok_or(EFAULT)?;
        let [sec, nsec] = read_timespec(pos, short)?;
        *total = sec as u128 * SECOND + nsec as u128;
    }
    Ok(result)
}

pub(in crate::syscall::linux) fn output_valid(ptr: u64, short: bool) -> bool {
    let len = if short { 16 } else { 32 };
    ptr != 0
        && (!compat32() || ptr <= (1u64 << 32) - len)
        && handlers::helpers::is_user_range_writable(ptr, len)
}

pub(in crate::syscall::linux) fn store(ptr: u64, short: bool, values: [u128; 2]) -> u64 {
    let mut out = [0u8; 32];
    let width = if short { 4 } else { 8 };
    for (i, n) in values.iter().enumerate() {
        let sec = n / SECOND;
        if short && sec > i32::MAX as u128 {
            return linux_err(75);
        } // EOVERFLOW
        let off = 2 * i * width;
        out[off..off + width].copy_from_slice(&sec.to_le_bytes()[..width]);
        out[off + width..off + 2 * width].copy_from_slice(&(n % SECOND).to_le_bytes()[..width]);
    }
    if copy_to_user_bytes(ptr, &out[..4 * width], 32) {
        0
    } else {
        linux_err(EFAULT)
    }
}

pub(in crate::syscall::linux) fn gettime(fd: u32, ptr: u64, short: bool) -> u64 {
    let obj = match get(fd) {
        Ok(obj) => obj,
        Err(e) => return linux_err(e),
    };
    let Object::Timer(timer) = obj.as_ref() else {
        return linux_err(EINVAL);
    };
    if !output_valid(ptr, short) {
        return linux_err(EFAULT);
    }
    let old = timer.state.lock().snapshot();
    store(ptr, short, old)
}

pub(in crate::syscall::linux) fn settime(
    fd: u32,
    flags: u32,
    ptr: u64,
    prior: u64,
    short: bool,
) -> u64 {
    if flags & !(ABSTIME | CANCEL_ON_SET) != 0 {
        return linux_err(EINVAL);
    }
    let [interval, first] = match fields(ptr, short) {
        Ok(v) => v,
        Err(e) => return linux_err(e),
    };
    let obj = match get(fd) {
        Ok(obj) => obj,
        Err(e) => return linux_err(e),
    };
    let Object::Timer(timer) = obj.as_ref() else {
        return linux_err(EINVAL);
    };
    let absolute = flags & ABSTIME != 0;
    let wall = absolute && timer.clock == 0;
    if wall && flags & CANCEL_ON_SET != 0 {
        return linux_err(EOPNOTSUPP);
    }
    if prior != 0 && !output_valid(prior, short) {
        return linux_err(EFAULT);
    }
    let previous = {
        let mut state = timer.state.lock();
        let previous = state.snapshot();
        state.wall = wall;
        state.interval = interval;
        state.pending = 0;
        state.deadline = if first == 0 || absolute {
            first
        } else {
            now(false) + first
        };
        previous
    };
    if let Some(FdKind::LinuxEvent { id }) = scheduler::current_fd_get(fd).map(|e| e.kind) {
        notify(Source::Event(id));
    }
    if prior == 0 {
        0
    } else {
        store(prior, short, previous)
    }
}
