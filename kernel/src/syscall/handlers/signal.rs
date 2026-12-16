//! Signal handling syscall handlers and delivery functions.
//!
//! Covers signal registration (sigaction), mask manipulation (sigprocmask),
//! signal return (sigreturn), and pending signal delivery after syscalls.

#[allow(unused_imports)]
use super::helpers::is_valid_user_ptr;

// =========================================================================
// Signal syscalls
// =========================================================================

/// sys_sigaction - Set or query a signal handler.
/// sig: signal number, handler_addr: new handler address (SIG_DFL=0, SIG_IGN=1, or user addr).
/// Returns the old handler address.
pub fn sys_sigaction(sig: u32, handler_addr: u64) -> u32 {
    use crate::ipc::signal::{SIGKILL, SIGSTOP};
    if sig == 0 || sig >= 32 || sig == SIGKILL || sig == SIGSTOP {
        return u32::MAX;
    }
    let old = crate::task::scheduler::current_signal_set_handler(sig, handler_addr);
    old as u32
}

/// sys_sigprocmask - Get/set the signal blocked mask.
/// how: 0=SIG_BLOCK (add set to mask), 1=SIG_UNBLOCK (remove set from mask),
///      2=SIG_SETMASK (set mask to set).
/// set: bitmask of signals to add/remove/set.
/// Returns the old blocked mask.
pub fn sys_sigprocmask(how: u32, set: u32) -> u32 {
    use crate::ipc::signal::{SIGKILL, SIGSTOP};
    let old_mask = crate::task::scheduler::current_signal_get_blocked();
    // SIGKILL and SIGSTOP can never be blocked
    let sanitized = set & !((1 << SIGKILL) | (1 << SIGSTOP));
    let new_mask = match how {
        0 => old_mask | sanitized,  // SIG_BLOCK
        1 => old_mask & !sanitized, // SIG_UNBLOCK
        2 => sanitized,             // SIG_SETMASK
        _ => return old_mask,       // Invalid how — just return old mask
    };
    crate::task::scheduler::current_signal_set_blocked(new_mask);
    old_mask
}

/// sys_sigreturn - Restore context saved by the signal trampoline.
///
/// Called from `syscall_dispatch_64` when SYS_SIGRETURN is intercepted.
/// Reads the signal frame from the user stack and restores the saved registers
/// into the syscall return frame so the thread resumes where it was before
/// the signal.
///
/// NOTE: the existing frame layout (4-byte slots, 32-bit-style) is a leftover
/// from the now-removed INT 0x80 / 32-bit user-space path. It still works as
/// long as user RIP/RSP fit in 32 bits, but should be widened to 8-byte slots
/// when proper 64-bit user-handler signal delivery is implemented in
/// `deliver_pending_signal_default`. There is currently no caller path that
/// produces such a frame — 64-bit user handlers are not delivered today —
/// so this function is effectively a placeholder until that work lands.
///
/// Signal frame (from new_esp):
///   +0:  return addr → SIGRETURN_TRAMPOLINE_ADDR
///   +4:  signum
///   +8:  saved syscall result (RAX low 32 bits)
///   +12: saved RIP (low 32 bits)
///   +16: saved RFLAGS (low 32 bits)
pub fn sys_sigreturn(regs: &mut super::super::SyscallRegs) -> u32 {
    let user_esp = regs.rsp as u32;

    // Read saved context from user stack through one mapping-validated copy so
    // a crafted/unmapped user RSP returns an error instead of faulting the
    // kernel. Frame body is 12 bytes at user_esp+4 (saved_eax/eip/eflags).
    let buf = match super::helpers::copy_user_bytes((user_esp as u64) + 4, 12, 12) {
        Some(b) => b,
        None => {
            super::sys_exit(128 + crate::ipc::signal::SIGSEGV);
            return 0;
        }
    };
    let saved_eax = u32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]);
    let saved_eip = u32::from_le_bytes([buf[4], buf[5], buf[6], buf[7]]);
    let saved_eflags = u32::from_le_bytes([buf[8], buf[9], buf[10], buf[11]]);

    // Restore the return frame
    regs.rip = saved_eip as u64;
    regs.rflags = saved_eflags as u64;
    regs.rsp = (user_esp + 16) as u64; // restore original ESP

    // Return the saved syscall result (goes into RAX via asm stub)
    saved_eax
}

