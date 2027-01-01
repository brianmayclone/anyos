// SPDX-License-Identifier: MIT
//! Turns at the gate of a driver. In Windows another thread, an interrupt or a
//! deferred call comes in between at any instruction below DISPATCH_LEVEL. A driver
//! counts on that: it hands work to a thread and looks at memory until it is done,
//! without a call that would open the gate.
//!
//! So the timer ends the turn of a thread that had the gate for a while when others
//! stand there. It does so only in the code of the driver. In functions of anyOS a
//! list may be half changed, so there a turn ends before they begin (`border`). The thread goes on at the same instruction with all
//! registers once it has the gate again. The kernel does not use the floating point
//! registers, and the scheduler keeps them for each thread.
//!
//! Only drivers of graphics cards take turns. Threads of other drivers look like one
//! and the same to them, so a lock would take the second one for its owner.
use crate::{arch::x86::pit, sync::spinlock::Spinlock, task::scheduler};
use alloc::collections::VecDeque;
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

/// Threads in front of any gate. None means that no turn has to end.
pub(super) static WAITING: AtomicU32 = AtomicU32::new(0);
/// Ticks for one thread while others stand at the gate
const TURN: u32 = 2;
/// Ticks with an open gate after which the first in line counts as ended
const GONE: u32 = 50;

pub(super) struct Turn {
    /// Threads in front of the gate
    waiting: AtomicU32,
    /// Those of them that stand in line, by their numbers
    line: Spinlock<VecDeque<u32>>,
    /// The first of them, for a look with the scheduler locked
    first: AtomicU32,
    /// Tick at which the present thread came in
    since: AtomicU32,
}

impl Turn {
    pub(super) const fn new() -> Self {
        Self { waiting: AtomicU32::new(0), line: Spinlock::new(VecDeque::new()), first: AtomicU32::new(0), since: AtomicU32::new(0) }
    }
    /// Come in with `lock`, which may take a while.
    pub(super) fn wait(&self, lock: impl FnOnce()) {
        self.waiting.fetch_add(1, Ordering::Relaxed);
        WAITING.fetch_add(1, Ordering::Relaxed);
        lock();
        WAITING.fetch_sub(1, Ordering::Relaxed);
        self.waiting.fetch_sub(1, Ordering::Relaxed);
        self.since.store(pit::get_ticks(), Ordering::Relaxed);
    }
    /// Come in with `lock` after those that came before. The mutex only knows one thread
    /// that is next. Of three, the one that just left could take that place again and
    /// again, before the third one looked. So only the first of the line goes to it.
    /// `urgent`: this one handles interrupts. It stands right behind the first one. There is
    /// only one such thread, so at least every second turn is for the others. `free`: nobody
    /// has the gate.
    pub(super) fn wait_in_line(&self, urgent: bool, free: impl Fn() -> bool, lock: impl FnOnce()) {
        let own = scheduler::current_tid();
        self.change(|line| {
            let place = if urgent { line.len().min(1) } else { line.len() };
            line.insert(place, own);
        });
        self.wait(|| {
            self.stand(own, free);
            lock();
        });
        self.leave_line(own);
    }
    /// Until this thread is the first one
    fn stand(&self, own: u32, free: impl Fn() -> bool) {
        let (mut first, mut since) = (own, pit::get_ticks());
        loop {
            // One that was taken out goes on as well, the mutex keeps the order then.
            let now = {
                let line = self.line.lock();
                if line.contains(&own) { line.front().copied().unwrap_or(own) } else { own }
            };
            if now == own {
                return;
            }
            if now != first || !free() {
                (first, since) = (now, pit::get_ticks());
            } else if pit::get_ticks().wrapping_sub(since) > GONE {
                // The gate is open and the first one does not come: it has ended.
                crate::serial_println!("NT driver: thread {} does not come to the gate any more", now);
                self.leave_line(now);
                continue;
            }
            // Whoever leaves the line wakes the next one, the tick is only the safety net.
            scheduler::sleep_for_lock(self.place(), || self.first.load(Ordering::SeqCst) != own);
        }
    }
    fn leave_line(&self, thread: u32) {
        let next = self.change(|line| line.retain(|other| *other != thread));
        if next != 0 {
            scheduler::released(next, self.place());
        }
    }
    /// Answers who is the first now, or zero.
    fn change(&self, what: impl FnOnce(&mut VecDeque<u32>)) -> u32 {
        let mut line = self.line.lock();
        what(&mut line);
        let first = line.front().copied().unwrap_or(0);
        self.first.store(first, Ordering::SeqCst);
        first
    }
    fn place(&self) -> usize {
        &raw const self.line as usize
    }
    /// The present thread had the gate for its time, and others stand there.
    pub(super) fn is_over(&self) -> bool {
        self.waiting.load(Ordering::Relaxed) != 0
            && pit::get_ticks().wrapping_sub(self.since.load(Ordering::Relaxed)) >= TURN
    }
    /// The timer found the thread with the gate in the code of its driver, and its level
    /// allows others. If its turn is over, it continues in `nt_turn_ends`.
    /// The frame of the interrupt lies right below the stack of the driver, so nothing
    /// may be written there yet: `resume` keeps the address until then.
    pub(super) fn end(&self, rip: &mut u64, resume: &AtomicU64) {
        if !self.is_over() || raised() {
            return;
        }
        resume.store(*rip, Ordering::Relaxed);
        *rip = &raw const nt_turn_ends as u64;
    }
}

/// Drivers also set their level in the register of the processor, without a call.
pub(super) fn raised() -> bool {
    let level: u64;
    unsafe { core::arch::asm!("mov {}, cr8", out(reg) level, options(nomem, nostack, preserves_flags)) };
    level != 0
}

