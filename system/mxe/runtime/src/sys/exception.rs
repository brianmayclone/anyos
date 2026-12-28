//! Faults as messages to a port, which a thread asks for with
//! `thread_set_exception_ports`. SpiderMonkey needs this for WebAssembly. The
//! thread waits while the receiver reads and changes its registers. The ports of
//! the whole process are only kept and told: they belong to programs that
//! report crashes, and the report of a crash is made by MXE.
use super::port::{mach_msg, mig_get_reply_port, RECEIVE};
use super::{get, put, signal};
use std::cell::Cell;
use std::ffi::c_int;
use std::sync::atomic::{AtomicBool, Ordering::*};
use std::sync::Mutex;

const FAILURE: c_int = 5;
const INVALID_ARGUMENT: c_int = 4;
/// Exceptions have small numbers, a mask has the bit with that number.
const KINDS: usize = 14;
const BAD_ACCESS: usize = 1;
/// The message names the thread and the process.
const DEFAULT: u32 = 1;
const LONG_CODES: u32 = 0x8000_0000;

#[derive(Clone, Copy)]
struct Target {
    port: u32,
    behavior: u32,
    flavor: c_int,
}
thread_local!(static TARGETS: Cell<[Option<Target>; KINDS]> = const { Cell::new([None; KINDS]) });
static USED: AtomicBool = AtomicBool::new(false);

/// The registers of a thread that waits, as `thread_get_state` hands them out.
pub struct State {
    pub registers: (c_int, Vec<u32>),
    pub floats: (c_int, Vec<u32>),
}
static STOPPED: Mutex<Vec<(u32, State)>> = Mutex::new(Vec::new());

fn stopped() -> std::sync::MutexGuard<'static, Vec<(u32, State)>> {
    STOPPED.lock().unwrap_or_else(|e| e.into_inner())
}
fn kind(signal: c_int) -> Option<usize> {
    Some(match signal {
        10 | 11 => BAD_ACCESS,
        4 => 2,
        8 => 3,
        5 => 6,
        _ => return None,
    })
}
/// Whether some thread wants messages, so that faults have to be caught.
pub fn used() -> bool {
    USED.load(Relaxed)
}
fn target(signal: c_int) -> Option<Target> {
    TARGETS.get()[kind(signal).filter(|_| used())?]
}
/// Whether this thread wants a message for this signal of macOS.
pub fn wanted(signal: c_int) -> bool {
    target(signal).is_some()
}

/// Tells the port about a fault of this thread. True if the receiver took care
/// of it: the thread goes on with what is in `state` then.
pub unsafe fn raise(signal: c_int, code: c_int, address: usize, word: u32, state: &mut State) -> bool {
    let (Some(kind), Some(target)) = (kind(signal), target(signal)) else { return false };
    let own = libc::gettid() as u32;
    let taken = State {
        registers: (state.registers.0, std::mem::take(&mut state.registers.1)),
        floats: (state.floats.0, std::mem::take(&mut state.floats.1)),
    };
    stopped().push((own, taken));
    let handled = ask(kind, target, own, if kind == BAD_ACCESS { [code as i64, address as i64] } else { [1, word as i64] });
    let mut all = stopped();
    if let Some(at) = all.iter().position(|(thread, _)| *thread == own) {
        *state = all.swap_remove(at).1;
    }
    handled
}
unsafe fn ask(kind: usize, target: Target, own: u32, code: [i64; 2]) -> bool {
    const PORT: u32 = 19; // copy a right to send
    const ANSWER: u32 = 21; // make a right to send once
    let mut message = [0u32; 64];
    let m = message.as_mut_ptr().cast::<u8>();
    let reply = mig_get_reply_port();
    let long = target.behavior & LONG_CODES != 0;
    let size = if long { 84 } else { 76 };
    put(m, 0, 0x8000_0000 | ANSWER << 8 | PORT);
    put(m, 4, size as u32);
    put(m, 8, target.port);
    put(m, 12, reply);
    put(m, 20, if long { 2405u32 } else { 2401 });
    put(m, 24, 2u32);
    for (at, name) in [(28, own), (40, super::mach::TASK_SELF)] {
        put(m, at, name);
        put(m, at + 8, PORT << 16);
    }
    put(m, 52, 1u64 << 32); // little endian, as all messages between programs
    put(m, 60, kind as u32);
    put(m, 64, 2u32);
    for (i, c) in code.into_iter().enumerate() {
        if long {
            put(m, 68 + i * 8, c);
        } else {
            put(m, 68 + i * 4, c as i32);
        }
    }
    const SEND: c_int = 1;
    let r = mach_msg(m, SEND | RECEIVE, size as u32, std::mem::size_of_val(&message) as u32, reply, 0, 0);
    r == 0 && get::<c_int>(m, 32) == 0
}

