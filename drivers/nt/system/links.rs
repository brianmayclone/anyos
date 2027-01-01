// SPDX-License-Identifier: MIT
//! Query active PCI interfaces and explicit driver links in the same namespace.
//! Disabling or deleting a link stops new opens. Existing handles keep the old target
//! until close or domain teardown. PCI bus object names are permanent.
use super::{context, field, interfaces, pci_name, set, BAD_HANDLE, DENIED, INVALID, NOT_FOUND, OK};
use core::sync::atomic::{AtomicU64, Ordering};

const FIRST: u64 = 0x4c4e_0000_0000;
const LIMIT: u64 = FIRST + 0x1_0000_0000;
static NEXT: AtomicU64 = AtomicU64::new(FIRST);
const NO_RESOURCES: u32 = 0xc000_009a;
const BUFFER_TOO_SMALL: u32 = 0xc000_0023;

pub(super) fn owns(handle: u64) -> bool {
    (FIRST..LIMIT).contains(&handle)
}

pub(super) unsafe extern "win64" fn open(out: *mut u64, access: u32, object: *const u8) -> u32 {
    if out.is_null() || object.is_null() || context::irql() != 0 || field::<u32>(object, 0) != 48 {
        return INVALID;
    }
    // SYMBOLIC_LINK_QUERY, GENERIC_READ, and READ_CONTROL.
    if access & 0x8000_0001 == 0 || access & !0x8002_0001 != 0 {
        return DENIED;
    }
    if field::<u64>(object, 8) != 0 {
        return BAD_HANDLE;
    }
    let insensitive = field::<u32>(object, 24) & 0x40 != 0;
    let Some(name) = interfaces::counted(field(object, 16), interfaces::LINK_LIMIT) else {
        return INVALID;
    };
    let Some(domain) = context::domain() else {
        return NOT_FOUND;
    };
    let (id, pci) = {
        let entries = domain.interfaces.lock();
        let Some(entry) = entries.iter().find(|e| e.matches_link(&name, insensitive)) else {
            return NOT_FOUND;
        };
        (entry.id, entry.target.is_none().then_some(entry.device))
    };
    // Never nest the PCI list lock inside the interface lock.
    if pci.is_some_and(|device| pci_name(device).is_none()) {
        return NOT_FOUND;
    }
    let mut entries = domain.interfaces.lock();
    let Some(entry) = entries
        .iter_mut()
        .find(|e| e.id == id && e.matches_link(&name, insensitive))
    else {
        return NOT_FOUND;
    };
    if domain.dead() {
        return NOT_FOUND;
    }
    let Ok(handle) = NEXT.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |h| (h < LIMIT).then_some(h + 4))
    else {
        return NO_RESOURCES;
    };
    if entry.handles.try_reserve(1).is_err() {
        return NO_RESOURCES;
    }
    entry.handles.push(handle);
    drop(entries);
    out.write_unaligned(handle);
    OK
}

pub(super) unsafe extern "win64" fn query(handle: u64, target: *mut u8, returned: *mut u32) -> u32 {
    if target.is_null() || context::irql() != 0 {
        return INVALID;
    }
    let Some(domain) = context::domain() else {
        return BAD_HANDLE;
    };
    let (device, explicit) = {
        let entries = domain.interfaces.lock();
        let Some(entry) = entries.iter().find(|e| e.handles.contains(&handle)) else {
            return BAD_HANDLE;
        };
        if domain.dead() {
            return BAD_HANDLE;
        }
        (entry.device, entry.target.clone())
    };
    let name = match explicit {
        Some(target) => target,
        None => {
            let Some(name) = pci_name(device) else { return NOT_FOUND };
            name.encode_utf16().collect()
        }
    };
    let Ok(bytes) = u16::try_from(name.len() * 2) else {
        return INVALID;
    };
    let capacity = field::<u16>(target, 2);
    let data = field::<*mut u16>(target, 8);
    let mut needed = u32::from(bytes);
    if !returned.is_null() {
        needed += 2;
        returned.write_unaligned(needed);
    }
    if u32::from(capacity) < needed {
        return BUFFER_TOO_SMALL;
    }
    if data.is_null() {
        return INVALID;
    }
    for (i, c) in name.into_iter().enumerate() {
        data.add(i).write_unaligned(c);
    }
    if capacity - bytes >= 2 {
        data.add(usize::from(bytes) / 2).write_unaligned(0);
    }
    set(target, 0, bytes);
    OK
}

pub(super) fn close(handle: u64) -> u32 {
    let Some(domain) = context::domain() else {
        return BAD_HANDLE;
    };
    let mut entries = domain.interfaces.lock();
    for (index, entry) in entries.iter_mut().enumerate() {
        if let Some(i) = entry.handles.iter().position(|&h| h == handle) {
            entry.handles.swap_remove(i);
            if entry.retired() {
                let retired = entries.remove(index);
                drop(entries);
                drop(retired);
            }
            return OK;
        }
    }
    BAD_HANDLE
}
