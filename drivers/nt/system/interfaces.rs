// SPDX-License-Identifier: MIT
//! Device interface names are local to the driver domain. No registry
//! persistence or cross-driver opens are implied.
use super::{context, pnp, field, memory, set, INVALID, NOT_FOUND, NO_MEMORY, OK};
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU64, Ordering};

#[path = "aliases.rs"]
pub(crate) mod aliases;
pub(crate) use aliases::{create_link, delete_link, resolve_link};

const EXISTS: u32 = 0x4000_0000;
const INCLUDE_INACTIVE: u32 = 1;
const LIMIT: usize = 128;
const MAX_NAME: usize = 255;
pub(super) const LINK_LIMIT: usize = MAX_NAME + 32;
static NEXT: AtomicU64 = AtomicU64::new(1);

pub(crate) struct Interface {
    pub(super) id: u64,
    pub(super) target: Option<Vec<u16>>,
    class: [u8; 16],
    pub(super) device: u64,
    reference: Vec<u16>,
    name: Vec<u16>,
    active: bool,
    pub(super) handles: Vec<u64>,
}

impl Interface {
    pub(super) fn matches_link(&self, name: &[u16], insensitive: bool) -> bool {
        self.active && aliases::same(&self.name, name, insensitive)
    }

    pub(super) fn retired(&self) -> bool {
        self.target.is_some() && !self.active && self.handles.is_empty()
    }

    pub(super) fn active_name(&self, class: [u8; 16]) -> Option<&[u16]> {
        (self.target.is_none() && self.active && self.class == class).then_some(&self.name)
    }
}

// Copy counted UTF-16 before taking any lock. Preserve non-ASCII names.
pub(super) unsafe fn counted(input: *const u8, limit: usize) -> Option<Vec<u16>> {
    if input.is_null() {
        return None;
    }
    let bytes = field::<u16>(input, 0);
    if bytes % 2 != 0 || bytes > field::<u16>(input, 2) || bytes as usize / 2 > limit {
        return None;
    }
    let data = field::<*const u16>(input, 8);
    if bytes != 0 && data.is_null() {
        return None;
    }
    Some((0..bytes as usize / 2).map(|i| data.add(i).read_unaligned()).collect())
}

pub(super) unsafe extern "win64" fn register(
    device: u64,
    guid: *const u8,
    reference: *const u8,
    out: *mut u8,
) -> u32 {
    if device == 0 || guid.is_null() || out.is_null() {
        return INVALID;
    }
    let Some(domain) = context::domain() else {
        return INVALID;
    };
    let class = guid.cast::<[u8; 16]>().read_unaligned();
    let reference = if reference.is_null() {
        Vec::new()
    } else {
        let Some(text) = counted(reference, MAX_NAME) else {
            return INVALID;
        };
        if text.iter().any(|c| matches!(*c, 0 | 47 | 92)) {
            return INVALID;
        }
        text
    };
    // A fixed-width ID keeps the copy size identical for repeat registrations.
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let mut name: Vec<u16> = alloc::format!("\\??\\anyos#{id:016x}").encode_utf16().collect();
    if !reference.is_empty() {
        name.push(b'\\' as u16);
        name.extend_from_slice(&reference);
    }
    let bytes = name.len() * 2;
    let copy = memory::allocate(bytes + 2);
    if copy.is_null() {
        return NO_MEMORY;
    }
    let mut entries = domain.interfaces.lock();
    let status = if domain.dead() {
        INVALID
    } else if let Some(old) = entries
        .iter()
        .find(|e| e.target.is_none() && e.class == class && e.device == device && e.reference == reference)
    {
        name.copy_from_slice(&old.name);
        OK
    } else if entries.iter().any(|e| e.matches_link(&name, true)) {
        0xc000_0035
    } else if entries.len() >= LIMIT {
        NO_MEMORY
    } else {
        entries.push(Interface {
            id,
            target: None,
            class,
            device,
            reference,
            name: name.clone(),
            active: false,
            handles: Vec::new(),
        });
        OK
    };
    drop(entries);
    if status != OK {
        memory::free(copy);
        return status;
    }
    copy.copy_from_nonoverlapping(name.as_ptr().cast(), bytes);
    copy.add(bytes).cast::<u16>().write_unaligned(0);
    set(out, 0, bytes as u16);
    set(out, 2, (bytes + 2) as u16);
    set(out, 8, copy as u64);
    status
}

/// The driver of the calling thread, to tell its things from those of others
pub(crate) fn owner() -> usize {
    let Some(ref domain) = context::domain() else { return 0 };
    let domain: &context::Domain = domain;
    core::ptr::from_ref(domain) as usize
}

/// The registry uses the original registration number, including when a
/// repeat registration returned another copy of the same symbolic link.
/// An interface can have settings before the driver enables it.
pub(crate) unsafe fn interface_id(input: *const u8) -> Result<u64, u32> {
    let name = counted(input, LINK_LIMIT).ok_or(INVALID)?;
    if name.is_empty() {
        return Err(INVALID);
    }
    let domain = context::domain().ok_or(INVALID)?;
    let entries = domain.interfaces.lock();
    if domain.dead() {
        return Err(NOT_FOUND);
    }
    entries.iter().find(|e| e.target.is_none() && e.name == name).map(|e| e.id).ok_or(NOT_FOUND)
}

pub(super) unsafe extern "win64" fn enable(input: *const u8, enable: u8) -> u32 {
    let Some(ref domain) = context::domain() else {
        return INVALID;
    };
    if context::irql() != 0 {
        return INVALID;
    }
    let Some(name) = counted(input, LINK_LIMIT) else {
        return INVALID;
    };
    let mut entries = domain.interfaces.lock();
    let Some(entry) = entries.iter_mut().find(|e| e.target.is_none() && e.name == name) else {
        return NOT_FOUND;
    };
    if entry.active == (enable != 0) {
        return if entry.active { EXISTS } else { NOT_FOUND };
    }
    if let Err(status) = pnp::enqueue(domain, entry.class, &entry.name, enable != 0) {
        return status;
    }
    entry.active = enable != 0;
    drop(entries);
    super::later(pnp::deliver);
    OK
}

pub(super) unsafe extern "win64" fn list(guid: *const u8, device: u64, flags: u32, out: *mut *mut u8) -> u32 {
    if out.is_null() || guid.is_null() || flags & !INCLUDE_INACTIVE != 0 {
        return INVALID;
    }
    let class = guid.cast::<[u8; 16]>().read_unaligned();
    let mut text = Vec::new();
    // Storport has no driver domain and therefore no local registrations.
    if let Some(domain) = context::domain() {
        for entry in domain.interfaces.lock().iter() {
            if entry.target.is_none() && entry.class == class
                && (device == 0 || device == entry.device)
                && (entry.active || flags & INCLUDE_INACTIVE != 0)
            {
                text.extend_from_slice(&entry.name);
                text.push(0);
            }
        }
    }
    text.push(0);
    let bytes = text.len() * 2;
    let p = memory::allocate(bytes);
    if p.is_null() {
        return NO_MEMORY;
    }
    p.copy_from_nonoverlapping(text.as_ptr().cast(), bytes);
    out.write_unaligned(p);
    OK
}
