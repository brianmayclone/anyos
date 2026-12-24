//! A PCI device to learn and test driver development with. Its registers are
//! those of QEMU's `edu` device, so one driver works on both:
//!
//! - 0x00 identification, 0x04 returns the inverse of what was written
//! - 0x08 a number, replaced by its factorial while bit 0 of 0x20 is set
//! - 0x20 status, bit 7 asks for interrupt 1 after a factorial
//! - 0x24 pending interrupts, 0x60 raises some, 0x64 acknowledges them
//! - 0x80 source, 0x88 destination, 0x90 bytes and 0x98 command of a transfer
//!   between memory and the 4 KiB at 0x40000. Command bit 0 starts it, bit 1
//!   means towards memory, and bit 2 asks for interrupt 0x100 at its end.
//!   A write of 4 bytes clears the upper half, which cannot be written alone.
//!
//! Interrupts are messages only (MSI).
use alloc::{string::String, vec::Vec};

pub(super) const BYTES: u64 = 1 << 20;
const IDENTIFICATION: u32 = 0x0100_00ed;
const BUFFER: u64 = 0x40000;
const BUFFER_BYTES: usize = 4096;
const COMPUTING: u32 = 1;
const INTERRUPT_AFTER: u32 = 0x80;
const START: u64 = 1;
const TO_MEMORY: u64 = 2;
const INTERRUPT_AT_END: u64 = 4;
/// Long enough that a driver which does not wait sees the old values.
const COMPUTE_MS: u32 = 2;
const TRANSFER_MS: u32 = 10;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Training {
    inverse: u32,
    number: u32,
    status: u32,
    interrupts: u32,
    /// Source, destination, bytes and command.
    transfer: [u64; 4],
    buffer: Vec<u8>,
    computed: Option<u32>,
    transferred: Option<u32>,
    /// Interrupt messages to send.
    raised: bool,
    /// What the driver did wrong, in words for its developer.
    notes: Vec<String>,
    /// So many of them were passed on.
    told: usize,
}

impl Training {
    pub fn read(&self, offset: u64, width: u8) -> u32 {
        if offset >= 0x80 {
            return self.slot(offset, width).map_or(u32::MAX, |index| self.transfer[index] as u32);
        }
        match (offset, width) {
            (0x00, 4) => IDENTIFICATION,
            (0x04, 4) => self.inverse,
            (0x08, 4) => self.number,
            (0x20, 4) => self.status,
            (0x24, 4) => self.interrupts,
            _ => u32::MAX,
        }
    }

    pub fn write(&mut self, offset: u64, width: u8, value: u64, now: u32) {
        if let Some(index) = self.slot(offset, width) {
            // The registers belong to the transfer while it runs.
            if self.transferred.is_some() {
                return self.note("a transfer register was written while a transfer runs");
            }
            self.transfer[index] = if width == 8 { value } else { value & 0xffff_ffff };
            if index == 3 && self.transfer[3] & START != 0 {
                self.transferred = Some(now.wrapping_add(TRANSFER_MS));
            }
            return;
        }
        let value = value as u32;
        match (offset, width) {
            (0x04, 4) => self.inverse = !value,
            (0x08, 4) if self.status & COMPUTING == 0 => {
                self.number = value;
                self.status |= COMPUTING;
                self.computed = Some(now.wrapping_add(COMPUTE_MS));
            }
            (0x08, 4) => self.note("a number was written while the last one is computed"),
            (0x20, 4) => self.status = (self.status & !INTERRUPT_AFTER) | (value & INTERRUPT_AFTER),
            (0x60, 4) => self.raise(value),
            (0x64, 4) => self.interrupts &= !value,
            (0x84 | 0x8c | 0x94 | 0x9c, 4) => {
                self.note("a transfer register was written in halves, but it takes its 8 bytes only at once")
            }
            _ => self.note(&alloc::format!("there is no register to write at {offset:#x} with {width} bytes")),
        }
    }

    /// Index of a transfer register.
    fn slot(&self, offset: u64, width: u8) -> Option<usize> {
        let inside = (0x80..0xa0).contains(&offset) && matches!(width, 4 | 8) && offset % 8 == 0;
        inside.then(|| (offset as usize - 0x80) / 8)
    }

    fn raise(&mut self, interrupts: u32) {
        self.interrupts |= interrupts;
        self.raised |= self.interrupts != 0;
    }

    fn note(&mut self, text: &str) {
        // A driver can repeat a mistake very often.
        if self.notes.len() < 16 && !self.notes.iter().any(|n| n == text) {
            self.notes.push(text.into());
        }
    }

    /// Notes that were not returned before. Each appears only once.
    pub fn news(&mut self) -> Vec<String> {
        let new = self.notes[self.told..].to_vec();
        self.told = self.notes.len();
        new
    }

