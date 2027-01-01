// SPDX-License-Identifier: MIT
//! The only functions for drivers, besides those for exceptions, that touch the wide
//! registers of the processor. `tests/drivers/nt/registers.rs` runs them on the host.
use super::{
    memory,
    storport::{field, set},
};
use crate::{arch::x86::cpuid::user_xstate_mask, task::thread::FPU_STATE_SIZE};

const OK: u32 = 0;
const NO_MEMORY: u32 = 0xc000_009a;
const UNSUPPORTED: u32 = 0xc000_00bb;
/// Places in XSTATE_SAVE, which is opaque for drivers
const PARTS: usize = 0;
const AREA: usize = 24;

// The kernel is built without these registers, so nothing else may stand between the two
// ends: the first use after a change of threads traps, and `uses` allows that only here.
// The argument of sqrt stays in the register where the driver put it.
core::arch::global_asm!(
    // The compiler may put those who use them into another object file.
    ".globl anyos_nt_wide_begin, anyos_nt_sqrt, anyos_nt_wide_save",
    ".globl anyos_nt_wide_restore, anyos_nt_wide_end",
    "anyos_nt_wide_begin:",
    "anyos_nt_sqrt:", "sqrtsd xmm0, xmm0", "ret",
    // (area in rcx, parts in edx)
    "anyos_nt_wide_save:", "mov eax, edx", "xor edx, edx", "xsave64 [rcx]", "ret",
    "anyos_nt_wide_restore:", "mov eax, edx", "xor edx, edx", "xrstor64 [rcx]", "ret",
    "anyos_nt_wide_end:",
);
unsafe extern "win64" {
    fn anyos_nt_wide_begin();
    fn anyos_nt_wide_end();
    fn anyos_nt_sqrt();
    fn anyos_nt_wide_save(area: u64, parts: u32);
    fn anyos_nt_wide_restore(area: u64, parts: u32);
}
/// Whether this code may find the registers of its thread not loaded yet
pub(super) fn uses(rip: u64) -> bool {
    (anyos_nt_wide_begin as *const () as u64..anyos_nt_wide_end as *const () as u64).contains(&rip)
}
fn aligned(block: u64) -> u64 {
    block.next_multiple_of(64)
}

/// `KeSaveExtendedProcessorState`: the registers of these parts, as the caller has them now.
/// The parts are those of XCR0. What the processor or anyOS does not offer is refused.
unsafe extern "win64" fn save(parts: u64, out: *mut u8) -> u32 {
    set(out, AREA, 0u64);
    if !crate::arch::hal::has_xsave() || parts & !u64::from(user_xstate_mask()) != 0 {
        return UNSUPPORTED;
    }
    // Cleared, as XSAVE wants the head of the area
    let block = memory::allocate(FPU_STATE_SIZE + 64) as u64;
    if block == 0 {
        return NO_MEMORY;
    }
    anyos_nt_wide_save(aligned(block), parts as u32);
    set(out, PARTS, parts);
    set(out, AREA, block);
    OK
}
/// `KeRestoreExtendedProcessorState`, once for each call above that worked
unsafe extern "win64" fn restore(saved: *mut u8) {
    let block: u64 = field(saved, AREA);
    if block != 0 {
        anyos_nt_wide_restore(aligned(block), field::<u64>(saved, PARTS) as u32);
        set(saved, AREA, 0u64);
        memory::free(block as *mut u8);
    }
}

pub(super) fn find(name: &str) -> Option<u64> {
    let f = match name {
        "KeRestoreExtendedProcessorState" => restore as *const () as usize,
        "KeSaveExtendedProcessorState" => save as *const () as usize,
        "sqrt" => anyos_nt_sqrt as *const () as usize,
        _ => return None,
    };
    Some(f as u64)
}
