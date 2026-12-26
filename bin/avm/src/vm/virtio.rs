//! The part that all virtio devices share: registers, features and queues,
//! as in "Virtual I/O Device (VIRTIO) Version 1.2", chapter 4.1. Only the
//! modern interface exists. A driver chooses between the line of the PCI slot,
//! which it shares with other devices, and messages of its own (MSI-X).
//!
//! Everything here comes from the guest. A driver that breaks the rules sets
//! `NEEDS_RESET`, and the device stands still until the driver starts over.
use alloc::vec::Vec;

pub(super) mod console;
pub(super) mod disk;
pub(super) mod gpu;
pub(super) mod network;
pub(super) mod queue;

use queue::Queue;

/// Bytes of registers in the memory of the device.
pub(super) const BYTES: u64 = 0x8000;
pub(super) const COMMON: u32 = 0;
pub(super) const INTERRUPT: u32 = 0x1000;
pub(super) const DEVICE: u32 = 0x2000;
pub(super) const NOTIFY: u32 = 0x3000;
/// Where each message goes, and which of them wait
pub(super) const MESSAGES: u32 = 0x4000;
pub(super) const WAITING: u32 = 0x5000;
/// Distance between the places at which queues are notified.
pub(super) const NOTIFY_STEP: u32 = 4;

/// The device follows version 1 of the standard.
const VERSION_1: u64 = 1 << 32;
/// A descriptor can point to a table of descriptors.
const INDIRECT: u64 = 1 << 28;

const FEATURES_OK: u8 = 8;
const DRIVER_OK: u8 = 4;
const NEEDS_RESET: u8 = 64;

const QUEUE_INTERRUPT: u8 = 1;
const CONFIG_INTERRUPT: u8 = 2;

const NO_MESSAGE: u16 = 0xffff;
const MASKED: u32 = 1;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Transport {
    offered: u64,
    accepted: u64,
    /// Which half of the features the driver looks at, offered and accepted.
    halves: [u32; 2],
    status: u8,
    generation: u8,
    selected: u16,
    interrupts: u8,
    queues: Vec<Queue>,
    /// One bit for each queue with news.
    notified: u32,
    /// Chosen message for each queue, and for changes of the device at the end
    vectors: Vec<u16>,
    /// The same as bits, for those that are due.
    due: u32,
    /// Address, its upper half, data and mask of each message. They belong to
    /// the PCI function and stay when the driver starts over.
    messages: Vec<[u32; 4]>,
    /// The driver started over. The device has to forget everything.
    restarted: bool,
}

impl Transport {
    pub(super) fn new(features: u64, queues: usize) -> Self {
        Self {
            offered: features | VERSION_1 | INDIRECT,
            accepted: 0,
            halves: [0; 2],
            status: 0,
            generation: 0,
            selected: 0,
            interrupts: 0,
            queues: alloc::vec![Queue::default(); queues],
            notified: 0,
            vectors: alloc::vec![NO_MESSAGE; queues + 1],
            due: 0,
            messages: alloc::vec![[0, 0, 0, MASKED]; queues + 1],
            restarted: false,
        }
    }

    /// Read `width` bytes. `config` are the registers of the kind of device.
    pub(super) fn read(&mut self, offset: u32, width: u8, config: &[u8]) -> u32 {
        let value = match offset {
            0..INTERRUPT => self.common(offset),
            INTERRUPT => core::mem::take(&mut self.interrupts) as u32,
            DEVICE..NOTIFY => {
                let at = (offset - DEVICE) as usize;
                (0..4).fold(0, |value, i| value | (config.get(at + i).copied().unwrap_or(0) as u32) << (8 * i))
            }
            MESSAGES..WAITING => self.message(offset).map_or(0, |word| *word),
            WAITING => (0..self.messages.len()).fold(0, |bits, message| {
                let due = self.vectors.iter().enumerate().any(|(i, v)| self.due & 1 << i != 0 && *v as usize == message);
                bits | (due as u32) << message
            }),
            _ => 0,
        };
        match width {
            1 => value & 0xff,
            2 => value & 0xffff,
            _ => value,
        }
    }

    /// Write outside the registers of the kind of device.
    pub(super) fn write(&mut self, offset: u32, width: u8, value: u64) {
        match offset {
            0..INTERRUPT => self.set_common(offset, width, value),
            NOTIFY..MESSAGES => {
                let queue = (offset - NOTIFY) / NOTIFY_STEP;
                if (queue as usize) < self.queues.len() {
                    self.notified |= 1 << queue;
                }
            }
            MESSAGES..WAITING if width >= 4 => {
                if let Some(word) = self.message(offset) {
                    *word = value as u32;
                }
                if width == 8 {
                    if let Some(word) = self.message(offset + 4) {
                        *word = (value >> 32) as u32;
                    }
                }
            }
            _ => {}
        }
    }

