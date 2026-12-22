// SPDX-License-Identifier: MIT
//! Functions of the Windows kernel and HAL that drivers import. Each entry
//! behaves as documented for its callers. Leave out what is not implemented.
use super::context;
use crate::arch::x86::{pit, smp};
use core::ffi::{c_char, c_void};

/// Drivers bring their own mapping size and expect zero-based numbers.
extern "win64" fn processors(_group: u16) -> u32 {
    smp::cpu_count() as u32
}
extern "win64" fn irql() -> u8 {
    context::irql()
}
extern "win64" fn physical_address(p: *const c_void) -> u64 {
    super::memory::physical(p as u64).unwrap_or(0)
}
/// Arguments are not expanded: they may name memory that is not readable.
unsafe extern "win64" fn print(format: *const c_char) -> i32 {
    let text = core::ffi::CStr::from_ptr(format).to_str().unwrap_or("?");
    crate::serial_verbose_println!("NT driver: {}", text.trim_end());
    0
}
extern "win64" fn bug_check(code: u32) -> ! {
    bug_check_ex(code, 0, 0, 0, 0)
}
extern "win64" fn bug_check_ex(code: u32, a: u64, b: u64, c: u64, d: u64) -> ! {
    crate::serial_println!("NT driver: stop {:#x} ({:#x} {:#x} {:#x} {:#x})", code, a, b, c, d);
    context::abandon("driver reported a fatal error")
}
pub(super) extern "win64" fn stall(us: u32) {
    let start = pit::elapsed_100ns();
    while pit::elapsed_100ns().wrapping_sub(start) < u64::from(us) * 10 {
        core::hint::spin_loop();
    }
}

pub(super) fn find(name: &str) -> Option<u64> {
    let f = match name {
        "DbgPrint" => print as *const () as usize,
        "KeBugCheck" => bug_check as *const () as usize,
        "KeBugCheckEx" => bug_check_ex as *const () as usize,
        "KeGetCurrentIrql" => irql as *const () as usize,
        "KeQueryActiveProcessorCountEx" | "KeQueryMaximumProcessorCountEx" => {
            processors as *const () as usize
        }
        "KeStallExecutionProcessor" => stall as *const () as usize,
        "MmGetPhysicalAddress" => physical_address as *const () as usize,
        _ => return None,
    };
    Some(f as u64)
}
