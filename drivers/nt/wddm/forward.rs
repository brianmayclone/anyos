// SPDX-License-Identifier: MIT
//! IoForwardIrpSynchronously for PCI requests. The caller keeps its IRP
//! and completes it later. The bus finishes inline and returns the status
//! separately from the boolean that says whether it received the request.
use super::super::{
    context,
    storport::{field, set},
};
use super::pcilist;

const HEADER: usize = 0xd0;
const FRAME: usize = 0x48;

pub(super) unsafe extern "win64" fn forward(device: u64, irp: *mut u8) -> u8 {
    if device == 0 || irp.is_null() || context::irql() > 1 || field::<u16>(irp, 0) != 6 {
        return 0;
    }
    let count = usize::from(field::<u8>(irp, 0x42));
    let index = usize::from(field::<u8>(irp, 0x43));
    let size = usize::from(field::<u16>(irp, 2));
    if index < 2 || index > count || count > 127 || size < HEADER + count * FRAME {
        return 0;
    }
    let current = irp.add(HEADER + (index - 1) * FRAME);
    if field::<u64>(irp, 0xb8) != current as u64 {
        return 0;
    }

    // Only the parameters and file object travel down. Never invoke or
    // overwrite the original caller's completion routine.
    let mut lower = [0u8; FRAME];
    lower.as_mut_ptr().copy_from_nonoverlapping(current, 0x38);
    lower[3] = 0;
    set(lower.as_mut_ptr(), 0x28, device);
    if !pcilist::known_target(device) {
        return 0;
    }
    let Some((status, bytes)) = pcilist::firmware(device, irp, lower.as_ptr())
        .or_else(|| pcilist::request(device, lower.as_ptr()))
    else {
        return 0;
    };
    current
        .sub(FRAME)
        .copy_from_nonoverlapping(lower.as_ptr(), FRAME);
    set(irp, 0x30, status);
    set(irp, 0x38, bytes);
    1
}
