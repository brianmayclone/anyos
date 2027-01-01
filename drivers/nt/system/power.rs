// SPDX-License-Identifier: MIT
//! Only the already powered display adapter can complete a request here.
//! No bus transition or wake request is implemented.
use super::{active_display, INVALID, UNSUPPORTED};

const SET_POWER: u8 = 2;
const QUERY_POWER: u8 = 3;
const WAIT_WAKE: u8 = 0;
const D0: u32 = 1;
const INVALID_PARAMETER_2: u32 = 0xc000_00f0;
const PENDING: u32 = 0x103;

type Completion = unsafe extern "win64" fn(u64, u8, u32, u64, *const [u64; 2]);

pub(super) unsafe extern "win64" fn request(
    device: u64,
    minor: u8,
    state: u32,
    done: Option<Completion>,
    argument: u64,
    irp: *mut u64,
) -> u32 {
    if device == 0 {
        return INVALID;
    }
    match minor {
        WAIT_WAKE => return UNSUPPORTED,
        QUERY_POWER | SET_POWER => {}
        _ => return INVALID_PARAMETER_2,
    }
    // A caller may ask for an IRP pointer only for WAIT_WAKE.
    if !irp.is_null() || !(1..=4).contains(&state) {
        return INVALID;
    }
    if state != D0 || !active_display(device) {
        return UNSUPPORTED;
    }
    // Completion may run before the call returns. No lock is held here.
    if let Some(callback) = done {
        callback(device, minor, state, argument, &[0, 0]);
    }
    PENDING
}