/// Deliver pending signals using default actions only (64-bit native path).
///
/// Called after every syscall on the SYSCALL path. Since 64-bit native programs
/// (compositor, terminal, Rust apps) don't currently use signal handlers,
/// this only handles SIG_DFL terminate/ignore and SIG_IGN.
pub fn deliver_pending_signal_default() {
    use crate::ipc::signal::{SignalState, SIG_DFL, SIG_IGN};

    let sig = match crate::task::scheduler::current_signal_dequeue() {
        Some(s) => s,
        None => return,
    };

    let handler = crate::task::scheduler::current_signal_handler(sig);

    if handler == SIG_DFL {
        if SignalState::default_is_terminate(sig) {
            crate::serial_verbose_println!(
                "Signal {}: default terminate for T{} (64-bit)",
                sig,
                crate::task::scheduler::current_tid()
            );
            super::sys_exit(128 + sig);
        }
        if SignalState::default_is_stop(sig) {
            crate::task::scheduler::stop_current_thread(sig);
            return;
        }
        // Default ignore — do nothing
        return;
    }

    if handler == SIG_IGN {
        return;
    }

    // User handler for 64-bit path — not implemented yet.
    // For now, treat as SIG_DFL.
    if SignalState::default_is_terminate(sig) {
        crate::serial_verbose_println!(
            "Signal {}: no 64-bit trampoline, terminate T{}",
            sig,
            crate::task::scheduler::current_tid()
        );
        super::sys_exit(128 + sig);
    }
}

const LINUX_RT_SIGFRAME_MAGIC: u64 = 0x5349_4746_524d_3634;
const LINUX_SIGINFO_SIZE: u64 = 128;
const LINUX_RT_SIGFRAME_PRETCODE_OFFSET: u64 = 0;
const LINUX_UCONTEXT_OFFSET: u64 = LINUX_RT_SIGFRAME_PRETCODE_OFFSET + 8;
const LINUX_UCONTEXT_MCONTEXT_OFFSET: u64 = 40;
const LINUX_UCONTEXT_SIGMASK_OFFSET: u64 = 296;
const LINUX_KERNEL_SIGSET_SIZE: u64 = 8;
const LINUX_UCONTEXT_SIZE: u64 = LINUX_UCONTEXT_SIGMASK_OFFSET + LINUX_KERNEL_SIGSET_SIZE;
const LINUX_SIGINFO_OFFSET: u64 = LINUX_UCONTEXT_OFFSET + LINUX_UCONTEXT_SIZE;
const LINUX_RT_SIGFRAME_MAGIC_OFFSET: u64 = LINUX_SIGINFO_OFFSET + LINUX_SIGINFO_SIZE;
const LINUX_RT_SIGFRAME_REGS_OFFSET: u64 = LINUX_RT_SIGFRAME_MAGIC_OFFSET + 8;
const LINUX_RT_SIGFRAME_BLOCKED_OFFSET: u64 = LINUX_RT_SIGFRAME_REGS_OFFSET + 20 * 8;
const LINUX_RT_SIGFRAME_SIZE: u64 = LINUX_RT_SIGFRAME_BLOCKED_OFFSET + 8;
const LINUX_X86_64_RED_ZONE_SIZE: u64 = 128;
const LINUX_SA_NODEFER: u64 = 0x4000_0000;
const LINUX_UC_SIGCONTEXT_SS: u64 = 0x2;
const LINUX_UC_STRICT_RESTORE_SS: u64 = 0x4;

