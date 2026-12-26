//! What the controller reports to the guest: the event ring of chapter 4.9.4
//! and the interrupt that goes with it.
use super::ring::{read32, read64, write32, QUIET};
use alloc::collections::VecDeque;

/// Reports that wait for room. The controller does nothing new meanwhile.
const WAITING: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Event {
    pub parameter: u64,
    pub status: u32,
    pub control: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Events {
    /// IMAN: pending, enabled
    pending: bool,
    enabled: bool,
    pace: u32,
    segments: u32,
    table: u64,
    dequeue: u64,
    /// The guest still works on the last interrupt.
    busy: bool,
    /// Place of the ring and its number of entries, once it is in use
    ring: Option<(u64, u64)>,
    next: u64,
    cycle: bool,
    waiting: VecDeque<Event>,
    /// A message is to be sent.
    message: bool,
    /// Bit 3 of USBSTS
    pub news: bool,
}

impl Events {
    pub fn read(&self, offset: u32) -> u32 {
        match offset {
            0 => self.pending as u32 | (self.enabled as u32) << 1,
            4 => self.pace,
            8 => self.segments,
            0x10 => self.table as u32,
            0x14 => (self.table >> 32) as u32,
            0x18 => self.dequeue as u32 | (self.busy as u32) << 3,
            0x1c => (self.dequeue >> 32) as u32,
            _ => 0,
        }
    }

    pub fn write(&mut self, offset: u32, value: u32) {
        let high = |old: u64| old & 0xffff_ffff | (value as u64) << 32;
        let low = |old: u64, mask: u32| old & !0xffff_ffff | (value & mask) as u64;
        match offset {
            0 => {
                self.pending &= value & 1 == 0;
                self.enabled = value & 2 != 0;
            }
            4 => self.pace = value,
            8 => self.segments = value & 0xffff,
            // A new table starts the ring over.
            0x10 => (self.table, self.ring) = (low(self.table, !63), None),
            0x14 => (self.table, self.ring) = (high(self.table), None),
            0x18 => {
                self.dequeue = low(self.dequeue, !15);
                if value & 8 != 0 {
                    self.busy = false;
                    // More came while the guest was at work.
                    if self.ring.is_some_and(|(at, _)| at + self.next * 16 != self.dequeue) {
                        self.interrupt();
                    }
                }
            }
            0x1c => self.dequeue = high(self.dequeue),
            _ => {}
        }
    }

    pub fn push(&mut self, event: Event) {
        self.waiting.push_back(event);
    }
    pub fn room(&self) -> bool {
        self.waiting.len() < WAITING
    }

    /// Hand over what waits, as far as there is room.
    pub fn flush(&mut self, ram: &mut [u8]) -> Option<()> {
        if self.waiting.is_empty() {
            return Some(());
        }
        if self.ring.is_none() {
            // The controller offers a single segment.
            if self.segments != 1 {
                return None;
            }
            let count = read32(ram, self.table.checked_add(8)?)? as u64 & 0xffff;
            if !(16..=4096).contains(&count) {
                return None;
            }
            self.ring = Some((read64(ram, self.table)? & !63, count));
            (self.next, self.cycle) = (0, true);
        }
        let (at, count) = self.ring?;
        while let Some(&event) = self.waiting.front() {
            // One entry stays free, or a full ring would look like an empty one.
            if at.checked_add((self.next + 1) % count * 16)? == self.dequeue {
                break;
            }
            let place = at + self.next * 16;
            write32(ram, place, event.parameter as u32)?;
            write32(ram, place + 4, (event.parameter >> 32) as u32)?;
            write32(ram, place + 8, event.status)?;
            // The guest looks at this word from another processor.
            core::sync::atomic::fence(core::sync::atomic::Ordering::Release);
            write32(ram, place + 12, event.control & !QUIET | self.cycle as u32)?;
            self.waiting.pop_front();
            self.next += 1;
            if self.next == count {
                (self.next, self.cycle) = (0, !self.cycle);
            }
            if event.control & QUIET == 0 {
                self.interrupt();
            }
        }
        Some(())
    }

    fn interrupt(&mut self) {
        if !self.busy {
            (self.busy, self.pending, self.message, self.news) = (true, true, true, true);
        }
    }

    pub fn irq(&self) -> bool {
        self.pending && self.enabled
    }
    /// Is a message due? Sending it answers for the interrupt.
    pub fn take_message(&mut self) -> bool {
        let due = self.enabled && core::mem::take(&mut self.message);
        self.pending &= !due;
        due
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_ring_loses_nothing() {
        let mut ram = alloc::vec![0; 0x1000];
        write32(&mut ram, 0x40, 0x100).unwrap();
        write32(&mut ram, 0x48, 16).unwrap();
        let mut e = Events::default();
        for (offset, value) in [(0, 2), (8, 1), (0x10, 0x40), (0x18, 0x100)] {
            e.write(offset, value);
        }
        for n in 0..20 {
            e.push(Event { parameter: n, status: 0, control: 0 });
        }
        e.flush(&mut ram).unwrap();
        assert_eq!((e.waiting.len(), e.irq(), e.take_message(), e.irq()), (5, true, true, false));
        assert!(!e.take_message());
        // The guest took ten. Its interrupt comes again, as there are more.
        e.write(0x18, 0x1a0 | 8);
        assert!(e.take_message());
        e.flush(&mut ram).unwrap();
        assert_eq!((e.waiting.len(), read32(&ram, 0x130), read32(&ram, 0x13c)), (0, Some(19), Some(0)));
        assert_eq!(read32(&ram, 0x1fc), Some(1));
        // All read
        e.write(0x18, 0x140 | 8);
        assert!(!e.take_message());
    }

    #[test]
    fn tables_that_cannot_be_are_refused() {
        for (table, at, count) in [(0x40, 0x100, 4), (0x40, 0xfff0, 16), (0x1_0000, 0, 16), (0x40, u64::MAX & !63, 4096)] {
            let mut ram = alloc::vec![0; 0x1000];
            if table == 0x40 {
                write32(&mut ram, 0x40, at as u32).unwrap();
                write32(&mut ram, 0x44, (at >> 32) as u32).unwrap();
                write32(&mut ram, 0x48, count).unwrap();
            }
            let mut e = Events::default();
            e.write(8, 1);
            e.write(0x10, table);
            e.push(Event { parameter: 0, status: 0, control: 0 });
            assert_eq!(e.flush(&mut ram), None);
        }
    }
}
