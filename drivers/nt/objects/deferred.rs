// SPDX-License-Identifier: MIT
//! Drop the reference now. Only ownership of an object that has already
//! left its lookup table passes to the worker. Never replay a raw dereference.
use super::{context, events, free_device, later, stack, wmi};
use alloc::sync::Arc;

pub(crate) enum Retired {
    Event(Arc<events::Event>),
    Device(u64),
}

impl Retired {
    fn dispose(self) {
        match self {
            Self::Event(pin) => drop(pin),
            // Only stack::release can transfer an IoCreateDevice allocation
            // here, after IoDeleteDevice and the last reference.
            Self::Device(object) => unsafe { free_device(object as *mut u8) },
        }
    }
}

fn release(object: u64) -> (u64, Option<Retired>) {
    if let Some((count, event)) = events::adjust_pinned(object, false) {
        return (count, event.map(Retired::Event));
    }
    if let Some((count, free)) = stack::release(object) {
        return (count, free.then_some(Retired::Device(object)));
    }
    // The WMI block is embedded in the domain and has no destructor.
    (wmi::dereference(object), None)
}

pub(super) unsafe extern "win64" fn direct(object: u64) -> u64 {
    let (count, retired) = release(object);
    if let Some(item) = retired {
        item.dispose();
    }
    count
}

pub(super) unsafe extern "win64" fn defer(object: u64) {
    let Some(domain) = context::domain() else { return };
    let (_, Some(item)) = release(object) else { return };
    domain.deferred.lock().push(item);
    // The domain queue coalesces repeated requests for this worker.
    later(deliver);
}

unsafe extern "win64" fn deliver(_: u64) {
    if let Some(domain) = context::domain() {
        drain(domain);
    }
}

fn drain(domain: &context::Domain) {
    let batch = core::mem::take(&mut *domain.deferred.lock());
    for item in batch {
        item.dispose();
    }
}

/// A stopped worker may never have run. Only reclaim after the image
/// owner has established that no driver threads remain.
pub(crate) fn end(domain: &context::Domain) {
    drain(domain);
}
