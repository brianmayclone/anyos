// SPDX-License-Identifier: MIT
//! A driver asks on whose behalf it is called. The token is one object for all, and
//! its handle says whether the kernel or a program stood behind the call.
use super::{
    super::{access::Caller, executive, memory},
    identity::{describe, sids, Others, Who},
};
use crate::{sync::spinlock::Spinlock, task::scheduler};

const OK: u32 = 0;
const UNSUPPORTED: u32 = 0xc000_00bb;
const BAD_HANDLE: u32 = 0xc000_0008;
const INVALID: u32 = 0xc000_000d;
const SMALL: u32 = 0xc000_0023;
const NO_MEMORY: u32 = 0xc000_009a;
/// Not used by files, keys and events
const SYSTEM: u64 = 0x5e79_0000;
const USER: u64 = 0x5e79_0004;

static OTHERS: Spinlock<Others> = Spinlock::new(Others::new());

/// Work that came from another thread, and so perhaps from a program. A thread that
/// ends in the middle stays in the list, which can only take rights away.
pub(super) fn for_others<T>(work: impl FnOnce() -> T) -> T {
    let own = scheduler::current_tid();
    OTHERS.lock().begin(own);
    let result = work();
    OTHERS.lock().end(own);
    result
}
fn who() -> Who {
    OTHERS.lock().who(scheduler::current_tid())
}
/// The same for a check of rights
pub(in crate::drivers::nt) fn caller() -> Caller {
    let who = who();
    let system = who == Who::System;
    Caller { system, sids: sids(who), level: if system { 0x4000 } else { 0x2000 } }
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
