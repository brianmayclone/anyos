// SPDX-License-Identifier: MIT
//! Synaptics 06cb:00bd. The **only** operation is GET_VERSION on the
//! sensor's command channel. Never arm a fingerprint/interrupt endpoint,
//! initialize capture, enumerate templates, or publish a serial number.
//!
//! Protocol reference: libfprint drivers/synaptics/{synaptics.c,synaptics.h}
//! GET_VERSION device probe, excluding the subsequent biometric commands.
use super::{UsbDevice, UsbInterface, UsbSpeed};

pub(super) fn matches(dev: &UsbDevice, iface: &UsbInterface) -> bool {
    if (dev.vendor_id, dev.product_id) != (0x06cb, 0x00bd)
        || dev.speed != UsbSpeed::Full
        || dev.interfaces.len() != 1
        || (
            iface.number,
            iface.alternate,
            iface.class,
            iface.subclass,
            iface.protocol,
        ) != (0, 0, 0xff, 0, 0)
        || iface.endpoints.len() != 3
    {
        return false;
    }
    // Require the complete, non-aliased layout regardless of descriptor order.
    [(0x01, 2, 64), (0x81, 2, 64), (0x83, 3, 8)]
        .iter()
        .all(|&(addr, kind, mps)| {
            iface.endpoints.iter().any(|ep| {
                ep.address == addr
                    && ep.attributes == kind
                    && ep.max_packet_size == mps
                    && (addr != 0x83 || ep.interval == 4)
            })
        })
}

pub(super) const VERSION: u8 = 1;
pub(super) const REPLY_LEN: usize = 40;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Firmware {
    pub major: u8,
    pub minor: u8,
    pub build: u32,
}

pub(super) fn firmware(reply: &[u8]) -> Option<Firmware> {
    // Require the whole documented structure, including the final type byte.
    // Bytes 18..24 identify an individual sensor and must remain private.
    if !(28..=REPLY_LEN).contains(&reply.len())
        || reply[..2] != [0, 0]
        || matches!(reply[10], 0 | 0xff)
    {
        return None;
    }
    Some(Firmware {
        major: reply[10],
        minor: reply[11],
        build: u32::from_le_bytes(reply[6..10].try_into().ok()?),
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Phase {
    Start,
    Sending,
    Receiving,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Query {
    pub attachment: u64,
    pub phase: Phase,
    started: u32,
    polls: u16,
}
impl Query {
    pub fn new(attachment: u64) -> Self {
        Self {
            attachment,
            phase: Phase::Start,
            started: 0,
            polls: 0,
        }
    }
    pub fn enter(&mut self, phase: Phase, now: u32) {
        self.phase = phase;
        self.started = now;
        self.polls = 0;
    }
    pub fn expired(&mut self, now: u32) -> bool {
        // One second per transfer. The poll bound also covers a stalled PIT.
        self.polls = self.polls.saturating_add(1);
        self.phase != Phase::Start && (now.wrapping_sub(self.started) >= 1000 || self.polls >= 200)
    }
}

#[cfg(not(test))]
mod worker {
    use super::*;
    use crate::drivers::usb::{xhci, ControllerType, USB_DEVICES};
    use core::sync::atomic::{AtomicBool, Ordering};

    static PENDING: AtomicBool = AtomicBool::new(false);

    pub(in crate::drivers::usb) fn prepare(dev: &UsbDevice) -> Option<Query> {
        if dev.controller != ControllerType::Xhci {
            return None;
        }
        xhci::synaptics_probe::attachment(dev.address).map(Query::new)
    }
    pub(in crate::drivers::usb) fn wake() {
        PENDING.store(true, Ordering::Release);
    }

    pub(in crate::drivers::usb) fn poll() {
        if !PENDING.swap(false, Ordering::AcqRel) {
            return;
        }
        let pending = USB_DEVICES.lock().iter().find_map(|dev| {
            let iface = dev.interfaces.first()?;
            Some((dev.address, iface.sensor_query?))
        });
        let Some((addr, mut q)) = pending else { return };
        // Do not touch the controller under the USB registry lock. A slot can
        // disappear here, so compare its unique attachment again on publish.
        let old = q;
        let result = xhci::synaptics_probe::advance(addr, &mut q);
        let mut devices = USB_DEVICES.lock();
        if let Some(iface) = devices
            .iter_mut()
            .filter(|d| d.controller == ControllerType::Xhci && d.address == addr)
            .filter_map(|d| d.interfaces.first_mut())
            .find(|i| i.sensor_query == Some(old))
        {
            match result {
                Ok(None) => iface.sensor_query = Some(q),
                Ok(Some(version)) => {
                    iface.sensor_query = None;
                    iface.binding = 1;
                    crate::serial_verbose_println!(
                        "  USB: Synaptics sensor firmware {}.{} build {}",
                        version.major,
                        version.minor,
                        version.build
                    );
                }
                Err(()) => {
                    iface.sensor_query = None;
                    iface.binding = 3;
                }
            }
        }
        // Also check for a second device on the next class tick.
        wake();
    }
}

#[cfg(not(test))]
pub(super) use worker::{poll, prepare, wake};
