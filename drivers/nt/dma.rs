// SPDX-License-Identifier: MIT
//! Transactions of the driver framework: a buffer goes to the hardware in
//! pieces that it can take, one after another.
use super::{
    context,
    ndis::pieces,
    storport::field,
    wdf::{call, create, hand_out, host, object, Kind, DISPATCH, INVALID, NO_MEMORY, OK},
};
use alloc::{boxed::Box, vec::Vec};

const MORE: u32 = 0xc000_0016; // STATUS_MORE_PROCESSING_REQUIRED

#[derive(Default)]
pub(super) struct Transaction {
    longest: usize,
    program: u64,
    direction: u32,
    mdl: u64,
    offset: usize,
    length: usize,
    /// Bytes that are through, and the ones with the hardware now
    done: usize,
    current: usize,
    argument: u64,
    request: u64,
    /// SCATTER_GATHER_LIST of the current piece
    list: Vec<u64>,
}
fn transaction(handle: u64) -> &'static mut Transaction {
    match &mut object(handle).kind {
        Kind::Transaction(t) => t,
        _ => context::abandon("driver passed a handle of another kind as a transaction"),
    }
}
unsafe extern "win64" fn new(_: u64, dma: u64, attributes: *const u8, out: *mut u64) -> u32 {
    let Kind::Dma { longest } = object(dma).kind else { return INVALID };
    let t = Transaction { longest: longest.max(1), ..Default::default() };
    hand_out(create(Kind::Transaction(Box::new(t)), attributes, dma), out)
}
unsafe extern "win64" fn at_offset(
    _: u64, handle: u64, program: u64, direction: u32, mdl: u64, offset: usize, length: usize,
) -> u32 {
    if program == 0 || mdl == 0 || length == 0 {
        return INVALID;
    }
    let t = transaction(handle);
    *t = Transaction { longest: t.longest, program, direction, mdl, offset, length, ..Default::default() };
    OK
}
unsafe extern "win64" fn at_address(
    _: u64, handle: u64, program: u64, direction: u32, mdl: *const u8, address: u64, length: usize,
) -> u32 {
    if mdl.is_null() {
        return INVALID;
    }
    // The address counts from the first byte that the list describes.
    let first = field::<u64>(mdl, 0x20) + u64::from(field::<u32>(mdl, 0x2c));
    let Some(offset) = address.checked_sub(first) else { return INVALID };
    at_offset(0, handle, program, direction, mdl as u64, offset as usize, length)
}
unsafe extern "win64" fn at_request(_: u64, _handle: u64, _request: u64, _program: u64, _direction: u32) -> u32 {
    0xc000_00bb // requests here have no buffers of a program
}
/// Hand the next piece to the driver, which starts the hardware.
unsafe fn next(handle: u64) -> bool {
    let t = transaction(handle);
    t.current = (t.length - t.done).min(t.longest);
    let Some(parts) = pieces(t.mdl as *const u8, t.offset + t.done, t.current) else { return false };
    t.list = alloc::vec![parts.len() as u64, 0];
    for (address, bytes) in parts {
        t.list.extend([address, bytes as u64, 0]);
    }
    let (program, direction, argument, list) = (t.program, t.direction, t.argument, t.list.as_ptr() as u64);
    let old = context::raise(DISPATCH);
    let started = call!(program, handle, host().state().device, argument, direction, list) as u8 != 0;
    context::lower(old);
    started
}
unsafe extern "win64" fn execute(_: u64, handle: u64, argument: u64) -> u32 {
    transaction(handle).argument = argument;
    if next(handle) { OK } else { NO_MEMORY }
}
unsafe extern "win64" fn release(_: u64, handle: u64) -> u32 {
    let t = transaction(handle);
    *t = Transaction { longest: t.longest, ..Default::default() };
    OK
}
unsafe extern "win64" fn completed(_: u64, handle: u64, status: *mut u32) -> u8 {
    completed_with(0, handle, transaction(handle).current, status)
}
unsafe extern "win64" fn completed_with(_: u64, handle: u64, bytes: usize, status: *mut u32) -> u8 {
    let t = transaction(handle);
    t.done += bytes.min(t.current);
    t.current = 0;
    if t.done >= t.length {
        status.write(OK);
        return 1;
    }
    if next(handle) {
        status.write(MORE);
        0
    } else {
        status.write(NO_MEMORY);
        1
    }
}
unsafe extern "win64" fn completed_final(_: u64, handle: u64, bytes: usize, status: *mut u32) -> u8 {
    let t = transaction(handle);
    t.done += bytes.min(t.current);
    t.current = 0;
    status.write(OK);
    1
}
extern "win64" fn moved(_: u64, handle: u64) -> usize {
    transaction(handle).done
}
extern "win64" fn limit(_: u64, handle: u64, longest: usize) {
    transaction(handle).longest = longest.max(1);
}
extern "win64" fn request_of(_: u64, handle: u64) -> u64 {
    transaction(handle).request
}
extern "win64" fn current(_: u64, handle: u64) -> usize {
    transaction(handle).current
}
extern "win64" fn device_of(_: u64, _handle: u64) -> u64 {
    host().state().device
}
/// Nothing waits for memory here, so there is nothing to take back.
extern "win64" fn cancel(_: u64, _handle: u64) -> u8 {
    0
}
pub(super) fn fill(t: &mut [usize]) {
    let all = [
        (98, new as *const () as usize),
        (99, at_address as *const () as usize),
        (100, at_request as *const () as usize),
        (101, execute as *const () as usize),
        (102, release as *const () as usize),
        (103, completed as *const () as usize),
        (104, completed_with as *const () as usize),
        (105, completed_final as *const () as usize),
        (106, moved as *const () as usize),
        (107, limit as *const () as usize),
        (108, request_of as *const () as usize),
        (109, current as *const () as usize),
        (110, device_of as *const () as usize),
        (406, at_offset as *const () as usize),
        (414, cancel as *const () as usize),
    ];
    for (i, f) in all {
        t[i] = f;
    }
}
