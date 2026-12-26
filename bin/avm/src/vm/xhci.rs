//! USB controller for devices that the user lends to the guest, after
//! "eXtensible Host Controller Interface for Universal Serial Bus" 1.0. It has
//! four ports for USB 2 and four for USB 3, no hubs, no streams, and refuses
//! endpoints for sound and pictures.
//!
//! All addresses, lengths and states come from the guest. Whatever is outside
//! of its memory ends the request or stops the controller.
pub(super) mod device;
mod events;
mod ring;
mod slot;
mod transfer;

use alloc::vec::Vec;
use device::{Ask, Device, Speed};
use events::{Event, Events};
use ring::Ring;
use slot::{Slot, SLOTS};

/// Bytes of registers
pub(super) const BYTES: u64 = 0x4000;
const OPERATION: u32 = 0x40;
const PORT_REGISTERS: u32 = 0x440;
const RUNTIME: u32 = 0x1000;
const DOORBELLS: u32 = 0x2000;
/// The table of the interrupt message (MSI-X), and whether it waits
pub(super) const MESSAGES: u32 = 0x3000;
pub(super) const WAITING: u32 = 0x3800;

/// Ports of each kind, those for USB 2 come first
const KIND: usize = 4;
pub(super) const PORTS: usize = 2 * KIND;

const RUN: u32 = 1;
const RESET: u32 = 2;
const INTERRUPTS: u32 = 4;

const HALTED: u32 = 1;
const BROKEN: u32 = 4;
const EVENT: u32 = 8;
const PORT_CHANGE: u32 = 16;
/// The state that the guest wants back was not kept.
const NOT_RESTORED: u32 = 1 << 10;

const CONNECTED: u32 = 1;
const ENABLED: u32 = 2;
const PORT_RESET: u32 = 16;
const LINK: u32 = 15 << 5;
const POWER: u32 = 1 << 9;
const WRITE_LINK: u32 = 1 << 16;
const CONNECT_CHANGE: u32 = 1 << 17;
const WARM_CHANGE: u32 = 1 << 19;
const RESET_CHANGE: u32 = 1 << 21;
const LINK_CHANGE: u32 = 1 << 22;
const CHANGES: u32 = 0x7f << 17;
const WAKE: u32 = 7 << 25;
const WARM_RESET: u32 = 1 << 31;
/// States of the link: working, nothing there, waiting for a reset
const WORKING: u32 = 0;
const ABSENT: u32 = 5 << 5;
const POLLING: u32 = 7 << 5;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Port {
    state: u32,
    device: Option<Device>,
}

