// SPDX-License-Identifier: MIT
//! Threads that execute driver code. All threads of one device share a gate
//! and only one of them is inside the driver at a time. A thread leaves the
//! gate while it waits, as Windows would run others then. Spin locks of the
//! driver are therefore never contended and only move the interrupt level. One that
//! stays inside for long is interrupted for the others, see `turns`.
pub(super) mod critical;

use super::{
    delay::{self, Holder, What},
    interrupt::Line,
    seh, unwind,
};
use crate::{
    arch::x86::{idt::InterruptFrame, pit},
    sync::{mutex::Mutex, spinlock::Spinlock},
    task::scheduler,
};
use alloc::{boxed::Box, collections::VecDeque, vec::Vec};
use core::cell::UnsafeCell;
use core::sync::atomic::{compiler_fence, AtomicBool, AtomicU32, AtomicU64, AtomicU8, AtomicUsize, Ordering};

/// One device with its own copy of the driver
pub(super) struct Domain {
    gate: Mutex<()>,
    dead: AtomicBool,
    /// Its threads have objects of their own. Only for drivers of graphics cards so
    /// far, the others see one for all of them.
    pub(super) apart: AtomicBool,
    pub(super) etw: super::etw::Providers,
    /// Bus, device and function of its graphics card
    pub(super) card: Spinlock<Option<(u8, u8, u8)>>,
    /// Wakes the thread that runs interrupts and deferred calls.
    pub(super) line: Line,
    /// With the time at which each was queued
    calls: Spinlock<VecDeque<(usize, u64, u64, u64)>>,
    pub(super) holder: Holder,
    stay: delay::Stay,
    /// Which routine for interrupts runs now, counted, or zero, and how many there were
    routine: AtomicU32,
    routines: AtomicU32,
    pub(super) turn: super::turns::Turn,
    /// How many of them ran, for the trace
    ran: AtomicU32,
    pub(super) bugchecks: Spinlock<super::system::bugcheck::Table>,
    pub(super) deferred: Spinlock<Vec<super::objects::deferred::Retired>>,
    pub(super) events: Spinlock<super::executive::events::Table>,
    pub(super) processes: Spinlock<super::executive::process::Handles>,
    pub(super) threads: Spinlock<super::executive::handles::Threads>,
    pub(super) stack: Spinlock<super::wddm::stack::Table>,
    pub(super) sections: Spinlock<super::system::sections::Table>,
    pub(super) files: Spinlock<super::system::files::Table>,
    pub(super) registrations: Spinlock<super::system::notifications::Table>,
    pub(super) notifications: Spinlock<super::system::Notifications>,
    pub(super) interfaces: Spinlock<Vec<super::system::Interface>>,
    pub(super) smbios: AtomicUsize,
    pub(super) timers: super::system::Timers,
    pub(super) work: super::workers::Queue,
    /// Threads that were asked for and are not among `THREADS` yet
    coming: AtomicU32,
    /// No thread starts any more.
    closed: AtomicBool,
    pub(super) mark: super::images::Mark,
}

pub(super) struct Context {
    caller: super::executive::process::Caller,
    irql: AtomicU8,
    critical: AtomicU32,
    /// Microseconds of short waits since this thread last left the gate
    stalled: AtomicU32,
    domain: Option<&'static Domain>,
    /// What the kernel moves for the driver right now: two addresses and a length
    moving: [AtomicU64; 3],
    /// The registers of the driver at that call, if they are known
    entry: AtomicU64,
    /// This thread has the memory of a program now, see `wddm/visit.rs`.
    visits: AtomicBool,
    /// An exception of the processor on its way to the handler of the driver
    trap: UnsafeCell<seh::Trap>,
    /// Where it goes on in the driver after the others had their turn
    resume: AtomicU64,
    /// From `join`, so the next thread of the domain may have it
    joined: bool,
}
// SAFETY: only the thread of a context touches `trap`, the rest is atomic.
unsafe impl Sync for Context {}
static THREADS: Spinlock<Vec<(u32, &'static Context)>> = Spinlock::new(Vec::new());
/// Those whose thread has ended. A driver may start a hundred threads in a second. They stay
/// with their domain and are never freed, as `watch` may still look at one.
static SPARE: Spinlock<Vec<&'static Context>> = Spinlock::new(Vec::new());

/// Those that ever had a thread. They stay for good.
static DOMAINS: Spinlock<Vec<&'static Domain>> = Spinlock::new(Vec::new());

/// The one whose driver code this thread runs, without its context: that thread
/// holds the gate.
fn entered() -> Option<&'static Domain> {
    let tid = scheduler::current_tid();
    DOMAINS.lock().iter().copied().find(|d| d.gate.is_owned_by_thread(tid))
}

