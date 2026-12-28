//! Deferred signals and handlers for ARM code translated on an Intel host.
use super::*;

/// Ends the process like a fault that nobody takes care of.
pub unsafe fn end_by_fault(f: Fault) -> ! {
    let linux = to_linux(f.signal).unwrap_or(libc::SIGABRT);
    crate::report::tell(&format!("mxe: the program was stopped by signal {linux} at address {:#x}\n", f.address));
    crate::report::tell(&around(f.address));
    crate::arm64::report();
    end_by(linux);
    let mut only = std::mem::zeroed();
    libc::sigemptyset(&mut only);
    libc::sigaddset(&mut only, linux);
    libc::pthread_sigmask(libc::SIG_UNBLOCK, &only, std::ptr::null_mut());
    libc::raise(linux);
    libc::abort()
}
/// An instruction of a translated program that failed.
#[derive(Clone, Copy)]
pub struct Fault {
    pub signal: c_int,
    pub code: c_int,
    pub address: usize,
    pub write: bool,
}
impl Fault {
    const SENT: c_int = 0x10001; // SI_USER
    /// No fault, but a signal from this or another program.
    pub fn sent(signal: c_int) -> Self {
        Fault { signal, code: Self::SENT, address: 0, write: false }
    }
    pub fn is_sent(&self) -> bool {
        self.code == Self::SENT
    }
}
thread_local!(pub(super) static FAULT: std::cell::Cell<Option<Fault>> = const { std::cell::Cell::new(None) });
impl Fault {
    pub fn of(memory: bool, breakpoint: bool, pc: u64) -> Option<Fault> {
        if memory {
            return FAULT.take();
        }
        Some(Fault { signal: if breakpoint { 5 } else { 4 }, code: 1, address: pc as usize, write: false })
    }
}
/// The handler of a translated program for its own fault, the end of the stack
/// for it, and the signals that were blocked so far.
pub unsafe fn begin_handler(signal: c_int, fault: bool, sp: usize) -> Option<(usize, usize, u32)> {
    let action = &ACTIONS[signal as usize];
    let handler = action.handler.load(Acquire);
    if handler <= 1 {
        return None;
    }
    // A few only: Java, for one, uses faults as part of its normal work.
    static TOLD: AtomicU32 = AtomicU32::new(0);
    if fault && crate::debug() && TOLD.fetch_add(1, Relaxed) < 4 {
        eprintln!("mxe: the program takes care of signal {signal} itself");
        crate::arm64::report();
    }
    let flags = action.flags.load(Relaxed);
    let own = if flags & 0x10 != 0 { 0 } else { 1 << (signal - 1) };
    let mut old = std::mem::zeroed();
    libc::pthread_sigmask(libc::SIG_BLOCK, &set_to_linux(action.mask.load(Relaxed) | own), &mut old);
    let before = set_to_mac(&old);
    if !fault && before >> (signal - 1) & 1 != 0 {
        libc::pthread_sigmask(libc::SIG_SETMASK, &old, std::ptr::null_mut());
        keep(signal);
        return None;
    }
    Some((handler, stack_for(flags, sp), before))
}
pub unsafe fn end_handler(mask: u32) {
    libc::pthread_sigmask(libc::SIG_SETMASK, &set_to_linux(mask), std::ptr::null_mut());
}

// The stack for handlers of a translated program. The host has its own.
thread_local!(pub(super) static STACK: std::cell::Cell<(usize, usize)> = const { std::cell::Cell::new((0, 0)) });

/// Where the stack of a handler with these flags ends, when the program uses `sp`.
fn stack_for(flags: u32, sp: usize) -> usize {
    let (start, size) = STACK.get();
    if flags & 1 != 0 && size != 0 && !(start..start + size).contains(&sp) { start + size } else { sp }
}

/// The other stack for handlers of a translated program: start and size.
pub fn other_stack() -> (usize, usize) {
    STACK.get()
}

thread_local!(pub(super) static WAITING: AtomicU32 = const { AtomicU32::new(0) });