extern "C" {
    static nt_turn_ends: u8;
}
core::arch::global_asm!(
    "nt_turn_ends:",
    // Room for the address to return to, without a change of the flags. The driver
    // has nothing below its stack.
    "lea rsp, [rsp - 8]",
    "pushfq",
    "push rax",
    "push rcx",
    "push rdx",
    "push rbx",
    "push rbp",
    "push rsi",
    "push rdi",
    "push r8",
    "push r9",
    "push r10",
    "push r11",
    "push r12",
    "push r13",
    "push r14",
    "push r15",
    "cld",
    "mov rbp, rsp",
    "lea rdi, [rbp + 128]",
    "and rsp, -16",
    "call {between}",
    "mov rsp, rbp",
    "pop r15",
    "pop r14",
    "pop r13",
    "pop r12",
    "pop r11",
    "pop r10",
    "pop r9",
    "pop r8",
    "pop rdi",
    "pop rsi",
    "pop rbp",
    "pop rbx",
    "pop rdx",
    "pop rcx",
    "pop rax",
    "popfq",
    "ret",
    between = sym between,
);

/// `back` is the place of the return address.
unsafe extern "C" fn between(back: *mut u64) {
    back.write(super::context::resumes());
    // Whoever is next has the gate reserved, so this thread comes after it.
    super::context::outside(scheduler::schedule);
    super::context::resumed();
}

/// The turn of a thread is over. It ends at level 0, but not at a level that the
/// driver wrote to the register of the processor itself.
#[cfg(feature = "kunit")]
pub(super) fn test_raised() -> bool {
    let turn = Turn::new();
    turn.waiting.store(1, Ordering::Relaxed);
    turn.since.store(pit::get_ticks().wrapping_sub(TURN), Ordering::Relaxed);
    let ends = |level: u64| {
        let (mut rip, resume) = (0x1000, AtomicU64::new(0));
        // No other thread gets this processor meanwhile.
        let guard = crate::sync::spinlock::Spinlock::new(());
        let guard = guard.lock();
        unsafe { core::arch::asm!("mov cr8, {}", in(reg) level, options(nostack, preserves_flags)) };
        turn.end(&mut rip, &resume);
        unsafe { core::arch::asm!("mov cr8, {}", in(reg) 0u64, options(nostack, preserves_flags)) };
        drop(guard);
        (rip != 0x1000, resume.load(Ordering::Relaxed))
    };
    ends(0) == (true, 0x1000) && ends(1) == (false, 0) && ends(2) == (false, 0)
}

/// Some threads use the gate all the time, one of them handles interrupts. How many others
/// came in at most while one of them stood in front of it?
#[cfg(feature = "kunit")]
pub(crate) fn test_line(ctx: &mut crate::kunit::TestContext) {
    use super::context::Domain;
    const THREADS: u32 = 6;
    const ROUNDS: u32 = 30;
    static PLACE: crate::sync::spinlock::Spinlock<Option<&'static Domain>> = crate::sync::spinlock::Spinlock::new(None);
    static CAME: AtomicU32 = AtomicU32::new(0);
    // Of the one for interrupts, and of the others
    static MOST: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];
    static ENDED: AtomicU32 = AtomicU32::new(0);
    extern "C" fn uses_the_gate() {
        let domain = PLACE.lock().unwrap();
        let own = scheduler::current_tid();
        let usual = usize::from(domain.line.thread.compare_exchange(0, own, Ordering::SeqCst, Ordering::SeqCst).is_err());
        for _ in 0..ROUNDS {
            let before = CAME.load(Ordering::SeqCst);
            domain.enter();
            MOST[usual].fetch_max(CAME.fetch_add(1, Ordering::SeqCst) - before, Ordering::SeqCst);
            // Leaves between two ticks. One that only looks at each tick finds the gate taken.
            let since = pit::get_ticks();
            while pit::get_ticks().wrapping_sub(since) < TURN {
                core::hint::spin_loop();
            }
            let since = pit::elapsed_100ns();
            while pit::elapsed_100ns().wrapping_sub(since) < 5_000 {
                core::hint::spin_loop();
            }
            domain.exit();
            scheduler::schedule();
        }
        ENDED.fetch_add(1, Ordering::SeqCst);
        scheduler::exit_current(0);
    }
    let domain: &'static Domain = alloc::boxed::Box::leak(alloc::boxed::Box::new(Domain::new()));
    domain.apart.store(true, Ordering::Relaxed);
    *PLACE.lock() = Some(domain);
    // One that ended while it stood there. No thread has this number.
    domain.turn.change(|line| line.push_back(u32::MAX - 1));
    for counter in [&CAME, &MOST[0], &MOST[1], &ENDED] {
        counter.store(0, Ordering::SeqCst);
    }
    let begun = (0..THREADS).filter(|_| scheduler::spawn_worker(uses_the_gate, 50, "nt_line_test") != 0).count() as u32;
    let limit = pit::get_ticks();
    while ENDED.load(Ordering::SeqCst) < begun && pit::get_ticks().wrapping_sub(limit) < 20_000 {
        super::context::pause(5);
    }
    let [urgent, usual] = [0, 1].map(|i| MOST[i].load(Ordering::SeqCst));
    crate::serial_println!("NT driver test: at most {} others came in before one that waited, {} before interrupts", usual, urgent);
    ctx.expect_true(begun == THREADS && ENDED.load(Ordering::SeqCst) == begun, "all of them come to an end");
    // The one in the gate, the first in line, and one that comes while this one is about to
    // stand there
    ctx.expect_true(urgent <= 3, "interrupts come soon");
    // All others, and the one for interrupts once for each of them
    ctx.expect_true(usual <= 2 * THREADS, "each has its turn");
}
