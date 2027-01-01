//! Debugging of user processes: stop, inspect, breakpoints, single step.
//!
//! A debugger controls whole processes. Threads stop only where they would
//! return to user mode, so a stopped thread never holds a kernel lock and can
//! still be ended. The debugger edits a copy of the registers, which the
//! thread itself puts into its user frame when it goes on.
//!
//! Without a debugger, every hook costs one atomic load.
//!
//! Lock order: `STATE`, then the scheduler, then the page tables.

pub mod record;
pub(crate) mod watch;

use super::scheduler::{self, Process};
use crate::arch::hal;
use crate::arch::x86::idt::InterruptFrame;
use crate::memory::address::PhysAddr;
use crate::memory::virtual_mem::{self, debug_access::{access, Access}};
use crate::sync::spinlock::Spinlock;
use crate::syscall::SyscallRegs;
use alloc::{collections::VecDeque, string::String, vec::Vec};
use core::sync::atomic::{AtomicUsize, Ordering};

/// A breakpoint of the debugger.
pub const BREAKPOINT: u32 = 1;
/// One instruction, or one system call, is done.
pub const STEP: u32 = 2;
/// The process is gone. `code` is its exit status, `u64::MAX` if unknown.
pub const EXIT: u32 = 3;
/// A new program is about to run its first instruction.
pub const PROGRAM: u32 = 4;
/// The debugger asked for a stop.
pub const PAUSED: u32 = 5;
/// An exception. `code` is its vector, `addr` the address it is about.
pub const FAULT: u32 = 6;
/// A breakpoint instruction that belongs to the program.
pub const TRAP: u32 = 7;
/// The program, or the kernel for it, touched watched memory at `addr`.
pub const WATCH: u32 = 8;

/// Resume only the named thread.
pub const ONLY: u32 = 1;
/// Retry after a fault instead of handing it to the program.
pub const DISCARD_FAULT: u32 = 2;

const TF: u64 = 1 << 8;
/// CF, PF, AF, ZF, SF, DF and OF may be changed.
const FLAGS: u64 = 0xCD5;
const USER_END: u64 = 1 << 47;
const INT3: u8 = 0xCC;
const MAX_POINTS: usize = 1024;
/// Threads look this often (in ms) whether they were ended or their debugger
/// is gone. Everything else wakes them at once.
const POLL: u32 = 20;
/// A processor may still report a breakpoint that was just removed.
const LINGER: u32 = 200;

/// User registers. The layout is shared with `anyos_std::debug::DebugRegs`.
#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct Regs {
    pub rax: u64,
    pub rbx: u64,
    pub rcx: u64,
    pub rdx: u64,
    pub rsi: u64,
    pub rdi: u64,
    pub rbp: u64,
    pub r8: u64,
    pub r9: u64,
    pub r10: u64,
    pub r11: u64,
    pub r12: u64,
    pub r13: u64,
    pub r14: u64,
    pub r15: u64,
    pub rsp: u64,
    pub rip: u64,
    pub rflags: u64,
    pub cs: u64,
    pub ss: u64,
    pub fs_base: u64,
    pub gs_base: u64,
}
crate::syscall::record::record!(Regs, 176;
    rax, rbx, rcx, rdx, rsi, rdi, rbp, r8, r9, r10, r11, r12, r13, r14, r15, rsp, rip, rflags, cs, ss,
    fs_base, gs_base);

pub(crate) trait UserFrame {
    /// Take over everything but the segments, which stay as they are.
    fn load(&mut self, regs: &Regs);
}

macro_rules! user_frame {
    ($frame:ty) => {
        impl From<&$frame> for Regs {
            fn from(f: &$frame) -> Self {
                Self {
                    rax: f.rax, rbx: f.rbx, rcx: f.rcx, rdx: f.rdx, rsi: f.rsi, rdi: f.rdi,
                    rbp: f.rbp, r8: f.r8, r9: f.r9, r10: f.r10, r11: f.r11, r12: f.r12,
                    r13: f.r13, r14: f.r14, r15: f.r15, rsp: f.rsp, rip: f.rip,
                    rflags: f.rflags, cs: f.cs, ss: f.ss, fs_base: 0, gs_base: 0,
                }
            }
        }
        impl UserFrame for $frame {
            fn load(&mut self, r: &Regs) {
                self.rax = r.rax; self.rbx = r.rbx; self.rcx = r.rcx; self.rdx = r.rdx;
                self.rsi = r.rsi; self.rdi = r.rdi; self.rbp = r.rbp; self.r8 = r.r8;
                self.r9 = r.r9; self.r10 = r.r10; self.r11 = r.r11; self.r12 = r.r12;
                self.r13 = r.r13; self.r14 = r.r14; self.r15 = r.r15; self.rsp = r.rsp;
                self.rip = r.rip; self.rflags = r.rflags;
            }
        }
    };
}
user_frame!(SyscallRegs);
user_frame!(InterruptFrame);