fn linux_mask_from_internal(mask: u32) -> u64 {
    let mut linux = 0u64;
    for sig in 1..32u32 {
        if (mask & (1u32 << sig)) != 0 {
            linux |= 1u64 << (sig - 1);
        }
    }
    linux
}

unsafe fn write_siginfo(base: u64, sig: u32, info: crate::ipc::signal::SignalInfo) {
    core::ptr::write_bytes(base as *mut u8, 0, LINUX_SIGINFO_SIZE as usize);
    *(base as *mut u32) = sig;
    *((base + 4) as *mut i32) = 0;
    *((base + 8) as *mut i32) = info.code;
    *((base + 16) as *mut u32) = info.pid;
    *((base + 20) as *mut u32) = info.uid;
    *((base + 24) as *mut u32) = info.status;
}

unsafe fn write_ucontext_greg(ucontext: u64, index: u64, value: u64) {
    *((ucontext + LINUX_UCONTEXT_MCONTEXT_OFFSET + index * 8) as *mut u64) = value;
}

unsafe fn write_ucontext(
    base: u64,
    regs: &super::super::SyscallRegs,
    result: u64,
    old_blocked: u32,
) {
    core::ptr::write_bytes(base as *mut u8, 0, LINUX_UCONTEXT_SIZE as usize);

    *(base as *mut u64) = LINUX_UC_SIGCONTEXT_SS | LINUX_UC_STRICT_RESTORE_SS;

    // Linux x86_64's signal ucontext starts with uc_flags, uc_link, stack_t,
    // then the UAPI sigcontext. Keep that layout exact so libc/signal helpers
    // can inspect the frame without seeing our private restore area.
    write_ucontext_greg(base, 0, regs.r8);
    write_ucontext_greg(base, 1, regs.r9);
    write_ucontext_greg(base, 2, regs.r10);
    write_ucontext_greg(base, 3, regs.r11);
    write_ucontext_greg(base, 4, regs.r12);
    write_ucontext_greg(base, 5, regs.r13);
    write_ucontext_greg(base, 6, regs.r14);
    write_ucontext_greg(base, 7, regs.r15);
    write_ucontext_greg(base, 8, regs.rdi);
    write_ucontext_greg(base, 9, regs.rsi);
    write_ucontext_greg(base, 10, regs.rbp);
    write_ucontext_greg(base, 11, regs.rbx);
    write_ucontext_greg(base, 12, regs.rdx);
    write_ucontext_greg(base, 13, result);
    write_ucontext_greg(base, 14, regs.rcx);
    write_ucontext_greg(base, 15, regs.rsp);
    write_ucontext_greg(base, 16, regs.rip);
    write_ucontext_greg(base, 17, regs.rflags);
    let segments = (regs.cs & 0xffff) | ((regs.ss & 0xffff) << 48);
    write_ucontext_greg(base, 18, segments);
    write_ucontext_greg(base, 21, linux_mask_from_internal(old_blocked));
    *((base + LINUX_UCONTEXT_SIGMASK_OFFSET) as *mut u64) = linux_mask_from_internal(old_blocked);
}

unsafe fn write_sigframe_regs(base: u64, regs: &super::super::SyscallRegs, result: u64) {
    let values = [
        regs.r15,
        regs.r14,
        regs.r13,
        regs.r12,
        regs.r11,
        regs.r10,
        regs.r9,
        regs.r8,
        regs.rbp,
        regs.rdi,
        regs.rsi,
        regs.rdx,
        regs.rcx,
        regs.rbx,
        result,
        regs.rip,
        regs.cs,
        regs.rflags,
        regs.rsp,
        regs.ss,
    ];
    for (idx, value) in values.iter().enumerate() {
        *((base + LINUX_RT_SIGFRAME_REGS_OFFSET + (idx as u64) * 8) as *mut u64) = *value;
    }
}

