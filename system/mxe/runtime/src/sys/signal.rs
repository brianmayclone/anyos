//! Signals. One native handler translates numbers and structures.
use super::{errno, exception, get, put};
use std::ffi::{c_int, c_void};
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering::*};

#[cfg(target_arch = "aarch64")]
mod native;
#[cfg(target_arch = "aarch64")]
use native::{fault, raise_native};
#[cfg(target_arch = "aarch64")]
pub use native::{answer_looks, look_after};
#[cfg(target_arch = "x86_64")]
mod translated;
#[cfg(target_arch = "x86_64")]
pub use translated::{begin_handler, deliver_waiting, each_waiting, end_by_fault, end_handler, look_after, other_stack, waiting, Fault};
#[cfg(target_arch = "x86_64")]
use translated::{look, run_translated, FAULT, STACK, WAITING};

/// macOS number by Linux number, 0 when there is no counterpart.
const MAC: [u8; 32] = [
    0, 1, 2, 3, 4, 5, 6, 10, 8, 9, 30, 11, 31, 13, 14, 15, 0, 20, 19, 17, 18, 21, 22, 16, 24, 25,
    26, 27, 28, 23, 0, 12,
];

pub fn to_mac(linux: c_int) -> c_int {
    MAC.get(linux as usize).map_or(0, |&m| m as c_int)
}
pub fn to_linux(mac: c_int) -> Option<c_int> {
    // SIGEMT and SIGINFO have no counterpart. Real-time signals stand in.
    match mac {
        0 => Some(0),
        7 => Some(40),
        29 => Some(41),
        _ => MAC.iter().position(|&m| m as c_int == mac).map(|l| l as c_int),
    }
}
fn number(linux: c_int) -> c_int {
    match linux {
        40 => 7,
        41 => 29,
        n => to_mac(n),
    }
}

pub unsafe extern "C" fn strsignal(mac: c_int) -> *const std::ffi::c_char {
    match mac {
        7 => c"EMT trap".as_ptr(),
        29 => c"Information request".as_ptr(),
        _ => libc::strsignal(to_linux(mac).filter(|_| (1..32).contains(&mac)).unwrap_or(-1)),
    }
}

pub fn set_to_linux(mac: u32) -> libc::sigset_t {
    unsafe {
        let mut set = std::mem::zeroed();
        libc::sigemptyset(&mut set);
        for n in (1..32).filter(|n| mac >> (n - 1) & 1 != 0) {
            if let Some(l) = to_linux(n) {
                libc::sigaddset(&mut set, l);
            }
        }
        set
    }
}
pub fn set_to_mac(linux: &libc::sigset_t) -> u32 {
    (1..32)
        .filter(|&n| to_linux(n).is_some_and(|l| unsafe { libc::sigismember(linux, l) } == 1))
        .fold(0, |set, n| set | 1 << (n - 1))
}

struct Action {
    handler: AtomicUsize,
    mask: AtomicU32,
    flags: AtomicU32,
}
static ACTIONS: [Action; 32] =
    [const { Action { handler: AtomicUsize::new(0), mask: AtomicU32::new(0), flags: AtomicU32::new(0) } }; 32];

const FLAGS: &[(u32, u32)] = &[
    (0x1, libc::SA_ONSTACK as u32),
    (0x2, libc::SA_RESTART as u32),
    (0x4, libc::SA_RESETHAND as u32),
    (0x8, libc::SA_NOCLDSTOP as u32),
    (0x10, libc::SA_NODEFER as u32),
    (0x20, libc::SA_NOCLDWAIT as u32),
];
const SIGINFO: u32 = 0x40;

