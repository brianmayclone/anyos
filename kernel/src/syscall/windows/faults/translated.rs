//! Exceptions of x64 programs in the translator. It reports what the x86
//! processor would. The program sees the same as on such a processor: the
//! dispatcher of its own library runs on its own stack.

use super::*;

/// RIP, EFLAGS, RSP, vector, error code and address. The first three are also
/// where the program goes on.
const WORDS: usize = 6;

/// Zero if a dispatcher runs now, otherwise the code to end the process with.
pub(in crate::syscall::windows) fn deliver(place: u64) -> u64 {
    if !super::super::host::present() {
        return super::super::library::STATUS_INVALID_SYSTEM_SERVICE;
    }
    let Some(bytes) = helpers::copy_user_bytes(place, WORDS * 8, WORDS * 8) else { return u64::from(ACCESS_VIOLATION) };
    let mut given = [0u64; WORDS];
    for (value, bytes) in given.iter_mut().zip(bytes.chunks_exact(8)) {
        *value = bytes.iter().rev().fold(0, |value, &byte| value << 8 | u64::from(byte));
    }
    match dispatch(given) {
        Ok(goes_on) => {
            for (at, value) in goes_on.into_iter().enumerate() {
                if !write_user_u64(place + at as u64 * 8, value) {
                    return u64::from(ACCESS_VIOLATION);
                }
            }
            0
        }
        Err(code) => u64::from(code),
    }
}

fn dispatch([rip, flags, rsp, vector, error, address]: [u64; WORDS]) -> Result<[u64; 3], u32> {
    // The number of a gate comes from INT n. No handler runs then.
    if vector == 13 && error & 2 != 0 {
        return Err(if error >> 3 == 0x29 { FAIL_FAST } else { ACCESS_VIOLATION });
    }
    let (mut code, back, count, args) = describe(vector, error, address).ok_or(ILLEGAL_INSTRUCTION)?;
    let guard = current().ok_or(code)?;
    let ip = rip.wrapping_sub(back);
    if guard.unhandled.swap(NOWHERE, Ordering::AcqRel) == ip {
        return Err(guard.code.load(Ordering::Acquire));
    }
    if vector == 14 && guard.overflow(address) {
        code = STACK_OVERFLOW;
    } else if vector == 14 && error & 1 == 0 && crate::memory::vma::lazy_files::allowed(address) {
        code = IN_PAGE_ERROR;
    }
    guard.code.store(code, Ordering::Release);
    report(code, ip, args);
    let base = super::super::lookup_current_module_base("wxegdi.dll").ok_or(code)?;
    let entry = resolve_user_export_by_name(base, "KiUserExceptionDispatcher", 0).ok_or(code)?;
    if rip == entry {
        return Err(code); // the dispatcher itself failed
    }
    const TRAP: u64 = 0x100;
    let flags = flags & if vector == 1 { !TRAP } else { u64::MAX };
    let sp = rsp.checked_sub(64).ok_or(code)? & !15;
    let packet = packet([ip, flags, rsp, u64::from(code), u64::from(count), args[0], args[1], 0]);
    if !helpers::copy_to_user_bytes(sp, &packet, packet.len()) {
        return Err(code);
    }
    // Clear TF, DF and AC during dispatch.
    Ok([entry, flags & !(TRAP | 0x400 | 0x40000), sp])
}