impl Port {
    fn usable(&self) -> bool {
        self.device.is_some() && self.state & ENABLED != 0
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Controller {
    command: u32,
    status: u32,
    notify: u32,
    configured: u32,
    /// Ring of commands, and whether it runs
    commands: Ring,
    busy: bool,
    /// Table with the places of the slots' contexts
    contexts: u64,
    ports: [Port; PORTS],
    slots: [Slot; SLOTS],
    events: Events,
    message: [u32; 4],
    next_id: u64,
    now: u32,
}

impl Default for Controller {
    fn default() -> Self {
        Self {
            command: 0,
            status: HALTED,
            notify: 0,
            configured: 0,
            commands: Ring::default(),
            busy: false,
            contexts: 0,
            ports: [const { Port { state: POWER | ABSENT, device: None } }; PORTS],
            slots: Default::default(),
            events: Events::default(),
            message: [0, 0, 0, 1],
            next_id: 1,
            now: 0,
        }
    }
}

impl Controller {
    /// Plug a device in. Returns its port, or None if all are taken.
    pub fn plug(&mut self, speed: Speed) -> Option<usize> {
        let first = if speed == Speed::Super { KIND } else { 0 };
        let port = (first..first + KIND).find(|p| self.ports[*p].device.is_none())?;
        self.ports[port].device = Some(Device::new(speed));
        self.connect(port);
        self.changed(port);
        Some(port)
    }

    /// The device is gone. Whatever it was to do has failed.
    pub fn unplug(&mut self, port: usize, ram: &mut [u8]) {
        if self.ports[port].device.take().is_none() {
            return;
        }
        self.ports[port].state = self.ports[port].state & (CHANGES | WAKE) | POWER | ABSENT | CONNECT_CHANGE;
        self.changed(port);
        let lost: Vec<u64> = self.slots.iter().filter(|s| s.port == port + 1)
            .flat_map(|s| s.endpoints.iter().flatten().filter_map(|e| Some(e.work.as_ref()?.id)))
            .collect();
        for id in lost {
            self.answer(id, device::Answer::Failed, ram);
        }
    }

    /// New requests for the device at a port
    pub fn take_asks(&mut self, port: usize) -> Vec<(u64, Ask)> {
        self.ports[port].device.as_mut().map(|d| core::mem::take(&mut d.asks)).unwrap_or_default()
    }

    /// `port` counts from 1 here, 0 is none.
    fn ask(&mut self, port: usize, ask: Ask) {
        self.ask_as(port, 0, ask);
    }
    fn ask_as(&mut self, port: usize, id: u64, ask: Ask) {
        if let Some(device) = port.checked_sub(1).and_then(|p| self.ports[p].device.as_mut()) {
            device.asks.push((id, ask));
        }
    }

    fn connect(&mut self, port: usize) {
        let Some(device) = &self.ports[port].device else { return };
        let ready = if device.speed == Speed::Super { ENABLED | WORKING } else { POLLING };
        self.ports[port].state = POWER | CONNECTED | CONNECT_CHANGE | ready | (device.speed as u32) << 10;
    }

    fn changed(&mut self, port: usize) {
        if self.command & RUN != 0 {
            self.status |= PORT_CHANGE;
            self.events.push(Event { parameter: (port as u64 + 1) << 24, status: 1 << 24, control: 34 << 10 });
        }
    }

    fn start_over(&mut self) {
        let mut fresh = Self { message: self.message, next_id: self.next_id, now: self.now, ..Self::default() };
        for slot in 0..SLOTS {
            self.forget(slot, 1);
        }
        for (port, old) in self.ports.iter_mut().enumerate() {
            fresh.ports[port].device = old.device.take();
            fresh.connect(port);
        }
        *self = fresh;
    }

    pub fn read(&self, offset: u32, width: u8) -> u32 {
        let value = self.register(offset & !3) >> (8 * (offset & 3));
        match width {
            1 => value & 0xff,
            2 => value & 0xffff,
            _ => value,
        }
    }

    fn register(&self, offset: u32) -> u32 {
        match offset {
            0 => 0x0100_0000 | OPERATION,
            4 => (PORTS as u32) << 24 | 1 << 8 | SLOTS as u32,
            8 => 0xf,
            // Addresses of 64 bits, and where the list of the ports is
            0x10 => (0x20 >> 2) << 16 | 1,
            0x14 => DOORBELLS,
            0x18 => RUNTIME,
            0x20 => 0x0200_0402,
            0x30 => 0x0300_0002,
            0x24 | 0x34 => u32::from_le_bytes(*b"USB "),
            0x28 => (KIND as u32) << 8 | 1,
            0x38 => (KIND as u32) << 8 | (KIND as u32 + 1),
            0x40 => self.command,
            0x44 => self.status | if self.events.news { EVENT } else { 0 },
            0x48 => 1,
            0x54 => self.notify,
            // Only whether it runs can be read back.
            0x58 => (self.busy as u32) << 3,
            0x70 => self.contexts as u32,
            0x74 => (self.contexts >> 32) as u32,
            0x78 => self.configured,
            PORT_REGISTERS..RUNTIME if offset % 16 == 0 => {
                self.ports.get(((offset - PORT_REGISTERS) / 16) as usize).map_or(0, |p| p.state)
            }
            RUNTIME => self.now.wrapping_mul(8) & 0x3fff,
            0x1020..0x1040 => self.events.read(offset - 0x1020),
            MESSAGES..0x3010 => self.message[((offset - MESSAGES) / 4) as usize],
            WAITING => (self.events.irq() && self.message[3] & 1 != 0) as u32,
            _ => 0,
        }
    }

    pub fn write(&mut self, offset: u32, width: u8, value: u64) {
        if offset % 4 != 0 || width < 4 {
            return;
        }
        self.set_register(offset, value as u32);
        if width == 8 {
            self.set_register(offset + 4, (value >> 32) as u32);
        }
    }

    fn set_register(&mut self, offset: u32, value: u32) {
        match offset {
            0x40 => {
                if value & RESET != 0 {
                    self.start_over();
                    return;
                }
                if value & 1 << 9 != 0 {
                    self.status |= NOT_RESTORED;
                }
                self.command = value & (RUN | INTERRUPTS | 8);
                if self.status & BROKEN != 0 {
                    self.command &= !RUN;
                }
                if self.command & RUN != 0 {
                    self.status &= !HALTED;
                } else {
                    self.status |= HALTED;
                    self.busy = false;
                }
            }
            0x44 => {
                self.status &= !(value & (PORT_CHANGE | NOT_RESTORED));
                self.events.news &= value & EVENT == 0;
            }
            0x54 => self.notify = value & 0xffff,
            0x58 if self.busy => {
                // Commands are done at once, so there is never one to break off.
                if value & 6 != 0 {
                    self.busy = false;
                    self.events.push(Event { parameter: self.commands.at, status: 24 << 24, control: 33 << 10 });
                }
            }
            0x58 => self.commands = Ring::new(self.commands.at & !0xffff_ffff | (value & !62) as u64),
            0x5c if !self.busy => self.commands.at = self.commands.at & 0xffff_ffff | (value as u64) << 32,
            0x70 => self.contexts = self.contexts & !0xffff_ffff | (value & !63) as u64,
            0x74 => self.contexts = self.contexts & 0xffff_ffff | (value as u64) << 32,
            0x78 => self.configured = value & 0xff,
            PORT_REGISTERS..RUNTIME if offset % 16 == 0 => {
                let port = ((offset - PORT_REGISTERS) / 16) as usize;
                if port < PORTS {
                    self.set_port(port, value);
                }
            }
            0x1020..0x1040 => self.events.write(offset - 0x1020, value),
            DOORBELLS => self.busy |= self.command & RUN != 0,
            0x2004..=0x2020 => {
                let slot = &mut self.slots[((offset - DOORBELLS) / 4 - 1) as usize];
                if let Some(endpoint) = &mut slot.endpoints[(value & 31) as usize] {
                    endpoint.rung = true;
                    if endpoint.state == slot::State::Stopped {
                        endpoint.state = slot::State::Running;
                        endpoint.resumed = true;
                    }
                }
            }
            MESSAGES..0x3010 => self.message[((offset - MESSAGES) / 4) as usize] = value,
            _ => {}
        }
    }

    fn set_port(&mut self, port: usize, value: u32) {
        let fast = port >= KIND;
        let state = &mut self.ports[port].state;
        *state = *state & !(value & CHANGES) & !WAKE | value & WAKE;
        if *state & CONNECTED == 0 {
            return;
        }
        if value & PORT_RESET != 0 || fast && value & WARM_RESET != 0 {
            *state = *state & !LINK | ENABLED | WORKING | RESET_CHANGE;
            if value & WARM_RESET != 0 {
                *state |= WARM_CHANGE;
            }
            self.ask(port + 1, Ask::Reset);
            self.changed(port);
            return;
        }
        if value & ENABLED != 0 {
            *state &= !ENABLED;
        }
        if value & WRITE_LINK != 0 && *state & ENABLED != 0 {
            let before = *state & LINK;
            *state = *state & !LINK | value & LINK;
            // The guest wakes the device up again.
            if before != WORKING && value & LINK == WORKING {
                *state |= LINK_CHANGE;
                self.changed(port);
            }
        }
    }

    /// Carry out what the guest has asked for since the last time.
    pub fn tick(&mut self, now: u32, ram: &mut [u8]) {
        self.now = now;
        if self.command & RUN == 0 {
            return;
        }
        while self.busy && self.events.room() {
            match self.commands.next(ram) {
                Ok(Some(trb)) => {
                    let (code, slot) = self.command(&trb, ram);
                    self.events.push(Event {
                        parameter: trb.at,
                        status: (code as u32) << 24,
                        control: 33 << 10 | (slot as u32) << 24,
                    });
                }
                Ok(None) => break,
                Err(ring::Broken) => return self.fail(),
            }
        }
        for slot in 0..SLOTS {
            if !self.slots[slot].enabled {
                continue;
            }
            for number in 1..32 {
                let due = |e: &slot::Endpoint| e.rung && e.state == slot::State::Running && (e.work.is_none() || e.resumed);
                if self.slots[slot].endpoints[number].as_ref().is_some_and(due) && self.events.room() {
                    self.start(slot, number, ram);
                }
            }
        }
        if self.events.flush(ram).is_none() {
            self.fail();
        }
    }

    /// Nothing helps but a reset by the guest.
    fn fail(&mut self) {
        self.status |= HALTED | BROKEN;
        self.command &= !RUN;
        self.busy = false;
    }

    pub fn irq(&self) -> bool {
        self.command & INTERRUPTS != 0 && self.events.irq()
    }

    /// Address and data of the message that is due. `allowed` is false while
    /// the guest holds all of them back.
    pub fn take_message(&mut self, allowed: bool) -> Option<(u32, u32)> {
        let [address, high, data, masked] = self.message;
        let send = allowed && masked & 1 == 0 && self.command & INTERRUPTS != 0 && self.events.take_message();
        (send && high == 0).then_some((address, data))
    }
}

#[cfg(test)]
mod tests;