/// Shared with `anyos_std::debug::DebugEvent`.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Event {
    pub kind: u32,
    pub tid: u32,
    pub addr: u64,
    pub code: u64,
}
crate::syscall::record::record!(Event, 24;
    kind, tid, addr, code);

struct Point {
    addr: u64,
    original: u8,
    /// Removed breakpoints stay listed for processors that just hit them.
    set: bool,
}

#[derive(Default)]
struct Thread {
    tid: u32,
    /// Waits in `hold`, and `regs` are its registers.
    stopped: bool,
    go: bool,
    /// Runs although the process is stopped.
    free: bool,
    step: bool,
    /// The trap flag is in its user frame.
    armed: bool,
    discard: bool,
    /// The program itself now gets the fault that was reported.
    passing: bool,
    regs: Regs,
}

struct Session {
    /// First thread of the debugger.
    owner: u32,
    leader: u32,
    /// `NO_SPACE` once the process has ended, and while it changes programs.
    space: PhysAddr,
    stop: bool,
    /// Report the stop as soon as a thread has reached it.
    announce: bool,
    /// Since when the debugger is detached.
    closing: Option<u32>,
    entry: Option<(u64, u8)>,
    points: Vec<Point>,
    threads: Vec<Thread>,
    events: VecDeque<Event>,
    /// Address whose page a stopped thread should bring in.
    want: Option<u64>,
    waiter: u32,
    exit: u64,
    record: Option<record::Recording>,
}

/// Never the address space of a process.
const NO_SPACE: PhysAddr = PhysAddr::new(0);

struct Launch {
    owner: Process,
    caller: u32,
    linux: bool,
    name: String,
}

struct State {
    sessions: Vec<Session>,
    launches: Vec<Launch>,
}

static STATE: Spinlock<State> = Spinlock::new(State { sessions: Vec::new(), launches: Vec::new() });
/// Sessions and awaited programs.
static ACTIVE: AtomicUsize = AtomicUsize::new(0);

#[inline]
fn active() -> bool {
    ACTIVE.load(Ordering::Acquire) != 0
}

impl State {
    fn count(&self) {
        ACTIVE.store(self.sessions.len() + self.launches.len(), Ordering::Release);
    }

    fn of_space(&mut self, space: PhysAddr) -> Option<&mut Session> {
        self.sessions.iter_mut().find(|s| s.space == space)
    }

    /// Forget detached processes that no longer need the session.
    fn prune(&mut self) {
        let now = hal::timer_current_ticks();
        self.sessions.retain(|s| {
            let Some(since) = s.closing else { return true };
            let members = scheduler::members(s.space);
            let busy = s.threads.iter().any(|t| (t.stopped || t.armed) && members.iter().any(|m| m.0 == t.tid));
            busy || (now.wrapping_sub(since) < LINGER && !members.is_empty())
        });
        self.count();
    }
}

impl Session {
    fn new(owner: u32, process: Process) -> Self {
        Self {
            owner,
            leader: process.leader,
            space: process.space,
            stop: false,
            announce: false,
            closing: None,
            entry: None,
            points: Vec::new(),
            threads: Vec::new(),
            events: VecDeque::new(),
            want: None,
            waiter: 0,
            exit: u64::MAX,
            record: None,
        }
    }

    fn thread(&mut self, tid: u32) -> &mut Thread {
        if let Some(i) = self.threads.iter().position(|t| t.tid == tid) {
            return &mut self.threads[i];
        }
        self.threads.push(Thread { tid, ..Default::default() });
        self.threads.last_mut().unwrap()
    }

    /// Start a step that was asked for while the thread was running.
    fn arm(&mut self, tid: u32, regs: &mut Regs) {
        if let Some(t) = self.threads.iter_mut().find(|t| t.tid == tid && t.step && !t.armed) {
            t.armed = true;
            regs.rflags |= TF;
        }
    }

    /// Remove every trace from the process and let it run. Returns the
    /// threads to wake once the lock is released.
    fn close(&mut self) -> Vec<u32> {
        if self.closing.is_some() {
            return Vec::new();
        }
        let space = self.space;
        if let Some((addr, byte)) = self.entry.take() {
            put(space, addr, byte);
        }
        for p in self.points.iter_mut().filter(|p| p.set) {
            put(space, p.addr, p.original);
            p.set = false;
        }
        watch::forget(space);
        self.stop = false;
        self.announce = false;
        self.events.clear();
        self.closing = Some(hal::timer_current_ticks());
        self.release()
    }

