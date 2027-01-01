// SPDX-License-Identifier: MIT
//! Driver-local dispatcher events. A handle grants access, an object reference
//! pins the storage, and the last handle removes the name even if a wait is pending.
use super::{context, field, kernel, memory, system::aliases};
use alloc::{sync::Arc, vec::Vec};
use core::sync::atomic::{AtomicU64, Ordering::Relaxed};

const FIRST: u64 = 0x4556_0000_0000;
const LIMIT: u64 = FIRST + 0x1_0000_0000;
static NEXT: AtomicU64 = AtomicU64::new(FIRST);
const INVALID: u32 = 0xc000_000d;
const BAD_HANDLE: u32 = 0xc000_0008;
const DENIED: u32 = 0xc000_0022;
const NOT_FOUND: u32 = 0xc000_0034;
const COLLISION: u32 = 0xc000_0035;
const EXISTS: u32 = 0x4000_0000;
const NO_MEMORY: u32 = 0xc000_009a;
const UNSUPPORTED: u32 = 0xc000_00bb;
const BAD_DESCRIPTOR: u32 = 0xc000_0079;
const ALL: u32 = 0x1f_0003;
const INSENSITIVE: u32 = 0x40;
const OPENIF: u32 = 0x80;
const PERMANENT: u32 = 0x10;
const KERNEL: u32 = 0x200;

pub(crate) struct Event(u64);
impl Event {
    pub(crate) fn ptr(&self) -> *mut u8 {
        self.0 as *mut u8
    }
}
impl Drop for Event {
    fn drop(&mut self) {
        unsafe { memory::free(self.ptr()) }
    }
}

struct Handle {
    id: u64,
    access: u32,
    owner: Option<u64>,
}
struct Entry {
    object: Arc<Event>,
    name: Option<Vec<u16>>,
    handles: Vec<Handle>,
    refs: u64,
    /// Keeps its name without a handle, until the driver is gone
    permanent: bool,
}

#[derive(Default)]
pub(crate) struct Table {
    entries: Vec<Entry>,
}

fn caller() -> u64 {
    context::caller().map_or(0, |c| c.owner())
}

pub(crate) fn process_ended(domain: &context::Domain, owner: u64) {
    if owner == 0 {
        return;
    }
    let mut table = domain.events.lock();
    for i in (0..table.entries.len()).rev() {
        table.entries[i].handles.retain(|h| h.owner != Some(owner));
        table.release(i);
    }
}

impl Table {
    fn lookup(&self, id: u64, access: u32) -> Result<(usize, usize), u32> {
        let owner = caller();
        for (i, entry) in self.entries.iter().enumerate() {
            if let Some(j) = entry
                .handles
                .iter()
                .position(|h| h.id == id && h.owner.is_none_or(|p| p == owner))
            {
                if access & !entry.handles[j].access != 0 {
                    return Err(DENIED);
                }
                return Ok((i, j));
            }
        }
        Err(BAD_HANDLE)
    }

    fn release(&mut self, i: usize) -> u64 {
        let entry = &mut self.entries[i];
        if entry.handles.is_empty() && !entry.permanent {
            entry.name = None;
        }
        let count = entry.handles.len() as u64 + entry.refs;
        if count == 0 && !entry.permanent {
            self.entries.swap_remove(i);
        }
        count
    }
}

pub(crate) fn owns(handle: u64) -> bool {
    (FIRST..LIMIT).contains(&handle)
}

pub(crate) fn close(handle: u64) -> u32 {
    let Some(domain) = context::domain() else {
        return BAD_HANDLE;
    };
    let mut table = domain.events.lock();
    let Ok((i, j)) = table.lookup(handle, 0) else {
        return BAD_HANDLE;
    };
    table.entries[i].handles.swap_remove(j);
    table.release(i);
    0
}

pub(crate) fn get(handle: u64, access: u32) -> Result<Arc<Event>, u32> {
    let domain = context::domain().ok_or(BAD_HANDLE)?;
    let table = domain.events.lock();
    if domain.dead() {
        return Err(BAD_HANDLE);
    }
    let (i, _) = table.lookup(handle, access)?;
    Ok(table.entries[i].object.clone())
}

