//! Services of ntdll that the runtime implements in user mode. Their stubs
//! are system calls like all others, because programs with a sandbox copy
//! and redirect them. The kernel sends such a call to an entry in ntdll that
//! jumps to the function.

use super::{current_process_pd, lookup_current_module_base, resolve_user_export_by_name, SyscallRegs, WXE_PROCESSES};

/// Numbers from here on, see `LIBRARY_CALLS` in libs/libwxecore/src/wxedll.rs
pub(super) const FIRST: u32 = 0x1000;
pub(super) const LAST: u32 = 0x1FFF;

pub(super) const STATUS_INVALID_SYSTEM_SERVICE: u64 = 0xC000_001C;

/// Leaves everything but the instruction pointer unchanged.
pub(super) fn call(regs: &mut SyscallRegs) -> u64 {
    let Some(entry) = entry() else { return STATUS_INVALID_SYSTEM_SERVICE };
    regs.rip = entry;
    regs.rax & 0xFFFF_FFFF
}

pub(super) fn entry() -> Option<u64> {
    let pd = current_process_pd()?;
    let known = WXE_PROCESSES.lock().iter().find(|p| p.pd == pd)?.library_entry;
    if known != 0 {
        return Some(known);
    }
    let base = lookup_current_module_base("ntdll.dll")?;
    // Returning to an address outside of user space would fault in the kernel.
    let entry = resolve_user_export_by_name(base, "WxeLibraryCall", 0).filter(|&entry| entry < 1 << 47)?;
    WXE_PROCESSES.lock().iter_mut().find(|p| p.pd == pd)?.library_entry = entry;
    Some(entry)
}
