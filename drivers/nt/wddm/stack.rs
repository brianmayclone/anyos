// SPDX-License-Identifier: MIT
//! Attachments above the permanent PCI pair belong to one display domain.
//! Never write a private pointer into the bus objects shared by all drivers.
use super::{super::{context, storport::set}, pcilist};
use alloc::vec::Vec;
use core::sync::atomic::Ordering;

#[derive(Default)]
pub(crate) struct Table(Vec<Node>);

struct Node {
    object: u64,
    below: u64,
    depth: u8,
    references: u32,
    deleted: bool,
}

fn display() -> Option<&'static context::Domain> {
    context::domain().filter(|d| d.apart.load(Ordering::Relaxed))
}

/// Only allocations made by IoCreateDevice in this domain may be linked.
/// Keep them registered until just before IoDeleteDevice releases memory.
pub(crate) unsafe fn remember(object: u64) -> bool {
    let Some(domain) = display() else { return true };
    let mut list = domain.stack.lock();
    if domain.dead() || object == 0 || list.index(object).is_some() || list.0.try_reserve(1).is_err() {
        return false;
    }
    list.0.push(Node { object, below: 0, depth: 1, references: 0, deleted: false });
    true
}

impl Table {
    fn index(&self, object: u64) -> Option<usize> {
        self.0.iter().position(|node| node.object == object)
    }

    fn above(&self, object: u64) -> Option<usize> {
        if object == 0 { return None; }
        self.0.iter().position(|node| node.below == object)
    }

    fn top(&self, mut object: u64) -> u64 {
        while let Some(i) = self.above(object) {
            object = self.0[i].object;
        }
        object
    }

    // The pair of PCI objects is zero-initialized with alignment FILE_BYTE_ALIGNMENT.
    unsafe fn align(&self, object: u64) -> u32 {
        if self.index(object).is_none() { return 0; }
        (object as *const u8).add(0x98).cast::<u32>().read_unaligned()
    }

    unsafe fn remove(&mut self, i: usize) {
        let Node { object, below, depth, .. } = self.0[i];
        let above = self.above(object);
        if self.index(below).is_some() {
            set(below as *mut u8, 0x18, above.map_or(0u64, |j| self.0[j].object));
        }
        // Removing the base of a private stack leaves a new standalone base.
        let mut next = above;
        let mut parent = below;
        let mut size = depth;
        while let Some(j) = next {
            let item = self.0[j].object;
            self.0[j].below = parent;
            self.0[j].depth = size;
            set(item as *mut u8, 0x4c, size);
            set(item as *mut u8, 0x98, self.align(parent));
            next = self.above(item);
            parent = item;
            size += 1;
        }
        self.0[i].below = 0;
        self.0[i].depth = 1;
        set(object as *mut u8, 0x18, 0u64);
        set(object as *mut u8, 0x4c, 1u8);
    }
}

pub(crate) unsafe fn forget(object: u64) -> bool {
    let Some(domain) = display() else { return true };
    let mut list = domain.stack.lock();
    let Some(i) = list.index(object) else { return false };
    if list.0[i].deleted { return false; }
    list.remove(i);
    if list.0[i].references != 0 {
        list.0[i].deleted = true;
        return false;
    }
    list.0.swap_remove(i);
    true
}

pub(crate) unsafe extern "win64" fn attach(source: u64, target: u64) -> u64 {
    let Some(domain) = display() else { return target };
    let target = pcilist::topmost(target);
    let bus = pcilist::known_target(target);
    let mut list = domain.stack.lock();
    let Some(i) = list.index(source) else { return 0 };
    if list.0[i].deleted || list.index(target).is_some_and(|j| list.0[j].deleted) { return 0; }
    if domain.dead() || list.0[i].below != 0 || list.above(source).is_some()
        || source == target || (!bus && list.index(target).is_none()) { return 0; }
    let below = list.top(target);
    let base = list.index(below);
    let depth = base.map_or(2, |j| list.0[j].depth);
    if depth >= 127 { return 0; }
    list.0[i].below = below;
    list.0[i].depth = depth + 1;
    set(source as *mut u8, 0x4c, depth + 1);
    set(source as *mut u8, 0x98, list.align(below));
    if base.is_some() { set(below as *mut u8, 0x18, source); }
    below
}

pub(crate) unsafe extern "win64" fn detach(below: u64) {
    let Some(domain) = display() else { return };
    let mut list = domain.stack.lock();
    if let Some(i) = list.above(below) { list.remove(i); }
}

pub(crate) extern "win64" fn topmost(object: u64) -> u64 {
    let top = pcilist::topmost(object);
    display().map_or(top, |domain| domain.stack.lock().top(top))
}

pub(crate) extern "win64" fn lowest(mut object: u64) -> u64 {
    if let Some(domain) = display() {
        let list = domain.stack.lock();
        while let Some(i) = list.index(object) {
            if list.0[i].below == 0 { break; }
            object = list.0[i].below;
        }
    }
    pcilist::lowest(object)
}

pub(crate) extern "win64" fn lower(object: u64) -> u64 {
    if let Some(domain) = display() {
        let list = domain.stack.lock();
        if let Some(i) = list.index(object) { return list.0[i].below; }
    }
    let base = pcilist::lowest(object);
    if base == object { 0 } else { base }
}

/// Keep a removed allocation until the last object reference is returned.
/// No driver memory is freed while holding the table lock.
pub(crate) fn reference(object: u64) -> Option<u64> {
    let domain = display()?;
    let mut list = domain.stack.lock();
    let i = list.index(object)?;
    let node = &mut list.0[i];
    node.references = node.references.saturating_add(1);
    Some(u64::from(node.references))
}

pub(crate) fn release(object: u64) -> Option<(u64, bool)> {
    let domain = display()?;
    let mut list = domain.stack.lock();
    let i = list.index(object)?;
    let node = &mut list.0[i];
    node.references = node.references.saturating_sub(1);
    let count = u64::from(node.references);
    let free = node.deleted && count == 0;
    if free { list.0.swap_remove(i); }
    Some((count, free))
}

// Driver calls in one domain hold its gate across lookup and reference.
pub(crate) extern "win64" fn top_reference(device: u64) -> u64 {
    let object = topmost(device);
    reference(object);
    object
}

pub(crate) extern "win64" fn base_reference(device: u64) -> u64 {
    let object = lowest(device);
    reference(object);
    object
}

pub(crate) extern "win64" fn lower_reference(device: u64) -> u64 {
    let object = lower(device);
    reference(object);
    object
}

pub(crate) fn depth(device: u64) -> usize {
    if let Some(domain) = display() {
        let list = domain.stack.lock();
        if let Some(i) = list.index(device) { return list.0[i].depth.into(); }
    }
    if pcilist::lowest(device) != device { 2 } else { 1 }
}