pub unsafe extern "C" fn thread_set_exception_ports(thread: u32, mask: u32, port: u32, behavior: u32, flavor: c_int) -> c_int {
    // Those with the registers in the message are not known.
    if thread != libc::gettid() as u32 || port != 0 && behavior & !LONG_CODES != DEFAULT {
        return FAILURE;
    }
    let mut all = TARGETS.get();
    for (kind, t) in all.iter_mut().enumerate().filter(|(kind, _)| mask >> kind & 1 != 0) {
        // The other kinds never happen here.
        *t = (port != 0 && matches!(kind, 1 | 2 | 3 | 6)).then_some(Target { port, behavior, flavor });
    }
    TARGETS.set(all);
    if port != 0 {
        USED.store(true, SeqCst);
        signal::catch_faults();
    }
    0
}
/// Writes the ports of the kinds in `mask` to the lists of the caller.
unsafe fn tell(all: &[Option<Target>; KINDS], mask: u32, masks: *mut u32, count: *mut u32, ports: *mut u32, behaviors: *mut u32, flavors: *mut c_int) {
    let found = all.iter().enumerate().filter_map(|(kind, t)| t.filter(|_| mask >> kind & 1 != 0).map(|t| (kind, t)));
    let mut n = 0;
    for (kind, t) in found.take(*count as usize) {
        *masks.add(n) = 1 << kind;
        *ports.add(n) = t.port;
        *behaviors.add(n) = t.behavior;
        *flavors.add(n) = t.flavor;
        n += 1;
    }
    *count = n as u32;
}
pub unsafe extern "C" fn thread_get_exception_ports(
    thread: u32, mask: u32, masks: *mut u32, count: *mut u32, ports: *mut u32, behaviors: *mut u32, flavors: *mut c_int,
) -> c_int {
    if thread != libc::gettid() as u32 {
        return FAILURE;
    }
    tell(&TARGETS.get(), mask, masks, count, ports, behaviors, flavors);
    0
}

static OF_PROCESS: Mutex<[Option<Target>; KINDS]> = Mutex::new([None; KINDS]);
/// The locks that a fork holds, see `fork`.
pub fn try_hold(held: &mut Vec<super::fork::Held>) -> Option<()> {
    held.push(super::fork::try_hold(&STOPPED)?);
    held.push(super::fork::try_hold(&OF_PROCESS)?);
    Some(())
}

pub unsafe extern "C" fn task_set_exception_ports(task: u32, mask: u32, port: u32, behavior: u32, flavor: c_int) -> c_int {
    if task != super::mach::TASK_SELF {
        return FAILURE;
    }
    let mut all = OF_PROCESS.lock().unwrap_or_else(|e| e.into_inner());
    for (_, t) in all.iter_mut().enumerate().filter(|(kind, _)| mask >> kind & 1 != 0) {
        *t = (port != 0).then_some(Target { port, behavior, flavor });
    }
    0
}
pub unsafe extern "C" fn task_get_exception_ports(
    task: u32, mask: u32, masks: *mut u32, count: *mut u32, ports: *mut u32, behaviors: *mut u32, flavors: *mut c_int,
) -> c_int {
    if task != super::mach::TASK_SELF {
        return FAILURE;
    }
    tell(&OF_PROCESS.lock().unwrap_or_else(|e| e.into_inner()), mask, masks, count, ports, behaviors, flavors);
    0
}
/// Sets the ports and tells those before.
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn task_swap_exception_ports(
    task: u32, mask: u32, port: u32, behavior: u32, flavor: c_int, masks: *mut u32, count: *mut u32, ports: *mut u32, behaviors: *mut u32, flavors: *mut c_int,
) -> c_int {
    match task_get_exception_ports(task, mask, masks, count, ports, behaviors, flavors) {
        0 => task_set_exception_ports(task, mask, port, behavior, flavor),
        failed => failed,
    }
}

/// Only threads that wait for the answer to a fault show their registers.
unsafe fn with_state(thread: u32, flavor: c_int, count: u32, f: impl FnOnce(&mut Vec<u32>)) -> c_int {
    let mut all = stopped();
    let Some((_, state)) = all.iter_mut().find(|(t, _)| *t == thread) else { return FAILURE };
    let part = [&mut state.registers, &mut state.floats].into_iter().find(|part| part.0 == flavor);
    match part {
        Some((_, words)) if count as usize >= words.len() => {
            f(words);
            0
        }
        _ => INVALID_ARGUMENT,
    }
}
pub unsafe extern "C" fn thread_get_state(thread: u32, flavor: c_int, out: *mut u32, count: *mut u32) -> c_int {
    with_state(thread, flavor, *count, |words| {
        std::ptr::copy_nonoverlapping(words.as_ptr(), out, words.len());
        *count = words.len() as u32;
    })
}
pub unsafe extern "C" fn thread_set_state(thread: u32, flavor: c_int, new: *const u32, count: u32) -> c_int {
    with_state(thread, flavor, count, |words| std::ptr::copy_nonoverlapping(new, words.as_mut_ptr(), words.len()))
}
