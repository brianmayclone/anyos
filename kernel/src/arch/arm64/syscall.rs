//! ARM64 syscall entry/exit.
//!
//! Syscalls use `SVC #0` from EL0, with:
//! - X8 = syscall number
//! - X0-X5 = arguments
//! - X0 = return value
//!
//! The handler in exceptions.S saves the registers and calls `arm64_syscall`.

use crate::arch::arm64::exceptions::ExceptionFrame;
use crate::arch::hal;
use crate::syscall::{
    SYS_FORK, SYS_MAP_FRAMEBUFFER, SYS_MMAP, SYS_MMAP64, SYS_MUNMAP, SYS_MUNMAP64, SYS_SBRK,
};

/// A program called the kernel. Its kind decides what the number means:
/// 10 is fork for anyOS programs and fgetxattr for Linux programs.
#[no_mangle]
pub extern "C" fn arm64_syscall(frame: &mut ExceptionFrame) {
    let abi = crate::task::scheduler::current_thread_abi();
    frame.x[0] = if abi.is_linux() {
        crate::syscall::linux::arm64::dispatch(abi, frame)
    } else if abi == crate::task::abi::AbiPersonality::WindowsX86_64 {
        with_interrupts(|| crate::syscall::windows::arm64::call(frame))
    } else if frame.x[8] as u32 == SYS_FORK {
        with_interrupts(|| fork(frame))
    } else {
        with_interrupts(|| native(frame))
    };
}

/// The processor enters the kernel with interrupts off. A call that waits or
/// takes long needs them, and memory of the program may come from a disk. The
/// way back needs them off again.
pub(crate) fn with_interrupts<T>(run: impl FnOnce() -> T) -> T {
    hal::enable_interrupts();
    let result = run();
    hal::disable_interrupts();
    result
}

/// Number in X8, up to five arguments in X0 to X4.
fn native(frame: &ExceptionFrame) -> u64 {
    let nr = frame.x[8] as u32;
    let [arg0, arg1, arg2, arg3, arg4, ..] = frame.x;

    // Pointer-bearing syscalls that must keep full 64-bit arguments/returns
    // (cannot go through the u32-oriented dispatch_inner path).
    match nr {
        SYS_SBRK => return crate::syscall::handlers::sys_sbrk_u64(arg0 as i64),
        SYS_MMAP => return crate::syscall::handlers::sys_mmap_u64(arg0),
        SYS_MUNMAP => return crate::syscall::handlers::sys_munmap_u64(arg0, arg1),
        SYS_MMAP64 => return crate::syscall::handlers::sys_mmap64(arg0),
        SYS_MUNMAP64 => return crate::syscall::handlers::sys_munmap64(arg0, arg1),
        SYS_MAP_FRAMEBUFFER => return extended(crate::syscall::handlers::sys_map_framebuffer(arg0)),
        _ => {}
    }
    extended(crate::syscall::dispatch_inner(nr, arg0, arg1, arg2, arg3, arg4))
}

/// The error value of native calls fills the whole register.
fn extended(result: u32) -> u64 {
    if result == u32::MAX { u64::MAX } else { result as u64 }
}

/// `fork()` needs the full saved register frame so the child can resume with
/// an `eret`-based return path and X0=0.
fn fork(frame: &mut ExceptionFrame) -> u64 {
    crate::task::scheduler::set_last_syscall(crate::arch::hal::cpu_id(), SYS_FORK);
    let regs = crate::syscall::linux::arm64::registers(SYS_FORK as u64, frame);
    let result = crate::syscall::handlers::sys_fork(&regs);
    crate::task::scheduler::check_current_stack_canary(SYS_FORK);
    extended(result)
}

/// Initialize syscall handling for the BSP.
///
/// On ARM64, syscalls are handled via the SVC exception vector,
/// which is set up in `exceptions::init()`. No MSR configuration needed
/// (unlike x86's LSTAR/STAR/SFMASK).
pub fn init_bsp() {
    crate::serial_verbose_println!("[OK] Syscall: SVC #0 handler active (via VBAR_EL1)");
}

/// Initialize syscall handling for an Application Processor.
///
/// VBAR_EL1 is already set by `exceptions::init()` called from `arm64_ap_init`.
/// Nothing additional is needed per-CPU on ARM64.
pub fn init_cpu(_cpu_id: usize) {
    // VBAR_EL1 set by exceptions::init() — syscalls via SVC #0 are ready.
}
