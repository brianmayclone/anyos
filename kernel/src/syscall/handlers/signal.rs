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
    let old = crate::task::scheduler::current_signal_get_blocked();
    let old_mask = old as u32;
    // SIGKILL and SIGSTOP can never be blocked
    let sanitized = set & !((1 << SIGKILL) | (1 << SIGSTOP));
    let new_mask = match how {
        0 => old_mask | sanitized,  // SIG_BLOCK
        1 => old_mask & !sanitized, // SIG_UNBLOCK
        2 => sanitized,             // SIG_SETMASK
        _ => return old_mask,       // Invalid how — just return old mask
    };
    crate::task::scheduler::current_signal_set_blocked(old & !(u32::MAX as u64) | new_mask as u64);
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

/// Honor default dispositions and SIG_IGN on native and Linux i386 returns.
/// Linux x86-64 installs user handler frames in deliver_pending_signal_linux64.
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
                "Signal {}: default terminate for T{}",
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

    // Neither of these return paths can install a user handler frame yet.
    if SignalState::default_is_terminate(sig) {
        crate::serial_verbose_println!(
            "Signal {}: no trampoline, terminate T{}",
            sig,
            crate::task::scheduler::current_tid()
        );
        super::sys_exit(128 + sig);
    }
}

const LINUX_RT_SIGFRAME_MAGIC: u64 = 0x5349_4746_524d_3634;
#[cfg(target_arch = "aarch64")]
mod arm64;
#[cfg(target_arch = "aarch64")]
pub(crate) use arm64::{
    after_fault, after_interrupt, after_linux_call, deliver_linux_seccomp_trap, return_from_handler,
};
#[cfg(target_arch = "x86_64")]
mod i386;
#[cfg(target_arch = "x86_64")]
pub(crate) use i386::{
    deliver_pending_signal_linux32, linux_sigreturn32, I386_SIGRETURN_CODE, I386_SIGRETURN_PAGE,
};
const LINUX_SIGINFO_SIZE: u64 = 128;
const LINUX_RT_SIGFRAME_PRETCODE_OFFSET: u64 = 0;
const LINUX_UCONTEXT_OFFSET: u64 = LINUX_RT_SIGFRAME_PRETCODE_OFFSET + 8;
const LINUX_UCONTEXT_MCONTEXT_OFFSET: u64 = 40;
const LINUX_UCONTEXT_SIGMASK_OFFSET: u64 = 296;
const LINUX_KERNEL_SIGSET_SIZE: u64 = 8;
const LINUX_UCONTEXT_SIZE: u64 = LINUX_UCONTEXT_SIGMASK_OFFSET + LINUX_KERNEL_SIGSET_SIZE;
const LINUX_SIGINFO_OFFSET: u64 = LINUX_UCONTEXT_OFFSET + LINUX_UCONTEXT_SIZE;
const LINUX_RT_SIGFRAME_MAGIC_OFFSET: u64 = LINUX_SIGINFO_OFFSET + LINUX_SIGINFO_SIZE;
// The return address at frame_base is 8 mod 16. Align the public fpstate
// to 16 bytes. Transfer via a kernel-owned 64-byte aligned XSAVE area.
const LINUX_FPSTATE_OFFSET: u64 = LINUX_RT_SIGFRAME_MAGIC_OFFSET + 16;

/// Bytes of a signal frame, with as much register state as there is.
fn linux_rt_sigframe_size() -> u64 {
    LINUX_FPSTATE_OFFSET + fpstate_size() as u64
}

fn fpstate_size() -> usize {
    #[cfg(target_arch = "x86_64")]
    return crate::arch::x86::cpuid::user_xstate_size();
    #[cfg(not(target_arch = "x86_64"))]
    crate::task::thread::FPU_STATE_SIZE
}
const LINUX_X86_64_RED_ZONE_SIZE: u64 = 128;
const LINUX_SA_RESETHAND: u64 = 0x8000_0000;
const LINUX_SA_NODEFER: u64 = 0x4000_0000;
const LINUX_UC_SIGCONTEXT_SS: u64 = 0x2;
const LINUX_UC_STRICT_RESTORE_SS: u64 = 0x4;

fn linux_mask_from_internal(mask: u64) -> u64 {
    mask.rotate_right(1)
}