    fn message(&mut self, offset: u32) -> Option<&mut u32> {
        let at = ((offset - MESSAGES) / 4) as usize;
        self.messages.get_mut(at / 4).map(|message| &mut message[at % 4])
    }

    fn queue(&self) -> Option<&Queue> {
        self.queues.get(self.selected as usize)
    }

    fn common(&self, offset: u32) -> u32 {
        let half = |features: u64, half: u32| match half {
            0 => features as u32,
            1 => (features >> 32) as u32,
            _ => 0,
        };
        let queue = self.queue();
        let address = |which: usize, high: bool| {
            queue.map_or(0, |q| (q.addresses[which] >> if high { 32 } else { 0 }) as u32)
        };
        let vector = match queue {
            Some(_) => self.vectors[self.selected as usize] as u32,
            None => NO_MESSAGE as u32,
        };
        match offset {
            0x00 => self.halves[0],
            0x04 => half(self.offered, self.halves[0]),
            0x08 => self.halves[1],
            0x0c => half(self.accepted, self.halves[1]),
            0x10 => self.vectors[self.queues.len()] as u32 | (self.queues.len() as u32) << 16,
            0x12 => self.queues.len() as u32,
            0x14 => self.status as u32 | (self.generation as u32) << 8 | (self.selected as u32) << 16,
            0x15 => self.generation as u32,
            0x16 => self.selected as u32,
            0x18 => queue.map_or(0, |q| q.size as u32) | vector << 16,
            0x1a => vector,
            0x1c => queue.map_or(0, |q| q.enabled as u32) | (self.selected as u32) << 16,
            0x1e => self.selected as u32,
            0x20..0x38 if offset % 4 == 0 => address((offset as usize - 0x20) / 8, offset % 8 != 0),
            _ => 0,
        }
    }

    fn set_common(&mut self, offset: u32, width: u8, value: u64) {
        let low = value as u32;
        match (offset, width) {
            (0x00, 4) => self.halves[0] = low,
            (0x08, 4) => self.halves[1] = low,
            (0x0c, 4) if self.status & FEATURES_OK == 0 => {
                let shift = match self.halves[1] {
                    0 => 0,
                    1 => 32,
                    _ => return,
                };
                self.accepted = self.accepted & !(0xffff_ffff << shift) | (low as u64) << shift;
            }
            (0x10, 2) => self.choose(self.queues.len(), low as u16),
            (0x1a, 2) if self.queue().is_some() => self.choose(self.selected.into(), low as u16),
            (0x14, 1) => self.set_status(low as u8),
            (0x16, 2) => self.selected = low as u16,
            (0x18, 2) => {
                let size = low as u16;
                if let Some(queue) = self.stopped_queue() {
                    if size.is_power_of_two() && size <= queue::SIZE {
                        queue.size = size;
                    }
                }
            }
            (0x1c, 2) if low & 1 != 0 => {
                if let Some(queue) = self.stopped_queue() {
                    queue.enabled = true;
                }
            }
            (0x20..0x38, 4) if offset % 4 == 0 => {
                if let Some(queue) = self.stopped_queue() {
                    let address = &mut queue.addresses[(offset as usize - 0x20) / 8];
                    let shift = if offset % 8 != 0 { 32 } else { 0 };
                    *address = *address & !(0xffff_ffff << shift) | (low as u64) << shift;
                }
            }
            (0x20 | 0x28 | 0x30, 8) => {
                if let Some(queue) = self.stopped_queue() {
                    queue.addresses[(offset as usize - 0x20) / 8] = value;
                }
            }
            _ => {}
        }
    }

    /// The driver reads the choice back to see if the message exists.
    fn choose(&mut self, event: usize, message: u16) {
        self.vectors[event] = if (message as usize) < self.messages.len() { message } else { NO_MESSAGE };
    }

    /// The selected queue, while the driver may still change it.
    fn stopped_queue(&mut self) -> Option<&mut Queue> {
        self.queues.get_mut(self.selected as usize).filter(|q| !q.enabled)
    }