    /// Finishes work that is due. `memory` is empty as long as the device may
    /// not access it. Returns whether to send an interrupt message.
    pub fn tick(&mut self, now: u32, memory: &mut [u8]) -> bool {
        let due = |at: Option<u32>| at.is_some_and(|at| now.wrapping_sub(at) as i32 >= 0);
        if due(self.computed) {
            self.computed = None;
            // Every factorial from 34 on is a multiple of 2 to the 32.
            self.number = (1..=self.number.min(34)).fold(1, u32::wrapping_mul);
            self.status &= !COMPUTING;
            if self.status & INTERRUPT_AFTER != 0 {
                self.raise(1);
            }
        }
        if due(self.transferred) {
            self.transferred = None;
            self.copy(memory);
            self.transfer[3] &= !START;
            if self.transfer[3] & INTERRUPT_AT_END != 0 {
                self.raise(0x100);
            }
        }
        core::mem::take(&mut self.raised)
    }

    fn copy(&mut self, memory: &mut [u8]) {
        let [source, destination, bytes, command] = self.transfer;
        let up = command & TO_MEMORY != 0;
        let (device, address) = if up { (source, destination) } else { (destination, source) };
        if memory.is_empty() {
            return self.note("a transfer was started, but bus mastering is off (bit 2 of the PCI command)");
        }
        let range = |from: u64, limit: usize| {
            let end = from.checked_add(bytes).filter(|&end| end <= limit as u64)?;
            Some(from as usize..end as usize)
        };
        let Some(inside) = device.checked_sub(BUFFER).and_then(|at| range(at, BUFFER_BYTES)) else {
            return self.note("a transfer leaves the 4096 bytes at 0x40000 of the device");
        };
        let Some(outside) = range(address, memory.len()) else {
            return self.note("a transfer uses an address that is no memory. Is it a physical one?");
        };
        self.buffer.resize(BUFFER_BYTES, 0);
        if up {
            memory[outside].copy_from_slice(&self.buffer[inside]);
        } else {
            self.buffer[inside].copy_from_slice(&memory[outside]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_and_reports_with_an_interrupt() {
        let mut device = Training::default();
        assert_eq!(device.read(0, 4), IDENTIFICATION);
        assert_eq!(device.read(0, 1), u32::MAX);
        device.write(4, 4, 0x1234, 0);
        assert_eq!(device.read(4, 4), !0x1234);
        device.write(0x20, 4, 0xff, 0);
        device.write(8, 4, 5, 100);
        assert_eq!(device.read(0x20, 4), COMPUTING | INTERRUPT_AFTER);
        assert!(!device.tick(101, &mut []));
        assert!(device.tick(102, &mut []));
        assert_eq!((device.read(8, 4), device.read(0x20, 4), device.read(0x24, 4)), (120, 0x80, 1));
        // One message for each time.
        assert!(!device.tick(103, &mut []));
        device.write(0x64, 4, 1, 0);
        assert_eq!(device.read(0x24, 4), 0);
        for (number, result) in [(0, 1), (13, 1_932_053_504), (34, 0), (u32::MAX, 0)] {
            device.write(8, 4, number.into(), 0);
            device.tick(2, &mut []);
            assert_eq!(device.read(8, 4), result);
        }
    }

    #[test]
    fn transfers_both_ways_and_explains_mistakes() {
        let mut device = Training::default();
        let mut memory = alloc::vec![0; 8192];
        memory[100..104].copy_from_slice(b"abcd");
        let mut run = |values: [u64; 4], memory: &mut [u8]| {
            for (index, value) in values.into_iter().enumerate() {
                device.write(0x80 + index as u64 * 8, 8, value, u32::MAX);
            }
            assert_eq!(device.read(0x98, 4) & 1, 1);
            assert!(!device.tick(0, memory));
            let interrupt = device.tick(TRANSFER_MS, memory);
            assert_eq!(device.read(0x98, 4) & 1, 0);
            let news = device.news().len();
            assert!(device.news().is_empty());
            (interrupt, news)
        };
        assert_eq!(run([100, BUFFER + 8, 4, START], &mut memory), (false, 0));
        assert_eq!(run([BUFFER + 9, 200, 2, START | TO_MEMORY | INTERRUPT_AT_END], &mut memory), (true, 0));
        assert_eq!(&memory[199..203], b"\0bc\0");
        let before = memory.clone();
        // Every mistake is explained once.
        for (wrong, news) in [
            ([BUFFER, 8191, 2, 3], 1),
            ([BUFFER, u64::MAX, 2, 3], 0),
            ([BUFFER + 4095, 0, 2, 3], 1),
            ([0, 0, 1, 3], 0),
            ([BUFFER, 0, u64::MAX, 3], 0),
        ] {
            assert_eq!(run(wrong, &mut memory), (false, news));
        }
        assert_eq!(run([BUFFER, 0, 4, 3], &mut []), (false, 1));
        assert_eq!(memory, before);
    }

    #[test]
    fn transfer_registers_take_no_halves() {
        let mut device = Training::default();
        device.write(0x80, 8, 7 << 32 | 1, 0);
        assert_eq!(device.transfer[0], 7 << 32 | 1);
        // As with the original, addresses beyond 4 GiB need one write.
        device.write(0x80, 4, 9, 0);
        assert_eq!(device.transfer[0], 9);
        assert!(device.notes.is_empty());
        device.write(0x84, 4, 7, 0);
        device.write(0x84, 4, 7, 0);
        assert_eq!((device.transfer[0], device.notes.len()), (9, 1));
        device.write(0x82, 4, 1, 0);
        assert_eq!(device.notes.len(), 2);
    }
}