unsafe fn write_siginfo(base: u64, sig: u32, info: crate::ipc::signal::SignalInfo) {
    core::ptr::write_bytes(base as *mut u8, 0, LINUX_SIGINFO_SIZE as usize);
    *(base as *mut u32) = sig;
    *((base + 4) as *mut i32) = 0;
    *((base + 8) as *mut i32) = info.code;
    *((base + 16) as *mut u32) = info.pid;
    *((base + 20) as *mut u32) = info.uid;
    if info.has_value() {
        *((base + 24) as *mut u64) = info.value;
    } else {
        *((base + 24) as *mut u32) = info.status;
    }
}

unsafe fn write_ucontext_greg(ucontext: u64, index: u64, value: u64) {
    *((ucontext + LINUX_UCONTEXT_MCONTEXT_OFFSET + index * 8) as *mut u64) = value;
}

unsafe fn write_ucontext(
    base: u64,
    regs: &super::super::SyscallRegs,
    result: u64,
    old_blocked: u64,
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

#[cfg(target_arch = "x86_64")]
fn transfer_fpstate(address: u64, restore: bool, mut legacy: Option<&mut [u8]>) {
    use crate::{arch::hal, task::thread::FxState};

    // Never pass a user pointer or an unchecked state header to XRSTOR.
    let mut state = FxState::new_default();
    let fp = address as *mut u8;
    if restore {
        unsafe {
            core::ptr::copy_nonoverlapping(fp, state.data.as_mut_ptr(), fpstate_size());
        }
        if let Some(prefix) = legacy.as_deref() {
            i386::import_i387(prefix, &mut state.data);
        }
        // Only what XCR0 enables can be loaded. Require standard
        // (non-compacted) layout and mask reserved MXCSR bits.
        state.data[512] &= crate::arch::x86::cpuid::user_xstate_mask() as u8;
        state.data[513..576].fill(0);
    }
    let flags = hal::save_and_disable_interrupts();
    crate::task::scheduler::handle_device_not_available();
    if restore {
        // DAZ is optional, even on a processor with SSE2. Use the actual
        // hardware mask rather than the mutable mask from the signal frame.
        let mut current = FxState::new_default();
        hal::fpu_save(current.data.as_mut_ptr());
        let mask = u32::from_le_bytes(current.data[28..32].try_into().unwrap());
        let mask = if mask == 0 { 0xffbf } else { mask };
        let mxcsr = u32::from_le_bytes(state.data[24..28].try_into().unwrap());
        state.data[24..28].copy_from_slice(&(mxcsr & mask).to_le_bytes());
        hal::fpu_restore(state.data.as_ptr());
    } else {
        hal::fpu_save(state.data.as_mut_ptr());
    }
    hal::restore_interrupt_state(flags);
    if !restore {
        if let Some(prefix) = legacy.as_deref_mut() {
            i386::export_i387(prefix, &state.data);
        }
        unsafe {
            core::ptr::copy_nonoverlapping(state.data.as_ptr(), fp, fpstate_size());
        }
    }
}

#[derive(Clone, Copy)]
struct LinuxFault {
    addr: u64,
    code: u32,
    trap: u64,
    error: u64,
}

#[cfg(target_arch = "x86_64")]
pub fn deliver_linux_page_fault(
    frame: &mut crate::arch::x86::idt::InterruptFrame,
    addr: u64,
) -> bool {
    let fault = LinuxFault {
        addr,
        code: if frame.err_code & 1 == 0 { 1 } else { 2 }, // MAPERR / ACCERR
        trap: 14,
        error: frame.err_code,
    };
    let (_, entries) = crate::memory::virtual_mem::fault_walk(addr);
    crate::serial_verbose_println!(
        "lxe linux fault: tid={} rip={:#x} addr={:#x} err={:#x} pde={:#x} pte={:#x} free={} MiB",
        crate::task::scheduler::current_tid(), frame.rip, addr, frame.err_code, entries[2], entries[3],
        crate::memory::physical::free_frame_count() / 256,
    );
    // An allowed access to a file mapping only fails for want of the content.
    if frame.err_code & 1 == 0 && crate::memory::vma::lazy_files::allowed(addr) {
        let fault = LinuxFault { code: 2, ..fault }; // BUS_ADRERR
        return deliver_linux_fault(frame, crate::ipc::signal::SIGBUS, fault);
    }
    deliver_linux_fault(frame, crate::ipc::signal::SIGSEGV, fault)
}

#[cfg(target_arch = "x86_64")]
pub fn deliver_linux_invalid_opcode(frame: &mut crate::arch::x86::idt::InterruptFrame) -> bool {
    // #UD leaves RIP at the instruction. A runtime may replace the saved
    // PC in ucontext before rt_sigreturn, e.g. to deoptimize compiled code.
    let fault = LinuxFault { addr: frame.rip, code: 2, trap: 6, error: 0 }; // ILL_ILLOPN
    deliver_linux_fault(frame, crate::ipc::signal::SIGILL, fault)
}

/// An address that is not canonical, or an instruction only for the kernel.
/// The processor does not tell the address.
#[cfg(target_arch = "x86_64")]
pub fn deliver_linux_protection(frame: &mut crate::arch::x86::idt::InterruptFrame) -> bool {
    let fault = LinuxFault { addr: 0, code: 0x80, trap: 13, error: frame.err_code }; // SI_KERNEL
    deliver_linux_fault(frame, crate::ipc::signal::SIGSEGV, fault)
}

/// INT3. RIP is behind the instruction, where the handler returns to.
#[cfg(target_arch = "x86_64")]
pub fn deliver_linux_breakpoint(frame: &mut crate::arch::x86::idt::InterruptFrame) -> bool {
    let fault = LinuxFault { addr: 0, code: 0x80, trap: 3, error: 0 }; // SI_KERNEL
    deliver_linux_fault(frame, crate::ipc::signal::SIGTRAP, fault)
}

/// The program set TF itself, as the debugger inside of .NET does to get past
/// its own breakpoints. Without a handler the step ends it.
#[cfg(target_arch = "x86_64")]
pub fn deliver_linux_step(frame: &mut crate::arch::x86::idt::InterruptFrame) -> bool {
    let fault = LinuxFault { addr: frame.rip, code: 2, trap: 1, error: 0 }; // TRAP_TRACE
    deliver_linux_fault(frame, crate::ipc::signal::SIGTRAP, fault)
}

/// A caught synchronous fault must build the signal frame now, before the
/// faulting instruction can be retried. Never enqueue it as a pending signal.
#[cfg(target_arch = "x86_64")]
fn deliver_linux_fault(
    frame: &mut crate::arch::x86::idt::InterruptFrame,
    sig: u32,
    fault: LinuxFault,
) -> bool {
    use crate::task::{abi::AbiPersonality, scheduler};
    if frame.cs == 0x1b && scheduler::current_thread_abi() == AbiPersonality::LinuxI386 {
        return i386::synchronous_fault(frame, sig, fault);
    }
    if frame.cs != 0x2b || !scheduler::current_thread_abi().is_linux64() {
        return false;
    }
    let blocked = scheduler::current_signal_get_blocked();
    if blocked & (1 << sig) != 0 {
        return false;
    }
    let action = scheduler::current_signal_action(sig);
    if action.0 <= 1 || action.2 == 0 {
        return false;
    }
    let mut regs = regs_of(frame);
    install_linux_signal(&mut regs, frame.rax, sig, action, blocked, blocked, Some(fault))
        && enter_handler(frame, &regs)
}

/// Translated programs run single steps as signals, too many for the log.
fn mac_program() -> bool {
    crate::task::scheduler::current_thread_abi() == crate::task::abi::AbiPersonality::MacX86_64
}

#[cfg(target_arch = "x86_64")]
fn regs_of(frame: &crate::arch::x86::idt::InterruptFrame) -> super::super::SyscallRegs {
    super::super::SyscallRegs {
        r15: frame.r15,
        r14: frame.r14,
        r13: frame.r13,
        r12: frame.r12,
        r11: frame.r11,
        r10: frame.r10,
        r9: frame.r9,
        r8: frame.r8,
        rbp: frame.rbp,
        rdi: frame.rdi,
        rsi: frame.rsi,
        rdx: frame.rdx,
        rcx: frame.rcx,
        rbx: frame.rbx,
        rax: frame.rax,
        rip: frame.rip,
        cs: frame.cs,
        rflags: frame.rflags,
        rsp: frame.rsp,
        ss: frame.ss,
    }
}

#[cfg(target_arch = "x86_64")]
fn enter_handler(frame: &mut crate::arch::x86::idt::InterruptFrame, regs: &super::super::SyscallRegs) -> bool {
    frame.rax = regs.rax;
    frame.rdi = regs.rdi;
    frame.rsi = regs.rsi;
    frame.rdx = regs.rdx;
    frame.rip = regs.rip;
    frame.rsp = regs.rsp;
    frame.rflags = regs.rflags;
    true
}

/// A device or timer interrupted a Linux program in its own code. One that
/// only computes would otherwise never see a signal. Handlers are complete
/// and nothing of the kernel is held, so this may wait for memory or exit.
#[cfg(target_arch = "x86_64")]
pub(crate) fn deliver_linux_interrupted(frame: &mut crate::arch::x86::idt::InterruptFrame) {
    use crate::task::{abi::AbiPersonality, scheduler};
    let narrow = match (scheduler::current_thread_abi(), frame.cs) {
        (AbiPersonality::LinuxX86_64 | AbiPersonality::MacX86_64, 0x2b) => false,
        (AbiPersonality::LinuxI386, 0x1b) => true,
        _ => return,
    };
    if scheduler::no_signal_for_return() {
        return;
    }
    crate::arch::hal::enable_interrupts();
    if let Some((sig, action, active, blocked)) = next_linux_handler(|_| false) {
        let installed = if narrow {
            i386::install(frame, sig, action, active, blocked, None)
        } else {
            let mut regs = regs_of(frame);
            action.2 != 0
                && install_linux_signal(&mut regs, frame.rax, sig, action, active, blocked, None)
                && enter_handler(frame, &regs)
        };
        if !installed {
            end_linux_program(crate::ipc::signal::SIGSEGV);
        }
    }
    crate::memory::virtual_mem::finish_cow_writes();
    crate::arch::hal::disable_interrupts();
}

/// Ends all threads of a Linux program. Its parent learns the signal.
pub(crate) fn end_linux_program(sig: u32) {
    use crate::task::scheduler;
    let code = scheduler::linux_signal_exit(sig);
    scheduler::exit_linux_group(code);
    if let Some(pd) = scheduler::current_thread_page_directory() {
        crate::syscall::linux::undo_semaphores(pd);
    }
    super::sys_exit(code);
}

type LinuxAction = (u64, u64, u64, u64);
const SA_RESTART: u64 = 0x1000_0000;

/// A stopped program halts in here, and sees the signals that came until then
/// before it goes on. Before a signal ends it, `spare` may drop the signal.
fn next_linux_handler(spare: impl Fn(u32) -> bool) -> Option<(u32, LinuxAction, u64, u64)> {
    use crate::ipc::signal::{SignalState, SIG_DFL, SIG_IGN};

    crate::task::scheduler::affinity::user_boundary();
    let (sig, active_mask, old_blocked) = crate::task::scheduler::linux_signal_for_return()?;

    let action = crate::task::scheduler::current_signal_action(sig);
    let handler = action.0;

    if handler == SIG_DFL {
        if SignalState::default_is_terminate(sig) {
            if spare(sig) {
                return None;
            }
            end_linux_program(sig);
        }
        if SignalState::default_is_stop(sig) {
            crate::task::scheduler::stop_current_thread(sig);
            return next_linux_handler(spare);
        }
        return None;
    }
    if handler == SIG_IGN {
        return None;
    }
    Some((sig, action, active_mask, old_blocked))
}

/// Deliver one pending Linux x86_64 signal using the same user-visible
/// rt_sigframe as synchronous exceptions.
#[cfg(target_arch = "x86_64")]
pub fn deliver_pending_signal_linux64(regs: &mut super::super::SyscallRegs, mut result: u64) -> u64 {
    // A driver test whose program sends itself a deadly signal: a debugger stops
    // before the call, which is then made again.
    let sends = result == 0 && matches!(regs.rax, 62 | 200 | 234); // kill, tkill, tgkill
    let spared = core::cell::Cell::new(false);
    let next = next_linux_handler(|sig| {
        spared.set(sends && crate::drivers::module::host::program_gives_up(regs.rip - 2, regs.rbp, regs.rsp, sig));
        spared.get()
    });
    if spared.get() {
        regs.rip -= 2; // SYSCALL
        return regs.rax;
    }
    // rt_sigreturn restores any value of an interrupted program in both.
    let always = result as i64 == -(crate::syscall::linux::ERESTARTNOINTR as i64);
    if (always || result as i64 == -(crate::syscall::linux::ERESTARTSYS as i64)) && regs.rax != result {
        if always || next.is_none_or(|(_, action, _, _)| action.1 & SA_RESTART != 0) {
            result = regs.rax;
            regs.rip -= 2; // SYSCALL
        } else {
            result = -4i64 as u64; // EINTR
        }
    }
    let Some((sig, action, active_mask, old_blocked)) = next else { return result };
    let (handler, _, restorer, _) = action;
    if restorer == 0 {
        crate::serial_verbose_println!(
            "lxe linux signal: cannot deliver sig={} handler={:#x} without restorer",
            sig,
            handler
        );
        return result;
    }

    if !install_linux_signal(regs, result, sig, action, active_mask, old_blocked, None) {
        end_linux_program(crate::ipc::signal::SIGSEGV);
        return result;
    }
    0
}

/// Synchronous Linux x86-64 SYS_SECCOMP. RIP already points beyond
/// SYSCALL and the saved RAX holds the denied call number.
#[cfg(target_arch = "x86_64")]
pub(crate) fn deliver_linux_seccomp_trap(
    regs: &mut super::super::SyscallRegs,
    syscall: u32,
    data: u16,
) -> bool {
    use crate::task::scheduler;
    const SIGSYS: u32 = 31;
    let blocked = scheduler::current_signal_get_blocked();
    let action = scheduler::current_signal_action(SIGSYS);
    let ip = regs.rip;
    if blocked & (1 << SIGSYS) != 0 || action.0 <= 1 || action.2 == 0
        || !install_linux_signal(regs, syscall as u64, SIGSYS, action, blocked, blocked, None)
    {
        return false;
    }
    // install_linux_signal validated and initialized the whole frame.
    let info = regs.rsi;
    unsafe {
        *((info + 4) as *mut u32) = data as u32;
        *((info + 8) as *mut u32) = 1; // SYS_SECCOMP
        *((info + 16) as *mut u64) = ip;
        *((info + 24) as *mut u32) = syscall;
        *((info + 28) as *mut u32) = 0xc000003e; // AUDIT_ARCH_X86_64
    }
    true
}

/// What changes for the program while the handler of `sig` runs.
#[inline(always)]
fn enter_handler_mask(sig: u32, flags: u64, active: u64, mask: u64) {
    // A one-shot handler may re-raise the signal before rt_sigreturn.
    // Reset the disposition before handing control to user space.
    if flags & LINUX_SA_RESETHAND != 0 {
        crate::task::scheduler::current_signal_set_action(sig, 0, 0, 0, 0);
    }
    let mut blocked = active | mask;
    if (flags & LINUX_SA_NODEFER) == 0 {
        blocked |= crate::ipc::signal::signal_bit(sig);
    }
    crate::task::scheduler::current_signal_set_blocked(blocked);
}

fn install_linux_signal(
    regs: &mut super::super::SyscallRegs,
    result: u64,
    sig: u32,
    (handler, flags, restorer, mask): (u64, u64, u64, u64),
    active_mask: u64,
    old_blocked: u64,
    fault: Option<LinuxFault>,
) -> bool {
    if !is_valid_user_ptr(handler, 1) || !is_valid_user_ptr(restorer, 1) {
        return false;
    }
    let siginfo = crate::task::scheduler::current_signal_info(sig);
    // Linux signal delivery must preserve the SysV x86_64 red zone. Shells
    // like dash can keep wait/job state there across a blocking wait4; placing
    // the rt frame directly below RSP corrupts that state before rt_sigreturn.
    const SA_ONSTACK: u64 = 0x0800_0000;
    let (alt_base, alt_size) = crate::task::scheduler::current_altstack(None);
    let on_stack = regs.rsp.wrapping_sub(alt_base) < alt_size;
    let switch = flags & SA_ONSTACK != 0 && alt_size != 0 && !on_stack;
    let signal_stack_top = if switch {
        alt_base.wrapping_add(alt_size)
    } else {
        regs.rsp.wrapping_sub(LINUX_X86_64_RED_ZONE_SIZE)
    };
    let frame_base =
        ((signal_stack_top.wrapping_sub(linux_rt_sigframe_size())) & !0xf).wrapping_sub(8);
    if ((switch || on_stack) && frame_base < alt_base)
        || !super::helpers::is_user_range_writable(frame_base, linux_rt_sigframe_size())
    {
        return false;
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
        let info = frame_base + LINUX_SIGINFO_OFFSET;
        let uc = frame_base + LINUX_UCONTEXT_OFFSET;
        write_siginfo(info, sig, siginfo);
        if let Some(fault) = fault {
            *((info + 8) as *mut u32) = fault.code;
            *((info + 16) as *mut u64) = fault.addr;
            write_ucontext_greg(uc, 19, fault.error);
            write_ucontext_greg(uc, 20, fault.trap);
            if fault.trap == 14 {
                write_ucontext_greg(uc, 22, fault.addr);
            }
        }
        #[cfg(target_arch = "x86_64")]
        {
            transfer_fpstate(frame_base + LINUX_FPSTATE_OFFSET, false, None);
            write_ucontext_greg(uc, 23, frame_base + LINUX_FPSTATE_OFFSET);
        }
        *((frame_base + LINUX_RT_SIGFRAME_MAGIC_OFFSET) as *mut u64) = LINUX_RT_SIGFRAME_MAGIC;
    }

    enter_handler_mask(sig, flags, active_mask, mask);

    if !mac_program() {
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
    }
    if matches!(sig, 4 | 7 | 8 | 11) {
        if let Some((file, offset)) = crate::memory::vma::fault_location(regs.rip, &mut [0; 96]) {
            crate::serial_verbose_println!("lxe linux signal: at {} (file offset {:#x})", file, offset);
        }
    }

    regs.rip = handler;
    regs.rsp = frame_base;
    regs.rdi = sig as u64;
    // Match Linux x86_64 signal-entry register state: even handlers that were
    // installed without SA_SIGINFO receive valid second/third argument
    // pointers, and RAX is cleared for handlers declared without prototypes.
    regs.rax = 0;
    regs.rsi = frame_base + LINUX_SIGINFO_OFFSET;
    regs.rdx = frame_base + LINUX_UCONTEXT_OFFSET;
    regs.rflags &= !0x10500; // clear RF, DF and TF for the handler
    true
}

pub fn linux_rt_sigreturn(regs: &mut super::super::SyscallRegs) -> u64 {
    if regs.rsp < 8 {
        return (-14i64) as u64;
    }
    let frame_base = regs.rsp - 8;
    if frame_base & 15 != 8
        || !super::helpers::is_user_range_writable(frame_base, linux_rt_sigframe_size())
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

    // POSIX handlers can edit the interrupted context, including RIP.
    // Copy each value once. Never take selectors, privileged flags or a
    // kernel-space return address from the user-controlled signal frame.
    let uc = frame_base + LINUX_UCONTEXT_OFFSET;
    let get =
        |index: u64| unsafe { *((uc + LINUX_UCONTEXT_MCONTEXT_OFFSET + index * 8) as *const u64) };
    let (rip, rsp) = (get(16), get(15));
    if !is_valid_user_ptr(rip, 1) || !is_valid_user_ptr(rsp, 1) {
        return (-14i64) as u64;
    }
    let mask = unsafe { *((uc + LINUX_UCONTEXT_SIGMASK_OFFSET) as *const u64) };
    use crate::ipc::signal::{SIGKILL, SIGSTOP};
    let old_blocked = mask.rotate_left(1) & !((1 << SIGKILL) | (1 << SIGSTOP));
    crate::task::scheduler::current_signal_set_blocked(old_blocked);

    regs.r8 = get(0);
    regs.r9 = get(1);
    regs.r10 = get(2);
    regs.r11 = get(3);
    regs.r12 = get(4);
    regs.r13 = get(5);
    regs.r14 = get(6);
    regs.r15 = get(7);
    regs.rdi = get(8);
    regs.rsi = get(9);
    regs.rbp = get(10);
    regs.rbx = get(11);
    regs.rdx = get(12);
    regs.rax = get(13);
    regs.rcx = get(14);
    regs.rsp = rsp;
    regs.rip = rip;
    regs.rflags = (get(17) & 0x250dd5) | 0x202;
    #[cfg(target_arch = "x86_64")]
    transfer_fpstate(frame_base + LINUX_FPSTATE_OFFSET, true, None);

    if !mac_program() {
        crate::serial_verbose_println!(
            "lxe linux rt_sigreturn: ok tid={} restore rax={:#x} rip={:#x} rsp={:#x} rbp={:#x} blocked={:#x}",
            crate::task::scheduler::current_tid(),
            regs.rax,
            regs.rip,
            regs.rsp,
            regs.rbp,
            old_blocked
        );
    }

    regs.rax
}