#[cfg(target_arch = "x86_64")]
/// Register order of the macOS thread state and its Linux counterpart.
const REGISTERS: [(usize, c_int); 18] = [
    (0, libc::REG_RAX), (1, libc::REG_RBX), (2, libc::REG_RCX), (3, libc::REG_RDX),
    (4, libc::REG_RDI), (5, libc::REG_RSI), (6, libc::REG_RBP), (7, libc::REG_RSP),
    (8, libc::REG_R8), (9, libc::REG_R9), (10, libc::REG_R10), (11, libc::REG_R11),
    (12, libc::REG_R12), (13, libc::REG_R13), (14, libc::REG_R14), (15, libc::REG_R15),
    (16, libc::REG_RIP), (17, libc::REG_EFL),
];

unsafe extern "C" fn deliver(linux: c_int, info: *mut libc::siginfo_t, context: *mut c_void) {
    let signal = number(linux);
    let action = &ACTIONS[signal as usize & 31];
    let handler = action.handler.load(Acquire);
    let own_fault = FAULTS.contains(&linux) && (*info).si_code > 0;
    #[cfg(target_arch = "x86_64")]
    if own_fault && crate::arm64::active() && crate::arm64::tags::handled(linux, &mut (*(context as *mut libc::ucontext_t)).uc_mcontext.gregs) {
        return;
    }
    if handler <= 1 && !(own_fault && exception::wanted(signal)) {
        if handler == 0 && FAULTS.contains(&linux) {
            // Only caught for the ports of another thread.
            end_by(linux);
            if !own_fault {
                libc::raise(linux);
            }
        }
        return;
    }
    if own_fault && crate::debug() {
        let interrupted = &*(context as *mut libc::ucontext_t);
        let address = (*info).si_addr() as usize;
        if crate::arm64::active() {
            #[cfg(target_arch = "x86_64")]
            {
                let registers = &interrupted.uc_mcontext.gregs;
                crate::arm64::report_host(linux, address, registers[libc::REG_RIP as usize] as usize, registers[libc::REG_RSP as usize] as usize);
            }
        } else {
            eprintln!("mxe: signal {linux} at address {address:#x}");
            super::extra::tell_calls_from("signal", &Link::native(interrupted).frame);
        }
    }
    #[cfg(target_arch = "x86_64")]
    if crate::arm64::active() && crate::arm64::interrupt() {
        if own_fault {
            let registers = &mut (*(context as *mut libc::ucontext_t)).uc_mcontext.gregs;
            let mut ip = registers[libc::REG_RIP as usize] as u64;
            if crate::arm64::fault(&mut ip) {
                let write = registers[libc::REG_ERR as usize] & 2 != 0;
                registers[libc::REG_RIP as usize] = ip as i64;
                FAULT.set(Some(Fault { signal, code: (*info).si_code, address: (*info).si_addr() as usize, write }));
            } else {
                // Within the host. The registers of the program are not known here.
                fault(linux, info, context);
            }
        } else {
            WAITING.with(|w| w.fetch_or(1 << signal, Relaxed));
        }
        return;
    }
    let saved = *libc::__errno_location();
    let context = &mut *(context as *mut libc::ucontext_t);
    if own_fault && exception::wanted(signal) {
        let handled = raise_native(signal, info, context);
        *libc::__errno_location() = saved;
        if handled {
            return;
        }
        if handler <= 1 {
            return end_by(linux);
        }
    }

    let mut mac_info = [0u64; 13];
    let i = mac_info.as_mut_ptr() as *mut u8;
    put(i, 0, signal);
    let code = (*info).si_code;
    let from_kernel = code > 0;
    put(i, 8, if from_kernel { code } else { 0x10001 }); // SI_USER
    match linux {
        libc::SIGSEGV | libc::SIGBUS | libc::SIGILL | libc::SIGFPE | libc::SIGTRAP if from_kernel => {
            put(i, 24, (*info).si_addr() as usize);
        }
        libc::SIGCHLD => {
            put(i, 12, (*info).si_pid());
            put(i, 16, (*info).si_uid());
            put(i, 20, (*info).si_status());
        }
        _ => {
            put(i, 12, (*info).si_pid());
            put(i, 16, (*info).si_uid());
        }
    }

    #[cfg(target_arch = "x86_64")]
    if crate::arm64::active() {
        run_translated(signal, handler, i, set_to_mac(&context.uc_sigmask));
        *libc::__errno_location() = saved;
        return;
    }

    #[cfg(target_arch = "aarch64")]
    native::invoke(signal, handler, action.flags.load(Relaxed) & SIGINFO != 0, i, context);
    #[cfg(target_arch = "x86_64")]
    {
        // Exception state (16 bytes), thread state, floating-point state.
        let mut machine = [0u64; 2 + 21 + 66];
        let m = machine.as_mut_ptr() as *mut u8;
        let link = Link::native(context);
        let registers = &mut context.uc_mcontext.gregs;
        put(m, 0, registers[libc::REG_TRAPNO as usize] as u16);
        put(m, 4, registers[libc::REG_ERR as usize] as u32);
        put(m, 8, registers[libc::REG_CR2 as usize]);
        for (slot, register) in REGISTERS {
            machine[2 + slot] = registers[register as usize] as u64;
        }
        machine[2 + 18] = 0x2b;
        let mut user = [0u64; 8];
        let u = user.as_mut_ptr() as *mut u8;
        let mask = set_to_mac(&context.uc_sigmask);
        put(u, 4, mask);
        put(u, 8, context.uc_stack.ss_sp as usize);
        put(u, 16, context.uc_stack.ss_size);
        put(u, 40, std::mem::size_of_val(&machine));
        put(u, 48, m as usize);

        if action.flags.load(Relaxed) & SIGINFO != 0 {
            let f: Handler = std::mem::transmute(handler);
            mxe_run_handler(f, signal, i, u, &link);
            // The handler may continue somewhere else.
            for (slot, register) in REGISTERS {
                registers[register as usize] = std::ptr::read_volatile(&machine[2 + slot]) as i64;
            }
            let new_mask: u32 = std::ptr::read_volatile(u.add(4) as *const u32);
            if new_mask != mask {
                context.uc_sigmask = set_to_linux(new_mask);
            }
        } else {
            let f: Handler = std::mem::transmute(handler);
            mxe_run_handler(f, signal, i, u, &link);
        }
    }
    *libc::__errno_location() = saved;
}