    fn set_status(&mut self, value: u8) {
        if value == 0 {
            let queues = self.queues.len();
            let messages = core::mem::take(&mut self.messages);
            let fresh = Self::new(self.offered, queues);
            *self = Self { generation: self.generation, restarted: true, messages, ..fresh };
            return;
        }
        let mut value = value;
        // The driver reads the bit back to see if its choice is acceptable.
        if value & FEATURES_OK != 0 && (self.accepted & !self.offered != 0 || self.accepted & VERSION_1 == 0) {
            value &= !FEATURES_OK;
        }
        self.status = value | self.status & NEEDS_RESET;
    }

    pub(super) fn take_restart(&mut self) -> bool {
        core::mem::take(&mut self.restarted)
    }

    pub(super) fn running(&self) -> bool {
        self.status & (DRIVER_OK | FEATURES_OK | NEEDS_RESET) == DRIVER_OK | FEATURES_OK
    }

    /// Does the driver use this feature?
    fn accepts(&self, feature: u64) -> bool {
        self.accepted & feature != 0
    }

    /// Has the driver sent something?
    pub(super) fn waiting(&self) -> bool {
        self.notified != 0 && self.running()
    }

    /// The next request in a queue.
    pub(super) fn request(&mut self, index: usize, ram: &[u8]) -> Option<queue::Request> {
        if !self.running() || self.notified & 1 << index == 0 {
            return None;
        }
        match self.queues[index].next(ram, self.accepted & INDIRECT != 0) {
            Ok(Some(request)) => Some(request),
            Ok(None) => {
                self.notified &= !(1 << index);
                None
            }
            Err(queue::Broken) => {
                self.fail();
                None
            }
        }
    }

    /// Give a request back, with so many bytes written for the driver.
    pub(super) fn finish(&mut self, index: usize, ram: &mut [u8], head: u16, written: u32) {
        match self.queues[index].finish(ram, head, written) {
            Ok(true) => {
                self.interrupts |= QUEUE_INTERRUPT;
                self.due |= 1 << index;
            }
            Ok(false) => {}
            Err(queue::Broken) => self.fail(),
        }
    }

    fn fail(&mut self) {
        self.status |= NEEDS_RESET;
        self.notified = 0;
        self.announce_change();
    }

    /// The registers of the kind of device changed.
    pub(super) fn config_changed(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        if self.running() {
            self.announce_change();
        }
    }

    fn announce_change(&mut self) {
        self.interrupts |= CONFIG_INTERRUPT;
        self.due |= 1 << self.queues.len();
    }

    /// Address and data of the messages that are due. `allowed` is false while
    /// the driver holds all of them back.
    pub(super) fn take_messages(&mut self, allowed: bool) -> Vec<(u32, u32)> {
        let mut sent = Vec::new();
        for event in 0..self.vectors.len() {
            if self.due & 1 << event == 0 {
                continue;
            }
            let message = self.messages.get(self.vectors[event] as usize);
            if message.is_some_and(|m| !allowed || m[3] & MASKED != 0) {
                continue;
            }
            self.due &= !(1 << event);
            if let Some(&[address, 0, data, _]) = message {
                if !sent.contains(&(address, data)) {
                    sent.push((address, data));
                }
            }
        }
        sent
    }