unsafe fn read_sigframe_reg(base: u64, idx: u64) -> u64 {
    *((base + LINUX_RT_SIGFRAME_REGS_OFFSET + idx * 8) as *const u64)
}

/// Deliver one pending Linux x86_64 signal by building a minimal rt_sigframe.
///
/// The userspace restorer still performs the real `rt_sigreturn` syscall. Our
/// private restore state lives after the Linux-shaped rt_sigframe so libc,
/// unwinders and SA_SIGINFO handlers can inspect the public part safely.
pub fn deliver_pending_signal_linux64(regs: &mut super::super::SyscallRegs, result: u64) -> u64 {
    use crate::ipc::signal::{SignalState, SIG_DFL, SIG_IGN};

    let Some((sig, active_mask, old_blocked)) = crate::task::scheduler::linux_signal_for_return() else {
        return result;
    };

    let siginfo = crate::task::scheduler::current_signal_info(sig);
    let (handler, flags, restorer, mask) = crate::task::scheduler::current_signal_action(sig);

    if handler == SIG_DFL {
        if SignalState::default_is_terminate(sig) {
            super::sys_exit(128 + sig);
        }
        if SignalState::default_is_stop(sig) {
            crate::task::scheduler::stop_current_thread(sig);
        }
        return result;
    }
    if handler == SIG_IGN {
        return result;
    }
    if restorer == 0 {
        crate::serial_verbose_println!(
            "lxe linux signal: cannot deliver sig={} handler={:#x} without restorer",
            sig,
            handler
        );
        return result;
    }

    // Linux signal delivery must preserve the SysV x86_64 red zone. Shells
    // like dash can keep wait/job state there across a blocking wait4; placing
    // the rt frame directly below RSP corrupts that state before rt_sigreturn.
    const SA_ONSTACK: u64 = 0x0800_0000;
    let (alt_base, alt_size) = crate::task::scheduler::current_altstack(None);
    let on_stack = regs.rsp.wrapping_sub(alt_base) < alt_size;
    let switch = flags & SA_ONSTACK != 0 && alt_size != 0 && !on_stack;
    let signal_stack_top = if switch {
        alt_base + alt_size
    } else {
        regs.rsp.wrapping_sub(LINUX_X86_64_RED_ZONE_SIZE)
    };
    let frame_base =
        ((signal_stack_top.wrapping_sub(LINUX_RT_SIGFRAME_SIZE)) & !0xf).wrapping_sub(8);
    if ((switch || on_stack) && frame_base < alt_base)
        || !super::helpers::is_user_range_accessible(frame_base, LINUX_RT_SIGFRAME_SIZE)
    {
        super::sys_exit(128 + crate::ipc::signal::SIGSEGV);
        return result;
    }

    unsafe {
        *((frame_base + LINUX_RT_SIGFRAME_PRETCODE_OFFSET) as *mut u64) = restorer;
        write_ucontext(
            frame_base + LINUX_UCONTEXT_OFFSET,
            regs,
            result,
            old_blocked,
        );
        let uc_stack = frame_base + LINUX_UCONTEXT_OFFSET + 16;
        *(uc_stack as *mut u64) = alt_base;
        *((uc_stack + 8) as *mut u32) = if alt_size == 0 { 2 } else { on_stack as u32 };
        *((uc_stack + 16) as *mut u64) = alt_size;
        write_siginfo(frame_base + LINUX_SIGINFO_OFFSET, sig, siginfo);
        *((frame_base + LINUX_RT_SIGFRAME_MAGIC_OFFSET) as *mut u64) = LINUX_RT_SIGFRAME_MAGIC;
        write_sigframe_regs(frame_base, regs, result);
        *((frame_base + LINUX_RT_SIGFRAME_BLOCKED_OFFSET) as *mut u64) = old_blocked as u64;
    }

    let mut new_blocked = active_mask | (mask as u32);
    if (flags & LINUX_SA_NODEFER) == 0 {
        new_blocked |= 1u32 << sig;
    }
    crate::task::scheduler::current_signal_set_blocked(new_blocked);

    crate::serial_verbose_println!(
        "lxe linux signal: deliver abi=v4 tid={} sig={} handler={:#x} restorer={:#x} frame={:#x} result={:#x} saved_rip={:#x} saved_rsp={:#x} saved_rbp={:#x} si_pid={} si_status={}",
        crate::task::scheduler::current_tid(),
        sig,
        handler,
        restorer,
        frame_base,
        result,
        regs.rip,
        regs.rsp,
        regs.rbp,
        siginfo.pid,
        siginfo.status
    );

    regs.rip = handler;
    regs.rsp = frame_base;
    regs.rdi = sig as u64;
    // Match Linux x86_64 signal-entry register state: even handlers that were
    // installed without SA_SIGINFO receive valid second/third argument
    // pointers, and RAX is cleared for handlers declared without prototypes.
    regs.rax = 0;
    regs.rsi = frame_base + LINUX_SIGINFO_OFFSET;
    regs.rdx = frame_base + LINUX_UCONTEXT_OFFSET;
    0
}