pub(crate) fn reference(handle: u64, access: u32) -> Result<u64, u32> {
    let domain = context::domain().ok_or(BAD_HANDLE)?;
    let mut table = domain.events.lock();
    if domain.dead() {
        return Err(BAD_HANDLE);
    }
    let (i, _) = table.lookup(handle, access)?;
    let entry = &mut table.entries[i];
    entry.refs += 1;
    Ok(entry.object.0)
}

pub(crate) fn adjust(object: u64, add: bool) -> Option<u64> {
    adjust_pinned(object, add).map(|(count, _)| count)
}

/// Return the final storage reference to the caller for immediate or
/// deferred release outside the table lock. Waiters hold independent pins.
pub(crate) fn adjust_pinned(object: u64, add: bool) -> Option<(u64, Option<Arc<Event>>)> {
    let domain = context::domain()?;
    let mut table = domain.events.lock();
    let i = table.entries.iter().position(|e| e.object.0 == object)?;
    let refs = &mut table.entries[i].refs;
    if add {
        *refs += 1;
    } else {
        *refs = refs.saturating_sub(1);
    }
    if *refs == 0 && table.entries[i].handles.is_empty() && !table.entries[i].permanent {
        return Some((0, Some(table.entries.swap_remove(i).object)));
    }
    Some((table.release(i), None))
}

/// Single rights in place of the general ones. MAXIMUM_ALLOWED gives all.
fn single(access: u32) -> u32 {
    // Read, write, execute, all
    let general = [(31, 0x2_0001), (30, 0x2_0002), (29, 0x12_0000), (28, ALL), (25, ALL)];
    general.iter().fold(access, |sum, &(bit, rights)| {
        if sum & 1 << bit != 0 { sum & !(1 << bit) | rights } else { sum }
    })
}

unsafe fn acquire(
    name: *const u8,
    access: u32,
    flags: u32,
    init: Option<(u8, u8)>,
) -> Result<(u64, u64, u32), u32> {
    if context::irql() != 0 {
        return Err(INVALID);
    }
    let access = single(access);
    if access & !ALL != 0 {
        return Err(DENIED);
    }
    if flags & !(KERNEL | OPENIF | INSENSITIVE | PERMANENT) != 0 {
        return Err(UNSUPPORTED);
    }
    let name = if name.is_null() {
        if init.is_none() {
            return Err(INVALID);
        }
        None
    } else {
        let units = aliases::path(name, 1024)?;
        // System conditions need a real producer. No local stand-ins.
        if units[1..]
            .split(|&u| u == 92)
            .next()
            .is_some_and(|part| aliases::same(part, &"KernelObjects".encode_utf16().collect::<Vec<_>>(), true))
        {
            return Err(NOT_FOUND);
        }
        Some(units)
    };
    let domain = context::domain().ok_or(BAD_HANDLE)?;
    let owner = (flags & KERNEL == 0).then(caller);
    let mut table = domain.events.lock();
    if domain.dead() {
        return Err(BAD_HANDLE);
    }
    let found = name.as_ref().and_then(|n| {
        table.entries.iter().position(|e| {
            e.name
                .as_ref()
                .is_some_and(|other| aliases::same(n, other, flags & INSENSITIVE != 0))
        })
    });
    let mut status = 0;
    if found.is_some() {
        if init.is_some() {
            if flags & OPENIF == 0 {
                return Err(COLLISION);
            }
            status = EXISTS;
        }
    } else if init.is_none() {
        return Err(NOT_FOUND);
    }
    if table.entries.len() >= 1024 && found.is_none()
        || table.entries.iter().map(|e| e.handles.len()).sum::<usize>() >= 4096
    {
        return Err(NO_MEMORY);
    }
    let id = NEXT
        .try_update(Relaxed, Relaxed, |v| (v < LIMIT).then_some(v + 4))
        .map_err(|_| NO_MEMORY)?;
    let handle = Handle { id, owner, access };
    let object = if let Some(i) = found {
        let e = &mut table.entries[i];
        e.handles.try_reserve(1).map_err(|_| NO_MEMORY)?;
        e.handles.push(handle);
        e.object.0
    } else {
        let (kind, state) = init.ok_or(NOT_FOUND)?;
        table.entries.try_reserve(1).map_err(|_| NO_MEMORY)?;
        let p = memory::allocate(0x18);
        if p.is_null() {
            return Err(NO_MEMORY);
        }
        kernel::object(p, kind, 0x18, i32::from(state != 0));
        table.entries.push(Entry {
            object: Arc::new(Event(p as u64)),
            permanent: flags & PERMANENT != 0 && name.is_some(),
            name,
            handles: alloc::vec![handle],
            refs: 0,
        });
        p as u64
    };
    Ok((id, object, status))
}

