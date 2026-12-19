//! One USB HCI adapter. Enumeration can hold the controller lock. It only
//! publishes the device. All transfers run later on the USB poll thread.

use super::{
    hci::{Controller, State},
    BdAddr,
};
use crate::arch::x86::pit::{get_ticks, TICK_HZ};
use crate::drivers::usb::{
    uhci, ControllerType, SetupPacket, UsbDevice, UsbEndpoint, UsbInterface, UsbSpeed,
};
use crate::sync::spinlock::Spinlock;

struct Adapter {
    port: u8,
    address: u8,
    interface: u8,
    max_packet: u16,
    events: UsbEndpoint,
    pipes: Option<uhci::Pipes>,
    toggle: u8,
    command_active: bool,
    hci: Controller,
}

static ADAPTER: Spinlock<Option<Adapter>> = Spinlock::new(None);

pub fn status() -> (State, Option<BdAddr>) {
    ADAPTER
        .lock()
        .as_ref()
        .map(|a| (a.hci.state, a.hci.addr))
        .unwrap_or((State::Detached, None))
}

pub(super) fn inquiry(cancel: bool) -> bool {
    ADAPTER
        .lock()
        .as_mut()
        .is_some_and(|a| a.hci.inquiry(cancel, get_ticks()))
}

pub fn probe(dev: &UsbDevice, iface: &UsbInterface) -> bool {
    if (iface.class, iface.subclass, iface.protocol) != (0xE0, 1, 1) {
        return false;
    }
    // EHCI/xHCI have no usable interrupt-IN queue yet. Never report a
    // functioning radio based solely on a USB descriptor.
    if dev.controller != ControllerType::Uhci || dev.speed != UsbSpeed::Full {
        crate::serial_println!("[BT] USB controller lacks HCI event support");
        return false;
    }
    if !(1..=127).contains(&dev.address) || !matches!(dev.max_packet_size, 8 | 16 | 32 | 64) {
        return false;
    }
    let endpoint = |kind, direction| {
        iface.endpoints.iter().find(|e| {
            e.attributes & 3 == kind
                && e.address & 0x80 == direction
                && e.address & 0x70 == 0
                && e.address & 15 != 0
                && (1..=64).contains(&e.max_packet_size)
        })
    };
    let Some(&events) = endpoint(3, 0x80) else {
        return false;
    };
    if events.interval == 0 || endpoint(2, 0x80).is_none() || endpoint(2, 0).is_none() {
        return false;
    }
    let mut slot = ADAPTER.lock();
    if slot.is_some() {
        return false;
    }
    *slot = Some(Adapter {
        port: dev.port,
        address: dev.address,
        interface: iface.number,
        max_packet: dev.max_packet_size,
        events,
        pipes: None,
        toggle: 0,
        command_active: false,
        hci: Controller::new(get_ticks()),
    });
    crate::serial_println!(
        "[BT] USB HCI attached, addr={} ep={:#04x}",
        dev.address,
        events.address
    );
    true
}

pub fn disconnect(dev: &UsbDevice) {
    if dev.controller != ControllerType::Uhci {
        return;
    }
    let mut slot = ADAPTER.lock();
    if let Some(adapter) = slot.as_ref() {
        if adapter.port != dev.port || adapter.address != dev.address {
            return;
        }
        if let Some(pipes) = &adapter.pipes {
            pipes.stop();
        }
        *slot = None;
        super::clear_discovered();
        crate::serial_println!("[BT] USB HCI detached");
    }
}

pub fn poll() {
    if matches!(status().0, State::Detached | State::Failed) {
        return;
    }
    // Never acquire a controller lock while holding ADAPTER. Port removal
    // and hotplug enumeration already take these in the opposite order.
    let queues = uhci::bluetooth_pipes();
    let mut slot = ADAPTER.lock();
    let Some(adapter) = slot.as_mut() else { return };
    if let Err(reason) = adapter.step(queues, get_ticks()) {
        if let Some(pipes) = adapter.pipes.take() {
            pipes.stop();
        }
        adapter.hci.state = State::Failed;
        adapter.hci.addr = None;
        super::clear_discovered();
        crate::serial_println!("[BT] USB HCI stopped: {}", reason);
    }
}

impl Adapter {
    fn step(&mut self, queues: Option<uhci::Pipes>, now: u32) -> Result<(), &'static str> {
        if self.pipes.is_none() {
            if let Some(pipes) = queues {
                // Enumeration can finish well before the USB thread starts.
                // Start the HCI response deadline at first dispatch.
                self.hci = Controller::new(now);
                pipes.listen(
                    self.address,
                    self.events.address,
                    self.toggle,
                    self.events.max_packet_size,
                );
                self.pipes = Some(pipes);
            } else if self.hci.expired(now, TICK_HZ) {
                return Err("controller unavailable");
            } else {
                return Ok(());
            }
        }
        let pipes = self.pipes.as_mut().unwrap();
        if self.command_active && pipes.command_done()? {
            self.command_active = false;
        }
        // A command may have been accepted by the controller before its
        // USB status stage has completed. Check both before issuing another.
        if !self.command_active {
            let mut packet = [0; 64];
            if let Some(n) = pipes.event(&mut packet[..self.events.max_packet_size as usize])? {
                self.toggle ^= 1;
                self.hci.receive(&packet[..n], now)?;
                pipes.listen(
                    self.address,
                    self.events.address,
                    self.toggle,
                    self.events.max_packet_size,
                );
            }
        }
        if self.hci.expired(now, TICK_HZ) {
            return Err("timeout");
        }
        if !self.command_active {
            if let Some(bytes) = self.hci.command() {
                let setup = SetupPacket {
                    bm_request_type: if self.interface == 0 { 0x20 } else { 0x21 },
                    b_request: 0,
                    w_value: 0,
                    w_index: self.interface as u16,
                    w_length: bytes.len() as u16,
                };
                pipes.command(self.address, self.max_packet, setup, bytes);
                self.command_active = true;
            }
        }
        Ok(())
    }
}

/// No ACL endpoint scheduling yet. Do not claim successful transmission.
pub fn send_acl(_data: &[u8]) -> Result<(), &'static str> {
    Err("Bluetooth ACL transport unavailable")
}
