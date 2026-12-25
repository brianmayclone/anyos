// SPDX-License-Identifier: MIT
//! The timer of each CPU: a steady tick, and between two ticks the end of
//! short waits.
//!
//! The local APIC has one timer. It is set to whatever comes first, the next
//! tick or the end of a wait. The next tick is always the last planned one
//! plus one period, so late interrupts do not add up. Without a steady time
//! stamp counter the timer repeats by itself as before, and waits end at a tick.
use super::{apic, cpuid, pit, smp, virt};
use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicU64, AtomicU8, Ordering};

const REPEATING: u8 = 0;
/// A new count for every interrupt
const COUNTED: u8 = 1;
/// The interrupt comes at a value of the time stamp counter.
const DEADLINE: u8 = 2;
static MODE: AtomicU8 = AtomicU8::new(REPEATING);
/// Time stamp counts per tick and per microsecond
static TICK: AtomicU64 = AtomicU64::new(0);
static MICROSECOND: AtomicU64 = AtomicU64::new(0);

const TSC_DEADLINE: u32 = 0x6E0;
/// Waits of one CPU that can end between ticks. Others end at the next tick.
const WAITS: usize = 16;
/// Two waits end at least this many microseconds apart, unless together. No
/// program can keep a CPU busy with interrupts. Linux delays by the same time.
const APART: u64 = 50;
/// Longer waits end at a tick. They would occupy a place for too long.
const LONGEST_NS: u128 = 20_000_000;
/// The scheduler was locked: try again after this many microseconds.
const RETRY: u64 = 10;

#[derive(Clone, Copy)]
struct Wait {
    due: u64,
    /// The end that the thread asked for. It tells an old entry from a new one.
    until: u64,
    tid: u32,
}

struct Timer {
    next_tick: u64,
    period: u64,
    last_wake: u64,
    count: usize,
    waits: [Wait; WAITS],
}

/// Only used by its own CPU, with interrupts disabled.
struct Local(UnsafeCell<Timer>);
unsafe impl Sync for Local {}
static TIMERS: [Local; smp::MAX_CPUS] = [const {
    Local(UnsafeCell::new(Timer {
        next_tick: 0, period: 0, last_wake: 0, count: 0,
        waits: [Wait { due: 0, until: 0, tid: 0 }; WAITS],
    }))
}; smp::MAX_CPUS];

/// # Safety
/// Interrupts are disabled, and no other reference is in use.
unsafe fn local() -> Option<&'static mut Timer> {
    TIMERS.get(smp::current_cpu_id() as usize).map(|t| &mut *t.0.get())
}

/// Called once by the first CPU, after its timer and the clock were measured.
pub(super) fn choose() {
    let hz = pit::tsc_hz();
    let features = cpuid::cpuid(1, 0).2;
    let steady = cpuid::cpuid(0x8000_0000, 0).0 >= 0x8000_0007
        && cpuid::cpuid(0x8000_0007, 0).3 & 1 << 8 != 0;
    // Virtual machines keep the counter steady, but seldom say so.
    let guest = features & 1 << 31 != 0;
    let mode = if hz == 0 || !(steady || guest) {
        REPEATING
    } else if features & 1 << 24 != 0 && (guest || !faulty_deadline()) {
        DEADLINE
    } else {
        COUNTED
    };
    TICK.store(hz / u64::from(pit::TICK_HZ), Ordering::Relaxed);
    MICROSECOND.store(hz / 1_000_000, Ordering::Relaxed);
    MODE.store(mode, Ordering::Release);
    crate::serial_println!("Timer: {}", match mode {
        DEADLINE => "time stamp deadline",
        COUNTED => "single counts",
        _ => "repeating, short waits end at a tick",
    });
}

/// Some Intel processors need a newer microcode before the deadline can be
/// trusted. Each entry has the model, its first and last stepping and the
/// oldest microcode that works.
const DEADLINE_FIXED: [(u32, u32, u32, u32); 17] = [
    (0x3C, 0, 15, 0x22),
    (0x3D, 0, 15, 0x25),
    (0x3F, 2, 2, 0x3A),
    (0x3F, 4, 4, 0x0F),
    (0x45, 0, 15, 0x20),
    (0x46, 0, 15, 0x17),
    (0x47, 0, 15, 0x17),
    (0x4E, 0, 15, 0xB2),
    (0x4F, 0, 15, 0x0B00_0020),
    (0x55, 3, 3, 0x0100_0136),
    (0x55, 4, 4, 0x0200_0014),
    (0x56, 2, 2, 0x11),
    (0x56, 3, 3, 0x0700_000E),
    (0x56, 4, 4, 0x0F00_000C),
    (0x56, 5, 5, 0x0E00_0003),
    (0x5E, 0, 15, 0xB2),
    (0x8E, 0, 15, 0x52),
];

