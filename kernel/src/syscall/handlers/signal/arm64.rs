//! Signals of Linux programs on ARM64: the frame on the stack of the program,
//! the way into the handler and back. `next_linux_handler` selects the signal.

use super::{
    end_linux_program, enter_handler_mask, linux_mask_from_internal, next_linux_handler, write_siginfo,
    LinuxAction, SA_RESTART,
};
use crate::arch::arm64::{exceptions::ExceptionFrame, syscall::with_interrupts};
use crate::ipc::signal::{SignalInfo, SIGBUS, SIGFPE, SIGILL, SIGKILL, SIGSEGV, SIGSTOP, SIGTRAP};
use crate::syscall::handlers::helpers::{copy_to_user_bytes, copy_user_bytes, is_valid_user_ptr};
use crate::syscall::linux::layout::signal::{ContextHeader, FpsimdContext, RtSigFrame, Stack, FPSIMD_MAGIC, MINIMUM_STACK};
use crate::syscall::linux::{ERESTARTNOINTR, ERESTARTSYS};
use crate::syscall::SyscallRegs;
use crate::task::loader::SIGRETURN_TRAMPOLINE_ADDR;
use crate::task::scheduler;
use alloc::boxed::Box;
use core::mem::{offset_of, size_of};

const EINTR: i32 = 4;
const SIGSYS: u32 = 31;
const SA_ONSTACK: u64 = 0x0800_0000;
const SA_RESTORER: u64 = 0x0400_0000;
const SVC_SIZE: u64 = 4;
const ESR_MAGIC: u32 = 0x4553_5201;
/// Condition flags, the only part of the state that a program may choose.
const PSTATE_FLAGS: u64 = 0xf000_0000;

/// What the program did wrong. A register set may show the syndrome.
#[derive(Clone, Copy)]
struct Fault {
    code: u32,
    addr: u64,
    syndrome: u64,
}

/// The frame of Linux, and above it the record of a function call with which
/// debuggers find the interrupted code.
#[repr(C)]
struct StackFrame {
    signal: RtSigFrame,
    call: [u64; 2],
}

/// After a system call with this result. Returns the value for X0, which still
/// holds the first argument.
pub(crate) fn after_linux_call(frame: &mut ExceptionFrame, mut result: u64) -> u64 {
    let always = result == errno(ERESTARTNOINTR);
    let interrupted = always || result == errno(ERESTARTSYS);
    if !interrupted && scheduler::no_signal_for_return() {
        return result;
    }
    with_interrupts(|| {
        let next = next_linux_handler(|_| false);
        if interrupted {
            if always || next.is_none_or(|(_, action, _, _)| action.1 & SA_RESTART != 0) {
                result = frame.x[0];
                frame.elr_el1 -= SVC_SIZE;
            } else {
                result = errno(EINTR);
            }
        }
        let Some((sig, action, active, blocked)) = next else { return result };
        frame.x[0] = result;
        let info = scheduler::current_signal_info(sig);
        enter_or_end(frame, sig, action, active, blocked, info, None);
        frame.x[0]
    })
}

/// An interrupt came while the program computed. It may never call the kernel.
pub(crate) fn after_interrupt(frame: &mut ExceptionFrame) {
    use crate::task::abi::AbiPersonality::{LinuxX86_64, MacX86_64};
    if scheduler::no_signal_for_return() || !matches!(scheduler::current_thread_abi(), LinuxX86_64 | MacX86_64) {
        return;
    }
    with_interrupts(|| {
        if let Some((sig, action, active, blocked)) = next_linux_handler(|_| false) {
            let info = scheduler::current_signal_info(sig);
            enter_or_end(frame, sig, action, active, blocked, info, None);
        }
    });
}

/// The program itself caused an exception that the kernel cannot resolve. A
/// handler runs before the instruction can be repeated. False if this is not
/// a Linux program or the exception has no signal.
pub(crate) fn after_fault(frame: &mut ExceptionFrame, syndrome: u64, addr: u64) -> bool {
    if !scheduler::current_thread_abi().is_linux64() {
        return false;
    }
    let pc = frame.elr_el1;
    let status = syndrome & 0x3f;
    let (sig, code, addr) = match syndrome >> 26 & 0x3f {
        0x20 | 0x24 => match status & 0x3c {
            // An allowed access to a file only fails for want of the content.
            0x04 if crate::memory::vma::lazy_files::allowed(addr) => (SIGBUS, 2, addr),
            0x04 => (SIGSEGV, 1, addr),
            0x08 | 0x0c => (SIGSEGV, 2, addr),
            _ if status == 0x21 => (SIGBUS, 1, addr),
            _ => (SIGBUS, 3, addr),
        },
        0x00 | 0x0e | 0x18 => (SIGILL, 1, pc),
        0x22 => (SIGBUS, 1, addr),
        // The processor reports no address for a misaligned stack.
        0x26 => (SIGBUS, 1, frame.sp_el0),
        0x2c => (SIGFPE, 0, pc),
        0x30 | 0x3c => (SIGTRAP, 1, pc),
        0x32 => (SIGTRAP, 2, pc),
        _ => return false,
    };
    with_interrupts(|| {
        if !caught(frame, sig, Fault { code, addr, syndrome }, 0) {
            end_linux_program(sig);
        }
    });
    true
}