    fn release(&mut self) -> Vec<u32> {
        let mut wake = Vec::new();
        for t in self.threads.iter_mut() {
            t.free = false;
            t.step = false;
            if t.stopped {
                t.go = true;
                wake.push(t.tid);
            }
        }
        wake
    }
}

/// Access within one page of a live process.
fn peek_poke(space: PhysAddr, addr: u64, data: &mut [u8], write: bool) -> Access {
    loop {
        match scheduler::with_space(space, |cr3| access(cr3, addr, data, write)) {
            Some(Access::Busy) => core::hint::spin_loop(),
            Some(done) => return done,
            None => return Access::Absent,
        }
    }
}

fn put(space: PhysAddr, addr: u64, byte: u8) -> bool {
    peek_poke(space, addr, &mut [byte], true) == Access::Done
}

fn wake_all(tids: Vec<u32>) {
    for tid in tids {
        scheduler::wake_thread(tid);
    }
}

/// Run `f` with interrupts on and restore them afterwards.
fn interruptible<R>(f: impl FnOnce() -> R) -> R {
    let on = hal::interrupts_enabled();
    hal::enable_interrupts();
    let result = f();
    if !on {
        hal::disable_interrupts();
    }
    result
}

// ---- Hooks of the debugged process ----

struct Outcome {
    changed: bool,
    discard: bool,
}

/// Stop the current thread until the debugger lets it go on.
fn hold(space: PhysAddr, regs: &mut Regs, event: Option<(u32, u64, u64)>) -> Outcome {
    let tid = scheduler::current_tid();
    let armed = regs.rflags & TF;
    regs.rflags &= !TF;
    regs.fs_base = unsafe { crate::arch::x86::power::rdmsr(0xC000_0100) };
    regs.gs_base = scheduler::current_thread_user_gs_base();
    let before = *regs;
    let mut out = Outcome { changed: false, discard: false };

    let waiter = {
        let mut state = STATE.lock();
        let Some(s) = state.of_space(space).filter(|s| s.closing.is_none()) else { return out };
        if event.is_none() && (!s.stop || s.threads.iter().any(|t| t.tid == tid && t.free)) {
            // Continued since `pending` looked. Nobody would wake it again.
            regs.rflags |= armed;
            s.arm(tid, regs);
            return out;
        }
        if let Some((kind, addr, code)) = event {
            s.stop = true;
            s.announce = false;
            s.events.push_back(Event { kind, tid, addr, code });
        } else if core::mem::take(&mut s.announce) {
            s.events.push_back(Event { kind: PAUSED, tid, addr: regs.rip, code: 0 });
        }
        let t = s.thread(tid);
        *t = Thread { tid, stopped: true, regs: *regs, ..Default::default() };
        s.waiter
    };
    if waiter != 0 {
        scheduler::wake_thread(waiter);
    }

    interruptible(|| loop {
        let ended = scheduler::user_retirement_requested();
        let mut wanted = None;
        let mut owner = 0;
        {
            let mut state = STATE.lock();
            let Some(s) = state.of_space(space) else { break };
            owner = if s.closing.is_none() { s.owner } else { owner };
            let want = s.want;
            let t = s.thread(tid);
            if ended || t.go {
                t.stopped = false;
                t.go = false;
                *regs = t.regs;
                out.discard = t.discard;
                t.armed = t.step && !ended;
                if t.armed {
                    regs.rflags |= TF;
                }
                break;
            }
            wanted = want.or(wanted);
        }
        if let Some(addr) = wanted {
            crate::syscall::handlers::helpers::fault_in(addr);
            let waiter = {
                let mut state = STATE.lock();
                state.of_space(space).map_or(0, |s| {
                    if s.want == Some(addr) {
                        s.want = None;
                    }
                    s.waiter
                })
            };
            if waiter != 0 {
                scheduler::wake_thread(waiter);
            }
            continue;
        }
        if owner != 0 && !scheduler::thread_exists(owner) {
            debugger_gone(owner);
            continue;
        }
        scheduler::sleep_until(hal::timer_current_ticks().wrapping_add(POLL));
    });
    watch::refresh(space);
    let mut plain = *regs;
    plain.rflags &= !TF;
    out.changed = plain != before;
    out
}

/// What the thread has to do where it returns to user mode.
fn pending(space: PhysAddr, tid: u32, after_syscall: bool, regs: &mut Regs) -> Option<Option<(u32, u64, u64)>> {
    let mut state = STATE.lock();
    let s = state.of_space(space)?;
    if s.closing.is_some() {
        regs.rflags &= !TF;
        s.thread(tid).armed = false;
        state.prune();
        return None;
    }
    let stop = s.stop;
    let rip = regs.rip;
    let touched = watch::touched(space, tid);
    watch::refresh(space);
    if let Some(addr) = touched {
        return Some(Some((WATCH, addr, 0)));
    }
    let Some(t) = s.threads.iter_mut().find(|t| t.tid == tid) else { return stop.then_some(None) };
    t.passing = false;
    if after_syscall && t.step {
        return Some(Some((STEP, rip, 0)));
    }
    if stop && !t.free {
        return Some(None);
    }
    s.arm(tid, regs);
    None
}

