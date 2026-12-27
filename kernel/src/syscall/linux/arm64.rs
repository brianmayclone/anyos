//! System calls of Linux programs on ARM64. They have their own numbers and
//! registers. Behind this file both computers use the numbers of x86-64.

use super::{handlers, layout::flags, linux_err, numbers_arm64, seccomp, SyscallRegs, ENOSYS, ERESTARTNOINTR, ERESTARTSYS};
use crate::arch::arm64::{exceptions::ExceptionFrame, syscall::with_interrupts};
use crate::task::abi::AbiPersonality;

/// Numbers of ARM64
const RT_SIGRETURN: u32 = 139;
/// Numbers of x86-64
const CLONE: u64 = 56;
const FCNTL: u64 = 72;
const MQ_OPEN: u64 = 240;
const OPENAT: u64 = 257;
const PIPE2: u64 = 293;
const OPEN_BY_HANDLE_AT: u64 = 304;
const F_GETFL: u64 = 3;
const F_SETFL: u64 = 4;

/// Number in X8, arguments in X0 to X5.
pub(crate) fn dispatch(abi: AbiPersonality, frame: &mut ExceptionFrame) -> u64 {
    if frame.x[8] as u32 == RT_SIGRETURN {
        handlers::return_from_handler(frame);
        handlers::after_interrupt(frame);
        return frame.x[0];
    }
    let result = with_interrupts(|| call(abi, frame));
    if abi != AbiPersonality::AndroidX86_64 {
        return handlers::after_linux_call(frame, result);
    }
    // No signal delivery follows here that could restart a call.
    if [ERESTARTSYS, ERESTARTNOINTR].map(linux_err).contains(&result) {
        return linux_err(super::EINTR);
    }
    result
}

fn call(abi: AbiPersonality, frame: &mut ExceptionFrame) -> u64 {
    let guest = frame.x[8] as u32;
    let arguments = core::array::from_fn(|i| frame.x[i]);
    // Filters know the numbers of the program and also see unknown ones.
    let mut filtered = registers(guest as u64, frame);
    if let Some(result) = seccomp::check(guest, frame.elr_el1, arguments, Some(&mut filtered)) {
        return result;
    }
    // An unknown number must not be taken for one of x86-64.
    let Some(number) = numbers_arm64::to_x86_64(guest as u64) else {
        if abi == AbiPersonality::MacX86_64 {
            return super::mac::arm64::extension(frame);
        }
        return linux_err(ENOSYS);
    };
    let mut regs = registers(number, frame);
    let asks_flags = number == FCNTL && regs.rsi as u32 as u64 == F_GETFL;
    if let Some(open_flags) = flags_of(&mut regs) {
        *open_flags = flags::to_x86_64(*open_flags);
    }
    let result = match abi {
        AbiPersonality::LinuxX86_64 => super::dispatch(&mut regs),
        AbiPersonality::AndroidX86_64 => super::dispatch_android(&mut regs),
        AbiPersonality::MacX86_64 => super::dispatch_mac(&mut regs),
        _ => return linux_err(ENOSYS),
    };
    if asks_flags && (result as i64) >= 0 {
        return flags::from_x86_64(result);
    }
    result
}

/// The argument with the flags of `open`, some of which have other values.
fn flags_of(regs: &mut SyscallRegs) -> Option<&mut u64> {
    match regs.rax {
        OPENAT | OPEN_BY_HANDLE_AT => Some(&mut regs.rdx),
        PIPE2 | MQ_OPEN => Some(&mut regs.rsi),
        FCNTL if regs.rsi as u32 as u64 == F_SETFL => Some(&mut regs.rdx),
        _ => None,
    }
}

/// The registers in the order of x86-64, which the shared code uses.
pub(crate) fn registers(number: u64, frame: &mut ExceptionFrame) -> SyscallRegs {
    let [a1, a2, a3, mut a4, mut a5, a6, ..] = frame.x;
    if number == CLONE {
        // ARM64 has the thread pointer before the address of the child number.
        (a4, a5) = (a5, a4);
    }
    SyscallRegs {
        rax: number,
        rdi: a1,
        rsi: a2,
        rdx: a3,
        r10: a4,
        r8: a5,
        r9: a6,
        rip: frame.elr_el1,
        rsp: frame.sp_el0,
        rbp: frame.x[29],
        r15: 0,
        r14: 0,
        r13: 0,
        r12: 0,
        r11: 0,
        rcx: 0,
        rbx: 0,
        cs: 0,
        rflags: 0,
        ss: 0,
        frame,
    }
}