/// A filter refused a call. The handler sees the registers as before the call.
pub(crate) fn deliver_linux_seccomp_trap(regs: &mut SyscallRegs, number: u32, data: u16) -> bool {
    const SYS_SECCOMP: u32 = 1;
    const AUDIT_ARCH_AARCH64: u64 = 0xc000_00b7;
    // SAFETY: the frame lies on the kernel stack of the running call.
    let frame = unsafe { &mut *regs.frame };
    let fault = Fault { code: SYS_SECCOMP, addr: frame.elr_el1, syndrome: 0 };
    caught(frame, SIGSYS, fault, number as u64 | AUDIT_ARCH_AARCH64 << 32)
        .then(|| {
            // si_errno holds the data of the filter.
            let info = frame.x[1];
            copy_to_user_bytes(info + 4, &(data as u32).to_le_bytes(), 4)
        })
        .unwrap_or(false)
}

/// Call the handler for a signal of the program to itself, if there is one.
/// `value` goes behind the address in the information about the signal.
fn caught(frame: &mut ExceptionFrame, sig: u32, fault: Fault, value: u64) -> bool {
    let blocked = scheduler::current_signal_get_blocked();
    let action = scheduler::current_signal_action(sig);
    if blocked & 1 << sig != 0 || action.0 <= 1 {
        return false;
    }
    let mut info = SignalInfo::empty();
    info.value = value;
    enter(frame, sig, action, blocked, blocked, info, Some(fault))
}

fn enter_or_end(
    frame: &mut ExceptionFrame, sig: u32, action: LinuxAction, active: u64, blocked: u64, info: SignalInfo,
    fault: Option<Fault>,
) {
    if !enter(frame, sig, action, active, blocked, info, fault) {
        end_linux_program(SIGSEGV);
    }
}

/// Put the state of the program on its stack and continue in the handler.
fn enter(
    frame: &mut ExceptionFrame, sig: u32, (handler, flags, restorer, mask): LinuxAction, active: u64, blocked: u64,
    info: SignalInfo, fault: Option<Fault>,
) -> bool {
    if !is_valid_user_ptr(handler, 1) {
        return false;
    }
    let (alt_base, alt_size) = scheduler::current_altstack(None);
    let on_stack = frame.sp_el0.wrapping_sub(alt_base) < alt_size;
    let switch = flags & SA_ONSTACK != 0 && alt_size != 0 && !on_stack;
    let top = if switch { alt_base.wrapping_add(alt_size) } else { frame.sp_el0 };
    let Some(base) = top.checked_sub(size_of::<StackFrame>() as u64).map(|base| base & !15) else {
        return false;
    };
    if (switch || on_stack) && base < alt_base {
        return false;
    }

    let mut new = Box::new(StackFrame { signal: RtSigFrame::EMPTY, call: [frame.x[29], frame.x[30]] });
    let information = new.signal.info.as_mut_ptr() as u64;
    // SAFETY: the record has the 128 bytes of siginfo_t.
    unsafe { write_siginfo(information, sig, info) };
    let context = &mut new.signal.uc;
    context.uc_stack = Stack {
        ss_sp: alt_base,
        ss_flags: if alt_size == 0 { 2 } else { on_stack as i32 },
        pad: 0,
        ss_size: alt_size,
    };
    context.uc_sigmask = linux_mask_from_internal(blocked);
    let machine = &mut context.uc_mcontext;
    machine.regs = frame.x;
    machine.sp = frame.sp_el0;
    machine.pc = frame.elr_el1;
    machine.pstate = frame.spsr_el1;
    scheduler::with_saved_vectors(|saved| {
        let vectors = &mut machine.reserved.fpsimd;
        vectors.vregs = saved.registers;
        vectors.fpcr = saved.control as u32;
        vectors.fpsr = saved.status as u32;
    });
    if let Some(fault) = fault {
        machine.fault_address = fault.addr;
        if fault.syndrome != 0 {
            // The empty record behind this one is already there.
            machine.reserved.terminator = ContextHeader { magic: ESR_MAGIC, size: 16 };
            machine.reserved.pad = fault.syndrome.to_le_bytes();
        }
        new.signal.info[8..12].copy_from_slice(&fault.code.to_le_bytes());
        new.signal.info[16..24].copy_from_slice(&fault.addr.to_le_bytes());
        new.signal.info[24..32].copy_from_slice(&info.value.to_le_bytes());
    }
    // SAFETY: plain numbers without gaps, checked by the sizes in `layout`.
    let bytes = unsafe { core::slice::from_raw_parts((&raw const *new).cast::<u8>(), size_of::<StackFrame>()) };
    if !copy_to_user_bytes(base, bytes, bytes.len()) {
        return false;
    }

    enter_handler_mask(sig, flags, active, mask);
    crate::serial_verbose_println!(
        "lxe linux signal: tid={} sig={} handler={:#x} frame={:#x} pc={:#x} sp={:#x}",
        scheduler::current_tid(), sig, handler, base, frame.elr_el1, frame.sp_el0,
    );
    frame.x[0] = sig as u64;
    frame.x[1] = base + offset_of!(RtSigFrame, info) as u64;
    frame.x[2] = base + offset_of!(RtSigFrame, uc) as u64;
    frame.x[29] = base + offset_of!(StackFrame, call) as u64;
    frame.x[30] = if flags & SA_RESTORER != 0 { restorer } else { SIGRETURN_TRAMPOLINE_ADDR };
    frame.sp_el0 = base;
    frame.elr_el1 = handler;
    frame.spsr_el1 &= PSTATE_FLAGS;
    true
}

