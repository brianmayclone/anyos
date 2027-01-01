// SPDX-License-Identifier: MIT
//! Win64 bug-check reason registrations. KeBugCheckEx stops the driver
//! without writing a Windows dump, so no dump phase invokes these routines.
//! Registration can run at any IRQL. Use fixed storage and never touch
//! driver memory under the domain lock, including during teardown.
use super::{context, set};
use core::sync::atomic::{AtomicU8, Ordering};

const STATE: usize = 0x2c;
const EMPTY: u8 = 0;
const INSERTED: u8 = 1;

#[derive(Default)]
pub(crate) struct Table {
    closed: bool,
    records: [u64; 32],
}

pub(crate) fn end(domain: &context::Domain) {
    let mut table = domain.bugchecks.lock();
    table.closed = true;
    table.records.fill(0);
}

pub(super) unsafe extern "win64" fn register(record: *mut u8, routine: u64, reason: u32, component: u64) -> u8 {
    // KbCallbackSecondaryDumpData through KbCallbackTriageDumpData.
    if record.is_null()
        || !record.cast::<u64>().is_aligned()
        || routine == 0
        || component == 0
        || !(2..=7).contains(&reason)
    {
        return 0;
    }
    let Some(domain) = context::domain() else { return 0 };
    let address = record as u64;
    // The low bit marks a reservation. Deregistration cannot take it
    // until the caller's initialized record has been filled in.
    let index = {
        let mut table = domain.bugchecks.lock();
        if table.closed || domain.dead() || table.records.iter().any(|r| r & !1 == address) {
            return 0;
        }
        let Some(index) = table.records.iter().position(|&r| r == 0) else {
            return 0;
        };
        table.records[index] = address | 1;
        index
    };
    let state = AtomicU8::from_ptr(record.add(STATE));
    if state
        .compare_exchange(EMPTY, INSERTED, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        domain.bugchecks.lock().records[index] = 0;
        return 0;
    }
    set(record, 0x10, routine);
    set(record, 0x18, component);
    set(record, 0x28, reason);
    let mut table = domain.bugchecks.lock();
    if table.closed || domain.dead() {
        table.records[index] = 0;
        drop(table);
        state.store(EMPTY, Ordering::Release);
        return 0;
    }
    table.records[index] = address;
    1
}

pub(super) unsafe extern "win64" fn deregister(record: *mut u8) -> u8 {
    if record.is_null() || !record.cast::<u64>().is_aligned() {
        return 0;
    }
    let Some(domain) = context::domain() else { return 0 };
    let mut table = domain.bugchecks.lock();
    if table.closed || domain.dead() {
        return 0;
    }
    let Some(slot) = table.records.iter_mut().find(|r| **r == record as u64) else {
        return 0;
    };
    *slot = 0;
    drop(table);
    AtomicU8::from_ptr(record.add(STATE)).store(EMPTY, Ordering::Release);
    1
}
