// SPDX-License-Identifier: MIT
//! Threads that execute driver code. All threads of one device share a gate
//! and only one of them is inside the driver at a time. A thread leaves the
//! gate while it waits, as Windows would run others then. Spin locks of the
//! driver are therefore never contended and only move the interrupt level.
use super::interrupt::Line;
use crate::{
    arch::x86::pit,
    sync::{mutex::Mutex, spinlock::Spinlock},
    task::scheduler,
};
use alloc::{boxed::Box, collections::VecDeque, vec::Vec};
use core::sync::atomic::{compiler_fence, AtomicBool, AtomicU32, AtomicU64, AtomicU8, Ordering};

/// One device with its own copy of the driver
pub(super) struct Domain {
    gate: Mutex<()>,
    dead: AtomicBool,
    /// Its threads have objects of their own. Only for drivers of graphics cards so
    /// far, the others see one for all of them.
    pub(super) apart: AtomicBool,
    /// Wakes the thread that runs interrupts and deferred calls.
    pub(super) line: Line,
    calls: Spinlock<VecDeque<(usize, u64, u64)>>,
    /// How many of them ran, for the trace
    ran: AtomicU32,
    pub(super) timers: super::system::Timers,
    pub(super) work: super::workers::Queue,
}

pub(super) struct Context {
    irql: AtomicU8,
    /// Microseconds of short waits since this thread last left the gate
    stalled: AtomicU32,
    domain: Option<&'static Domain>,
    /// What the kernel moves for the driver right now: two addresses and a length
    moving: [AtomicU64; 3],
}
static THREADS: Spinlock<Vec<(u32, &'static Context)>> = Spinlock::new(Vec::new());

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
    THREADS.lock().retain(|(t, _)| *t != tid);
}
fn current() -> Option<&'static Context> {
    let tid = scheduler::current_tid();
    THREADS.lock().iter().find(|(t, _)| *t == tid).map(|(_, c)| *c)
}

