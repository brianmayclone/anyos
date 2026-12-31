// SPDX-License-Identifier: MIT
//! A driver asks on whose behalf it is called. The token is one object for all, and
//! its handle says whether the kernel or a program stood behind the call.
use super::{
    super::{executive, memory},
    identity::{describe, Who},
};
use core::sync::atomic::{AtomicBool, Ordering};

const OK: u32 = 0;
const UNSUPPORTED: u32 = 0xc000_00bb;
const BAD_HANDLE: u32 = 0xc000_0008;
const INVALID: u32 = 0xc000_000d;
const SMALL: u32 = 0xc000_0023;
const NO_MEMORY: u32 = 0xc000_009a;
/// Not used by files, keys and events
const SYSTEM: u64 = 0x5e79_0000;
const USER: u64 = 0x5e79_0004;

/// The thread of the card runs one job after the other, so one flag is enough.
static FOR_OTHERS: AtomicBool = AtomicBool::new(false);

/// Work that came from another thread, and so perhaps from a program
pub(super) fn for_others<T>(work: impl FnOnce() -> T) -> T {
    let before = FOR_OTHERS.swap(true, Ordering::AcqRel);
    let result = work();
    FOR_OTHERS.store(before, Ordering::Release);
    result
}
fn who() -> Who {
    if FOR_OTHERS.load(Ordering::Acquire) { Who::User } else { Who::System }
}
fn handle() -> u64 {
    if who() == Who::System { SYSTEM } else { USER }
}

unsafe extern "win64" fn open(object: u64, _: u32, _: u64, _: u32, _: u64, _: u8, out: *mut u64) -> u32 {
    if out.is_null() {
        return INVALID;
    }
    out.write(0);
    if object != executive::token() {
        crate::serial_println!("NT display: no handle for the object {:#x}", object);
        return UNSUPPORTED;
    }
    out.write(handle());
    OK
}
unsafe extern "win64" fn open_of_process(process: u64, _: u32, _: u32, out: *mut u64) -> u32 {
    if out.is_null() {
        return INVALID;
    }
    out.write(0);
    // NtCurrentProcess
    if process != u64::MAX {
        return BAD_HANDLE;
    }
    out.write(handle());
    OK
}
fn unknown(class: u32) -> u32 {
    crate::serial_println!("NT display: class {} of a token is not known", class);
    UNSUPPORTED
}
unsafe extern "win64" fn ask(handle: u64, class: u32, out: *mut u8, bytes: u32, needed: *mut u32) -> u32 {
    let who = match handle {
        SYSTEM => Who::System,
        USER => Who::User,
        _ => return BAD_HANDLE,
    };
    let Some(answer) = describe(who, class, out as u64) else { return unknown(class) };
    if !needed.is_null() {
        needed.write(answer.len() as u32);
    }
    if out.is_null() || (bytes as usize) < answer.len() {
        return SMALL;
    }
    out.copy_from_nonoverlapping(answer.as_ptr(), answer.len());
    OK
}
/// The driver frees the answer.
unsafe extern "win64" fn ask_object(object: u64, class: u32, out: *mut u64) -> u32 {
    if object != executive::token() || out.is_null() {
        return INVALID;
    }
    out.write(0);
    // Single numbers come in another way here, which is not built.
    let Some(size) = describe(who(), class, 0).filter(|a| a.len() > 8).map(|a| a.len()) else { return unknown(class) };
    let place = memory::allocate(size);
    if place.is_null() {
        return NO_MEMORY;
    }
    if let Some(answer) = describe(who(), class, place as u64) {
        place.copy_from_nonoverlapping(answer.as_ptr(), size);
    }
    out.write(place as u64);
    OK
}

pub(super) fn find(name: &str) -> Option<u64> {
    let f = match name {
        "ObOpenObjectByPointer" => open as *const () as usize,
        "ZwOpenProcessTokenEx" => open_of_process as *const () as usize,
        "ZwQueryInformationToken" => ask as *const () as usize,
        "SeQueryInformationToken" => ask_object as *const () as usize,
        _ => return None,
    };
    Some(f as u64)
}