    pub(super) fn irq(&self) -> bool {
        self.interrupts != 0
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// Bring a device up as a driver does, with every queue at 0x1000 * n.
    pub fn start(transport: &mut Transport, features: u64) {
        transport.write(0x14, 1, 3);
        for half in 0..2 {
            transport.write(8, 4, half);
            transport.write(0x0c, 4, (features | VERSION_1) >> (32 * half) & 0xffff_ffff);
        }
        transport.write(0x14, 1, 11);
        assert_eq!(transport.read(0x14, 1, &[]), 11);
        for index in 0..transport.queues.len() as u64 {
            transport.write(0x16, 2, index);
            transport.write(0x18, 2, 8);
            for (which, at) in [(0x20, 0), (0x28, 0x400), (0x30, 0x800)] {
                transport.write(which, 4, 0x1000 * (index + 1) + at);
                transport.write(which + 4, 4, 0);
            }
            transport.write(0x1c, 2, 1);
        }
        transport.write(0x14, 1, 15);
    }

    #[test]
    fn features_need_version_1_and_nothing_unknown() {
        for (accepted, fine) in [(0, false), (VERSION_1, true), (VERSION_1 | 1 << 40, false)] {
            let mut t = Transport::new(2, 1);
            t.write(0, 4, 1);
            assert_eq!(t.read(4, 4, &[]), 1);
            for half in 0..2 {
                t.write(8, 4, half);
                t.write(0x0c, 4, accepted >> (32 * half) & 0xffff_ffff);
            }
            t.write(0x14, 1, 11);
            assert_eq!(t.read(0x14, 1, &[]) & 8 != 0, fine);
            // Without agreement nothing starts.
            t.write(0x14, 1, 15);
            t.write(NOTIFY, 2, 0);
            assert_eq!(t.waiting(), fine);
        }
    }

    #[test]
    fn a_started_queue_keeps_its_place_until_a_restart() {
        let mut t = Transport::new(0, 2);
        start(&mut t, 0);
        t.write(0x16, 2, 1);
        t.write(0x20, 8, 0x55);
        t.write(0x18, 2, 4);
        assert_eq!((t.read(0x20, 4, &[]), t.read(0x18, 2, &[])), (0x2000, 8));
        t.write(0x14, 1, 0);
        assert!(t.take_restart() && !t.take_restart());
        t.write(0x16, 2, 1);
        assert_eq!((t.read(0x14, 1, &[]), t.read(0x1c, 2, &[]), t.read(0x20, 4, &[])), (0, 0, 0));
        // Queues that do not exist have no size.
        t.write(0x16, 2, 7);
        t.write(0x20, 8, 1);
        assert_eq!(t.read(0x18, 2, &[]), 0);
        // Sizes have to be a power of two.
        t.write(0x16, 2, 0);
        for bad in [0, 3, 0x8000] {
            t.write(0x18, 2, bad);
            assert_eq!(t.read(0x18, 2, &[]), queue::SIZE as u32);
        }
    }

    #[test]
    fn a_broken_queue_stops_the_device() {
        let mut t = Transport::new(0, 1);
        start(&mut t, 0);
        t.write(NOTIFY, 2, 0);
        // The queue lies outside of the memory.
        assert_eq!(t.request(0, &[0; 16]), None);
        assert_eq!(t.read(0x14, 1, &[]) as u8, 15 | NEEDS_RESET);
        assert!(t.irq());
        assert_eq!(t.read(INTERRUPT, 1, &[]) as u8, CONFIG_INTERRUPT);
        assert!(!t.irq());
        t.write(NOTIFY, 2, 0);
        assert!(!t.waiting());
    }

    #[test]
    fn messages_go_where_the_driver_wants_them() {
        let mut t = Transport::new(0, 2);
        let mut ram = [0; 0x3000];
        for (queue, vector, reads) in [(0, 1, 1), (1, 9, 0xffff), (1, 2, 2)] {
            t.write(0x16, 2, queue);
            t.write(0x1a, 2, vector);
            assert_eq!((t.read(0x1a, 2, &[]), t.read(0x18, 4, &[]) >> 16), (reads, reads));
        }
        t.write(0x10, 2, 0);
        for message in 0..3 {
            let at = MESSAGES + 16 * message;
            t.write(at, 8, 0xfee0_0000);
            t.write(at + 8, 4, 0x40 + message as u64);
            t.write(at + 12, 4, (message == 2) as u64);
        }
        start(&mut t, 0);
        t.finish(0, &mut ram, 0, 0);
        t.finish(1, &mut ram, 0, 0);
        assert_eq!(t.read(WAITING, 4, &[]), 6);
        assert_eq!(t.take_messages(false), []);
        assert_eq!(t.take_messages(true), [(0xfee0_0000, 0x41)]);
        assert_eq!((t.read(WAITING, 4, &[]), t.take_messages(true)), (4, alloc::vec![]));
        t.write(MESSAGES + 44, 4, 0);
        assert_eq!(t.take_messages(true), [(0xfee0_0000, 0x42)]);
        t.config_changed();
        assert_eq!(t.take_messages(true), [(0xfee0_0000, 0x40)]);
        // Places outside of the table do nothing.
        t.write(MESSAGES + 48, 8, u64::MAX);
        t.write(WAITING - 4, 8, u64::MAX);
        assert_eq!((t.read(MESSAGES + 48, 4, &[]), t.read(MESSAGES + 40, 4, &[])), (0, 0x42));
        // The table stays, the choice does not.
        t.write(0x14, 1, 0);
        assert_eq!((t.read(MESSAGES + 8, 4, &[]), t.read(0x10, 2, &[])), (0x40, 0xffff));
        t.finish(0, &mut ram, 0, 0);
        assert_eq!((t.take_messages(true), t.due), (alloc::vec![], 0));
    }

    #[test]
    fn registers_of_the_kind_end_with_zeros() {
        let mut t = Transport::new(0, 1);
        assert_eq!(t.read(DEVICE + 1, 4, &[1, 2, 3]), 0x0302);
        assert_eq!(t.read(DEVICE + 0xfff, 4, &[1, 2, 3]), 0);
    }
}
