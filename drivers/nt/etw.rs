// SPDX-License-Identifier: MIT
//! Modern ETW providers of a display driver. Classic WPP is separate.
//! The serial trace is the only session. Its level is set before DriverEntry.
use super::{context, trace};
use core::sync::atomic::{AtomicU64, AtomicU8, Ordering};

const BAD_HANDLE: u32 = 0xc000_0008;
const INVALID: u32 = 0xc000_000d;
const NO_SPACE: u32 = 0xc000_009a;
const WRONG_LEVEL: u32 = 0xc000_0184;
const SLOTS: usize = 64;
const CLOSED: u64 = u64::MAX;
static NEXT: AtomicU64 = AtomicU64::new(1);

pub(super) struct Providers {
    pub(super) level: AtomicU8,
    slots: [AtomicU64; SLOTS],
}

impl Providers {
    pub(super) const fn new() -> Self {
        Self {
            level: AtomicU8::new(0),
            slots: [const { AtomicU64::new(0) }; SLOTS],
        }
    }

    pub(super) fn end(&self) {
        // A concurrent register can only claim a zero slot. Never reopen one
        // after teardown, even if a driver thread has not exited yet.
        for slot in &self.slots {
            slot.store(CLOSED, Ordering::Release);
        }
    }

    fn register(&self) -> Result<u64, u32> {
        let level = self.level.load(Ordering::Relaxed);
        let tag = NEXT
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |v| {
                (v < (u64::MAX >> 16)).then_some(v + 1)
            })
            .map_err(|_| NO_SPACE)?;
        for (i, slot) in self.slots.iter().enumerate() {
            let handle = (tag << 16) | (u64::from(level) << 8) | i as u64;
            match slot.compare_exchange(0, handle, Ordering::AcqRel, Ordering::Relaxed) {
                Ok(_) => return Ok(handle),
                Err(CLOSED) => return Err(WRONG_LEVEL),
                Err(_) => {}
            }
        }
        Err(NO_SPACE)
    }
}

// One domain lookup and one indexed token check, also for disabled writes.
// A token from a different domain or a previous use of this slot never matches.
fn slot(handle: u64) -> Option<&'static AtomicU64> {
    if handle == 0 || handle == CLOSED {
        return None;
    }
    context::domain()?.etw.slots.get(handle as u8 as usize)
}

fn level(handle: u64) -> Option<u8> {
    (slot(handle)?.load(Ordering::Acquire) == handle).then_some((handle >> 8) as u8)
}

unsafe extern "win64" fn register(id: u64, callback: u64, arg: u64, out: *mut u64) -> u32 {
    if context::irql() != 0 {
        return WRONG_LEVEL;
    }
    if id == 0 || out.is_null() {
        return INVALID;
    }
    let Some(domain) = context::domain() else {
        return INVALID;
    };
    if domain.dead() {
        return WRONG_LEVEL;
    }
    let handle = match domain.etw.register() {
        Ok(handle) => handle,
        Err(status) => return status,
    };
    out.write_unaligned(handle);
    let enabled = (handle >> 8) as u8;
    if enabled != 0 && callback != 0 {
        // Publish first: a callback can itself write an event. No driver
        // pointer is retained because the session never changes at runtime.
        type Enable = unsafe extern "win64" fn(u64, u32, u8, u64, u64, u64, u64);
        let enable: Enable = core::mem::transmute(callback);
        enable(id, 1, enabled, u64::MAX, 0, 0, arg);
    }
    0
}

unsafe extern "win64" fn unregister(handle: u64) -> u32 {
    if context::irql() != 0 {
        return WRONG_LEVEL;
    }
    let Some(s) = slot(handle) else {
        return BAD_HANDLE;
    };
    match s.compare_exchange(handle, 0, Ordering::AcqRel, Ordering::Relaxed) {
        Ok(_) => 0,
        Err(_) => BAD_HANDLE,
    }
}

// The enable callback offers all keywords and no mandatory bits.
unsafe extern "win64" fn enabled(handle: u64, severity: u8, _: u64) -> u8 {
    u8::from(level(handle).is_some_and(|n| n != 0 && severity <= n))
}

unsafe extern "win64" fn write(
    handle: u64,
    d: *const u8,
    _: u64,
    count: u32,
    data: *const u8,
) -> u32 {
    let Some(limit) = level(handle) else {
        return BAD_HANDLE;
    };
    if d.is_null() || count > 128 || (count != 0 && data.is_null()) {
        return INVALID;
    }
    // EVENT_DESCRIPTOR.Level is the fifth byte. No descriptor or payload
    // needs to be touched when the session is off.
    if limit == 0 || d.add(4).read() > limit {
        return 0;
    }
    trace::event(d, count, data)
}

unsafe extern "win64" fn transfer(
    handle: u64,
    d: *const u8,
    activity: u64,
    _: u64,
    count: u32,
    data: *const u8,
) -> u32 {
    write(handle, d, activity, count, data)
}

unsafe extern "win64" fn information(handle: u64, _: u32, data: *const u8, size: u32) -> u32 {
    if context::irql() != 0 {
        return WRONG_LEVEL;
    }
    if level(handle).is_none() {
        return BAD_HANDLE;
    }
    if size != 0 && data.is_null() {
        return INVALID;
    }
    0xc000_0010 // No provider traits or filters on the serial session.
}

pub(super) fn find(name: &str) -> Option<u64> {
    Some(match name {
        "EtwRegister" => register as *const () as u64,
        "EtwUnregister" => unregister as *const () as u64,
        "EtwProviderEnabled" => enabled as *const () as u64,
        "EtwWrite" => write as *const () as u64,
        "EtwWriteTransfer" => transfer as *const () as u64,
        "EtwSetInformation" => information as *const () as u64,
        _ => return None,
    })
}
