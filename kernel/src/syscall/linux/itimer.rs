//! The timers of a process that send a signal: alarm, setitimer and
//! timer_create. One kernel thread waits for the earliest deadline of all
//! processes. fork does not inherit an entry, because the table is keyed by
//! the process ID. execve keeps the interval timers and drops the others.
use super::*;
use crate::{
    arch::hal::{cpu_count, timer_current_ticks, timer_frequency_hz},
    ipc::signal::{SignalInfo, SIGALRM, SI_TIMER},
    sync::spinlock::Spinlock,
    task::scheduler::{self, TimerSignal},
};
use alloc::collections::BTreeMap;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

const SECOND: u128 = 1_000_000_000;
const FAR: u32 = u32::MAX / 2;
const PER_PROCESS: usize = 1024;
/// The interval timers have negative IDs. timer_create counts from zero.
const REAL: i32 = -1;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Clock {
    Monotonic,
    Wall,
    /// CPU time of the process, with or without the time in the kernel.
    Process { user: bool },
    Thread { tid: u32, user: bool },
}

impl Clock {
    /// The CPU time clocks of the calling process. libc also uses negative
    /// numbers: the inverted ID above three bits for thread and kind.
    fn cpu(clock: i32) -> Option<Clock> {
        let tid = scheduler::current_tid();
        match clock {
            2 => return Some(Clock::Process { user: false }),
            3 => return Some(Clock::Thread { tid, user: false }),
            0.. => return None,
            _ if clock & 3 == 3 => return None, // clock of a file descriptor
            _ => {}
        }
        let user = clock & 3 == 1;
        let pid = scheduler::linux_process_id();
        let id = match !(clock >> 3) as u32 {
            0 if clock & 4 != 0 => tid,
            0 => pid,
            id => scheduler::linux_pid_native(id)?,
        };
        if clock & 4 == 0 {
            (id == pid).then_some(Clock::Process { user })
        } else {
            scheduler::linux_task_ids(pid).contains(&id).then_some(Clock::Thread { tid: id, user })
        }
    }

    /// None if the task has ended.
    fn now(self, pid: u32) -> Option<u128> {
        let ticks = match self {
            Clock::Monotonic => return Some(linux_monotonic_ns()),
            Clock::Wall => return Some(crate::time::wall_clock_unix_ms() as u128 * 1_000_000),
            Clock::Process { user } => scheduler::linux_task_cpu_ticks(pid, false, user)?,
            Clock::Thread { tid, user } => scheduler::linux_task_cpu_ticks(tid, true, user)?,
        };
        Some(ticks as u128 * SECOND / timer_frequency_hz().max(1) as u128)
    }