/// The handler is done. It may have changed everything in the frame, so only
/// what a program may set itself is taken over.
pub(crate) fn return_from_handler(frame: &mut ExceptionFrame) {
    if with_interrupts(|| restore(frame)).is_none() {
        with_interrupts(|| end_linux_program(SIGSEGV));
    }
}

fn restore(frame: &mut ExceptionFrame) -> Option<()> {
    let base = frame.sp_el0;
    if base % 16 != 0 {
        return None;
    }
    let bytes = copy_user_bytes(base, size_of::<RtSigFrame>(), size_of::<RtSigFrame>())?;
    // SAFETY: the copy is large enough and any bits are valid numbers.
    let old = unsafe { bytes.as_ptr().cast::<RtSigFrame>().read_unaligned() };
    let machine = &old.uc.uc_mcontext;
    if !is_valid_user_ptr(machine.pc, 1) {
        return None;
    }
    let area = offset_of!(RtSigFrame, uc.uc_mcontext.reserved);
    let vectors = vectors_in(&bytes[area..])?;
    let blocked = old.uc.uc_sigmask.rotate_left(1) & !(1 << SIGKILL | 1 << SIGSTOP);
    scheduler::current_signal_set_blocked(blocked);
    scheduler::with_saved_vectors(|saved| {
        saved.registers = vectors.vregs;
        saved.control = vectors.fpcr as u64;
        saved.status = vectors.fpsr as u64;
    });
    frame.x = machine.regs;
    frame.sp_el0 = machine.sp;
    frame.elr_el1 = machine.pc;
    frame.spsr_el1 = machine.pstate & PSTATE_FLAGS;
    restore_stack(&old.uc.uc_stack, machine.sp);
    Some(())
}

/// The stack for signals as the handler left it in the frame. As on Linux, a
/// stack in use stays, and a wrong one is ignored.
fn restore_stack(stack: &Stack, sp: u64) {
    let (base, size) = scheduler::current_altstack(None);
    if sp.wrapping_sub(base) < size {
        return;
    }
    match stack.ss_flags {
        2 => scheduler::current_altstack(Some((0, 0))),
        0 | 1 if stack.ss_size >= MINIMUM_STACK => scheduler::current_altstack(Some((stack.ss_sp, stack.ss_size))),
        _ => return,
    };
}

/// The record with the vector registers. An empty record ends the list.
fn vectors_in(mut area: &[u8]) -> Option<FpsimdContext> {
    const HEAD: usize = size_of::<ContextHeader>();
    let mut found = None;
    loop {
        let word = |at: usize| Some(u32::from_le_bytes(area.get(at..at + 4)?.try_into().ok()?));
        let (magic, size) = (word(0)?, word(4)? as usize);
        match magic {
            0 if size == 0 => return found,
            FPSIMD_MAGIC if size == size_of::<FpsimdContext>() && area.len() >= size && found.is_none() => {
                // SAFETY: the record is complete and any bits are valid numbers.
                found = Some(unsafe { area.as_ptr().cast::<FpsimdContext>().read_unaligned() });
            }
            ESR_MAGIC if size >= HEAD => {}
            _ => return None,
        }
        if size % 16 != 0 {
            return None;
        }
        area = area.get(size..)?;
    }
}

const fn errno(number: i32) -> u64 {
    -(number as i64) as u64
}