/// Move or compare memory for the driver. A wrong address of it stops the driver, not
/// the system, so `run` takes no lock and asks for no memory.
pub(super) fn moving<T>(a: *const u8, b: *const u8, bytes: usize, run: impl FnOnce() -> T) -> T {
    let context = current();
    let set = |bytes: usize| {
        compiler_fence(Ordering::SeqCst);
        if let Some(c) = context {
            let all = [a as u64, b as u64, bytes as u64];
            c.moving.iter().zip(all).for_each(|(to, value)| to.store(value, Ordering::Relaxed));
        }
        compiler_fence(Ordering::SeqCst);
    };
    set(bytes);
    let result = run();
    set(0);
    result
}

/// The same for a function with an entry of its own: the driver can handle a wrong
/// address itself.
pub(super) fn moving_for<T>(
    trap: *mut seh::Trap, a: *const u8, b: *const u8, bytes: usize, run: impl FnOnce() -> T,
) -> T {
    let context = current();
    let set = |to: u64| {
        if let Some(c) = context {
            c.entry.store(to, Ordering::Relaxed);
        }
    };
    set(trap as u64);
    let result = moving(a, b, bytes, run);
    set(0);
    result
}

/// Later routines of this thread run with this context.
pub(super) fn replace(context: &'static Context) {
    let tid = scheduler::current_tid();
    let mut threads = THREADS.lock();
    threads.retain(|(t, _)| *t != tid);
    threads.push((tid, context));
}
pub(super) fn leave() {
    super::memory::be(0);
    let tid = scheduler::current_tid();
    let mut former = None;
    THREADS.lock().retain(|(t, c)| {
        let own = *t == tid;
        if own {
            former = Some(*c);
        }
        !own
    });
    // Nothing of this thread touches it from here on.
    if let Some(context) = former.filter(|c| c.joined) {
        SPARE.lock().push(context);
    }
}
pub(super) fn caller() -> Option<&'static super::executive::process::Caller> {
    current().map(|c| &c.caller)
}

fn current() -> Option<&'static Context> {
    let tid = scheduler::current_tid();
    THREADS.lock().iter().find(|(t, _)| *t == tid).map(|(_, c)| *c)
}

/// The threads of any other driver: the one that serves it, its own and those for work
/// items. All the same and not below programs, as those that only compute leave threads
/// below them next to nothing of the processor.
pub(super) const DRIVERS: u8 = crate::task::abi::NORMAL_USER_PRIORITY;
/// The threads of a driver of a graphics card. Programs wait for them, and one that only
/// computes would keep threads below it from their processor. In a loop they get as much
/// as a program.
pub(super) const CARDS: u8 = crate::task::abi::NORMAL_USER_PRIORITY;
/// The one for its interrupts, like those of USB and the network
pub(super) const INTERRUPTS: u8 = 110;
/// Those that end a driver which hangs, so above all of its threads. They sleep mostly.
pub(super) const WATCHERS: u8 = 112;

