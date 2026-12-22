//! The real-time interval timer of a process: alarm, setitimer, getitimer.
//! One kernel thread waits for the earliest deadline of all processes and
//! sends SIGALRM. fork does not inherit an entry, execve keeps it, because
//! the table is keyed by the process ID.
use super::*;
use crate::{
    arch::hal::{timer_current_ticks, timer_frequency_hz},
    ipc::signal::{SignalInfo, SIGALRM},
    sync::spinlock::Spinlock,
    task::scheduler,
};
use alloc::{collections::BTreeMap, vec::Vec};
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

const SECOND: u128 = 1_000_000_000;
const REAL: u32 = 0;
const FAR: u32 = u32::MAX / 2;

#[derive(Clone, Copy, Default, PartialEq, Debug)]
struct Timer {
    deadline: u128,
    interval: u128,
}

impl Timer {
    /// Account for the elapsed periods. Late periods merge into one signal.
    /// Returns whether the timer fired, and stays armed only with an interval.
    fn fire(&mut self, now: u128) -> bool {
        if now < self.deadline {
            return false;
        }
        self.deadline = if self.interval == 0 {
            0
        } else {
            self.deadline + (1 + (now - self.deadline) / self.interval) * self.interval
        };
        true
    }

    /// Interval and remaining time. An armed timer never reports zero.
    fn values(self, now: u128) -> [u128; 2] {
        let left = if self.deadline == 0 { 0 } else {
            self.deadline.saturating_sub(now).max(1000)
        };
        [self.interval, left]
    }
}

static TIMERS: Spinlock<BTreeMap<u32, Timer>> = Spinlock::new(BTreeMap::new());
static STARTED: AtomicBool = AtomicBool::new(false);
static WORKER: AtomicU32 = AtomicU32::new(0);

extern "C" fn worker() {
    // The context switch starts kernel threads with interrupts off.
    crate::arch::hal::enable_interrupts();
    // Published before the first look at the table. Whoever adds a timer
    // after that look can wake this thread.
    WORKER.store(scheduler::current_tid(), Ordering::Release);
    let mut due = Vec::new();
    loop {
        {
            let mut timers = TIMERS.lock();
            let now = linux_monotonic_ns();
            timers.retain(|&pid, timer| {
                if timer.fire(now) {
                    due.push(pid);
                }
                timer.deadline != 0
            });
            if due.is_empty() {
                let ticks = timers.values().map(|t| t.deadline).min().map_or(FAR, |deadline| {
                    let ticks = ns_to_ticks(deadline - now, timer_frequency_hz().max(1) as u128);
                    ticks.clamp(1, FAR as u128) as u32
                });
                // Block before releasing the table, so no wake gets lost.
                scheduler::prepare_to_block_until(timer_current_ticks().wrapping_add(ticks));
            }
        }
        if due.is_empty() {
            scheduler::schedule();
            continue;
        }
        for pid in due.drain(..) {
            let info = SignalInfo { code: 0x80, ..SignalInfo::empty() }; // SI_KERNEL
            if !scheduler::send_signal_to_thread_with_info(pid, SIGALRM, info) {
                TIMERS.lock().remove(&pid);
            }
        }
    }
}

/// Replace the timer of the current process and return the previous values.
fn replace([interval, value]: [u128; 2]) -> [u128; 2] {
    let pid = scheduler::linux_process_id();
    let old = {
        let mut timers = TIMERS.lock();
        let now = linux_monotonic_ns();
        let old = if value == 0 {
            timers.remove(&pid)
        } else {
            timers.insert(pid, Timer { deadline: now + value, interval })
        };
        old.unwrap_or_default().values(now)
    };
    if value != 0 {
        if !STARTED.swap(true, Ordering::AcqRel) {
            if scheduler::spawn(worker, 100, "lxe_itimer") == 0 {
                STARTED.store(false, Ordering::Release);
            }
        } else {
            scheduler::wake_thread(WORKER.load(Ordering::Acquire));
        }
    }
    old
}