    /// How long to wait before looking at this clock again.
    fn recheck(self, left: u128) -> u128 {
        const STEP: u128 = 4_000_000; // CPU time is no more exact than this
        match self {
            Clock::Monotonic => left,
            Clock::Wall => left.min(SECOND), // someone may set the clock
            Clock::Process { .. } => (left / cpu_count().max(1) as u128).max(STEP),
            Clock::Thread { .. } => left.max(STEP),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct Timer {
    clock: Clock,
    deadline: u128,
    interval: u128,
    /// Thread that gets the signal. Signal 0 only counts the time.
    target: u32,
    sig: u32,
    value: u64,
    /// Periods without a signal of their own since the last one.
    missed: u32,
    /// The same for the signal before that one.
    before: u32,
    /// Expired while another timer's signal of the same number was queued.
    waiting: bool,
}

impl Timer {
    fn new(clock: Clock, target: u32, sig: u32, value: u64) -> Self {
        Self { clock, deadline: 0, interval: 0, target, sig, value, missed: 0, before: 0, waiting: false }
    }

    /// The number of elapsed periods. Stays armed only with an interval.
    fn fire(&mut self, now: u128) -> u128 {
        if self.deadline == 0 || now < self.deadline {
            return 0;
        }
        if self.interval == 0 {
            self.deadline = 0;
            return 1;
        }
        let periods = 1 + (now - self.deadline) / self.interval;
        self.deadline += periods * self.interval;
        periods
    }

    /// Interval and remaining time. An armed timer never reports zero.
    fn values(self, now: u128) -> [u128; 2] {
        let left = if self.deadline == 0 { 0 } else {
            self.deadline.saturating_sub(now).max(1000)
        };
        [self.interval, left]
    }

    /// Send the signal for the elapsed periods. Returns false if nobody is left
    /// to receive it.
    fn signal(&mut self, id: i32, periods: u128) -> bool {
        let count = |n: u128| n.min(i32::MAX as u128) as u32;
        if self.waiting {
            self.missed = count(self.missed as u128 + periods);
        }
        let first = if self.waiting { self.missed } else { count(periods - 1) };
        let info = if id < 0 {
            SignalInfo { code: 0x80, ..SignalInfo::empty() } // SI_KERNEL
        } else {
            SignalInfo { code: SI_TIMER, pid: id as u32, uid: first, value: self.value, status: 0 }
        };
        let more = if self.waiting { 0 } else { count(periods) };
        match scheduler::offer_timer_signal(self.target, self.sig, info, more) {
            TimerSignal::Gone => return false,
            TimerSignal::Queued => {
                if !self.waiting { self.before = self.missed; }
                self.missed = first;
                self.waiting = false;
            }
            // One queued signal covers all expirations of the same timer.
            TimerSignal::Pending(old) if id < 0 || (old.code == SI_TIMER && old.pid == id as u32) => {
                self.missed = count(self.missed as u128 + more as u128);
                self.waiting = false;
            }
            TimerSignal::Pending(_) => {
                if !self.waiting { self.before = self.missed; }
                self.missed = first;
                self.waiting = true;
            }
        }
        true
    }
}

static TIMERS: Spinlock<BTreeMap<(u32, i32), Timer>> = Spinlock::new(BTreeMap::new());
static STARTED: AtomicBool = AtomicBool::new(false);
static WORKER: AtomicU32 = AtomicU32::new(0);

/// Handle one timer. Returns the time until it needs attention again, or None
/// if its process has ended.
fn advance(pid: u32, id: i32, timer: &mut Timer) -> Option<u128> {
    if timer.deadline == 0 && !timer.waiting {
        return Some(u128::MAX);
    }
    let alive = match timer.clock.now(pid) {
        Some(now) => {
            let periods = timer.fire(now);
            (periods == 0 && !timer.waiting) || timer.sig == 0 || timer.signal(id, periods)
        }
        None => false,
    };
    if !alive {
        // The target can be one thread of a process that still runs.
        timer.deadline = 0;
        timer.waiting = false;
        return if scheduler::thread_exists(pid) { Some(u128::MAX) } else { None };
    }
    if timer.waiting {
        return Some(1_000_000);
    }
    if timer.deadline == 0 {
        return Some(u128::MAX);
    }
    let left = timer.deadline.saturating_sub(timer.clock.now(pid).unwrap_or(0));
    Some(timer.clock.recheck(left))
}

extern "C" fn worker() {
    // The context switch starts kernel threads with interrupts off.
    crate::arch::hal::enable_interrupts();
    // Published before the first look at the table. Whoever adds a timer
    // after that look can wake this thread.
    WORKER.store(scheduler::current_tid(), Ordering::Release);
    loop {
        {
            let mut timers = TIMERS.lock();
            let mut next = u128::MAX;
            timers.retain(|&(pid, id), timer| match advance(pid, id, timer) {
                Some(wait) => {
                    next = next.min(wait);
                    true
                }
                None => false,
            });
            let ticks = if next == u128::MAX { FAR } else {
                ns_to_ticks(next, timer_frequency_hz().max(1) as u128).clamp(1, FAR as u128) as u32
            };
            // Block before releasing the table, so no wake gets lost.
            scheduler::prepare_to_block_until(timer_current_ticks().wrapping_add(ticks));
        }
        scheduler::schedule();
    }
}

fn wake_worker() {
    if !STARTED.swap(true, Ordering::AcqRel) {
        if scheduler::spawn(worker, 100, "lxe_itimer") == 0 {
            STARTED.store(false, Ordering::Release);
        }
    } else {
        scheduler::wake_thread(WORKER.load(Ordering::Acquire));
    }
}

/// Replace an interval timer of the current process and return the previous values.
fn replace(id: i32, [interval, value]: [u128; 2]) -> [u128; 2] {
    let pid = scheduler::linux_process_id();
    let (clock, sig) = interval_timer(id);
    let old = {
        let mut timers = TIMERS.lock();
        let now = clock.now(pid).unwrap_or(0);
        let old = if value == 0 {
            timers.remove(&(pid, id))
        } else {
            let timer = Timer { deadline: now + value, interval, ..Timer::new(clock, pid, sig, 0) };
            timers.insert((pid, id), timer)
        };
        old.map_or([0; 2], |timer| timer.values(now))
    };
    if value != 0 {
        wake_worker();
    }
    old
}

fn interval_timer(id: i32) -> (Clock, u32) {
    match id {
        REAL => (Clock::Monotonic, SIGALRM),
        -2 => (Clock::Process { user: true }, 26),  // ITIMER_VIRTUAL, SIGVTALRM
        _ => (Clock::Process { user: false }, 27), // ITIMER_PROF, SIGPROF
    }
}

pub(super) fn alarm(seconds: u32) -> u64 {
    let [_, left] = replace(REAL, [0, seconds as u128 * SECOND]);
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

/// The table ID of ITIMER_REAL, ITIMER_VIRTUAL or ITIMER_PROF.
fn interval_id(which: u32) -> Option<i32> {
    (which <= 2).then(|| REAL - which as i32)
}

pub(super) fn get(which: u32, ptr: u64) -> u64 {
    let Some(id) = interval_id(which) else { return linux_err(EINVAL) };
    write(ptr, current(id).unwrap_or([0; 2]))
}

pub(super) fn set(which: u32, new: u64, old: u64) -> u64 {
    let Some(id) = interval_id(which) else { return linux_err(EINVAL) };
    // Linux treats a missing new value as zero.
    let values = match if new == 0 { Ok([0; 2]) } else { read(new) } {
        Ok(values) => values,
        Err(error) => return linux_err(error),
    };
    let previous = replace(id, values);
    if old == 0 { 0 } else { write(old, previous) }
}

/// Interval and remaining time of a timer of the current process.
fn current(id: i32) -> Option<[u128; 2]> {
    let pid = scheduler::linux_process_id();
    let timers = TIMERS.lock();
    let timer = timers.get(&(pid, id))?;
    Some(timer.values(timer.clock.now(pid).unwrap_or(0)))
}

pub(super) fn create(clock: i32, event: u64, out: u64) -> u64 {
    let pid = scheduler::linux_process_id();
    let clock = match clock {
        0 => Clock::Wall,
        1 | 7 => Clock::Monotonic, // BOOTTIME: the monotonic clock includes sleep
        8 | 9 => return linux_err(EPERM), // wake alarms require CAP_WAKE_ALARM
        _ => match Clock::cpu(clock) {
            Some(clock) => clock,
            None => return linux_err(EINVAL),
        },
    };
    let mut timer = Timer::new(clock, pid, SIGALRM, 0);
    if event != 0 {
        // struct sigevent: sigval, signal, notification, thread ID
        let word = if compat32() { 4 } else { 8 };
        let Some(bytes) = handlers::helpers::copy_user_bytes(event, 64, 64) else {
            return linux_err(EFAULT);
        };
        let int = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
        timer.value = int(0) as u64 | if word == 8 { (int(4) as u64) << 32 } else { 0 };
        timer.sig = int(word);
        match int(word + 4) {
            0 | 2 => {} // SIGEV_SIGNAL, SIGEV_THREAD (libc handles the thread)
            1 => timer.sig = 0, // SIGEV_NONE
            4 => {
                // SIGEV_THREAD_ID
                let tid = scheduler::linux_pid_native(int(word + 8));
                match tid.filter(|tid| scheduler::linux_task_ids(pid).contains(tid)) {
                    Some(tid) => timer.target = tid,
                    None => return linux_err(EINVAL),
                }
            }
            _ => return linux_err(EINVAL),
        }
        if int(word + 4) != 1 && !(1..=64).contains(&timer.sig) {
            return linux_err(EINVAL);
        }
    }
    if !handlers::helpers::is_user_range_writable(out, 4) {
        return linux_err(EFAULT);
    }
    let id = {
        let mut timers = TIMERS.lock();
        // Unarmed timers of ended processes are not on the worker's path.
        timers.retain(|&(owner, _), _| owner == pid || scheduler::thread_exists(owner));
        let own = timers.range((pid, 0)..=(pid, i32::MAX));
        if own.clone().count() >= PER_PROCESS {
            return linux_err(EAGAIN);
        }
        // The lowest free ID. There are few timers.
        let id = own.zip(0..).find(|((key, _), n)| key.1 != *n).map_or_else(
            || timers.range((pid, 0)..=(pid, i32::MAX)).count() as i32, |(_, n)| n);
        if event == 0 {
            timer.value = id as u64;
        }
        timers.insert((pid, id), timer);
        id
    };
    if !handlers::helpers::copy_to_user_bytes(out, &id.to_le_bytes(), 4) {
        delete(id);
        return linux_err(EFAULT);
    }
    0
}

pub(super) fn settime(id: i32, flags: u32, new: u64, old: u64, short: bool) -> u64 {
    let [interval, value] = match event::timerfd::fields(new, short) {
        Ok(values) => values,
        Err(error) => return linux_err(error),
    };
    if old != 0 && !event::timerfd::output_valid(old, short) {
        return linux_err(EFAULT);
    }
    let pid = scheduler::linux_process_id();
    let previous = {
        let mut timers = TIMERS.lock();
        let Some(timer) = timers.get_mut(&(pid, id)).filter(|_| id >= 0) else {
            return linux_err(EINVAL);
        };
        let now = timer.clock.now(pid).unwrap_or(0);
        let previous = timer.values(now);
        timer.interval = interval;
        timer.missed = 0;
        timer.before = 0;
        timer.waiting = false;
        timer.deadline = match value {
            0 => 0,
            _ if flags & 1 != 0 => value, // TIMER_ABSTIME
            _ => now + value,
        };
        previous
    };
    if value != 0 {
        wake_worker();
    }
    if old == 0 { 0 } else { event::timerfd::store(old, short, previous) }
}

pub(super) fn gettime(id: i32, out: u64, short: bool) -> u64 {
    let Some(values) = current(id).filter(|_| id >= 0) else { return linux_err(EINVAL) };
    if !event::timerfd::output_valid(out, short) {
        return linux_err(EFAULT);
    }
    event::timerfd::store(out, short, values)
}

/// Overruns of the signal that the program received last, not of a queued one.
pub(super) fn getoverrun(id: i32) -> u64 {
    let timers = TIMERS.lock();
    match timers.get(&(scheduler::linux_process_id(), id)).filter(|_| id >= 0) {
        Some(timer) => {
            let queued = timer.waiting
                || scheduler::timer_signal_queued(timer.target, timer.sig, id as u32);
            (if queued { timer.before } else { timer.missed }) as u64
        }
        None => linux_err(EINVAL),
    }
}

pub(super) fn delete(id: i32) -> u64 {
    if id >= 0 && TIMERS.lock().remove(&(scheduler::linux_process_id(), id)).is_some() {
        0
    } else {
        linux_err(EINVAL)
    }
}

/// Current value of a CPU time clock in nanoseconds.
pub(super) fn cpu_time(clock: i32) -> Option<u128> {
    Clock::cpu(clock)?.now(scheduler::linux_process_id())
}

/// execve drops the timers of timer_create.
pub(crate) fn exec() {
    let pid = scheduler::linux_process_id();
    TIMERS.lock().retain(|&(owner, id), _| owner != pid || id < 0);
}

pub(super) fn pause() -> u64 {
    while !scheduler::sleep_until_signal(timer_current_ticks().wrapping_add(FAR)) {}
    linux_err(EINTR)
}

#[cfg(feature = "kunit")]
pub(crate) fn timer_periods(ctx: &mut crate::kunit::TestContext) {
    let armed = |deadline, interval| Timer {
        deadline, interval, ..Timer::new(Clock::Monotonic, 0, 0, 0)
    };
    let mut t = armed(100_000, 10_000);
    ctx.expect_true(t.fire(99_999) == 0, "not due yet");
    ctx.expect_true(t.values(40_000) == [10_000, 60_000], "remaining time");
    ctx.expect_true(t.fire(100_000) == 1 && t.deadline == 110_000, "next period");
    ctx.expect_true(t.fire(145_000) == 4 && t.deadline == 150_000, "late periods merge without drift");
    ctx.expect_true(t.values(149_999)[1] == 1000, "an armed timer never reads zero");
    let mut once = armed(5, 0);
    ctx.expect_true(once.fire(9) == 1 && once.deadline == 0, "one shot disarms");
    ctx.expect_true(once.values(9) == [0, 0] && once.fire(10) == 0, "disarmed reads zero");
    ctx.expect_true(Clock::Wall.recheck(5 * SECOND) == SECOND, "wall clock is checked again");
    ctx.expect_true(Clock::Thread { tid: 1, user: false }.recheck(1) == 4_000_000, "CPU time is not polled each tick");
}
