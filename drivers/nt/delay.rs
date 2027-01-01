// SPDX-License-Identifier: MIT
//! How long something of a graphics driver waited for its turn: an
//! interrupt until its routine, a deferred call, a work item, and a thread in front
//! of the gate. In Windows most of this starts at once on another processor.
use super::context::Domain;
use crate::{arch::x86::pit, sync::spinlock::Spinlock, task::scheduler};
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

#[derive(Clone, Copy)]
pub(super) enum What {
    Interrupt,
    Deferred,
    Work,
    Gate,
}
const NAMES: [&str; 4] = ["an interrupt", "a deferred call", "a work item", "a thread at the gate"];
/// Longest so far, in microseconds
static MOST: [AtomicU32; 4] = [const { AtomicU32::new(0) }; 4];
static TOLD: [AtomicU32; 4] = [const { AtomicU32::new(0) }; 4];
/// Every wait of this length has a line, and shorter ones if they are the longest yet.
const LONG_US: u32 = 5000;
const LINES: u32 = 150;
/// How many there were, and how many of them waited that long
static COUNT: [AtomicU32; 4] = [const { AtomicU32::new(0) }; 4];
static OFTEN: [AtomicU32; 4] = [const { AtomicU32::new(0) }; 4];
/// Microseconds of all of them together
static SUM: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
/// The timer found code of the driver at a level that only the register of the processor
/// knows: how often, and where first
static RAISED: AtomicU32 = AtomicU32::new(0);
static RAISED_AT: AtomicU64 = AtomicU64::new(0);

pub(super) fn raised(rip: u64, level: u8) {
    if level < 2 && RAISED.fetch_add(1, Ordering::Relaxed) == 0 {
        RAISED_AT.store(rip, Ordering::Relaxed);
    }
}
/// One line about all since the last one, also without `trace`, whose lines take time
/// themselves
pub(super) fn tell(when: &str) {
    let mut text = alloc::string::String::new();
    for i in 0..NAMES.len() {
        let [count, often, most] = [&COUNT, &OFTEN, &MOST].map(|all| all[i].swap(0, Ordering::Relaxed));
        let sum = SUM[i].swap(0, Ordering::Relaxed);
        text.push_str(&alloc::format!(" {}: {}, {} us together, longest {} us, {} over {} us;", NAMES[i], count, sum, most, often, LONG_US));
    }
    let (raised, at) = (RAISED.swap(0, Ordering::Relaxed), RAISED_AT.swap(0, Ordering::Relaxed));
    crate::serial_println!("NT waits {}:{} level raised without a call {} times, first at {:#x}", when, text, raised, at);
    let Longest { turn, wait, times } = core::mem::replace(&mut *LONGEST.lock(), Longest::new());
    crate::serial_println!(
        "NT waits {}: longest turn {} us by thread {}, {} ms of it computing, processor {} to {}; longest wait {} us by thread {}, {} turns of others, processor {}",
        when, turn.0, turn.1, turn.2, turn.3, turn.4, wait.0, wait.1, wait.2, wait.3
    );
    crate::serial_println!("NT waits {}: longest (us, processor, over at ms) of interrupts {:?}, at the gate {:?}, by a clock that says {} ms now", when, times[0], times[1], now() / 10_000);
    crate::arch::x86::stolen::tell(when);
}

/// Every two seconds in a trace: count, microseconds together and the longest since the last
/// `tell`. They go on counting, so two lines show what happened between them.
pub(super) fn so_far() {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let now = now();
    if !super::trace::on() || now < NEXT.load(Ordering::Relaxed) {
        return;
    }
    NEXT.store(now + 20_000_000, Ordering::Relaxed);
    let all: [(u32, u64, u32); 4] = core::array::from_fn(|i| {
        (COUNT[i].load(Ordering::Relaxed), SUM[i].load(Ordering::Relaxed), MOST[i].load(Ordering::Relaxed))
    });
    crate::serial_println!("NT waits so far (interrupt, deferred, work, gate): {:?}", all);
}

/// Milliseconds that the timer found each thread computing in the kernel, by the end of its
/// number. Two threads rarely share a place, and this only explains long waits.
static COMPUTED: [AtomicU32; 1024] = [const { AtomicU32::new(0) }; 1024];
fn computed(thread: u32) -> &'static AtomicU32 {
    &COMPUTED[thread as usize % COMPUTED.len()]
}
/// From the timer, for the thread it interrupted
pub(super) fn tick() {
    computed(scheduler::current_tid()).fetch_add(1, Ordering::Relaxed);
}
/// Microseconds that each thread stood at a gate, kept like `COMPUTED`
#[cfg(feature = "display-real-card-test")]
static STOOD: [AtomicU64; 1024] = [const { AtomicU64::new(0) }; 1024];
/// Those of the present thread so far
#[cfg(feature = "display-real-card-test")]
pub(crate) fn stood() -> u64 {
    STOOD[scheduler::current_tid() as usize % STOOD.len()].load(Ordering::Relaxed)
}
fn processor() -> u32 {
    crate::arch::x86::smp::current_cpu_id().into()
}

