// Registers of another thread on x86-64, a part of threads.rs.
const SET_CONTEXT: u32 = 0x0010;
/// The registers, a word that tells whether the thread is inside a system call
/// or which registers to replace (1 control, 2 general), and optionally the
/// x87 and SSE state in FXSAVE layout.
const CONTEXT_REGS: usize = core::mem::size_of::<crate::task::debug::Regs>();
const CONTEXT_BYTES: usize = CONTEXT_REGS + 8 + 512;

fn context(handle: u64, set: bool, buffer: u64) -> u64 {
    use crate::task::{debug::Regs, scheduler::Halt};
    if scheduler::current_thread_abi() == crate::task::abi::AbiPersonality::WindowsI386 {
        return fail(50, 0);
    }
    let tid = match resolve(handle, if set { SET_CONTEXT } else { GET_CONTEXT }) {
        Ok((tid, _)) => tid,
        Err(code) => return fail(code, 0),
    };
    let Some(mut bytes) = helpers::copy_user_bytes(buffer, CONTEXT_BYTES, CONTEXT_BYTES) else { return fail(998, 0) };
    // SAFETY: Regs consists of integers only.
    let new = set.then(|| unsafe { (bytes.as_ptr() as *const Regs).read_unaligned() });
    let parts = bytes[CONTEXT_REGS];
    let with_fpu = bytes[CONTEXT_REGS + 4] != 0;
    // A thread that reports an exception stands at the exception.
    if let Some(new) = &new {
        let state: &[u8; 512] = bytes[CONTEXT_REGS + 8..].try_into().unwrap();
        let state = with_fpu.then_some(state);
        if let Some(done) = super::debugger::set_registers(tid, new, parts & 1 != 0, parts & 2 != 0, state) {
            return if done { 1 } else { fail(998, 0) };
        }
    } else {
        let state: &mut [u8; 512] = (&mut bytes[CONTEXT_REGS + 8..]).try_into().unwrap();
        if let Some(regs) = super::debugger::registers(tid, state) {
            let Some(regs) = regs else { return fail(998, 0) };
            // SAFETY: Regs consists of integers only and the buffer has room for it.
            unsafe { (bytes.as_mut_ptr() as *mut Regs).write_unaligned(regs) };
            bytes[CONTEXT_REGS] = 0;
            return if helpers::copy_to_user_bytes(buffer, &bytes, CONTEXT_BYTES) { 1 } else { fail(998, 0) };
        }
    }
    // SuspendThread does not wait. A thread inside a call that does not
    // block may need a moment until it stands still.
    let start = crate::arch::hal::timer_current_ticks();
    let (regs, call) = loop {
        let change = new.as_ref().map(|new| (new, parts & 1 != 0, parts & 2 != 0));
        if let Some(regs) = crate::task::debug::unstarted(tid, change) {
            break (regs, false);
        }
        match scheduler::halted_registers(tid, change) {
            Halt::At(regs, call) => break (regs, call),
            Halt::Moving if crate::arch::hal::timer_current_ticks().wrapping_sub(start) < 2000 => {
                scheduler::sleep_until(crate::arch::hal::timer_current_ticks().wrapping_add(1));
                scheduler::stop_retired_user_thread();
            }
            _ => return fail(31, 0), // ERROR_GEN_FAILURE
        }
    };
    let own = tid == scheduler::current_tid();
    let state: &mut [u8; 512] = (&mut bytes[CONTEXT_REGS + 8..]).try_into().unwrap();
    if set {
        return if !with_fpu || !own && scheduler::set_saved_fpu(tid, state) { 1 } else { fail(50, 0) };
    }
    if with_fpu && (own || !scheduler::saved_fpu(tid, state)) {
        return fail(50, 0);
    }
    // SAFETY: as above, and the buffer has room for it.
    unsafe { (bytes.as_mut_ptr() as *mut Regs).write_unaligned(regs) };
    bytes[CONTEXT_REGS] = u8::from(call);
    if helpers::copy_to_user_bytes(buffer, &bytes, CONTEXT_BYTES) { 1 } else { fail(998, 0) }
}

/// Where the processor starts the thread
#[inline(always)]
fn started_at(_regs: &SyscallRegs, first: u64, rsp: u64) -> Option<(u64, u64)> {
    Some((first, rsp))
}

/// First instruction of a new thread, and what its start code finds at RSP.
#[inline(always)]
fn start_values(regs: &SyscallRegs) -> (u64, u64, u64) {
    (regs.r10, regs.r8, regs.r9)
}
