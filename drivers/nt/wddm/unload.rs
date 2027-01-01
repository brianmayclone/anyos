// SPDX-License-Identifier: MIT
//! DxgKrnl is built into the display kernel and has no DriverUnload entry.
//! Keep the current reply until the two vendor paths have been compared.
use super::super::{objects::unicode, trace};

const INVALID_DEVICE_REQUEST: u32 = 0xc000_0010;
const NOT_FOUND: u32 = 0xc000_0034;
const INVALID_PARAMETER: u32 = 0xc000_000d;

unsafe fn disposition(service: *const u8) -> u32 {
    if service.is_null() {
        return INVALID_PARAMETER;
    }
    let bytes = service.cast::<u16>().read_unaligned();
    let capacity = service.add(2).cast::<u16>().read_unaligned();
    if bytes == 0
        || bytes % 2 != 0
        || bytes > capacity
        || service
            .add(8)
            .cast::<*const u16>()
            .read_unaligned()
            .is_null()
    {
        return INVALID_PARAMETER;
    }
    let name = unicode(service);
    match name.rsplit('\\').next() {
        Some("") | None => INVALID_PARAMETER,
        Some(last) if last.eq_ignore_ascii_case("DxgKrnl") => INVALID_DEVICE_REQUEST,
        _ => NOT_FOUND,
    }
}

/// The trace identifies the built-in service without printing names
/// supplied by the driver. When disabled, do not even read its pointer.
pub(super) unsafe extern "win64" fn unload(service: *const u8) -> u32 {
    if trace::on() {
        crate::serial_println!(
            "NT display: ZwUnloadDriver would return {:#x}",
            disposition(service)
        );
    }
    0
}