/// Only asked without a hypervisor.
fn faulty_deadline() -> bool {
    let vendor = cpuid::cpuid(0, 0);
    if (vendor.1, vendor.3, vendor.2) != (0x756E_6547, 0x4965_6E69, 0x6C65_746E) {
        return false;
    }
    const REVISION: u32 = 0x8B;
    // CPUID puts the revision of the microcode into the cleared register.
    unsafe { virt::wrmsr(REVISION, 0) };
    let signature = cpuid::cpuid(1, 0).0;
    let revision = (unsafe { virt::rdmsr(REVISION) } >> 32) as u32;
    needs_newer_microcode(signature, revision)
}

fn needs_newer_microcode(signature: u32, revision: u32) -> bool {
    let model = signature >> 4 & 15 | signature >> 12 & 0xF0;
    let stepping = signature & 15;
    // Model 0x9E has the same limit as 0x8E.
    let model = if model == 0x9E { 0x8E } else { model };
    signature >> 8 & 15 == 6 && DEADLINE_FIXED.iter().any(|&(m, first, last, fixed)| {
        m == model && (first..=last).contains(&stepping) && revision < fixed
    })
}

/// Start the ticks of this CPU, one interrupt for every `every` of them. Also
/// after a sleep, when the timer has lost its count.
pub(super) fn start(every: u32) {
    let mode = MODE.load(Ordering::Acquire);
    if mode == REPEATING {
        return apic::start_repeating(every);
    }
    let saved = crate::arch::hal::save_and_disable_interrupts();
    if let Some(timer) = unsafe { local() } {
        apic::single_timer(mode == DEADLINE);
        timer.period = TICK.load(Ordering::Relaxed) * u64::from(every.max(1));
        let now = pit::rdtsc();
        if now < timer.last_wake {
            timer.forget();
        }
        timer.next_tick = now + timer.period;
        timer.arm(mode);
    }
    crate::arch::hal::restore_interrupt_state(saved);
}

/// Go on after the CPU had no power. Interrupts are disabled.
pub(super) fn resume() {
    let mode = MODE.load(Ordering::Acquire);
    if mode == REPEATING {
        return;
    }
    if let Some(timer) = unsafe { local() } {
        apic::single_timer(mode == DEADLINE);
        timer.forget();
        timer.next_tick = pit::rdtsc() + timer.period;
        timer.arm(mode);
    }
}

pub(super) enum Due {
    Tick,
    /// A thread woke up that this CPU should run now, not at the next tick.
    Thread,
    Nothing,
}

/// The timer interrupt
pub(super) fn interrupt() -> Due {
    let mode = MODE.load(Ordering::Acquire);
    if mode == REPEATING {
        return Due::Tick;
    }
    let mut ended = [Wait { due: 0, until: 0, tid: 0 }; WAITS];
    let mut count = 0;
    let tick;
    {
        let Some(timer) = (unsafe { local() }) else { return Due::Tick };
        let now = pit::rdtsc();
        tick = now >= timer.next_tick;
        if tick {
            timer.next_tick = following(timer.next_tick, now, timer.period);
        }
        let mut i = 0;
        while i < timer.count {
            if timer.waits[i].due <= now {
                ended[count] = timer.waits[i];
                count += 1;
                timer.count -= 1;
                timer.waits[i] = timer.waits[timer.count];
            } else {
                i += 1;
            }
        }
        if count != 0 {
            timer.last_wake = now;
        }
        timer.arm(mode);
    }
    let mut here = false;
    for wait in &ended[..count] {
        if let Some(run) = crate::task::scheduler::end_short_wait(wait.tid, wait.until) {
            here |= run;
        } else if let Some(timer) = unsafe { local() } {
            let due = pit::rdtsc() + RETRY * MICROSECOND.load(Ordering::Relaxed);
            timer.add(Wait { due, ..*wait }, mode);
        }
    }
    if tick { Due::Tick } else if here { Due::Thread } else { Due::Nothing }
}