fn boundary<F: UserFrame>(frame: &mut F, after_syscall: bool) where for<'a> Regs: From<&'a F> {
    let Some(process) = scheduler::current_process() else { return };
    let tid = scheduler::current_tid();
    let mut regs = Regs::from(&*frame);
    if let Some(event) = pending(process.space, tid, after_syscall, &mut regs) {
        hold(process.space, &mut regs, event);
    }
    frame.load(&regs);
}

/// A system call is about to return `result`.
#[inline]
pub(crate) fn after_syscall(regs: &mut SyscallRegs, result: u64) -> u64 {
    if !active() {
        return result;
    }
    regs.rax = result;
    record::returns(|| Regs::from(&*regs), true);
    boundary(regs, true);
    regs.rax
}

/// An interrupt, or an i386 system call, returns to user mode.
#[inline]
pub(crate) fn after_interrupt(frame: &mut InterruptFrame, syscall: bool) {
    if active() {
        record::returns(|| Regs::from(&*frame), syscall);
        boundary(frame, syscall);
        crate::task::scheduler::stop_retired_user_thread();
    }
}

/// The system call in RAX begins. A child must not inherit the trap flag of a
/// thread that is stepped.
macro_rules! before_syscall {
    ($name:ident, $frame:ty) => {
        #[inline]
        pub(crate) fn $name(frame: &mut $frame) {
            if !active() {
                return;
            }
            frame.rflags &= !TF;
            record::call_begins(|| Regs::from(&*frame), frame.rax as u32);
        }
    };
}
before_syscall!(before_syscall, SyscallRegs);
before_syscall!(before_interrupt_syscall, InterruptFrame);

/// #BP. False if no debugger knows this process.
pub(crate) fn breakpoint(frame: &mut InterruptFrame) -> bool {
    if !active() {
        return false;
    }
    let Some(process) = scheduler::current_process() else { return false };
    let addr = frame.rip.wrapping_sub(1);
    let event = {
        let mut state = STATE.lock();
        let Some(s) = state.of_space(process.space) else { return false };
        let closing = s.closing.is_some();
        if s.entry.is_some_and(|e| e.0 == addr) {
            let (_, byte) = s.entry.take().unwrap();
            put(process.space, addr, byte);
            frame.rip = addr;
            (PROGRAM, addr, 0)
        } else if let Some(p) = s.points.iter().find(|p| p.addr == addr) {
            frame.rip = addr;
            if !p.set {
                return true;
            }
            (BREAKPOINT, addr, 0)
        } else if closing {
            return false;
        } else {
            (TRAP, addr, 0)
        }
    };
    stop_at(process.space, frame, event);
    true
}

/// #DB in user mode because of watched memory. `status` is DR6.
pub(crate) fn watched(frame: &mut InterruptFrame, status: u64) -> bool {
    let place = scheduler::current_process().and_then(|p| Some((p.space, watch::named(p.space, status)?)));
    let Some((space, addr)) = place else {
        watch::drop_loaded();
        return false;
    };
    if let Some(s) = STATE.lock().of_space(space) {
        s.thread(scheduler::current_tid()).armed = false;
    }
    frame.rflags &= !TF;
    stop_at(space, frame, (WATCH, addr, 0));
    true
}

/// #DB in user mode. False if no debugger knows this process.
pub(crate) fn stepped(frame: &mut InterruptFrame) -> bool {
    if !active() {
        return false;
    }
    let Some(process) = scheduler::current_process() else { return false };
    let tid = scheduler::current_tid();
    let step = {
        let mut state = STATE.lock();
        let Some(s) = state.of_space(process.space) else { return false };
        let closing = s.closing.is_some();
        let t = s.thread(tid);
        t.armed = false;
        t.step && !closing
    };
    frame.rflags &= !TF;
    if step {
        let rip = frame.rip;
        stop_at(process.space, frame, (STEP, rip, 0));
    }
    true
}