type Handler = unsafe extern "C" fn(c_int, *mut u8, *mut u8);
/// Joins the calls of a handler with those that the signal interrupted, so that
/// a program can tell where it failed. `frame` looks like the start of a function.
#[repr(C)]
pub struct Link {
    mark: usize,
    sp: usize,
    pub frame: [usize; 2],
}
const MARK: usize = 0x4d58_4520_5349_474e;
impl Link {
    /// Stack pointer, frame and address of the interrupted code.
    pub fn new(sp: usize, frame: usize, ip: usize) -> Link {
        Link { mark: MARK, sp, frame: [frame, ip] }
    }
    #[cfg(target_arch = "x86_64")]
    fn native(context: &libc::ucontext_t) -> Link {
        let at = |register: c_int| context.uc_mcontext.gregs[register as usize] as usize;
        Link::new(at(libc::REG_RSP), at(libc::REG_RBP), at(libc::REG_RIP))
    }
    #[cfg(target_arch = "aarch64")]
    fn native(context: &libc::ucontext_t) -> Link {
        let m = &context.uc_mcontext;
        Link::new(m.sp as usize, m.regs[29] as usize, m.pc as usize)
    }
}
/// The stack pointer of the interrupted code, if `frame` belongs to a `Link`.
pub unsafe fn interrupted(frame: *const usize) -> Option<usize> {
    (*frame.sub(2) == MARK).then(|| *frame.sub(1))
}
extern "C" {
    fn mxe_run_handler(f: Handler, signal: c_int, info: *mut u8, context: *mut u8, link: *const Link);
}
#[cfg(target_arch = "x86_64")]
std::arch::global_asm!(
    ".globl mxe_run_handler",
    "mxe_run_handler:",
    "push rbp",
    "mov rax, rdi",
    "mov edi, esi",
    "mov rsi, rdx",
    "mov rdx, rcx",
    "lea rbp, [r8 + 16]",
    "call rax",
    "pop rbp",
    "ret",
);