pub fn linux_rt_sigreturn(regs: &mut super::super::SyscallRegs) -> u64 {
    if regs.rsp < 8 {
        return (-14i64) as u64;
    }
    let frame_base = regs.rsp - 8;
    if frame_base == 0
        || !super::helpers::is_user_range_accessible(frame_base, LINUX_RT_SIGFRAME_SIZE)
    {
        return (-14i64) as u64;
    }
    let magic = unsafe { *((frame_base + LINUX_RT_SIGFRAME_MAGIC_OFFSET) as *const u64) };
    if magic != LINUX_RT_SIGFRAME_MAGIC {
        crate::serial_verbose_println!(
            "lxe linux rt_sigreturn: bad frame magic={:#x} rsp={:#x}",
            magic,
            frame_base
        );
        return (-14i64) as u64;
    }

    let old_blocked = unsafe { *((frame_base + LINUX_RT_SIGFRAME_BLOCKED_OFFSET) as *const u64) };
    crate::task::scheduler::current_signal_set_blocked(old_blocked as u32);

    unsafe {
        regs.r15 = read_sigframe_reg(frame_base, 0);
        regs.r14 = read_sigframe_reg(frame_base, 1);
        regs.r13 = read_sigframe_reg(frame_base, 2);
        regs.r12 = read_sigframe_reg(frame_base, 3);
        regs.r11 = read_sigframe_reg(frame_base, 4);
        regs.r10 = read_sigframe_reg(frame_base, 5);
        regs.r9 = read_sigframe_reg(frame_base, 6);
        regs.r8 = read_sigframe_reg(frame_base, 7);
        regs.rbp = read_sigframe_reg(frame_base, 8);
        regs.rdi = read_sigframe_reg(frame_base, 9);
        regs.rsi = read_sigframe_reg(frame_base, 10);
        regs.rdx = read_sigframe_reg(frame_base, 11);
        regs.rcx = read_sigframe_reg(frame_base, 12);
        regs.rbx = read_sigframe_reg(frame_base, 13);
        regs.rax = read_sigframe_reg(frame_base, 14);
        regs.rip = read_sigframe_reg(frame_base, 15);
        regs.cs = read_sigframe_reg(frame_base, 16);
        regs.rflags = read_sigframe_reg(frame_base, 17);
        regs.rsp = read_sigframe_reg(frame_base, 18);
        regs.ss = read_sigframe_reg(frame_base, 19);
    }

    crate::serial_verbose_println!(
        "lxe linux rt_sigreturn: ok tid={} restore rax={:#x} rip={:#x} rsp={:#x} rbp={:#x} blocked={:#x}",
        crate::task::scheduler::current_tid(),
        regs.rax,
        regs.rip,
        regs.rsp,
        regs.rbp,
        old_blocked
    );

    regs.rax
}