unsafe fn zw(out: *mut u64, access: u32, attrs: *const u8, init: Option<(u8, u8)>) -> u32 {
    if out.is_null() {
        return INVALID;
    }
    let (name, flags) = if attrs.is_null() {
        (core::ptr::null(), 0)
    } else {
        if field::<u32>(attrs, 0) != 48 {
            return INVALID;
        }
        if field::<u64>(attrs, 8) != 0 {
            return BAD_HANDLE;
        }
        // A descriptor limits programs. Zw calls come from the kernel and are not checked
        // against it, and no program can reach the events of a driver.
        let limits: *const u8 = field(attrs, 32);
        if !limits.is_null() && field::<u8>(limits, 0) != 1 {
            return BAD_DESCRIPTOR;
        }
        // The quality of service only matters for a server that takes over a caller.
        (field(attrs, 16), field(attrs, 24))
    };
    match acquire(name, access, flags, init) {
        Ok((id, _, status)) => {
            out.write_unaligned(id);
            status
        }
        Err(status) => {
            if status == UNSUPPORTED {
                crate::serial_println!("NT driver: event refused, attributes {:#x}", flags);
            }
            status
        }
    }
}

pub(crate) unsafe extern "win64" fn create(
    out: *mut u64,
    access: u32,
    attrs: *const u8,
    kind: u32,
    set: u8,
) -> u32 {
    if kind > 1 {
        return INVALID;
    }
    zw(out, access, attrs, Some((kind as u8, set)))
}
pub(crate) unsafe extern "win64" fn open(out: *mut u64, access: u32, attrs: *const u8) -> u32 {
    zw(out, access, attrs, None)
}

unsafe fn io(name: *const u8, out: *mut u64, kind: u8) -> *mut u8 {
    if !out.is_null() {
        if let Ok((id, p, _)) = acquire(name, ALL, KERNEL | INSENSITIVE | OPENIF, Some((kind, 1))) {
            out.write_unaligned(id);
            return p as *mut u8;
        }
    }
    core::ptr::null_mut()
}

pub(crate) unsafe extern "win64" fn notification(name: *const u8, out: *mut u64) -> *mut u8 {
    io(name, out, 0)
}
pub(crate) unsafe extern "win64" fn synchronization(name: *const u8, out: *mut u64) -> *mut u8 {
    io(name, out, 1)
}

unsafe fn change(handle: u64, old: *mut i32, signal: bool) -> u32 {
    let event = match get(handle, 2) {
        Ok(e) => e,
        Err(status) => return status,
    };
    if !old.is_null() {
        old.write_unaligned(field(event.ptr(), 4));
    }
    if signal {
        kernel::set_event(event.ptr());
    } else {
        kernel::reset_event(event.ptr());
    }
    0
}

/// Only after teardown has established that no driver thread can use a raw PKEVENT.
pub(crate) fn end(domain: &context::Domain) -> usize {
    let table = core::mem::take(&mut *domain.events.lock());
    table.entries.len()
}

unsafe extern "win64" fn signal(handle: u64, old: *mut i32) -> u32 {
    change(handle, old, true)
}
unsafe extern "win64" fn reset(handle: u64, old: *mut i32) -> u32 {
    change(handle, old, false)
}
unsafe extern "win64" fn wait(handle: u64, _alert: u8, limit: *const i64) -> u32 {
    let event = match get(handle, 0x10_0000) {
        Ok(e) => e,
        Err(status) => return status,
    };
    if context::wait(kernel::limit(limit), || kernel::take(event.ptr())) {
        0
    } else {
        0x102
    }
}

/// Only display drivers use this namespace. Other driver classes keep their
/// existing event constructors, including controllers without a Domain.
pub(crate) fn find(name: &str) -> Option<u64> {
    let f = match name {
        "IoCreateNotificationEvent" => notification as *const (),
        "IoCreateSynchronizationEvent" => synchronization as *const (),
        "ZwCreateEvent" => create as *const (),
        "ZwOpenEvent" => open as *const (),
        "ZwSetEvent" => signal as *const (),
        "ZwResetEvent" => reset as *const (),
        "ZwWaitForSingleObject" => wait as *const (),
        _ => return None,
    };
    Some(f as u64)
}