const FAULTS: [c_int; 5] = [libc::SIGSEGV, libc::SIGBUS, libc::SIGILL, libc::SIGFPE, libc::SIGTRAP];

/// The signal ends the process when it comes again.
unsafe fn end_by(linux: c_int) {
    if crate::debug() {
        eprintln!("mxe: nobody took care of signal {linux}");
    }
    libc::signal(linux, libc::SIG_DFL);
}
/// The memory around an address: the area with it, and those next to it.
fn around(address: usize) -> String {
    let maps = std::fs::read_to_string("/proc/self/maps").unwrap_or_default();
    let end = |line: &str| line.split(['-', ' ']).nth(1).and_then(|n| usize::from_str_radix(n, 16).ok()).unwrap_or(0);
    let lines: Vec<&str> = maps.lines().collect();
    let at = lines.partition_point(|line| end(line) <= address);
    lines[at.saturating_sub(2).min(lines.len())..(at + 2).min(lines.len())].iter().map(|line| format!("mxe:   memory {line}\n")).collect::<String>() + &super::areas::about(address)
}
/// Catches the faults of a program that has no handlers for them.
pub fn catch_faults() {
    for linux in FAULTS {
        if ACTIONS[number(linux) as usize & 31].handler.load(Acquire) <= 1 {
            unsafe {
                let mut native: libc::sigaction = std::mem::zeroed();
                native.sa_sigaction = deliver as *const () as usize;
                native.sa_flags = libc::SA_SIGINFO | if crate::arm64::active() { 0 } else { libc::SA_ONSTACK };
                libc::sigaction(linux, &native, std::ptr::null_mut());
            }
        }
    }
}
#[cfg(target_arch = "x86_64")]
/// A fault of Intel code as a message to the port of the thread.
unsafe fn raise_native(signal: c_int, info: *const libc::siginfo_t, context: &mut libc::ucontext_t) -> bool {
    const THREAD_STATE: c_int = 4;
    const FLOAT_STATE: c_int = 5;
    let mut words = [0u64; 21];
    for (slot, register) in REGISTERS {
        words[slot] = context.uc_mcontext.gregs[register as usize] as u64;
    }
    words[18] = 0x2b;
    // Both systems have the form of FXSAVE there, macOS between other words.
    // Their pointer follows the registers, musl gives it no name.
    let floats = *context.uc_mcontext.gregs.as_ptr().add(23).cast::<*mut u32>();
    let mut all = vec![0u32; 131];
    if !floats.is_null() {
        std::ptr::copy_nonoverlapping(floats, all.as_mut_ptr().add(2), 128);
    }
    let mut state = exception::State {
        registers: (THREAD_STATE, words.iter().flat_map(|w| [*w as u32, (*w >> 32) as u32]).collect()),
        floats: (FLOAT_STATE, all),
    };
    if !exception::raise(signal, (*info).si_code, (*info).si_addr() as usize, 0, &mut state) {
        return false;
    }
    let new = &state.registers.1;
    for (slot, register) in REGISTERS {
        context.uc_mcontext.gregs[register as usize] = (new[slot * 2] as u64 | (new[slot * 2 + 1] as u64) << 32) as i64;
    }
    if !floats.is_null() {
        // The bytes after the registers belong to Linux.
        std::ptr::copy_nonoverlapping(state.floats.1.as_ptr().add(2), floats, 104);
    }
    true
}