/// An exception that would end the program or start its handler. True if the
/// instruction should run again.
pub(crate) fn fault(frame: &mut InterruptFrame, addr: u64) -> bool {
    if frame.cs & 3 != 3 || !active() {
        return false;
    }
    let Some(process) = scheduler::current_process() else { return false };
    let tid = scheduler::current_tid();
    {
        let mut state = STATE.lock();
        let Some(s) = state.of_space(process.space).filter(|s| s.closing.is_none()) else { return false };
        if core::mem::take(&mut s.thread(tid).passing) {
            return false;
        }
    }
    let vector = frame.int_no;
    let out = stop_at(process.space, frame, (FAULT, addr, vector));
    if out.changed || out.discard {
        return true;
    }
    if let Some(s) = STATE.lock().of_space(process.space) {
        s.thread(tid).passing = true;
    }
    false
}

fn stop_at(space: PhysAddr, frame: &mut InterruptFrame, event: (u32, u64, u64)) -> Outcome {
    interruptible(virtual_mem::finish_cow_writes);
    let mut regs = Regs::from(&*frame);
    let out = hold(space, &mut regs, Some(event));
    frame.load(&regs);
    scheduler::stop_retired_user_thread();
    out
}

/// The current thread is about to enter a new program at `entry`.
pub(crate) fn program_start(entry: u64) {
    if !active() {
        return;
    }
    hal::enable_interrupts();
    let Some(process) = scheduler::current_process() else { return };
    let tid = scheduler::current_tid();
    if !adopt(process, tid) {
        return;
    }
    crate::syscall::handlers::helpers::fault_in(entry);
    {
        let mut state = STATE.lock();
        let Some(s) = state.of_space(process.space) else { return };
        let mut byte = [0];
        if peek_poke(process.space, entry, &mut byte, false) == Access::Done && put(process.space, entry, INT3) {
            s.entry = Some((entry, byte[0]));
        } else {
            // Then the first interrupt has to do.
            s.stop = true;
            s.announce = true;
        }
    }
    virtual_mem::finish_cow_writes();
}

/// Whether a debugger follows or awaits the program that starts now.
fn adopt(process: Process, tid: u32) -> bool {
    let mut state = STATE.lock();
    if let Some(s) = state.sessions.iter_mut().find(|s| s.leader == process.leader && s.closing.is_none()) {
        s.space = process.space;
        if scheduler::debuggable(s.owner, tid).is_none() {
            // The new program has more rights than the debugger. The old
            // address space with its breakpoints is gone already.
            s.entry = None;
            s.points.clear();
            s.threads.clear();
            s.close();
            return false;
        }
        s.entry = None;
        s.points.clear();
        s.threads.clear();
        return true;
    }
    let linux = scheduler::current_thread_abi().is_linux();
    let name = scheduler::current_name();
    let name = &name[..name.iter().position(|&b| b == 0).unwrap_or(name.len())];
    let found = state.launches.iter().position(|l| {
        l.linux == linux
            && (l.name.is_empty() || l.name.as_bytes() == name)
            && (scheduler::current_descends_from(l.caller) || scheduler::current_descends_from(l.owner.leader))
            && scheduler::debuggable(l.owner.leader, tid).is_some()
    });
    let Some(i) = found else { return false };
    let launch = state.launches.remove(i);
    state.sessions.push(Session::new(launch.owner.leader, process));
    state.count();
    true
}

/// `child` was copied from `parent`. Its copy gets the original instructions.
pub(crate) fn forked(parent: PhysAddr, child: PhysAddr) {
    if !active() {
        return;
    }
    let mut state = STATE.lock();
    let Some(s) = state.of_space(parent) else { return };
    let points = s.points.iter().map(|p| (p.addr, p.original)).chain(s.entry);
    for (addr, original) in points {
        let edit = |data: &mut [u8], write| loop {
            match access(child.as_u64(), addr, data, write) {
                Access::Busy => core::hint::spin_loop(),
                done => return done == Access::Done,
            }
        };
        let mut byte = [0];
        if edit(&mut byte, false) && byte[0] == INT3 {
            edit(&mut [original], true);
        }
    }
}

/// The memory of this address space is about to be released. The next process
/// may get the same page directory and must not belong to the old debugger.
pub(crate) fn space_released(space: PhysAddr) {
    if !active() {
        return;
    }
    let mut state = STATE.lock();
    // Under the lock, so that nobody adds a place for this process meanwhile.
    watch::forget(space);
    if let Some(s) = state.of_space(space) {
        s.space = NO_SPACE;
        s.entry = None;
        s.points.clear();
    }
}

/// The current thread ends with `code`.
pub(crate) fn exiting(code: u32) {
    if !active() {
        return;
    }
    let Some(process) = scheduler::current_process() else { return };
    record::ends(process.space);
    if let Some(s) = STATE.lock().of_space(process.space) {
        // The other threads of a group follow with zero.
        if code != 0 || s.exit == u64::MAX {
            s.exit = code as u64;
        }
    }
}

