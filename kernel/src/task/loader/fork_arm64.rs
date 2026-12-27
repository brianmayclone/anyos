//! Registers with which a new process or thread enters its program.

use crate::arch::arm64::exceptions::ExceptionFrame;
use crate::syscall::SyscallRegs;
use crate::task::scheduler;

/// The assembler code reads the first five fields.
#[repr(C)]
pub struct ForkChildRegs {
    x: [u64; 31],
    sp_el0: u64,
    elr_el1: u64,
    spsr_el1: u64,
    tpidr_el0: u64,
    child_tidptr: u64,
}

extern "C" {
    fn arm64_fork_return_to_user(regs: *const ForkChildRegs) -> !;
}

impl ForkChildRegs {
    /// Everything as in the program that calls, except for the stack and, if
    /// given, the thread pointer. The child finds its number at `child_tidptr`.
    pub fn resume(regs: &SyscallRegs, stack: u64, tls: Option<u64>, child_tidptr: u64) -> Self {
        // SAFETY: the frame lies on the kernel stack of the running call.
        let frame: &ExceptionFrame = unsafe { &*regs.frame };
        Self {
            x: frame.x,
            sp_el0: stack,
            elr_el1: frame.elr_el1,
            spsr_el1: frame.spsr_el1,
            tpidr_el0: tls.unwrap_or(frame.tpidr_el0),
            child_tidptr,
        }
    }

    pub(super) fn enter(&self, tid: u32) -> ! {
        if self.child_tidptr != 0 {
            let number = scheduler::linux_pid_visible(tid);
            // SAFETY: the caller of clone checked that the program may write there.
            unsafe { (self.child_tidptr as *mut u32).write_unaligned(number) };
        }
        scheduler::stop_retired_user_thread();
        // SAFETY: these are the registers of a program that ran before.
        unsafe { arm64_fork_return_to_user(self) }
    }
}