pub(super) fn alarm(seconds: u32) -> u64 {
    let [_, left] = replace([0, seconds as u128 * SECOND]);
    // Round to the nearest second, but never report a pending alarm as none.
    let rounded = (left + SECOND / 2) / SECOND;
    if left == 0 { 0 } else { rounded.max(1) as u64 }
}

fn width() -> usize {
    if compat32() { 4 } else { 8 }
}

fn read(ptr: u64) -> Result<[u128; 2], i32> {
    let w = width();
    if compat32() && ptr > (1u64 << 32) - 16 {
        return Err(EFAULT);
    }
    let bytes = handlers::helpers::copy_user_bytes(ptr, 4 * w, 32).ok_or(EFAULT)?;
    let word = |i: usize| {
        let b = &bytes[i * w..(i + 1) * w];
        if w == 4 {
            i32::from_le_bytes(b.try_into().unwrap()) as i64
        } else {
            i64::from_le_bytes(b.try_into().unwrap())
        }
    };
    let mut out = [0; 2];
    for (i, total) in out.iter_mut().enumerate() {
        let (sec, usec) = (word(2 * i), word(2 * i + 1));
        if sec < 0 || !(0..1_000_000).contains(&usec) {
            return Err(EINVAL);
        }
        *total = sec as u128 * SECOND + usec as u128 * 1000;
    }
    Ok(out)
}

fn write(ptr: u64, values: [u128; 2]) -> u64 {
    let w = width();
    let mut out = [0u8; 32];
    for (i, ns) in values.into_iter().enumerate() {
        for (j, value) in [ns / SECOND, ns % SECOND / 1000].into_iter().enumerate() {
            let at = (2 * i + j) * w;
            out[at..at + w].copy_from_slice(&(value as u64).to_le_bytes()[..w]);
        }
    }
    if (compat32() && ptr > (1u64 << 32) - 16)
        || !handlers::helpers::copy_to_user_bytes(ptr, &out[..4 * w], 32)
    {
        return linux_err(EFAULT);
    }
    0
}

/// The timers that count CPU time (1 and 2) are not implemented.
fn check(which: u32) -> Result<(), u64> {
    match which {
        REAL => Ok(()),
        1 | 2 => Err(linux_err(ENOSYS)),
        _ => Err(linux_err(EINVAL)),
    }
}

pub(super) fn get(which: u32, ptr: u64) -> u64 {
    if let Err(error) = check(which) {
        return error;
    }
    let pid = scheduler::linux_process_id();
    let values = {
        let timers = TIMERS.lock();
        timers.get(&pid).copied().unwrap_or_default().values(linux_monotonic_ns())
    };
    write(ptr, values)
}

pub(super) fn set(which: u32, new: u64, old: u64) -> u64 {
    if let Err(error) = check(which) {
        return error;
    }
    // Linux treats a missing new value as zero.
    let values = match if new == 0 { Ok([0; 2]) } else { read(new) } {
        Ok(values) => values,
        Err(error) => return linux_err(error),
    };
    let previous = replace(values);
    if old == 0 { 0 } else { write(old, previous) }
}

pub(super) fn pause() -> u64 {
    while !scheduler::sleep_until_signal(timer_current_ticks().wrapping_add(FAR)) {}
    linux_err(EINTR)
}

#[cfg(feature = "kunit")]
pub(crate) fn timer_periods(ctx: &mut crate::kunit::TestContext) {
    let mut t = Timer { deadline: 100_000, interval: 10_000 };
    ctx.expect_true(!t.fire(99_999), "not due yet");
    ctx.expect_true(t.values(40_000) == [10_000, 60_000], "remaining time");
    ctx.expect_true(t.fire(100_000) && t.deadline == 110_000, "next period");
    ctx.expect_true(t.fire(145_000) && t.deadline == 150_000, "late periods merge without drift");
    ctx.expect_true(t.values(149_999)[1] == 1000, "an armed timer never reads zero");
    let mut once = Timer { deadline: 5, interval: 0 };
    ctx.expect_true(once.fire(9) && once.deadline == 0, "one shot disarms");
    ctx.expect_true(once.values(9) == [0, 0], "disarmed reads zero");
}