/// Release everything a debugger held. `tid` is any thread that ended.
pub(crate) fn debugger_gone(tid: u32) {
    if !active() {
        return;
    }
    let mut wake = Vec::new();
    {
        let mut state = STATE.lock();
        state.launches.retain(|l| l.owner.leader != tid);
        for s in state.sessions.iter_mut().filter(|s| s.owner == tid) {
            wake.append(&mut s.close());
        }
        state.count();
    }
    wake_all(wake);
    virtual_mem::finish_cow_writes();
}

// ---- Calls of the debugger ----

fn me() -> Option<u32> {
    scheduler::current_process().map(|p| p.leader)
}

/// Run `f` on the caller's session for the process of `tid`.
fn session<R>(tid: u32, f: impl FnOnce(&mut Session) -> R) -> Option<R> {
    if !active() {
        return None;
    }
    let owner = me()?;
    let space = scheduler::space_of(tid);
    let mut state = STATE.lock();
    let s = state.sessions.iter_mut().find(|s| {
        s.owner == owner && s.closing.is_none() && (s.leader == tid || Some(s.space) == space)
    })?;
    Some(f(s))
}

/// Take control of the process of `tid` and stop it.
pub fn attach(tid: u32) -> Option<u32> {
    let owner = me()?;
    let process = scheduler::debuggable(owner, tid)?;
    let mut state = STATE.lock();
    state.prune();
    // It may have ended since the check. From here on its end waits for STATE.
    if scheduler::space_of(tid) != Some(process.space)
        || state.sessions.iter().any(|s| s.space == process.space || s.leader == process.leader)
    {
        return None;
    }
    let mut s = Session::new(owner, process);
    s.stop = true;
    s.announce = true;
    state.sessions.push(s);
    state.count();
    Some(process.leader)
}

/// Take control of the next program that a descendant of the caller starts.
pub fn await_program(name: String, linux: bool) -> bool {
    let Some(owner) = scheduler::current_process() else { return false };
    let mut state = STATE.lock();
    state.launches.retain(|l| l.owner.leader != owner.leader);
    state.launches.push(Launch { owner, caller: scheduler::current_tid(), linux, name });
    state.count();
    true
}

/// First thread of an awaited program that has started, zero before that.
pub fn awaited() -> u32 {
    let Some(owner) = me() else { return 0 };
    let state = STATE.lock();
    if state.launches.iter().any(|l| l.owner.leader == owner) {
        return 0;
    }
    state.sessions.iter().rev().find(|s| s.owner == owner && s.closing.is_none()).map_or(0, |s| s.leader)
}

pub fn detach(tid: u32) -> bool {
    let Some(wake) = session(tid, Session::close) else { return false };
    wake_all(wake);
    STATE.lock().prune();
    true
}

pub fn pause(tid: u32) -> bool {
    session(tid, |s| {
        // While one thread is stepped, the others are stopped already.
        let mut free = false;
        for t in s.threads.iter_mut().filter(|t| t.free && !t.stopped) {
            (t.free, t.step) = (false, false);
            free = true;
        }
        if !s.stop || free {
            s.stop = true;
            s.announce = true;
        }
    })
    .is_some()
}

pub fn resume(tid: u32, step: bool, flags: u32) -> bool {
    let wake = session(tid, |s| {
        let mut wake = Vec::new();
        if flags & ONLY == 0 {
            wake = s.release();
            s.stop = false;
            s.announce = false;
            // These threads run into the same breakpoint again.
            s.events.retain(|e| e.kind != BREAKPOINT);
        } else {
            s.stop = true;
        }
        let t = s.thread(tid);
        t.free = flags & ONLY != 0;
        t.step = step;
        t.discard = flags & DISCARD_FAULT != 0;
        if t.stopped && !t.go {
            t.go = true;
            wake.push(tid);
        }
        wake
    });
    wake.map(wake_all).is_some()
}

/// Registers of a thread that is stopped or waits in the kernel.
pub fn registers(tid: u32) -> Option<Regs> {
    let stopped = session(tid, |s| s.threads.iter().find(|t| t.tid == tid && t.stopped).map(|t| t.regs))?;
    stopped.or_else(|| {
        let mut regs = scheduler::waiting_registers(tid)?;
        (regs.fs_base, regs.gs_base) = scheduler::segment_bases(tid);
        Some(regs)
    })
}

pub fn set_registers(tid: u32, new: &Regs) -> bool {
    session(tid, |s| {
        let Some(t) = s.threads.iter_mut().find(|t| t.tid == tid && t.stopped && !t.go) else { return false };
        edit(&mut t.regs, new)
    })
    .unwrap_or(false)
}

