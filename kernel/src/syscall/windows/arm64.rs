//! The calls of ARM64 Windows programs and the registers they start with.
//! The contract is in docs/arm64-wxe-abi.md.

use super::*;
use crate::arch::arm64::exceptions::ExceptionFrame;
use crate::task::scheduler;

mod translated;

/// Architecture and old processor type of the current program:
/// PROCESSOR_ARCHITECTURE_AMD64 and PROCESSOR_AMD_X8664 under the translator,
/// otherwise PROCESSOR_ARCHITECTURE_ARM64 and zero.
pub(super) fn processor_numbers() -> (u8, u32) {
    if host::present() { (9, 8664) } else { (12, 0) }
}

/// NtContinue and NtRaiseException. On x86-64 the runtime does both itself.
const CONTINUE: u32 = 0x0013;
const RAISE_EXCEPTION: u32 = 0x0014;

/// Service in X8, the first eight arguments in X0 to X7.
pub(crate) fn call(frame: &mut ExceptionFrame) -> u64 {
    let result = service(frame);
    // X18 is the thread environment block on every way back, whatever the
    // program did to it.
    frame.x[18] = scheduler::current_thread_windows_gs_base();
    result
}

fn service(frame: &mut ExceptionFrame) -> u64 {
    let [first, second, third, fourth, ..] = frame.x;
    // Continuing and raising replace all registers, X0 included.
    match frame.x[8] as u32 {
        CONTINUE => return faults::resume(frame, first),
        translated::CALL => return translated::call(frame),
        translated::FAULT => return faults::translated::deliver(frame.x[0]),
        translated::FAULT_ENTRY => return faults::set_entry(frame.x[0]),
        RAISE_EXCEPTION => return faults::raise(frame, first, second, third as u32 != 0),
        // The runtime takes over with all registers of the call.
        library::FIRST..=library::LAST => {
            let Some(entry) = library::entry().filter(|entry| entry % 4 == 0) else {
                return library::STATUS_INVALID_SYSTEM_SERVICE;
            };
            frame.elr_el1 = entry;
            return first;
        }
        _ => {}
    }
    let number = frame.x[8] as u32;
    let forgotten = host::forget(number, &frame.x);
    let mut regs = crate::syscall::linux::arm64::registers(number as u64, frame);
    // The shared services expect the order of x86-64.
    (regs.r10, regs.rdx, regs.r8, regs.r9) = (first, second, third, fourth);
    let result = dispatch(&mut regs);
    host::remember(number, &frame.x, result, forgotten);
    result
}

/// Argument `n`, counted from one. The ninth is at SP. Calls from the
/// translator have no frame, and the fifth lies behind the return address and
/// the room for four.
pub(super) fn argument(regs: &SyscallRegs, n: u32) -> Option<u64> {
    match n {
        0..=4 => None,
        _ if regs.frame.is_null() => read_user_u64(regs.rsp.checked_add(n as u64 * 8)?),
        // SAFETY: the registers live on the kernel stack for the whole call.
        5..=8 => Some(unsafe { (*regs.frame).x[n as usize - 1] }),
        _ => read_user_u64(regs.rsp.checked_add((n as u64 - 9) * 8)?),
    }
}

/// X0, X30 and X18 of a new thread. For Windows the first two are what lies
/// at SP. The start code of the runtime reads them there and sets its own.
pub(crate) fn start_registers(stack: u64, link: u64) -> (u64, u64, u64) {
    use crate::task::abi::AbiPersonality::WindowsX86_64;
    if scheduler::current_thread_abi() != WindowsX86_64 {
        return (0, link, 0);
    }
    let first = read_user_u64(stack).unwrap_or(0);
    let back = read_user_u64(stack + 8).unwrap_or(0);
    (first, back, scheduler::current_thread_windows_gs_base())
}

/// The drivers export no list of USB or I²C touchpads.
pub(super) fn devices() -> u64 {
    0
}

/// Time since the start in steps of 100 ns.
pub(super) fn elapsed_100ns() -> u64 {
    use crate::arch::hal::cycles;
    (u128::from(cycles::now()) * 10_000_000 / u128::from(cycles::per_second().max(1))) as u64
}