/// A program that has no handler of its own tells where it failed.
pub fn report_faults() {
    unsafe {
        let mut action: libc::sigaction = std::mem::zeroed();
        action.sa_sigaction = fault as *const () as usize;
        action.sa_flags = libc::SA_SIGINFO | libc::SA_NODEFER;
        for signal in [libc::SIGSEGV, libc::SIGBUS, libc::SIGILL, libc::SIGFPE] {
            libc::sigaction(signal, &action, std::ptr::null_mut());
        }
    }
}
#[cfg(target_arch = "x86_64")]
/// An access of an ARM64 program through a marked address ends with a single step.
pub fn catch_steps() {
    unsafe {
        let mut action: libc::sigaction = std::mem::zeroed();
        action.sa_sigaction = fault as *const () as usize;
        action.sa_flags = libc::SA_SIGINFO | libc::SA_NODEFER;
        libc::sigaction(libc::SIGTRAP, &action, std::ptr::null_mut());
    }
}
#[cfg(target_arch = "x86_64")]
/// With MXE_DEBUG, SIGPWR asks a thread what it is doing.
pub fn answer_looks() {
    unsafe {
        let mut action: libc::sigaction = std::mem::zeroed();
        action.sa_sigaction = look as *const () as usize;
        action.sa_flags = libc::SA_SIGINFO | libc::SA_RESTART;
        libc::sigaction(libc::SIGPWR, &action, std::ptr::null_mut());
    }
}
/// Two words of the own memory, if they can be read.
unsafe fn two_words(at: usize) -> Option<[usize; 2]> {
    let mut words = [0usize; 2];
    let here = libc::iovec { iov_base: words.as_mut_ptr().cast(), iov_len: 16 };
    let there = libc::iovec { iov_base: at as *mut c_void, iov_len: 16 };
    (libc::process_vm_readv(libc::getpid(), &here, 1, &there, 1, 0) == 16).then_some(words)
}
#[cfg(target_arch = "x86_64")]
/// What the functions of Intel code return to, the last one first. The stack may be damaged.
unsafe fn native_calls(registers: &[i64]) -> String {
    let show = |back: usize| format!("mxe:   called from {}\n", crate::arm64::place(back));
    let mut text = String::new();
    // A function that has no frame yet, such as a leaf, returns to what lies on top.
    if let Some([top, _]) = two_words(registers[libc::REG_RSP as usize] as usize) {
        if crate::dyld::describe(top).is_some() {
            text += &show(top);
        }
    }
    let mut frame = registers[libc::REG_RBP as usize] as usize;
    for _ in 0..40 {
        let Some([next, back]) = two_words(frame).filter(|words| words[1] != 0) else { break };
        text += &show(back);
        if next <= frame {
            break;
        }
        frame = next;
    }
    text
}
#[cfg(target_arch = "x86_64")]
unsafe extern "C" fn fault(linux: c_int, info: *mut libc::siginfo_t, context: *mut c_void) {
    if (*info).si_code > 0 && crate::arm64::active() && crate::arm64::tags::handled(linux, &mut (*(context as *mut libc::ucontext_t)).uc_mcontext.gregs) {
        return;
    }
    let registers = &mut (*(context as *mut libc::ucontext_t)).uc_mcontext.gregs;
    let mut ip = registers[libc::REG_RIP as usize] as u64;
    let address = (*info).si_addr() as usize;
    if (*info).si_code > 0 && crate::arm64::fault(&mut ip) {
        // Translated code stops with its registers, and arm64.rs reports them.
        let write = registers[libc::REG_ERR as usize] & 2 != 0;
        registers[libc::REG_RIP as usize] = ip as i64;
        FAULT.set(Some(Fault { signal: number(linux), code: (*info).si_code, address, write }));
        return;
    }
    crate::report::tell(&format!("mxe: the program was stopped by signal {linux} at address {address:#x} in {}\n", crate::arm64::place(ip as usize)));
    if crate::arm64::active() {
        crate::arm64::report();
    } else {
        crate::report::tell(&native_calls(registers));
    }
    // The instruction runs again and ends the process.
    libc::signal(linux, libc::SIG_DFL);
}