impl Context {
    pub(super) const fn new() -> Self {
        Self { irql: AtomicU8::new(0), stalled: AtomicU32::new(0), domain: None, moving: [const { AtomicU64::new(0) }; 3] }
    }
    /// Join a domain and enter its gate.
    pub(super) fn join(domain: &'static Domain) -> &'static Context {
        let context: &'static Context =
            Box::leak(Box::new(Self { domain: Some(domain), ..Self::new() }));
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
    fn moves(&self, vector: u64) -> bool {
        let [a, b, bytes] = self.moving.each_ref().map(|v| v.load(Ordering::Relaxed));
        if bytes == 0 {
            return false;
        }
        // No page fault tells the address if it is none at all.
        let real = |at: u64| !(0x8000_0000_0000..0xffff_8000_0000_0000).contains(&at);
        match vector {
            14 => {
                let address: u64;
                unsafe { core::arch::asm!("mov {}, cr2", out(reg) address, options(nomem, nostack, preserves_flags)) };
                address.wrapping_sub(a) < bytes || address.wrapping_sub(b) < bytes
            }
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
            line: Line::default(),
            calls: Spinlock::new(VecDeque::new()),
            ran: AtomicU32::new(0),
            timers: Spinlock::new(Vec::new()),
            work: super::workers::Queue::new(),
        }
    }
    pub(super) fn enter(&self) {
        core::mem::forget(self.gate.lock());
    }
    pub(super) fn exit(&self) {
        if self.gate.is_owned_by_thread(scheduler::current_tid()) {
            unsafe { self.gate.force_unlock() };
        }
    }
    pub(super) fn dead(&self) -> bool {
        self.dead.load(Ordering::Acquire)
    }
    pub(super) fn stop(&self) {
        self.dead.store(true, Ordering::Release);
        self.line.wake();
    }
    /// The next queued KDPC with its two arguments
    pub(super) fn call(&self) -> Option<(usize, u64, u64)> {
        let next = self.calls.lock().pop_front();
        if next.is_some() {
            self.ran.fetch_add(1, Ordering::Relaxed);
        }
        next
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
pub(super) fn defer(dpc: usize, a: u64, b: u64) -> bool {
    let Some(domain) = domain() else { return false };
    let mut calls = domain.calls.lock();
    if calls.iter().any(|(d, _, _)| *d == dpc) {
        return false;
    }
    calls.push_back((dpc, a, b));
    drop(calls);
    domain.line.wake();
    true
}

/// Take a KDPC out of the queue. False if it was not in it.
pub(super) fn withdraw(dpc: usize) -> bool {
    let Some(domain) = domain() else { return false };
    let mut calls = domain.calls.lock();
    let before = calls.len();
    calls.retain(|(d, _, _)| *d != dpc);
    calls.len() != before
}
/// Take a KDPC out of the queue before its memory goes away.
pub(super) fn forget(dpc: usize, then: impl FnOnce()) {
    if let Some(domain) = domain() {
        domain.calls.lock().retain(|(d, _, _)| *d != dpc);
    }
    then();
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
        if d.dead() {
            // Another thread of this device failed meanwhile.
            finish();
        }
    }
    result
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

/// End this driver thread without returning to the driver.
pub(super) fn finish() -> ! {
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
/// End the threads of a stopped domain. False if some are still there, which
/// then end as soon as they run driver code again.
pub(super) fn end(domain: &'static Domain) -> bool {
    domain.stop();
    ENDING.store(true, Ordering::Release);
    for _ in 0..500 {
        let (own, any) = {
            let all = THREADS.lock();
            let dead = || all.iter().filter_map(|(_, c)| c.domain).filter(|d| d.dead());
            (dead().any(|d| core::ptr::eq(d, domain)), dead().next().is_some())
        };
        if !own {
            // Threads of another driver may still have to end.
            ENDING.store(any, Ordering::Release);
            return true;
        }
        pause(10);
    }
    false
}
/// Called by the timer with the place it interrupted in the kernel. A thread
/// in a loop of a stopped driver does not go back there. It can hold no lock
/// of the kernel, because it was in code of the driver. So nobody may call a
/// driver while holding a lock or a mutex of the kernel, but for the gate of
/// its domain.
pub(crate) fn leave_loop(rip: &mut u64, rsp: &mut u64) {
    if !ENDING.load(Ordering::Relaxed) || !super::memory::in_image(*rip) {
        return;
    }
    if current().and_then(|c| c.domain).is_some_and(Domain::dead) {
        crate::serial_println!("NT driver: thread left a loop at {:#x}", *rip);
        *rip = ended as *const () as u64;
        *rsp = ((*rsp - 256) & !15) - 8;
    }
}

extern "C" fn crashed() -> ! {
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

/// Called for an exception in kernel mode. Continues on a safe path when
/// driver code on a driver thread caused it.
pub(crate) fn intercept(rip: &mut u64, rsp: &mut u64, vector: u64, error: u64) -> bool {
    // Also after a jump through an empty or wild pointer of the driver.
    let wild = *rip < 0xffff_8000_0000_0000;
    let helper = !wild && !super::memory::in_image(*rip);
    if helper && !current().is_some_and(|c| c.moves(vector)) {
        return false;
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
            return false;
        }
    }
    if helper {
        crate::serial_println!("NT driver: a wrong address for a function that moves memory");
    }
    if wild {
        let caller = unsafe { (*rsp as *const u64).read_volatile() };
        crate::serial_println!("NT driver: jump to {:#x} from {:#x}", *rip, caller);
    }
    crate::serial_println!("NT driver: exception {} (error {:#x}) at {:#x}", vector, error, *rip);
    if vector == 14 {
        let address: u64;
        unsafe { core::arch::asm!("mov {}, cr2", out(reg) address, options(nomem, nostack, preserves_flags)) };
        crate::serial_println!("NT driver:   address {:#x}", address);
    }
    if !wild && super::memory::physical(*rip).is_some() {
        // Which instruction failed tells an empty pointer from a missing feature.
        let code: [u8; 8] = unsafe { (*rip as *const [u8; 8]).read_unaligned() };
        crate::serial_println!("NT driver:   instruction {:02x?}", code);
    }
    show_calls(*rsp);
    *rip = crashed as *const () as u64;
    // As after a call: the return address slot is misaligned by eight.
    *rsp = ((*rsp - 256) & !15) - 8;
    true
}
/// Driver code may use SSE registers. The rest of the kernel never does.
pub(crate) fn uses_fpu(rip: u64) -> bool {
    super::memory::in_image(rip)
}

#[cfg(feature = "kunit")]
#[path = "crash_test.rs"]
mod crash_test;
#[cfg(feature = "kunit")]
pub(crate) use crash_test::{test_crashes, test_thread_objects, test_work_items};