pub fn waiting() -> bool {
    WAITING.with(|w| w.load(Relaxed) != 0)
}
/// Signals that arrived within translated code. Their handlers run between
/// two pieces of it, when the registers belong to the program.
pub unsafe fn deliver_waiting() {
    let mut all = std::mem::zeroed();
    libc::sigfillset(&mut all);
    let mut old = std::mem::zeroed();
    libc::pthread_sigmask(libc::SIG_SETMASK, &all, &mut old);
    let blocked = set_to_mac(&old);
    each_waiting(|signal| {
        let action = &ACTIONS[signal as usize];
        let handler = action.handler.load(Acquire);
        if blocked >> (signal - 1) & 1 != 0 {
            keep(signal);
        } else if handler > 1 {
            // As the kernel does, without the signal and those of the action.
            let block = blocked | action.mask.load(Relaxed) | 1 << (signal - 1);
            libc::pthread_sigmask(libc::SIG_SETMASK, &set_to_linux(block), std::ptr::null_mut());
            let mut info = [0u64; 13];
            put(info.as_mut_ptr() as *mut u8, 0, signal);
            put(info.as_mut_ptr() as *mut u8, 8, Fault::SENT);
            run_translated(signal, handler, info.as_mut_ptr() as *mut u8, blocked);
            libc::pthread_sigmask(libc::SIG_SETMASK, &all, std::ptr::null_mut());
        }
        true
    });
    libc::pthread_sigmask(libc::SIG_SETMASK, &old, std::ptr::null_mut());
}
/// Blocked since it arrived, by its own handler above all: the kernel keeps it.
unsafe fn keep(signal: c_int) {
    if let Some(linux) = to_linux(signal) {
        libc::pthread_kill(libc::pthread_self(), linux);
    }
}
/// Hands over each signal that arrived within translated code. `start` tells
/// whether the program has a handler for it.
pub unsafe fn each_waiting(mut start: impl FnMut(c_int) -> bool) {
    let waiting = WAITING.with(|w| w.swap(0, Relaxed));
    if waiting & 1 != 0 {
        eprint!("{}", crate::arm64::whereabouts());
    }
    for signal in (1..32).filter(|n| waiting >> n & 1 != 0) {
        start(signal);
    }
}

pub(super) unsafe fn run_translated(signal: c_int, handler: usize, info: *mut u8, mask: u32) {
    let flags = ACTIONS[signal as usize].flags.load(Relaxed);
    let on = |sp| stack_for(flags, sp);
    if flags & SIGINFO == 0 {
        crate::arm64::call_on(on, handler, &[signal as usize]);
        return;
    }
    // Exception state (16 bytes), thread state (272), vectors.
    let mut machine = [0u64; 2 + 34 + 66];
    machine[2..35].copy_from_slice(&crate::arm64::registers());
    let mut user = [0u64; 8];
    let u = user.as_mut_ptr() as *mut u8;
    put(u, 4, mask);
    put(u, 40, std::mem::size_of_val(&machine));
    put(u, 48, machine.as_mut_ptr() as usize);
    crate::arm64::call_on(on, handler, &[signal as usize, info as usize, u as usize]);
}

/// With MXE_DEBUG, SIGPWR shows where all threads of a translated program are,
/// which goes on after it.
pub(super) unsafe extern "C" fn look(signal: c_int, info: *mut libc::siginfo_t) {
    let own = libc::gettid();
    if (*info).si_code != libc::SI_TKILL {
        for task in std::fs::read_dir("/proc/self/task").into_iter().flatten().flatten() {
            if let Some(tid) = task.file_name().to_str().and_then(|t| t.parse::<c_int>().ok()).filter(|t| *t != own) {
                libc::syscall(libc::SYS_tgkill, libc::getpid(), tid, signal);
            }
        }
    }
    if crate::arm64::waits_outside() {
        eprint!("{}", crate::arm64::whereabouts());
    } else if crate::arm64::active() && crate::arm64::interrupt() {
        WAITING.with(|w| w.fetch_or(1, Relaxed));
    }
}

/// Shows all threads once, for a program that stands still.
pub fn look_after(seconds: u64) {
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(seconds));
        unsafe { libc::kill(libc::getpid(), libc::SIGPWR) };
        eprint!("{}{}", crate::sys::port::overview(), crate::sys::kqueue::overview());
        std::thread::sleep(std::time::Duration::from_secs(3));
        eprint!("{}", crate::sys::kqueue::overview());
    });
}
