// SPDX-License-Identifier: MIT
//! Who sends the event interrupts of the firmware, and how often. Counting
//! needs no access to the hardware. `sysinfo --power` shows the numbers, and
//! one line in the log names a source that does not stop.
use super::acpi_ec::Answer;
use crate::arch::x86::pit;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU32, AtomicU64, AtomicU8, AtomicUsize, Ordering::Relaxed};

/// General events 0 to 255, then the power button and the sleep button.
const BUTTONS: usize = 256;
const SOURCES: usize = BUTTONS + 2;
/// How a source is served. The numbers are part of `sysinfo(27)`.
const METHOD_LEVEL: u8 = 1;
const METHOD_EDGE: u8 = 2;
const CONTROLLER: u8 = 3;
const OTHER: u8 = 4;
const BUTTON: u8 = 5;

/// More events per second than this are a storm.
const STORM: u32 = 1000;
const WINDOW_MS: u64 = 1000;
const LINE_EVERY_MS: u64 = 60_000;

pub(super) struct Watch {
    interrupts: AtomicU32,
    unclaimed: AtomicU32,
    rounds: AtomicU32,
    counts: [AtomicU32; SOURCES],
    kinds: [AtomicU8; SOURCES],
    queries: AtomicU32,
    empty: AtomicU32,
    silent: AtomicU32,
    /// Time in milliseconds and number of the last answers
    recent: [AtomicU64; 8],
    next: AtomicUsize,
    /// The power worker alone uses these.
    before: [AtomicU32; SOURCES],
    looked: AtomicU64,
    told: AtomicU64,
}

pub(super) static WATCH: Watch = Watch::new();

impl Watch {
    const fn new() -> Self {
        Self {
            interrupts: AtomicU32::new(0),
            unclaimed: AtomicU32::new(0),
            rounds: AtomicU32::new(0),
            counts: [const { AtomicU32::new(0) }; SOURCES],
            kinds: [const { AtomicU8::new(0) }; SOURCES],
            queries: AtomicU32::new(0),
            empty: AtomicU32::new(0),
            silent: AtomicU32::new(0),
            recent: [const { AtomicU64::new(0) }; 8],
            next: AtomicUsize::new(0),
            before: [const { AtomicU32::new(0) }; SOURCES],
            looked: AtomicU64::new(0),
            told: AtomicU64::new(0),
        }
    }

    pub(super) fn interrupt(&self, claimed: bool) {
        self.interrupts.fetch_add(1, Relaxed);
        if !claimed {
            self.unclaimed.fetch_add(1, Relaxed);
        }
    }

    fn source(&self, number: usize, kind: u8) {
        if let Some(count) = self.counts.get(number) {
            count.fetch_add(1, Relaxed);
            self.kinds[number].store(kind, Relaxed);
        }
    }

    pub(super) fn answer(&self, answer: Answer, now: u64) {
        let number = match answer {
            Answer::Nothing => return,
            Answer::Empty => {
                self.empty.fetch_add(1, Relaxed);
                0
            }
            Answer::Silent => {
                self.silent.fetch_add(1, Relaxed);
                self.queries.fetch_add(1, Relaxed);
                return;
            }
            Answer::Event(number) => number,
        };
        self.queries.fetch_add(1, Relaxed);
        let place = self.next.fetch_add(1, Relaxed) % self.recent.len();
        self.recent[place].store(now << 8 | u64::from(number), Relaxed);
    }

    /// One round of the power worker. Returns the busiest source with its
    /// events per second if it does not stop, at most once per minute.
    fn round(&self, now: u64) -> Option<(usize, u32)> {
        self.rounds.fetch_add(1, Relaxed);
        let passed = now.wrapping_sub(self.looked.load(Relaxed));
        if passed < WINDOW_MS {
            return None;
        }
        self.looked.store(now, Relaxed);
        let mut most = (0, 0);
        for (number, (count, before)) in self.counts.iter().zip(&self.before).enumerate() {
            let count = count.load(Relaxed);
            let new = count.wrapping_sub(before.swap(count, Relaxed));
            if new > most.1 {
                most = (number, new);
            }
        }
        let rate = (u64::from(most.1) * 1000 / passed) as u32;
        let told = self.told.load(Relaxed);
        if rate < STORM || told != 0 && now.wrapping_sub(told) < LINE_EVERY_MS {
            return None;
        }
        self.told.store(now, Relaxed);
        Some((most.0, rate))
    }