/// The longest time that one thread kept the gate, and the longest wait in front of it
struct Longest {
    /// Microseconds, thread, those it computed, processor at its start and at its end
    turn: (u32, u32, u32, u32, u32),
    /// Microseconds, thread, turns of others meanwhile, processor
    wait: (u32, u32, u32, u32),
    /// The three longest from `LONG_US` on, of interrupts and at the gate: microseconds,
    /// processor, and the milliseconds since the system started at which it was over
    times: [[(u32, u32, u64); 3]; 2],
}
impl Longest {
    const fn new() -> Self {
        Self { turn: (0, 0, 0, 0, 0), wait: (0, 0, 0, 0), times: [[(0, 0, 0); 3]; 2] }
    }
    fn long(&mut self, which: usize, us: u32) {
        let all = &mut self.times[which];
        if let Some(place) = all.iter().position(|one| us > one.0) {
            all[place..].rotate_right(1);
            all[place] = (us, processor(), now() / 10_000);
        }
    }
}
static LONGEST: Spinlock<Longest> = Spinlock::new(Longest::new());

/// The present turn at a gate. Only the thread that has the gate changes it.
pub(super) struct Stay {
    since: AtomicU64,
    computed: AtomicU32,
    processor: AtomicU32,
    /// How many there were
    turns: AtomicU32,
}
impl Stay {
    pub(super) const fn new() -> Self {
        Self { since: AtomicU64::new(0), computed: AtomicU32::new(0), processor: AtomicU32::new(0), turns: AtomicU32::new(0) }
    }
    pub(super) fn turns(&self) -> u32 {
        self.turns.load(Ordering::Relaxed)
    }
    /// This thread has the gate now. It stood there since `since`, when there had been
    /// `before` turns.
    pub(super) fn begins(&self, since: u64, before: u32) {
        let (own, now) = (scheduler::current_tid(), now());
        let others = self.turns.fetch_add(1, Ordering::Relaxed).wrapping_sub(before);
        self.since.store(now, Ordering::Relaxed);
        self.computed.store(computed(own).load(Ordering::Relaxed), Ordering::Relaxed);
        self.processor.store(processor(), Ordering::Relaxed);
        let us = (now.saturating_sub(since) / 10) as u32;
        if us >= LONG_US {
            let mut all = LONGEST.lock();
            all.long(1, us);
            if us > all.wait.0 {
                all.wait = (us, own, others, processor());
            }
        }
    }
    /// It leaves the gate.
    pub(super) fn ends(&self) {
        let us = (now().saturating_sub(self.since.load(Ordering::Relaxed)) / 10) as u32;
        if us >= LONG_US {
            let own = scheduler::current_tid();
            let ms = computed(own).load(Ordering::Relaxed).wrapping_sub(self.computed.load(Ordering::Relaxed));
            let mut all = LONGEST.lock();
            if us > all.turn.0 {
                all.turn = (us, own, ms, self.processor.load(Ordering::Relaxed), processor());
            }
        }
    }
}

pub(super) fn now() -> u64 {
    pit::elapsed_100ns()
}

/// `what` has its turn now and was ready at `since`.
pub(super) fn over(what: What, since: u64, domain: &Domain) {
    if since == 0 || !domain.apart.load(Ordering::Relaxed) {
        return;
    }
    let us = (now().saturating_sub(since) / 10) as u32;
    let i = what as usize;
    COUNT[i].fetch_add(1, Ordering::Relaxed);
    OFTEN[i].fetch_add(u32::from(us >= LONG_US), Ordering::Relaxed);
    SUM[i].fetch_add(us.into(), Ordering::Relaxed);
    #[cfg(feature = "display-real-card-test")]
    if matches!(what, What::Gate) {
        STOOD[scheduler::current_tid() as usize % STOOD.len()].fetch_add(us.into(), Ordering::Relaxed);
    }
    if matches!(what, What::Interrupt) && us >= LONG_US {
        LONGEST.lock().long(0, us);
    }
    let longest = MOST[i].fetch_max(us, Ordering::Relaxed) < us && us >= 1000;
    if !super::trace::on() {
        return;
    }
    if (longest || us >= LONG_US) && TOLD[i].fetch_add(1, Ordering::Relaxed) < LINES {
        let [thread, rip, ticks] = domain.holder.0.each_ref().map(|v| v.load(Ordering::Relaxed));
        crate::serial_println!(
            "NT delay: {} waited {} us{}, last seen in the driver: thread {} at {:#x}, {} ticks there so far",
            NAMES[i], us, if longest { ", the longest yet" } else { "" }, thread, rip, ticks
        );
    }
}

/// Where the timer last found a thread in the code of the driver: thread, address, and
/// how often it found one there
pub(super) struct Holder([AtomicU64; 3]);
impl Holder {
    pub(super) const fn new() -> Self {
        Self([const { AtomicU64::new(0) }; 3])
    }
    /// The address, or zero
    pub(super) fn last(&self) -> u64 {
        self.0[1].load(Ordering::Relaxed)
    }
    pub(super) fn seen(&self, rip: u64) {
        self.0[0].store(scheduler::current_tid().into(), Ordering::Relaxed);
        self.0[1].store(rip, Ordering::Relaxed);
        self.0[2].fetch_add(1, Ordering::Relaxed);
    }
}