pub unsafe extern "C" fn sigaction(signal: c_int, new: *const u8, old: *mut u8) -> c_int {
    let Some(linux) = (1..32).contains(&signal).then(|| to_linux(signal)).flatten() else {
        return errno::fail(libc::EINVAL);
    };
    let action = &ACTIONS[signal as usize];
    let previous = (action.handler.load(Acquire), action.mask.load(Relaxed), action.flags.load(Relaxed));
    let mut inherited = None;
    if !old.is_null() && previous.0 == 0 {
        // Ignored signals survive exec without appearing in the table.
        let mut current: libc::sigaction = std::mem::zeroed();
        libc::sigaction(linux, std::ptr::null(), &mut current);
        inherited = (current.sa_sigaction == libc::SIG_IGN).then_some(1);
    }
    if !new.is_null() {
        let (handler, mask, flags): (usize, u32, u32) = (get(new, 0), get(new, 8), get(new, 12));
        let mut native: libc::sigaction = std::mem::zeroed();
        native.sa_mask = set_to_linux(mask);
        native.sa_flags = super::bits(flags, FLAGS) as c_int;
        if crate::arm64::active() {
            native.sa_flags &= !libc::SA_ONSTACK;
        }
        native.sa_sigaction = match handler {
            0 if crate::debug() && matches!(linux, libc::SIGSEGV | libc::SIGBUS | libc::SIGILL | libc::SIGFPE) => {
                native.sa_flags |= libc::SA_SIGINFO | libc::SA_NODEFER;
                fault as *const () as usize
            }
            0 | 1 if exception::used() && FAULTS.contains(&linux) => {
                native.sa_flags |= libc::SA_SIGINFO;
                deliver as *const () as usize
            }
            0 => libc::SIG_DFL,
            1 => libc::SIG_IGN,
            _ => {
                native.sa_flags |= libc::SA_SIGINFO;
                deliver as unsafe extern "C" fn(c_int, *mut libc::siginfo_t, *mut c_void) as usize
            }
        };
        action.mask.store(mask, Relaxed);
        action.flags.store(flags, Relaxed);
        action.handler.store(handler, Release);
        if libc::sigaction(linux, &native, std::ptr::null_mut()) != 0 {
            action.handler.store(previous.0, Release);
            return -1;
        }
    }
    if !old.is_null() {
        put(old, 0, inherited.unwrap_or(previous.0));
        put(old, 8, previous.1);
        put(old, 12, previous.2);
    }
    0
}

pub unsafe extern "C" fn signal(signal: c_int, handler: usize) -> usize {
    let mut new = [0u8; 16];
    let mut old = [0u8; 16];
    put(new.as_mut_ptr(), 0, handler);
    put(new.as_mut_ptr(), 12, 2u32); // SA_RESTART
    if sigaction(signal, new.as_ptr(), old.as_mut_ptr()) != 0 { usize::MAX } else { get(old.as_ptr(), 0) }
}

unsafe fn change_mask(how: c_int, new: *const u32, old: *mut u32) -> c_int {
    let how = match how {
        1 => libc::SIG_BLOCK,
        2 => libc::SIG_UNBLOCK,
        _ => libc::SIG_SETMASK,
    };
    let set = (!new.is_null()).then(|| set_to_linux(*new));
    let mut previous = std::mem::zeroed();
    let r = libc::pthread_sigmask(how, set.as_ref().map_or(std::ptr::null(), |s| s), &mut previous);
    if r == 0 && !old.is_null() {
        *old = set_to_mac(&previous);
    }
    r
}
pub unsafe extern "C" fn pthread_sigmask(how: c_int, new: *const u32, old: *mut u32) -> c_int {
    errno::returned(change_mask(how, new, old))
}
pub unsafe extern "C" fn sigprocmask(how: c_int, new: *const u32, old: *mut u32) -> c_int {
    match change_mask(how, new, old) {
        0 => 0,
        e => errno::fail(e),
    }
}
pub unsafe extern "C" fn sigsuspend(mask: *const u32) -> c_int {
    libc::sigsuspend(&set_to_linux(*mask))
}
pub unsafe extern "C" fn sigpending(out: *mut u32) -> c_int {
    let mut set = std::mem::zeroed();
    let r = libc::sigpending(&mut set);
    *out = set_to_mac(&set);
    r
}
pub unsafe extern "C" fn sigwait(set: *const u32, out: *mut c_int) -> c_int {
    let mut linux = 0;
    let r = libc::sigwait(&set_to_linux(*set), &mut linux);
    *out = number(linux);
    errno::returned(r)
}