    /// The first words of `sysinfo(27)`, then the sources that sent something.
    fn numbers(&self, worker: u32) -> ([u64; 15], Vec<[u64; 2]>) {
        let mut head = [0; 15];
        let counts = [&self.interrupts, &self.unclaimed, &self.rounds, &self.queries, &self.empty, &self.silent];
        for (word, count) in head.iter_mut().zip(counts) {
            *word = u64::from(count.load(Relaxed));
        }
        head[6] = u64::from(worker);
        let next = self.next.load(Relaxed);
        for (age, word) in head[7..].iter_mut().enumerate() {
            *word = self.recent[next.wrapping_sub(age + 1) % self.recent.len()].load(Relaxed);
        }
        let sources = self.counts.iter().zip(&self.kinds).enumerate()
            .map(|(number, (count, kind))| (number, count.load(Relaxed), kind.load(Relaxed)))
            .filter(|(_, count, _)| *count != 0)
            .map(|(number, count, kind)| [number as u64 | u64::from(kind) << 16, u64::from(count)])
            .collect();
        (head, sources)
    }
}

/// Called by uACPI in the interrupt for every general event that it takes.
/// `handler` is its `gpe_handler_type`, `edge` 0 for a level event.
#[no_mangle]
extern "C" fn anyos_event_source(number: u16, handler: u8, edge: u8) {
    let kind = match (handler, edge) {
        (1, 0) => METHOD_LEVEL,
        (1, _) => METHOD_EDGE,
        // Only the embedded controller has a routine of its own.
        (2, _) => CONTROLLER,
        _ => OTHER,
    };
    if usize::from(number) < BUTTONS {
        WATCH.source(number.into(), kind);
    }
}

/// `sleep`: 0 for the power button, 1 for the sleep button
#[no_mangle]
extern "C" fn anyos_event_button(sleep: u32) {
    WATCH.source(BUTTONS + sleep as usize, BUTTON);
}

pub(super) fn round() {
    if let Some((number, rate)) = WATCH.round(pit::real_ms_since_boot()) {
        crate::serial_println!(
            "[ACPI] event {:#04x} ({}) does not stop: {} times per second, {} empty answers of the controller so far",
            number, name(WATCH.kinds[number].load(Relaxed)), rate, WATCH.empty.load(Relaxed)
        );
    }
}

fn name(kind: u8) -> &'static str {
    match kind {
        METHOD_LEVEL => "method, level",
        METHOD_EDGE => "method, edge",
        CONTROLLER => "embedded controller",
        BUTTON => "button",
        _ => "other",
    }
}

pub(crate) fn numbers() -> ([u64; 15], Vec<[u64; 2]>) {
    WATCH.numbers(super::events::worker())
}

#[cfg(feature = "kunit")]
pub(crate) fn test(ctx: &mut crate::kunit::TestContext) {
    static W: Watch = Watch::new();
    for i in 0..5000u32 {
        W.interrupt(i % 10 != 0);
        W.source(0x6e, CONTROLLER);
        if i % 100 == 0 {
            W.source(0x69, METHOD_LEVEL);
        }
    }
    W.source(SOURCES, OTHER);
    ctx.expect_eq(W.round(500), None, "too early to tell");
    ctx.expect_eq(W.round(2000), Some((0x6e, 2500)), "a storm names its source");
    for _ in 0..5000 {
        W.source(0x6e, CONTROLLER);
    }
    ctx.expect_eq(W.round(3000), None, "one line per minute");
    for _ in 0..900 {
        W.source(0x69, METHOD_LEVEL);
    }
    ctx.expect_eq(W.round(63_000), None, "many events in a long time are no storm");
    for _ in 0..3000 {
        W.source(0x69, METHOD_LEVEL);
    }
    ctx.expect_eq(W.round(64_000), Some((0x69, 3000)), "another source after a minute");

    for answer in [Answer::Nothing, Answer::Empty, Answer::Silent, Answer::Event(0x26)] {
        W.answer(answer, 70_000);
    }
    let (head, sources) = W.numbers(7);
    ctx.expect_eq(head[..7].to_vec(), alloc::vec![5000, 500, 5, 3, 1, 1, 7], "totals");
    ctx.expect_eq(head[7..10].to_vec(), alloc::vec![70_000 << 8 | 0x26, 70_000 << 8, 0], "newest answer first");
    ctx.expect_eq(sources, alloc::vec![[0x69 | 1 << 16, 3950], [0x6e | 3 << 16, 10_000]], "only sources with events");
}