/// When a wait of `ns` from now is over, if it can end between two ticks.
pub(crate) fn end_of(ns: u128) -> Option<u64> {
    if ns == 0 || ns > LONGEST_NS || MODE.load(Ordering::Acquire) == REPEATING {
        return None;
    }
    Some(pit::rdtsc() + (ns * pit::tsc_hz() as u128).div_ceil(1_000_000_000) as u64)
}

/// Wake a thread of this CPU at `until`, in addition to its wait for a tick.
/// Interrupts are disabled.
pub(crate) fn wait(tid: u32, until: u64) {
    let mode = MODE.load(Ordering::Acquire);
    if mode == REPEATING {
        return;
    }
    if let Some(timer) = unsafe { local() } {
        let apart = APART * MICROSECOND.load(Ordering::Relaxed);
        let due = timer.together(until.max(timer.last_wake + apart), apart);
        timer.add(Wait { due, until, tid }, mode);
    }
}

/// The next planned tick after `now`, in step with the last one. Ticks that
/// the CPU could not take are left out. The clock does not count them.
fn following(planned: u64, now: u64, period: u64) -> u64 {
    if now < planned || period == 0 {
        return planned.max(now + 1);
    }
    planned + ((now - planned) / period + 1) * period
}

impl Timer {
    /// The counter may have started again. Old times could then lie far ahead
    /// and block new waits. Their threads wake up at a tick.
    fn forget(&mut self) {
        self.count = 0;
        self.last_wake = 0;
    }

    /// One interrupt serves waits that end within `apart`.
    fn together(&self, due: u64, apart: u64) -> u64 {
        self.waits[..self.count].iter().map(|w| w.due)
            .chain([self.next_tick])
            .filter(|&other| other >= due && other - due < apart)
            .min().unwrap_or(due)
    }

    fn add(&mut self, wait: Wait, mode: u8) {
        if self.count < WAITS {
            self.waits[self.count] = wait;
            self.count += 1;
            self.arm(mode);
        }
    }

    fn arm(&self, mode: u8) {
        let next = self.waits[..self.count].iter().map(|w| w.due).fold(self.next_tick, u64::min);
        if mode == DEADLINE {
            // A time in the past interrupts at once.
            unsafe { virt::wrmsr(TSC_DEADLINE, next) };
        } else {
            let left = next.saturating_sub(pit::rdtsc());
            apic::count_down(left, TICK.load(Ordering::Relaxed));
        }
    }
}

#[cfg(feature = "kunit")]
pub(crate) fn test_plan(ctx: &mut crate::kunit::TestContext) {
    ctx.expect_true(following(1000, 1000, 100) == 1100, "on time");
    ctx.expect_true(following(1000, 1030, 100) == 1100, "late, in step");
    ctx.expect_true(following(1000, 1350, 100) == 1400, "missed ticks, in step");
    ctx.expect_true(following(1000, 990, 100) == 1000, "too early");
    let mut timer = Timer {
        next_tick: 1000, period: 100, last_wake: 0, count: 0,
        waits: [Wait { due: 0, until: 0, tid: 0 }; WAITS],
    };
    ctx.expect_true(timer.together(970, 50) == 1000, "together with the tick");
    ctx.expect_true(timer.together(900, 50) == 900, "on its own");
    timer.waits[0].due = 930;
    timer.count = 1;
    ctx.expect_true(timer.together(900, 50) == 930, "together with another wait");
    ctx.expect_true(timer.together(940, 50) == 940, "never earlier");
    timer.last_wake = 1 << 40;
    timer.forget();
    ctx.expect_true(timer.count == 0 && timer.last_wake == 0, "nothing left after a sleep");
    ctx.expect_true(needs_newer_microcode(0x306F2, 0x39), "Haswell server, old microcode");
    ctx.expect_true(!needs_newer_microcode(0x306F2, 0x3A), "Haswell server, fixed");
    ctx.expect_true(needs_newer_microcode(0x906E9, 0x51), "Kaby Lake, old microcode");
    ctx.expect_true(!needs_newer_microcode(0x50657, 0), "Cascade Lake has no fault");
    ctx.expect_true(!needs_newer_microcode(0xA20F10, 0), "another family");
}