pub unsafe extern "C" fn sigemptyset(set: *mut u32) -> c_int {
    *set = 0;
    0
}
pub unsafe extern "C" fn sigfillset(set: *mut u32) -> c_int {
    *set = !0;
    0
}
fn bit(signal: c_int) -> Option<u32> {
    (1..=32).contains(&signal).then(|| 1 << (signal - 1))
}
pub unsafe extern "C" fn sigaddset(set: *mut u32, signal: c_int) -> c_int {
    bit(signal).map_or_else(|| errno::fail(libc::EINVAL), |b| { *set |= b; 0 })
}
pub unsafe extern "C" fn sigdelset(set: *mut u32, signal: c_int) -> c_int {
    bit(signal).map_or_else(|| errno::fail(libc::EINVAL), |b| { *set &= !b; 0 })
}
pub unsafe extern "C" fn sigismember(set: *const u32, signal: c_int) -> c_int {
    bit(signal).map_or_else(|| errno::fail(libc::EINVAL), |b| (*set & b != 0) as c_int)
}

/// `stack_t` is pointer, size, flags on macOS and pointer, flags, size here.
pub unsafe extern "C" fn sigaltstack(new: *const u8, old: *mut u8) -> c_int {
    const DISABLE: i32 = 4;
    #[cfg(target_arch = "x86_64")]
    if crate::arm64::active() {
        let (start, size) = STACK.get();
        if !new.is_null() {
            let on = get::<i32>(new, 16) & DISABLE == 0;
            STACK.set(if on { (get(new, 0), get(new, 8)) } else { (0, 0) });
        }
        if !old.is_null() {
            put(old, 0, start);
            put(old, 8, size);
            // 1: a handler runs on it right now.
            let used = (start..start + size).contains(&(crate::arm64::registers()[31] as usize));
            put(old, 16, if size == 0 { DISABLE } else { used as i32 });
        }
        return 0;
    }
    let stack = (!new.is_null()).then(|| {
        let disable = get::<i32>(new, 16) & DISABLE != 0;
        libc::stack_t {
            ss_sp: get(new, 0),
            ss_size: get(new, 8),
            ss_flags: if disable { libc::SS_DISABLE } else { 0 },
        }
    });
    let mut previous = std::mem::zeroed::<libc::stack_t>();
    let r = libc::sigaltstack(stack.as_ref().map_or(std::ptr::null(), |s| s), &mut previous);
    if r == 0 && !old.is_null() {
        put(old, 0, previous.ss_sp);
        put(old, 8, previous.ss_size);
        let flags = if previous.ss_flags & libc::SS_DISABLE != 0 { DISABLE } else { 0 };
        put(old, 16, flags | previous.ss_flags & 1);
    }
    r
}

pub unsafe extern "C" fn kill(pid: c_int, signal: c_int) -> c_int {
    to_linux(signal).map_or_else(|| errno::fail(libc::EINVAL), |s| libc::kill(pid, s))
}
pub unsafe extern "C" fn killpg(group: c_int, signal: c_int) -> c_int {
    to_linux(signal).map_or_else(|| errno::fail(libc::EINVAL), |s| libc::killpg(group, s))
}
pub unsafe extern "C" fn raise(signal: c_int) -> c_int {
    to_linux(signal).map_or_else(|| errno::fail(libc::EINVAL), |s| libc::raise(s))
}