/// Apply what a debugger may change. Nothing here can leave user mode.
pub(super) fn edit(regs: &mut Regs, new: &Regs) -> bool {
    let compat = regs.cs & 0xffff == 0x1b;
    let end = if compat { 1 << 32 } else { USER_END };
    if new.rip >= end || new.rsp >= end {
        return false;
    }
    let old = *regs;
    *regs = *new;
    regs.rflags = old.rflags & !FLAGS | new.rflags & FLAGS;
    (regs.cs, regs.ss) = (old.cs, old.ss);
    (regs.fs_base, regs.gs_base) = (old.fs_base, old.gs_base);
    true
}

/// Registers of a 64-bit thread that has not run yet. With `new` its entry
/// point and stack change. The general registers always start as zero, so
/// other values are refused.
#[cfg(target_arch = "x86_64")]
pub(crate) fn unstarted(tid: u32, new: Option<(&Regs, bool, bool)>) -> Option<Regs> {
    let (rip, rsp) = super::loader::pending_start(tid, None)?;
    let start = Regs { rip, rsp, rflags: 0x202, cs: 0x2b, ss: 0x23, ..Regs::default() };
    let Some((new, control, general)) = new else { return Some(start) };
    let mut regs = start;
    if control && !edit(&mut regs, &Regs { rip: new.rip, rsp: new.rsp, ..start }) {
        return None;
    }
    let zeros = Regs { rip: 0, rsp: 0, rflags: 0, cs: 0, ss: 0, fs_base: 0, gs_base: 0, ..*new };
    if general && zeros != Regs::default() {
        return None;
    }
    super::loader::pending_start(tid, Some((regs.rip, regs.rsp))).map(|_| regs)
}

pub fn fpu(tid: u32) -> Option<[u8; 512]> {
    session(tid, |_| ())?;
    let mut state = [0; 512];
    scheduler::saved_fpu(tid, &mut state).then_some(state)
}

pub fn set_fpu(tid: u32, new: &[u8; 512]) -> bool {
    let stopped = session(tid, |s| s.threads.iter().any(|t| t.tid == tid && t.stopped && !t.go));
    stopped == Some(true) && scheduler::set_saved_fpu(tid, new)
}

/// Let a stopped thread of the process bring in a page that is not there.
fn bring_in(tid: u32, addr: u64) -> bool {
    let asked = session(tid, |s| {
        let helper = s.threads.iter().find(|t| t.stopped && !t.go).map(|t| t.tid)?;
        s.waiter = scheduler::current_tid();
        s.want = Some(addr);
        Some(helper)
    });
    let Some(Some(helper)) = asked else { return false };
    scheduler::wake_thread(helper);
    for _ in 0..200 {
        if scheduler::user_retirement_requested() {
            return false;
        }
        match session(tid, |s| s.want == Some(addr)) {
            Some(true) => scheduler::sleep_until(hal::timer_current_ticks().wrapping_add(5)),
            Some(false) => return true,
            None => return false,
        }
    }
    false
}

/// Read or write memory of the process. Returns how much was possible.
pub fn memory(tid: u32, mut addr: u64, data: &mut [u8], write: bool) -> Option<usize> {
    session(tid, |_| ())?;
    let mut done = 0;
    while done < data.len() && addr < USER_END {
        let n = (4096 - (addr % 4096) as usize).min(data.len() - done);
        let part = &mut data[done..done + n];
        let mut result = piece(tid, addr, part, write)?;
        if result == Access::Absent && bring_in(tid, addr) {
            result = piece(tid, addr, part, write)?;
        }
        if result != Access::Done {
            break;
        }
        done += n;
        addr += n as u64;
    }
    Some(done)
}

/// Breakpoints stay invisible: reads give the original instructions, writes
/// go below them.
fn piece(tid: u32, addr: u64, data: &mut [u8], write: bool) -> Option<Access> {
    session(tid, |s| {
        let range = addr..addr + data.len() as u64;
        if !write {
            let result = peek_poke(s.space, addr, data, false);
            let set = s.points.iter().filter(|p| p.set).map(|p| (p.addr, p.original)).chain(s.entry);
            for (at, original) in set.filter(|p| range.contains(&p.0)) {
                data[(at - addr) as usize] = original;
            }
            return result;
        }
        let mut raw = data.to_vec();
        for p in s.points.iter().filter(|p| p.set && range.contains(&p.addr)) {
            raw[(p.addr - addr) as usize] = INT3;
        }
        let result = peek_poke(s.space, addr, &mut raw, true);
        if result == Access::Done {
            for p in s.points.iter_mut().filter(|p| p.set && range.contains(&p.addr)) {
                p.original = data[(p.addr - addr) as usize];
            }
        }
        result
    })
}

