// SPDX-License-Identifier: MIT
//! Objects behind handles. A number that no table knows is never an object: a driver
//! may pass on what a program has given to it, and would then write to that address.
use super::{context, events, process};

const INVALID: u32 = 0xc000_000d;
const BAD_HANDLE: u32 = 0xc000_0008;
const WRONG_KIND: u32 = 0xc000_0024;
const UNSUPPORTED: u32 = 0xc000_00bb;
/// What `PsThreadType` and `ExEventObjectType` point to
pub(crate) const THREAD: u64 = 1;
pub(crate) const EVENT: u64 = 2;

/// Handles of threads are the addresses of their objects, which stay until the driver
/// has ended.
#[derive(Default)]
pub(crate) struct Threads(alloc::vec::Vec<u64>);

impl Threads {
    pub(crate) fn add(&mut self, object: u64) -> bool {
        let room = self.0.try_reserve(1).is_ok();
        if room {
            self.0.push(object);
        }
        room
    }
    pub(crate) fn remove(&mut self, object: u64) {
        self.0.retain(|&o| o != object);
    }
}

/// ObReferenceObjectByHandle. A `mode` other than zero means that the handle is one of
/// the program.
pub(crate) unsafe extern "win64" fn reference(
    handle: u64,
    access: u32,
    kind: u64,
    mode: u8,
    out: *mut u64,
    information: u64,
) -> u32 {
    if out.is_null() {
        return INVALID;
    }
    let found = if events::owns(handle) {
        if kind != 0 && kind != EVENT {
            return WRONG_KIND;
        }
        if information != 0 || mode != 0 {
            return UNSUPPORTED;
        }
        events::reference(handle, access)
    } else if process::owns(handle) {
        // PsProcessType currently contains NULL. Other object types and
        // optional handle information are not modelled for this handle.
        if kind != 0 {
            return WRONG_KIND;
        }
        if information != 0 || mode != 0 {
            return UNSUPPORTED;
        }
        process::reference(handle, access)
    } else {
        thread(handle, kind, mode)
    };
    match found {
        Ok(object) => {
            out.write_unaligned(object);
            0
        }
        Err(status) => status,
    }
}

fn thread(handle: u64, kind: u64, mode: u8) -> Result<u64, u32> {
    let domain = context::domain();
    if mode != 0 {
        return Err(BAD_HANDLE);
    }
    // Other kinds of drivers have events whose handles are addresses too.
    if !domain.is_some_and(|d| d.apart.load(core::sync::atomic::Ordering::Relaxed)) {
        return Ok(handle);
    }
    if !domain.is_some_and(|d| d.threads.lock().0.contains(&handle)) {
        return Err(BAD_HANDLE);
    }
    if kind != 0 && kind != THREAD { Err(WRONG_KIND) } else { Ok(handle) }
}
