// SPDX-License-Identifier: MIT
//! Completed waits, grouped by the first IRQ and by the requested idle
//! state. TSC time includes entry and exit overhead, not hardware residency.
use crate::arch::x86::{pit, smp};
use core::fmt;
use core::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};

// IRQ stubs 0..55 include all MSI slots. The last bucket is for returns
// without an observed IRQ (e.g. a store to the monitored cache line).
const NO_IRQ: usize = 56;
const STATES: usize = 8; // HLT, MWAIT C1..C7

#[repr(align(64))]
struct Counts {
    start: AtomicU64,
    state: AtomicUsize,
    cycles: [AtomicU64; STATES],
    wakes: [AtomicU64; NO_IRQ + 1],
}

impl Counts {
    const fn new() -> Self {
        Self {
            start: AtomicU64::new(0),
            state: AtomicUsize::new(0),
            cycles: [const { AtomicU64::new(0) }; STATES],
            wakes: [const { AtomicU64::new(0) }; NO_IRQ + 1],
        }
    }

    fn begin(&self, hint: u32, now: u64) {
        let state = if hint == 0 { 0 } else { 1 + (hint >> 4) as usize };
        self.state.store(state, Relaxed);
        self.start.store(now, Relaxed);
    }

    // Only the local idle thread and its IRQ handlers finish waits. An
    // IRQ can schedule another thread before returning to the idle loop.
    fn finish(&self, source: usize, clock: impl FnOnce() -> u64) {
        if self.start.load(Relaxed) == 0 {
            return;
        }
        let now = clock();
        let start = self.start.swap(0, Relaxed);
        if start != 0 {
            let elapsed = now.saturating_sub(start);
            let state = self.state.load(Relaxed);
            if let Some(time) = self.cycles.get(state) {
                time.fetch_add(elapsed, Relaxed);
            }
            self.wakes[source].fetch_add(1, Relaxed);
        }
    }
}

static CPUS: [Counts; smp::MAX_CPUS] = [const { Counts::new() }; smp::MAX_CPUS];

fn local() -> &'static Counts {
    &CPUS[smp::current_cpu_id() as usize]
}

/// Pair with STI in the idle loop so an intervening IRQ cannot take the sample.
pub(crate) fn begin(hint: u32) {
    crate::arch::hal::disable_interrupts();
    local().begin(hint, pit::rdtsc());
}

pub(crate) fn interrupt(irq: u8) {
    local().finish(irq as usize, pit::rdtsc);
}

pub(crate) fn resumed() {
    local().finish(NO_IRQ, pit::rdtsc);
}

// Read each cumulative counter once. A wait crossing the sample boundary
// can appear on opposite sides in the two distributions.
impl fmt::Display for Counts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let hz = pit::tsc_hz();
        let mut total = 0;
        for (irq, count) in self.wakes.iter().enumerate() {
            let n = count.load(Relaxed);
            total += n;
            if n != 0 {
                if irq == NO_IRQ {
                    write!(f, " noirq={n}")?;
                } else {
                    write!(f, " irq{irq}={n}")?;
                }
            }
        }
        write!(f, " wakes={total}")?;
        if hz == 0 {
            return write!(f, " time=unavailable");
        }
        for (state, time) in self.cycles.iter().enumerate() {
            let cycles = time.load(Relaxed);
            let us = cycles as u128 * 1_000_000 / hz as u128;
            if state == 0 {
                write!(f, " hlt_us={us}")?;
            } else if cycles != 0 {
                write!(f, " mwait_c{state}_us={us}")?;
            }
        }
        Ok(())
    }
}

/// Words per CPU in `numbers`
pub(super) const WORDS: usize = STATES + NO_IRQ + 1;

/// Microseconds in each state, then how often each source ended a wait.
pub(super) fn numbers(cpu: usize) -> impl Iterator<Item = u64> {
    let (counts, hz) = (&CPUS[cpu], pit::tsc_hz().max(1));
    let time = counts.cycles.iter().map(move |c| (c.load(Relaxed) as u128 * 1_000_000 / hz as u128) as u64);
    time.chain(counts.wakes.iter().map(|w| w.load(Relaxed)))
}

/// Called by existing deferred maintenance outside the scheduler lock.
pub(crate) fn report() {
    const MINUTE: u64 = 60 * pit::TICK_HZ as u64;
    static NEXT: AtomicU64 = AtomicU64::new(MINUTE);
    let now = pit::get_ticks64();
    if now < NEXT.load(Relaxed) {
        return;
    }
    NEXT.store(now - now % MINUTE + MINUTE, Relaxed);
    for (cpu, counts) in CPUS.iter().take(smp::cpu_count() as usize).enumerate() {
        crate::serial_println!("idle cpu={cpu}{counts}");
    }
}

#[cfg(feature = "kunit")]
pub(crate) fn test_counts(ctx: &mut crate::kunit::TestContext) {
    let c = Counts::new();
    c.finish(16, || 1);
    c.begin(0, 100);
    c.finish(16, || 120);
    c.finish(22, || 200);
    c.finish(NO_IRQ, || 300);
    ctx.expect_eq(c.wakes[16].load(Relaxed), 1, "only IRQ ending HLT");
    ctx.expect_eq(c.wakes[22].load(Relaxed), 0, "nested IRQ ignored");
    ctx.expect_eq(c.cycles[0].load(Relaxed), 20, "exclude preemption");
    c.begin(0x21, 400);
    c.finish(NO_IRQ, || 450);
    ctx.expect_eq(c.wakes[NO_IRQ].load(Relaxed), 1, "return without IRQ");
    ctx.expect_eq(c.cycles[3].load(Relaxed), 50, "C3 substate");
    c.begin(0x60, 500);
    c.finish(55, || 490);
    ctx.expect_eq(c.cycles[7].load(Relaxed), 0, "backwards counter");
    ctx.expect_eq(c.wakes[55].load(Relaxed), 1, "last MSI");
}

#[cfg(feature = "kunit")]
pub(crate) static SUITE: crate::kunit::TestSuite = crate::kunit::TestSuite {
    name: "x86::power::idle",
    cases: &[crate::kunit::TestCase {
        name: "completed_waits",
        run: test_counts,
    }, crate::kunit::TestCase {
        name: "firmware_events",
        run: crate::arch::x86::acpi_pm::watch::test,
    }],
};