pub fn set_breakpoint(tid: u32, addr: u64) -> bool {
    // Brings in the page if necessary.
    if memory(tid, addr, &mut [0], false) != Some(1) {
        return false;
    }
    session(tid, |s| {
        if s.points.iter().any(|p| p.addr == addr && p.set) {
            return true;
        }
        if s.points.len() >= MAX_POINTS {
            s.points.retain(|p| p.set);
            if s.points.len() >= MAX_POINTS {
                return false;
            }
        }
        let mut byte = [0];
        if peek_poke(s.space, addr, &mut byte, false) != Access::Done || !put(s.space, addr, INT3) {
            return false;
        }
        s.points.retain(|p| p.addr != addr);
        s.points.push(Point { addr, original: byte[0], set: true });
        true
    })
    .unwrap_or(false)
}

pub fn clear_breakpoint(tid: u32, addr: u64) -> bool {
    session(tid, |s| {
        let space = s.space;
        let Some(p) = s.points.iter_mut().find(|p| p.addr == addr && p.set) else { return false };
        p.set = !put(space, addr, p.original);
        !p.set
    })
    .unwrap_or(false)
}

/// Stop when `len` bytes at `addr` are written, or read as well.
pub fn set_watch(tid: u32, addr: u64, len: u64, reads: bool, on: bool) -> bool {
    session(tid, |s| match on {
        true => watch::add(s.space, addr, len, reads),
        false => watch::remove(s.space, addr, len, reads),
    })
    .unwrap_or(false)
}

pub fn memory_map(tid: u32, max: usize) -> Option<Vec<(u64, u64, u64)>> {
    let space = session(tid, |s| s.space)?;
    Some(scheduler::memory_map(space, max))
}

/// Threads of the process: 0 runs, 1 is stopped, 2 waits in the kernel.
pub fn threads(tid: u32) -> Option<Vec<(u32, u32)>> {
    session(tid, |s| {
        let list = scheduler::members(s.space);
        s.threads.retain(|t| list.iter().any(|m| m.0 == t.tid));
        list.iter()
            .map(|&(tid, waits)| {
                let stopped = s.threads.iter().any(|t| t.tid == tid && t.stopped && !t.go);
                (tid, if stopped { 1 } else if waits { 2 } else { 0 })
            })
            .collect()
    })
}

/// Next event, once no thread of a stopped process runs any more. Waits up
/// to `timeout` ms. `None` without a session.
pub fn wait(tid: u32, timeout: u32) -> Option<Option<Event>> {
    let start = hal::timer_current_ticks();
    let caller = scheduler::current_tid();
    let mut settle = None;
    loop {
        let running = threads(tid)?.iter().any(|t| t.1 == 0);
        let gone = !scheduler::thread_exists(tid);
        let now = hal::timer_current_ticks();
        let found = session(tid, |s| {
            s.waiter = caller;
            if scheduler::members(s.space).is_empty() && gone {
                let event = Event { kind: EXIT, tid: s.leader, addr: 0, code: s.exit };
                // The end of a recording is still to be read.
                if s.record.is_none() {
                    s.close();
                }
                return Some(event);
            }
            if s.announce && !running {
                // Everything waits in the kernel.
                s.announce = false;
                return Some(Event { kind: PAUSED, tid: s.leader, ..Default::default() });
            }
            if s.events.is_empty() {
                return None;
            }
            let since = *settle.get_or_insert(now);
            if running && s.stop && now.wrapping_sub(since) < 500 {
                return None;
            }
            s.events.pop_front()
        })?;
        if found.is_some() || now.wrapping_sub(start) >= timeout || scheduler::user_retirement_requested() {
            session(tid, |s| s.waiter = 0);
            return Some(found);
        }
        let nap = if settle.is_some() { 1 } else { POLL };
        scheduler::sleep_until(now.wrapping_add(nap));
    }
}

/// Which thread debugs the process with this address space.
pub(crate) fn owner_of(tid: u32) -> u32 {
    if !active() {
        return 0;
    }
    let Some(space) = scheduler::space_of(tid) else { return 0 };
    STATE.lock().of_space(space).filter(|s| s.closing.is_none()).map_or(0, |s| s.owner)
}

#[cfg(feature = "kunit")]
pub(crate) fn kunit_edit(regs: &mut Regs, new: &Regs) -> bool {
    edit(regs, new)
}

/// Whether a session still knows an address space after its release.
#[cfg(feature = "kunit")]
pub(crate) fn kunit_space_survives(space: PhysAddr) -> bool {
    {
        let mut state = STATE.lock();
        // Neither thread exists.
        state.sessions.push(Session::new(u32::MAX - 1, Process { leader: u32::MAX - 2, space }));
        state.count();
    }
    space_released(space);
    let mut state = STATE.lock();
    let known = state.of_space(space).is_some();
    state.sessions.retain(|s| s.owner != u32::MAX - 1);
    state.count();
    known
}
