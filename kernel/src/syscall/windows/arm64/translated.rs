//! Calls of x86-64 programs that run in the translator, see
//! docs/arm64/steam.md. The translator passes the registers of the program,
//! and the services that x86-64 has as well answer them.

use super::*;

/// Outside of all numbers a program itself may call.
pub(super) const CALL: u32 = 0x2000;
/// Once per process: X0 is where exceptions of the program continue.
pub(super) const FAULT_ENTRY: u32 = 0x2001;

/// RAX, R10, RDX, R8, R9, RSP and RIP as eight bytes each. The program goes on
/// at RIP, which only the library calls of ntdll change.
const REGISTERS: usize = 7;

const CREATE_THREAD: u32 = 0x027a;
const ERROR_BAD_EXE_FORMAT: u32 = 193;
const STATUS_ACCESS_VIOLATION: u64 = 0xC000_0005;

/// These replace or start a set of registers. For a program in the translator
/// that is not the one of the ARM64 thread, so it needs a way of its own.
fn own_way(service: u32, first: u64, second: u64) -> bool {
    match service {
        // A CONTEXT is one of the program, not of the ARM64 thread. And a
        // single thread may only stop where it holds no lock of the translator.
        threads::SUSPEND => matches!(second, 0 | 3 | 5 | 6),
        debugger::SERVICE => first == 5,
        CONTINUE | RAISE_EXCEPTION | faults::SERVICE | CREATE_THREAD => true,
        _ => false,
    }
}

/// The values count no more than those of a program on x86-64, and the program
/// could make each of these calls directly as well.
pub(super) fn call(frame: &mut ExceptionFrame) -> u64 {
    let Some(bytes) = crate::syscall::handlers::helpers::copy_user_bytes(frame.x[0], REGISTERS * 8, REGISTERS * 8) else {
        return STATUS_ACCESS_VIOLATION;
    };
    let mut given = [0u64; REGISTERS];
    for (value, bytes) in given.iter_mut().zip(bytes.chunks_exact(8)) {
        *value = bytes.iter().rev().fold(0, |value, &byte| value << 8 | byte as u64);
    }
    let [rax, r10, rdx, r8, r9, rsp, rip] = given;
    if own_way(rax as u32, r10, rdx) {
        return library::STATUS_INVALID_SYSTEM_SERVICE;
    }
    if let library::FIRST..=library::LAST = rax as u32 {
        let Some(entry) = library::entry() else { return library::STATUS_INVALID_SYSTEM_SERVICE };
        let place = frame.x[0] + (REGISTERS as u64 - 1) * 8;
        return if write_user_u64(place, entry) { rax & 0xFFFF_FFFF } else { STATUS_ACCESS_VIOLATION };
    }
    // The initializers of a library that comes later need a list of their own.
    if matches!(rax as u32, WXE_PRIV_LOAD_LIBRARY_A | WXE_PRIV_LOAD_LIBRARY_W) {
        write_user_u32(last_error_address(), ERROR_BAD_EXE_FORMAT);
        return 0;
    }
    if let Some(answer) = host::refuse(rax as u32, r10, rdx, r8, r9) {
        return answer;
    }
    // Without a frame `argument` looks at the stack, like on x86-64.
    let regs = crate::syscall::linux::arm64::registers(rax as u32 as u64, frame);
    dispatch(&mut SyscallRegs { r10, rdx, r8, r9, rsp, rip, frame: core::ptr::null_mut(), ..regs })
}
