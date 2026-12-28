//! Registers of a thread that stands still, on ARM64.

use super::{fpu::SavedVectors, SCHEDULER};
use crate::arch::arm64::exceptions::ExceptionFrame;
use crate::task::thread::ThreadState;

/// What a request for the registers of a thread finds.
pub(crate) enum Halt<T> {
    /// Still on its way to a point where it stands still
    Moving,
    /// Runs and was not told to stop, or is gone
    Refused,
    At(T),
}

/// Top of the kernel stack of the running thread. The registers of its program
/// lie right below it, see `jump_to_user_mode`.
pub(crate) fn kernel_stack_top() -> u64 {
    let guard = SCHEDULER.lock();
    guard.as_ref()
        .and_then(|sched| sched.current_idx(super::get_cpu_id()).map(|i| sched.threads[i].kernel_stack_top()))
        .expect("a program starts in a thread")
}

/// Read or change the registers of a suspended or waiting thread, or of the
/// caller itself. `run` gets the thread environment block as well. A thread
/// inside a system call still gets the result of the call in X0.
pub(crate) fn with_halted<T>(
    tid: u32,
    run: impl FnOnce(&mut ExceptionFrame, &mut SavedVectors, u64) -> T,
) -> Halt<T> {
    let own = tid == super::current_tid();
    let mut guard = SCHEDULER.lock();
    let Some(sched) = guard.as_mut() else { return Halt::Refused };
    let Some(i) = sched.find_idx(tid) else { return Halt::Refused };
    let thread = &sched.threads[i];
    if !thread.is_user || thread.state == ThreadState::Terminated {
        return Halt::Refused;
    }
    let waits = matches!(thread.state.get(), ThreadState::Blocked | ThreadState::Stopped);
    // A processor may not have left the stack of the thread yet.
    let stands = waits || thread.state == ThreadState::Ready && super::frost::held(thread);
    if !own && (!stands || (0..sched.num_cpus()).any(|cpu| sched.current_idx(cpu) == Some(i))) {
        return if super::frost::suspended(thread) { Halt::Moving } else { Halt::Refused };
    }
    let thread = &mut sched.threads[i];
    let teb = thread.user_gs_base;
    let place = thread.kernel_stack_top() - core::mem::size_of::<ExceptionFrame>() as u64;
    // SAFETY: the stack stays allocated while its thread is in the list. Any
    // content is a valid number. The thread stands still while the lock is
    // held, or it is the caller, which uses the frame only on its way back.
    let frame = unsafe { &mut *(place as *mut ExceptionFrame) };
    if !frame.of_program() {
        return Halt::Refused;
    }
    // SAFETY: the buffer is larger and aligned to 64 bytes. It is up to date,
    // because every entry into the kernel writes it.
    let saved = unsafe { &mut *thread.fpu_state.data.as_mut_ptr().cast::<SavedVectors>() };
    let result = run(frame, saved, teb);
    if own {
        super::fpu::forget_live(tid);
    }
    Halt::At(result)
}
