//! Faults of translated instructions, and signals that arrive between them. Java,
//! .NET, Go and others catch their own ones, and stop their threads with a signal: the handler runs like on macOS, with the registers as they were
//! before the instruction, and may change them.
use super::{a64_fault, a64_get, a64_set, end, Thread, CURRENT, LINK, PC, SP, STATE};
use crate::sys::{exception, signal::{Fault, Link}};
use std::sync::atomic::Ordering::*;

/// For the handler of a signal: if an instruction of the program caused this
/// fault, translated code ends at `ip` with the registers as before it.
pub unsafe fn fault(ip: &mut u64) -> bool {
    let t = CURRENT.get();
    !t.is_null() && (*t).running.load(Relaxed) && a64_fault((*t).cpu, ip) != 0
}

/// Sends a fault to the port that the thread has for it. True if the receiver
/// took care of it.
pub(super) unsafe fn raise(t: &Thread, f: Fault) -> bool {
    const THREAD_STATE: i32 = 6;
    const VECTOR_STATE: i32 = 17;
    if !exception::wanted(f.signal) {
        return false;
    }
    let state = STATE.map(|r| a64_get(t.cpu, r));
    let mut registers: Vec<u32> = (0..=PC).flat_map(|n| [t.x(n) as u32, (t.x(n) >> 32) as u32]).collect();
    registers.extend([state[0] as u32, 0]);
    let mut vectors = vec![0u32; 132];
    std::ptr::copy_nonoverlapping(t.v as *const u32, vectors.as_mut_ptr(), 128);
    vectors[128] = state[2] as u32;
    vectors[129] = state[1] as u32;
    let mut all = exception::State { registers: (THREAD_STATE, registers), floats: (VECTOR_STATE, vectors) };
    let word = if f.signal == 4 { (t.x(PC) as *const u32).read_unaligned() } else { 0 };
    if !exception::raise(f.signal, f.code, f.address, word, &mut all) {
        return false;
    }
    let (new, vectors) = (&all.registers.1, &all.floats.1);
    for n in 0..=PC {
        t.set(n, new[n * 2] as u64 | (new[n * 2 + 1] as u64) << 32);
    }
    std::ptr::copy_nonoverlapping(vectors.as_ptr(), t.v as *mut u32, 128);
    for (r, value) in STATE.into_iter().zip([new[66] & 0xf000_0000, vectors[129], vectors[128]]) {
        a64_set(t.cpu, r, value as u64);
    }
    true
}

/// What a handler of the program gets for a fault, on its stack as on macOS.
#[repr(C, align(16))]
struct Frame {
    // Exception state, thread state, vectors.
    address: u64,
    syndrome: u32,
    exception: u32,
    x: [u64; PC + 1],
    flags: u64,
    v: [[u64; 2]; 32],
    float: [u32; 4], // FPSR, FPCR
    context: [u64; 8],
    info: [u64; 14],
    link: Link,
}
/// Starts the handler for a fault of the instruction at PC, or for a signal that
/// arrived there. The program goes
/// on where the handler says, or leaves it with `longjmp`.
pub(super) unsafe fn start_handler(t: &Thread, f: Fault) -> bool {
    let Some((handler, stack, mask)) = crate::sys::signal::begin_handler(f.signal, !f.is_sent(), t.x(SP) as usize) else {
        return false;
    };
    let frame = ((stack - 128 - std::mem::size_of::<Frame>()) & !15) as *mut Frame;
    let state = STATE.map(|r| a64_get(t.cpu, r));
    let mut context = [0u64; 8];
    context[0] = (mask as u64) << 32;
    context[5] = std::mem::offset_of!(Frame, context) as u64;
    context[6] = frame as u64;
    let mut info = [0u64; 14];
    info[0] = f.signal as u64;
    info[1] = f.code as u64;
    info[3] = f.address as u64;
    frame.write(Frame {
        address: f.address as u64,
        syndrome: if f.is_sent() { 0 } else { 0x9200_0006 | (f.write as u32) << 6 },
        exception: 0,
        x: std::array::from_fn(|n| t.x(n)),
        flags: state[0],
        v: *(t.v as *const _),
        float: [state[2] as u32, state[1] as u32, 0, 0],
        context,
        info,
        link: Link::new(t.x(SP) as usize, t.x(29) as usize, t.x(PC) as usize),
    });
    t.set(0, f.signal as u64);
    t.set(1, &raw const (*frame).info as u64);
    t.set(2, &raw const (*frame).context as u64);
    t.set(29, &raw const (*frame).link.frame as u64);
    t.set(LINK, end_of_handler());
    t.set(SP, frame as u64);
    t.set(PC, handler as u64);
    true
}
pub(super) unsafe fn finish_handler(t: &Thread) {
    let frame = &*(t.x(SP) as *const Frame);
    std::ptr::copy_nonoverlapping(frame.x.as_ptr(), t.x, frame.x.len());
    *(t.v as *mut [[u64; 2]; 32]) = frame.v;
    for (r, value) in STATE.into_iter().zip([frame.flags & 0xf000_0000, frame.float[1] as u64, frame.float[0] as u64]) {
        a64_set(t.cpu, r, value);
    }
    crate::sys::signal::end_handler((frame.context[0] >> 32) as u32);
}

pub(super) fn end_of_handler() -> u64 {
    end() + 1
}
