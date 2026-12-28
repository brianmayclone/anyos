// Registers of another thread on ARM64, a part of threads.rs.
use super::registers::Context;

const SET_CONTEXT: u32 = 0x0010;
/// SuspendThread does not wait. A thread inside a call that does not block
/// may need this many ticks until it stands still.
const PATIENCE: u32 = 2000;

/// `buffer` is the CONTEXT of the program. Its flags name the parts.
fn context(handle: u64, set: bool, buffer: u64) -> u64 {
    use crate::arch::hal::timer_current_ticks as now;
    use scheduler::Halt;
    let tid = match resolve(handle, if set { SET_CONTEXT } else { GET_CONTEXT }) {
        Ok((tid, _)) => tid,
        Err(code) => return fail(code, 0),
    };
    let Some(mut wish) = Context::read(buffer) else { return fail(998, 0) };
    if !wish.is_native() || set && !wish.is_valid() {
        return fail(87, 0);
    }
    if set && wish.sets_breakpoints() {
        return fail(50, 0); // ERROR_NOT_SUPPORTED
    }
    let start = now();
    loop {
        if let Some((pc, sp)) = crate::task::loader::pending_start(tid, None) {
            let teb = scheduler::segment_bases(tid).1;
            if !set {
                wish.fill(&Context::unstarted(pc, sp, teb), false);
                break;
            }
            // The other registers of a new thread are fixed.
            let Some(place) = wish.new_start((pc, sp)) else { return fail(31, 0) };
            if crate::task::loader::pending_start(tid, Some(place)).is_some() {
                break;
            }
        }
        let halt = scheduler::with_halted(tid, |frame, saved, teb| {
            if set {
                wish.put(frame, saved, teb);
            } else {
                wish.fill(&Context::take(frame, Some(saved)), frame.in_call());
            }
        });
        match halt {
            Halt::At(()) => break,
            Halt::Moving if now().wrapping_sub(start) < PATIENCE => {
                scheduler::sleep_until(now().wrapping_add(1));
                scheduler::stop_retired_user_thread();
            }
            _ => return fail(31, 0), // ERROR_GEN_FAILURE
        }
    }
    let bytes = wish.bytes();
    if set || helpers::copy_to_user_bytes(buffer, bytes, bytes.len()) { 1 } else { fail(998, 0) }
}

/// First instruction of a new thread, and what its start code finds at SP.
fn start_values(regs: &SyscallRegs) -> (u64, u64, u64) {
    (regs.r10, regs.r8, regs.r9)
}

/// Where the processor starts the thread. That of a program in the translator
/// begins in the translator, on a stack that it brings along in RSI. There
/// lie the argument and the first instruction.
fn started_at(regs: &SyscallRegs, first: u64, sp: u64) -> Option<(u64, u64)> {
    if !super::host::present() {
        return Some((first, sp));
    }
    let entry = read_user_u64(regs.rsi.checked_add(8)?)?;
    (regs.rsi % 16 == 0 && super::host::contains(entry)).then_some((entry, regs.rsi))
}
