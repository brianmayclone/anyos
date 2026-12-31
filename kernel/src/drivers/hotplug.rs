// SPDX-License-Identifier: MIT
//! Bounded USB registration history. Device changes are published under the
//! registry lock. Readers only take the history lock and never call drivers.
use crate::ipc::watch::{notify, Source};
use crate::sync::spinlock::Spinlock;

const CAPACITY: usize = 64;

#[derive(Clone, Copy)]
pub(crate) struct UsbChange {
    pub added: bool,
    pub controller: &'static str,
    pub address: u8,
    pub port: u8,
    pub vendor: u16,
    pub product: u16,
    pub class: [u8; 3],
}

#[cfg(target_arch = "x86_64")]
impl UsbChange {
    pub fn from_device(d: &super::usb::UsbDevice, added: bool) -> Self {
        use super::usb::ControllerType::*;
        Self {
            added,
            controller: match d.controller {
                Uhci => "uhci",
                Ohci => "ohci",
                Ehci => "ehci",
                Xhci => "xhci",
            },
            address: d.address,
            port: d.port,
            vendor: d.vendor_id,
            product: d.product_id,
            class: [d.class, d.subclass, d.protocol],
        }
    }
}

struct History {
    next: u64,
    changes: [Option<UsbChange>; CAPACITY],
}

static HISTORY: Spinlock<History> = Spinlock::new(History {
    next: 1,
    changes: [None; CAPACITY],
});

pub(super) fn publish(change: UsbChange) {
    let mut history = HISTORY.lock();
    let index = history.next as usize % CAPACITY;
    history.changes[index] = Some(change);
    history.next += 1;
    drop(history);
    notify(Source::Devices);
}

pub(crate) fn next_sequence() -> u64 {
    HISTORY.lock().next
}

/// On overrun, return the first sequence still available to the reader.
pub(crate) fn read(sequence: u64) -> Result<Option<UsbChange>, u64> {
    let history = HISTORY.lock();
    if sequence >= history.next {
        return Ok(None);
    }
    if history.next - sequence > CAPACITY as u64 {
        return Err(history.next - CAPACITY as u64);
    }
    Ok(history.changes[sequence as usize % CAPACITY])
}