impl Context {
    pub(super) const fn new() -> Self {
        Self {
            caller: super::executive::process::Caller::new(),
            irql: AtomicU8::new(0),
            critical: AtomicU32::new(0),
            stalled: AtomicU32::new(0),
            domain: None,
            moving: [const { AtomicU64::new(0) }; 3],
            entry: AtomicU64::new(0),
            visits: AtomicBool::new(false),
            trap: UnsafeCell::new(seh::Trap::new(unwind::Registers::EMPTY, 0)),
            resume: AtomicU64::new(0),
            joined: false,
        }
    }
    /// One of a thread that has ended, as if it were new, or a new one
    fn for_thread(domain: &'static Domain) -> &'static Context {
        let spare = {
            let mut all = SPARE.lock();
            let place = all.iter().position(|c| c.domain.is_some_and(|d| core::ptr::eq(d, domain)));
            place.map(|i| all.swap_remove(i))
        };
        let Some(c) = spare else {
            return Box::leak(Box::new(Self { domain: Some(domain), joined: true, ..Self::new() }));
        };
        // The former thread may have ended in the middle of anything.
        c.caller.forget();
        c.irql.store(0, Ordering::Relaxed);
        c.critical.store(0, Ordering::Relaxed);
        c.stalled.store(0, Ordering::Relaxed);
        c.moving.iter().for_each(|m| m.store(0, Ordering::Relaxed));
        c.entry.store(0, Ordering::Relaxed);
        c.visits.store(false, Ordering::Relaxed);
        c.resume.store(0, Ordering::Relaxed);
        // SAFETY: only its thread touches `trap`, and that is this one now.
        unsafe { *c.trap.get() = seh::Trap::new(unwind::Registers::EMPTY, 0) };
        c
    }
    /// Join a domain and enter its gate.
    pub(super) fn join(domain: &'static Domain) -> &'static Context {
        let context = Self::for_thread(domain);
        replace(context);
        let mut all = DOMAINS.lock();
        if !all.iter().any(|d| core::ptr::eq(*d, domain)) {
            all.push(domain);
        }
        drop(all);
        if domain.apart.load(Ordering::Relaxed) {
            super::memory::be_somebody();
        }
        domain.enter();
        context
    }
    /// Run a routine at the interrupt level its documentation promises.
    pub(super) fn at<T>(&self, level: u8, f: impl FnOnce() -> T) -> T {
        let old = self.irql.swap(level, Ordering::Relaxed);
        let result = f();
        self.irql.store(old, Ordering::Relaxed);
        result
    }
    /// The present exception comes from an address in `moving`.
    fn moves(&self, vector: u64, address: u64) -> bool {
        let [a, b, bytes] = self.moving.each_ref().map(|v| v.load(Ordering::Relaxed));
        if bytes == 0 {
            return false;
        }
        // No page fault tells the address if it is none at all.
        let real = |at: u64| !(0x8000_0000_0000..0xffff_8000_0000_0000).contains(&at);
        match vector {
            14 => address.wrapping_sub(a) < bytes || address.wrapping_sub(b) < bytes,
            12 | 13 => [a, b].iter().any(|at| !real(*at) || !real(at.wrapping_add(bytes - 1))),
            _ => false,
        }
    }
    pub(super) fn raise(&self, level: u8) -> u8 {
        self.irql.fetch_max(level, Ordering::Relaxed)
    }
    pub(super) fn lower(&self, level: u8) {
        self.irql.store(level, Ordering::Relaxed);
    }
}

impl Domain {
    pub(super) fn new() -> Self {
        Self {
            gate: Mutex::new(()),
            dead: AtomicBool::new(false),
            apart: AtomicBool::new(false),
            etw: super::etw::Providers::new(),
            card: Spinlock::new(None),
            line: Line::default(),
            calls: Spinlock::new(VecDeque::new()),
            holder: Holder::new(),
            stay: delay::Stay::new(),
            routine: AtomicU32::new(0),
            routines: AtomicU32::new(0),
            turn: super::turns::Turn::new(),
            ran: AtomicU32::new(0),
            bugchecks: Spinlock::new(Default::default()),
            deferred: Spinlock::new(Vec::new()),
            events: Spinlock::new(Default::default()),
            processes: Spinlock::new(super::executive::process::Handles::new()),
            threads: Spinlock::new(Default::default()),
            stack: Spinlock::new(Default::default()),
            sections: Spinlock::new(Default::default()),
            files: Spinlock::new(Default::default()),
            registrations: Spinlock::new(Default::default()),
            notifications: Spinlock::new(Default::default()),
            interfaces: Spinlock::new(Vec::new()),
            smbios: AtomicUsize::new(0),
            timers: Spinlock::new(Vec::new()),
            work: super::workers::Queue::new(),
            coming: AtomicU32::new(0),
            closed: AtomicBool::new(false),
            mark: super::images::Mark::new(),
        }
    }
    pub(super) fn enter(&self) {
        let (since, before) = (delay::now(), self.stay.turns());
        let lock = || core::mem::forget(self.gate.lock());
        // Only drivers that take turns, see there
        if self.apart.load(Ordering::Relaxed) {
            let urgent = self.line.thread.load(Ordering::Relaxed) == scheduler::current_tid();
            self.turn.wait_in_line(urgent, || !self.gate.is_locked(), lock);
        } else {
            self.turn.wait(lock);
        }
        if self.apart.load(Ordering::Relaxed) {
            self.stay.begins(since, before);
        }
        delay::over(What::Gate, since, self);
    }
    pub(super) fn exit(&self) {
        if self.gate.is_owned_by_thread(scheduler::current_tid()) {
            if self.apart.load(Ordering::Relaxed) {
                self.stay.ends();
            }
            unsafe { self.gate.unlock() };
        }
    }
    /// For a new thread of this driver. `usual`: if it does not drive a graphics card
    pub(super) fn priority(&self, usual: u8) -> u8 {
        if self.apart.load(Ordering::Relaxed) { CARDS } else { usual }
    }
    /// Runs one routine for interrupts, a deferred call or that of a timer, where the watch
    /// of the card sees it. Only the thread for interrupts does this.
    pub(super) fn routine<T>(&self, run: impl FnOnce() -> T) -> T {
        self.routine.store(self.routines.fetch_add(1, Ordering::Relaxed).wrapping_add(1).max(1), Ordering::Relaxed);
        let result = run();
        self.routine.store(0, Ordering::Relaxed);
        result
    }
    /// The one that runs now, or zero. They are short: the same one after seconds never ends,
    /// and while it runs no other thread of the driver does.
    pub(super) fn routine_now(&self) -> u32 {
        self.routine.load(Ordering::Relaxed)
    }
    pub(super) fn dead(&self) -> bool {
        self.dead.load(Ordering::Acquire)
    }
    pub(super) fn stop(&self) {
        self.dead.store(true, Ordering::Release);
        self.etw.end();
        super::system::end_notifications(self);
        super::system::bugcheck::end(self);
        self.processes.lock().stop();
        super::system::sections::end(self);
        super::system::files::end(self);
        let stack = core::mem::take(&mut *self.stack.lock());
        drop(stack);
        let interfaces = core::mem::take(&mut *self.interfaces.lock());
        drop(interfaces);
        self.line.wake();
    }
    /// The next queued KDPC with its two arguments
    pub(super) fn call(&self) -> Option<(usize, u64, u64)> {
        let next = self.calls.lock().pop_front();
        if next.is_some() {
            self.ran.fetch_add(1, Ordering::Relaxed);
        }
        let (dpc, a, b, since) = next?;
        delay::over(What::Deferred, since, self);
        Some((dpc, a, b))
    }
    /// Before a thread is started that will run code of the driver. Without one, or once
    /// it has joined, `came` has to follow. False: the driver has ended.
    pub(super) fn comes(&self) -> bool {
        let _threads = THREADS.lock();
        let open = !self.closed.load(Ordering::Relaxed);
        self.coming.fetch_add(u32::from(open), Ordering::AcqRel);
        open
    }
    pub(super) fn came(&self) {
        self.coming.fetch_sub(1, Ordering::AcqRel);
    }
    pub(super) fn forget_calls(&self) -> usize {
        core::mem::take(&mut *self.calls.lock()).len()
    }
    pub(super) fn forget_timers(&self) -> usize {
        core::mem::take(&mut *self.timers.lock()).len()
    }
    /// How many are queued now. One may queue itself again while it runs, and has to
    /// leave the gate to the threads in between: it may wait for one of them.
    pub(super) fn queued(&self) -> usize {
        self.calls.lock().len()
    }
}

pub(super) fn irql() -> u8 {
    current().map_or(0, |c| c.irql.load(Ordering::Relaxed))
}
pub(super) fn raise(level: u8) -> u8 {
    current().map_or(0, |c| c.raise(level))
}
pub(super) fn lower(level: u8) {
    if let Some(c) = current() {
        c.lower(level);
    }
}
/// Account a short wait. True once they add up to a millisecond on a thread
/// that may leave the gate.
pub(super) fn stalled(us: u32) -> bool {
    let Some(c) = current() else { return false };
    if c.irql.load(Ordering::Relaxed) >= 2 {
        return false;
    }
    let sum = c.stalled.load(Ordering::Relaxed).saturating_add(us);
    c.stalled.store(if sum >= 1000 { 0 } else { sum }, Ordering::Relaxed);
    sum >= 1000
}
pub(super) fn domain() -> Option<&'static Domain> {
    current()?.domain
}
/// Queue a KDPC once.
pub(super) unsafe fn defer(dpc: usize, a: u64, b: u64) -> bool {
    let Some(domain) = domain() else { return false };
    let first = super::dpc::at_head(dpc as *const u8);
    let mut calls = domain.calls.lock();
    if !super::dpc::enqueue(&mut calls, (dpc, a, b, delay::now()), first) {
        return false;
    }
    drop(calls);
    domain.line.wake();
    true
}

/// Take a KDPC out of the queue. False if it was not in it.
pub(super) fn withdraw(dpc: usize) -> bool {
    let Some(domain) = domain() else { return false };
    let mut calls = domain.calls.lock();
    let before = calls.len();
    calls.retain(|(d, ..)| *d != dpc);
    calls.len() != before
}
/// Take a KDPC out of the queue before its memory goes away.
pub(super) fn forget(dpc: usize, then: impl FnOnce()) {
    if let Some(domain) = domain() {
        domain.calls.lock().retain(|(d, ..)| *d != dpc);
    }
    then();
}

impl Domain {
    /// Deferred calls that ran so far
    pub(super) fn ran(&self) -> u32 {
        self.ran.load(Ordering::Relaxed)
    }
}

/// No deferred call is queued.
pub(super) fn idle() -> bool {
    domain().is_none_or(|d| d.calls.lock().is_empty())
}

/// Reports on threads of a domain that stand still, while tracing.
pub(super) extern "C" fn watch() {
    let (mut stuck, mut others) = (false, 0);
    loop {
        pause(4000);
        let threads: Vec<_> = THREADS.lock().iter().map(|(t, c)| (*t, *c)).collect();
        for (tid, c) in threads {
            let Some(domain) = c.domain else { continue };
            let Some((state, rip, rsp)) = scheduler::stalled_at(tid) else { continue };
            crate::serial_println!(
                "NT driver: watch {} {:?} level {} gate {} at {:#x}",
                tid, state, c.irql.load(Ordering::Relaxed),
                domain.gate.is_owned_by_thread(tid), rip
            );
            if domain.line.thread.load(Ordering::Relaxed) == tid {
                crate::serial_println!("NT driver:   {} deferred calls so far", domain.ran.load(Ordering::Relaxed));
            }
            // A driver waits for itself when one thread keeps the others out.
            let held = c.irql.load(Ordering::Relaxed) >= 2;
            stuck |= held;
            if domain.gate.is_owned_by_thread(tid) || (stuck && others < 60) {
                others += 1;
                show_calls(rsp);
            }
        }
        crate::serial_println!("NT driver: most calls{}", super::calls::busiest());
    }
}

/// Runs a routine that others have to wait for, and names it if it takes long.
pub(super) fn timed<T>(what: &str, routine: u64, run: impl FnOnce() -> T) -> T {
    static TOLD: AtomicU32 = AtomicU32::new(0);
    let start = pit::elapsed_100ns();
    let result = run();
    let ms = (pit::elapsed_100ns() - start) / 10_000;
    if ms >= 20 && super::trace::on() && TOLD.fetch_add(1, Ordering::Relaxed) < 300 {
        crate::serial_println!("NT driver: {} {:#x} took {} ms", what, routine, ms);
    }
    result
}

/// Every five seconds: which threads wait, and where. Service threads of a
/// driver appear as well.
fn show_wait() {
    static SEEN: Spinlock<(u64, Vec<u32>)> = Spinlock::new((0, Vec::new()));
    let now = pit::elapsed_100ns() / 10_000;
    if now % 5000 > 1000 {
        return;
    }
    let tid = scheduler::current_tid();
    {
        let mut seen = SEEN.lock();
        if seen.0 != now / 5000 {
            *seen = (now / 5000, Vec::new());
        }
        if seen.1.contains(&tid) {
            return;
        }
        seen.1.push(tid);
    }
    crate::serial_println!("NT driver: thread {} waits at level {}", tid, irql());
    show_calls(&raw const now as u64);
}

/// Wait outside the gate. Above DISPATCH_LEVEL - 1 a driver may hold a spin
/// lock, so the others have to stay out.
pub(super) fn outside<T>(f: impl FnOnce() -> T) -> T {
    if super::trace::on() {
        show_wait();
    }
    let domain = domain().filter(|_| irql() < 2);
    if let Some(d) = domain {
        d.exit();
    }
    let result = f();
    if let Some(d) = domain {
        d.enter();
        // With that feature one whose turn was over goes back into its loop.
        let stays = cfg!(feature = "display-held-test") && resumes() != 0;
        if d.dead() && !stays {
            // Another thread of this device failed meanwhile.
            finish();
        }
    }
    result
}
/// A place in functions of anyOS where nothing is half done: the others come in now if
/// the turn of this thread is over. The timer does that only in code of the driver.
pub(super) fn share() {
    if irql() < 2 && domain().is_some_and(|d| d.apart.load(Ordering::Relaxed) && d.turn.is_over()) && !super::turns::raised() {
        outside(scheduler::schedule);
    }
}
/// Wait until `ready` holds or the time is over. It is checked in the gate.
pub(super) fn wait(limit_ms: Option<u64>, mut ready: impl FnMut() -> bool) -> bool {
    let start = pit::elapsed_100ns();
    loop {
        if ready() {
            return true;
        }
        let late = (pit::elapsed_100ns() - start) / 10_000;
        if limit_ms.is_some_and(|limit| late >= limit) {
            return false;
        }
        outside(|| pause(1));
    }
}
pub(super) fn pause(ticks: u32) {
    scheduler::sleep_until(pit::get_ticks().wrapping_add(ticks));
}

/// A thread that sleeps until somebody has something for it. The pause of a tick stays as
/// a safety net. Who sleeps, and whether somebody called since it lay down.
pub(super) struct Sleeper(Spinlock<u32>, AtomicBool);
impl Sleeper {
    pub(super) const fn new() -> Self {
        Self(Spinlock::new(0), AtomicBool::new(false))
    }
    /// Sleeps for a tick at most, unless `ready` holds already.
    pub(super) fn sleep(&self, ready: impl FnOnce() -> bool) {
        self.1.store(false, Ordering::SeqCst);
        *self.0.lock() = scheduler::current_tid();
        // A call between this look and the sleep finds nobody to wake, so it leaves a note,
        // which is read under the lock that waking needs.
        if !ready() && scheduler::block_unless(pit::get_ticks().wrapping_add(1), |_| self.1.load(Ordering::SeqCst)) {
            scheduler::schedule();
        }
        *self.0.lock() = 0;
    }
    /// Wakes it only out of `sleep`: the lock keeps it in there, so it never leaves another
    /// wait too early. Others have the scheduler for some millionths of a second, and the
    /// thread itself while it lies down, so this tries for about that long. Then the end of
    /// the tick has to do, because a later wake could find the thread in a pause of its
    /// driver. Also from a routine for interrupts.
    pub(super) fn wake(&self) {
        const TRIES: u32 = 500;
        self.1.store(true, Ordering::SeqCst);
        let sleeping = self.0.lock();
        if *sleeping == 0 {
            return;
        }
        for _ in 0..TRIES {
            if scheduler::try_wake_thread(*sleeping) {
                return;
            }
            core::hint::spin_loop();
        }
        MISSED.fetch_add(1, Ordering::Relaxed);
    }
}
/// How often a sleeper was not woken, because others had the scheduler for too long
pub(super) static MISSED: AtomicU32 = AtomicU32::new(0);

/// For a driver, outside the gate. One that is stopped meanwhile does not sleep to the end,
/// so that its card soon gets another driver.
pub(super) fn sleep(ms: u32) {
    const STEP: u32 = 200;
    let since = pit::get_ticks();
    loop {
        let passed = pit::get_ticks().wrapping_sub(since);
        if passed >= ms || domain().is_some_and(Domain::dead) {
            return;
        }
        pause((ms - passed).min(STEP));
    }
}

/// Look every 10 ms until `done` or the time is over. By the clock: beside threads that
/// compute, each pause ends a little late, and four thousand of them by seconds.
pub(super) fn within(ms: u32, mut done: impl FnMut() -> bool) -> bool {
    let since = pit::get_ticks();
    loop {
        if done() {
            return true;
        }
        if pit::get_ticks().wrapping_sub(since) >= ms {
            return false;
        }
        pause(10);
    }
}

/// One step of a thread that watches a driver: how long it took. If the whole computer stood
/// still, the driver could not work either, so one step never counts for more than two.
pub(super) fn step(ms: u32) -> u32 {
    let since = pit::get_ticks();
    pause(ms);
    counted(pit::get_ticks().wrapping_sub(since), ms)
}
pub(super) fn counted(passed: u32, ms: u32) -> u32 {
    passed.min(2 * ms)
}

/// End this driver thread without returning to the driver.
pub(super) fn finish() -> ! {
    super::wddm::visit::over();
    // The number of this thread goes to another one later.
    super::kernel::forget_thread();
    super::calls::forget_thread();
    if let Some(domain) = domain() {
        domain.exit();
    }
    leave();
    scheduler::exit_current(1);
    loop {
        pause(60_000);
    }
}

/// The driver's state is unknown from here on. No thread returns to it, and
/// requests to the device fail.
pub(super) fn abandon(why: &str) -> ! {
    crate::serial_println!("NT driver: {}, device stopped", why);
    let domain = domain().or_else(entered);
    if let Some(domain) = domain {
        domain.mark.breaks();
        domain.stop();
        super::ndis::quarantine(domain);
        super::wdf::quarantine(domain);
    }
    super::storport::quarantine();
    super::release(domain);
    // `finish` finds the domain through the context, which may be missing.
    if let Some(domain) = domain {
        domain.exit();
    }
    finish()
}

/// Threads of a stopped driver are to end even if they never wait.
static ENDING: AtomicBool = AtomicBool::new(false);
extern "C" fn ended() -> ! {
    finish()
}
/// A thread of a stopped driver ends here instead of using the device again.
pub(super) fn end_if_dead() {
    if domain().is_some_and(Domain::dead) {
        finish();
    }
}
/// A stopped driver of this graphics card that still has threads, however it ended
pub(super) fn remains(card: (u8, u8, u8)) -> Option<&'static Domain> {
    let all: Vec<_> = THREADS.lock().iter().filter_map(|(_, c)| c.domain).filter(|d| d.dead()).collect();
    all.into_iter().find(|d| *d.card.lock() == Some(card))
}
/// Threads that run code of this driver or are about to, without the calling one
fn others(all: &[(u32, &'static Context)], domain: &Domain) -> u32 {
    let own = scheduler::current_tid();
    let of = |c: &Context| c.domain.is_some_and(|d| core::ptr::eq(d, domain));
    all.iter().filter(|(t, c)| *t != own && of(c)).count() as u32 + domain.coming.load(Ordering::Acquire)
}
pub(super) fn threads(domain: &Domain) -> u32 {
    others(&THREADS.lock(), domain)
}
/// If there is none, there will never be one again.
pub(super) fn close(domain: &Domain) -> bool {
    let all = THREADS.lock();
    let none = others(&all, domain) == 0;
    if none {
        domain.closed.store(true, Ordering::Relaxed);
    }
    none
}
/// End the threads of a stopped domain. False if some are still there, which
/// then end as soon as they run driver code again.
pub(super) fn end(domain: &'static Domain) -> bool {
    domain.stop();
    within(5000, || {
        // Each time: another driver that ends now may just have taken it back.
        ENDING.store(true, Ordering::Release);
        let (own, any) = {
            let all = THREADS.lock();
            let dead = || all.iter().filter_map(|(_, c)| c.domain).filter(|d| d.dead());
            (dead().any(|d| core::ptr::eq(d, domain)), dead().next().is_some())
        };
        if !own {
            // Threads of another driver may still have to end.
            ENDING.store(any, Ordering::Release);
        }
        !own
    })
}
/// The address at which the timer interrupted this thread for the others
pub(super) fn resumes() -> u64 {
    current().map_or(0, |c| c.resume.load(Ordering::Relaxed))
}

/// It goes on there now.
pub(super) fn resumed() {
    if let Some(c) = current() {
        c.resume.store(0, Ordering::Relaxed);
    }
}

/// Called by the timer with the place it interrupted in the kernel. A thread
/// in a loop of a stopped driver does not go back there. It can hold no lock
/// of the kernel, because it was in code of the driver. So nobody may call a
/// driver while holding a lock or a mutex of the kernel, but for the gate of
/// its domain.
///
/// A thread that only had the driver for too long comes back later.
pub(crate) fn leave_loop(rip: &mut u64, rsp: &mut u64) {
    delay::tick();
    if !super::memory::in_image(*rip) {
        return;
    }
    let Some((c, d)) = current().and_then(|c| c.domain.map(|d| (c, d))) else { return };
    d.holder.seen(*rip);
    if d.apart.load(Ordering::Relaxed) && super::turns::raised() {
        delay::raised(*rip, c.irql.load(Ordering::Relaxed));
    }
    if !d.dead() {
        let below = c.irql.load(Ordering::Relaxed) < 2;
        if below && d.apart.load(Ordering::Relaxed) && d.gate.is_owned_by_thread(scheduler::current_tid()) {
            d.turn.end(rip, &c.resume);
        }
        return;
    }
    if ENDING.load(Ordering::Relaxed) && !cfg!(feature = "display-held-test") {
        d.mark.breaks();
        crate::serial_println!("NT driver: thread left a loop at {:#x}", *rip);
        *rip = ended as *const () as u64;
        *rsp = ((*rsp - 256) & !15) - 8;
    }
}

/// The driver has no handler for its exception.
pub(super) fn unhandled(code: u32, rip: u64, rsp: u64) -> ! {
    crate::serial_println!("NT driver: nobody handles the exception {:#x} at {:#x}", code, rip);
    if OFFERED.load(Ordering::Relaxed) > TOLD {
        show_calls(rsp);
    }
    crashed()
}
/// A program can cause as many exceptions as it likes. So many are told in full.
const TOLD: u32 = 20;
static OFFERED: AtomicU32 = AtomicU32::new(0);
/// An exception that the driver may handle itself. The thread goes on at the search for
/// the handler.
fn offer(frame: &mut InterruptFrame, address: u64, helper: bool) -> bool {
    let Some(c) = current() else { return false };
    let (moved, trap) = (c.moving[2].load(Ordering::Relaxed), c.entry.load(Ordering::Relaxed));
    if frame.rflags & 0x200 == 0 || c.domain.is_none_or(Domain::dead) || helper && trap == 0 {
        return false;
    }
    let level = c.irql.load(Ordering::Relaxed);
    let Some((code, count, info)) = seh::meaning(frame.int_no, frame.err_code, address, level) else { return false };
    // The stack itself may be what is broken.
    const NEEDS: u64 = 16384;
    if [frame.rsp, frame.rsp.wrapping_sub(NEEDS)].iter().any(|at| super::memory::look(*at & !7).is_none()) {
        return false;
    }
    let trap = if helper {
        debug_assert!(moved != 0);
        c.moving[2].store(0, Ordering::Relaxed);
        c.entry.store(0, Ordering::Relaxed);
        let trap = trap as *mut seh::Trap;
        unsafe { ((*trap).code, (*trap).count, (*trap).info) = (code, count, info) };
        trap
    } else {
        let f = &*frame;
        let general = [
            f.rax, f.rcx, f.rdx, f.rbx, f.rsp, f.rbp, f.rsi, f.rdi, f.r8, f.r9, f.r10, f.r11, f.r12, f.r13, f.r14,
            f.r15,
        ];
        let at = unwind::Registers { general, rip: f.rip, flags: f.rflags, wide: [[0; 2]; 16] };
        // Only this thread uses it. Its stack is still in use below `f.rsp`.
        unsafe { c.trap.get().write(seh::Trap { at, code, count, info }) };
        c.trap.get()
    };
    frame.rsp = seh::begin(frame.rsp);
    frame.rcx = trap as u64;
    frame.rip = seh::caught as *const () as u64;
    true
}
extern "C" fn crashed() -> ! {
    super::wddm::tell_call();
    abandon("exception in driver code")
}

/// Where in the driver the present call comes from
pub(super) fn show_callers() {
    let here = 0u64;
    show_calls(&raw const here as u64);
}
/// Addresses in driver code on the stack, nearest call first. Some may be
/// leftovers of earlier calls.
fn show_calls(rsp: u64) {
    let at = rsp & !7;
    // Nothing is mapped behind the end of a stack.
    let end = crate::memory::stacks::end_of(at).unwrap_or((at | 4095) + 1);
    let mut shown = 0;
    for i in 0..256.min((end - at) / 8) {
        let value = unsafe { ((at + i * 8) as *const u64).read_volatile() };
        if super::memory::in_image(value) && shown < 12 {
            crate::serial_println!("NT driver:   called from {:#x}", value);
            shown += 1;
        }
    }
}

/// For the driver of Intel on a computer with a processor of AMD: registers of the
/// processor that are missing here keep nothing and read as 42 in every byte, which
/// is a plausible speed. Tells whether a register was read.
#[cfg(feature = "display-disguise-intel-test")]
pub(crate) fn missing_register(rip: u64, number: u64) -> Option<bool> {
    if !super::memory::in_image(rip) || current().is_none() {
        return None;
    }
    // SAFETY: the processor has just read this instruction.
    let read = match unsafe { (rip as *const [u8; 2]).read_unaligned() } {
        [0x0f, 0x32] => true,
        [0x0f, 0x30] => false,
        _ => return None,
    };
    crate::serial_println!("NT driver: processor register {:#x} is missing, read {}", number, read);
    Some(read)
}
/// The present thread gets the memory of a program, or has it no longer.
pub(super) fn visiting(now: bool) {
    if let Some(c) = current() {
        c.visits.store(now, Ordering::Release);
    }
}
/// Whether a function of the kernel, such as `strlen`, uses an address of the program that
/// this thread visits. Only programs have addresses in the lower half, and a visit takes
/// place for a driver alone, so a fault there is never one of the system itself. The empty
/// address belongs to it: a program can name that as well. Without interrupts the function
/// may hold a lock, and nobody would ever open it again. An address that is none at all
/// ends in another exception (12 or 13), which does not tell it.
fn of_program(vector: u64, address: u64, flags: u64) -> bool {
    let may = matches!(vector, 12 | 13) || vector == 14 && address < 0x8000_0000_0000;
    may && flags & 0x200 != 0 && current().is_some_and(|c| c.visits.load(Ordering::Acquire))
}
/// Called for an exception in kernel mode. Continues on a safe path when
/// driver code on a driver thread caused it. `address` is that of a page fault: the
/// register may have another one by now. The answer says whether to tell about it.
pub(crate) fn intercept(frame: &mut InterruptFrame, address: u64) -> Option<bool> {
    let (rip, rsp, vector, error) = (&frame.rip, &frame.rsp, frame.int_no, frame.err_code);
    // Also after a jump through an empty or wild pointer of the driver.
    let wild = *rip < 0xffff_8000_0000_0000;
    let helper = !wild && !super::memory::in_image(*rip);
    if helper && !current().is_some_and(|c| c.moves(vector, address)) && !of_program(vector, address, frame.rflags) {
        return None;
    }
    if current().is_none() {
        // With the gate it is certain which device has to end instead of the system.
        let found = entered().is_some();
        if found || !wild {
            let threads: Vec<u32> = THREADS.lock().iter().map(|(t, _)| *t).collect();
            crate::serial_println!(
                "NT driver: thread {} on processor {} is not among those of drivers {:?}",
                scheduler::current_tid(), crate::arch::hal::cpu_id(), threads
            );
        }
        if !found {
            if !wild {
                super::images::tell(*rip);
            }
            return None;
        }
    }
    let (failed, stack) = (*rip, *rsp);
    let (rip, rsp) = (&failed, &stack);
    let offered = !wild && offer(frame, address, helper);
    let before = if offered { OFFERED.fetch_add(1, Ordering::Relaxed) } else { 0 };
    if before >= TOLD {
        if before == TOLD {
            crate::serial_println!("NT driver: exceptions that drivers handle are not told any more");
        }
        return Some(false);
    }
    if helper {
        crate::serial_println!("NT driver: a wrong address for a function of the kernel");
    }
    if wild {
        let caller = unsafe { (*rsp as *const u64).read_volatile() };
        crate::serial_println!("NT driver: jump to {:#x} from {:#x}", *rip, caller);
    }
    crate::serial_println!("NT driver: exception {} (error {:#x}) at {:#x}", vector, error, *rip);
    if vector == 14 {
        crate::serial_println!("NT driver:   address {:#x}", address);
    }
    if !wild && super::memory::physical(*rip).is_some() {
        // Which instruction failed tells an empty pointer from a missing feature.
        let code: [u8; 8] = unsafe { (*rip as *const [u8; 8]).read_unaligned() };
        crate::serial_println!("NT driver:   instruction {:02x?}", code);
    }
    show_calls(*rsp);
    if !offered {
        frame.rip = crashed as *const () as u64;
        // As after a call: the return address slot is misaligned by eight.
        frame.rsp = ((frame.rsp - 256) & !15) - 8;
    }
    Some(true)
}
/// A page fault in the kernel at `rip`, before it counts as an exception of a driver:
/// whether it was memory of a program that is there now. Interrupts are off.
pub(crate) fn brings(rip: u64, address: u64, error: u64, flags: u64) -> bool {
    let of_driver = super::memory::in_image(rip) || current().is_some_and(|c| c.moves(14, address)) || of_program(14, address, flags);
    of_driver && super::wddm::visit::resolve(address, error, flags & 0x200 != 0)
}
/// Driver code may use SSE registers. The rest of the kernel never does.
pub(crate) fn uses_fpu(rip: u64) -> bool {
    #[cfg(feature = "kunit")]
    if crash_test::uses_fpu(rip) {
        return true;
    }
    super::memory::in_image(rip) || seh::uses_fpu(rip) || super::registers::uses(rip)
}

#[cfg(feature = "kunit")]
#[path = "crash_test.rs"]
mod crash_test;
#[cfg(feature = "kunit")]
pub(crate) use crash_test::{test_crashes, test_loop_beside_programs, test_new_thread, test_spare, test_thread_objects, test_turns, test_work_items};
