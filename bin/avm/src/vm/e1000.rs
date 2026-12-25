//! Intel PRO/1000 MT network card (82540EM). Its driver is part of nearly
//! every system, so a guest is online without additional software.
//!
//! Registers and descriptors follow Intel's "PCI/PCI-X Family of Gigabit
//! Ethernet Controllers Software Developer's Manual". The guest controls all
//! addresses, lengths and ring positions. Nothing outside of its memory is
//! ever touched, and one call handles a limited number of descriptors.
use alloc::{collections::VecDeque, vec::Vec};

pub(super) const BYTES: u64 = 128 << 10;
/// Frames that wait for the guest or for the network.
const QUEUE: usize = 256;
/// Descriptors handled in one call, so that a broken ring cannot stall AVM.
const BUDGET: usize = 512;
const LARGEST_FRAME: usize = 1518;
/// A driver may hand over up to 64 KiB for segmentation by the card.
const LARGEST_SEND: usize = (64 << 10) + 256;

const CTRL: usize = 0x0000;
const STATUS: usize = 0x0008;
const EECD: usize = 0x0010;
const EERD: usize = 0x0014;
const MDIC: usize = 0x0020;
const ICR: usize = 0x00c0;
const ICS: usize = 0x00c8;
const IMS: usize = 0x00d0;
const IMC: usize = 0x00d8;
const RCTL: usize = 0x0100;
const TCTL: usize = 0x0400;
const RDBAL: usize = 0x2800;
const RDBAH: usize = 0x2804;
const RDLEN: usize = 0x2808;
const RDH: usize = 0x2810;
const RDT: usize = 0x2818;
const TDBAL: usize = 0x3800;
const TDBAH: usize = 0x3804;
const TDLEN: usize = 0x3808;
const TDH: usize = 0x3810;
const TDT: usize = 0x3818;
const STATISTICS: core::ops::Range<usize> = 0x4000..0x4100;
const RAL: usize = 0x5400;
const RAH: usize = 0x5404;
const REGISTERS: usize = 0x6000;

const CTRL_LINK_UP: u32 = 1 << 6;
const CTRL_RESET: u32 = 1 << 26;
const CTRL_PHY_RESET: u32 = 1 << 31;
/// Full duplex, link up, 1000 Mbit/s.
const LINK_UP: u32 = 0x83;
const ENABLE: u32 = 2;
const RCTL_STRIP_CRC: u32 = 1 << 26;

const SENT: u32 = 1;
const SEND_RING_EMPTY: u32 = 2;
const LINK_CHANGED: u32 = 4;
const RECEIVED: u32 = 0x80;

const END_OF_PACKET: u8 = 1;
const REPORT_STATUS: u8 = 8;
const EXTENDED: u8 = 0x20;
const DONE: u8 = 1;

/// Offsets for checksums and segmentation that a context descriptor sets.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Context {
    ip_start: usize,
    ip_sum: usize,
    ip_end: usize,
    start: usize,
    sum: usize,
    end: usize,
    header: usize,
    segment: usize,
    tcp: bool,
    ipv4: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Offload {
    ip: bool,
    transport: bool,
    segments: bool,
}

/// The serial EEPROM that holds the address of the card.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Eeprom {
    control: u32,
    command: u32,
    bits: u32,
    output: Option<(u16, u32)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Card {
    mac: [u8; 6],
    registers: Vec<u32>,
    phy: [u16; 32],
    eeprom: Eeprom,
    /// Register that the I/O ports select.
    port: u32,
    context: Context,
    offload: Offload,
    /// Parts of the frame that the guest is handing over.
    sending: Vec<u8>,
    oversized: bool,
    pub outgoing: VecDeque<Vec<u8>>,
    incoming: VecDeque<Vec<u8>>,
}

impl Card {
    pub fn new(mac: [u8; 6]) -> Self {
        let mut card = Self {
            mac,
            registers: Vec::new(),
            phy: [0; 32],
            eeprom: Eeprom::default(),
            port: 0,
            context: Context::default(),
            offload: Offload::default(),
            sending: Vec::new(),
            oversized: false,
            outgoing: VecDeque::new(),
            incoming: VecDeque::new(),
        };
        card.reset();
        card
    }

    fn reset(&mut self) {
        self.registers.clear();
        self.registers.resize(REGISTERS / 4, 0);
        self.set(STATUS, LINK_UP);
        self.set(0x1000, 0x0010_0030); // Split of the packet buffer
        let [a, b, c, d, e, f] = self.mac;
        self.set(RAL, u32::from_le_bytes([a, b, c, d]));
        self.set(RAH, u32::from_le_bytes([e, f, 0, 0x80]));
        self.reset_phy();
        self.eeprom = Eeprom::default();
        self.context = Context::default();
        self.sending.clear();
        self.oversized = false;
        self.outgoing.clear();
        self.incoming.clear();
    }

    /// A Marvell 88E1011 with a finished negotiation of 1000 Mbit/s.
    fn reset_phy(&mut self) {
        self.phy = [0; 32];
        for (register, value) in [
            (0, 0x1140),
            (1, 0x796d),
            (2, 0x0141),
            (3, 0x0c20),
            (4, 0x0de1),
            (5, 0x45e1),
            (6, 0x0001),
            (9, 0x0e00),
            (10, 0x3c00),
            (15, 0x3000),
            (16, 0x0360),
            (17, 0xac00),
            (20, 0x0d60),
        ] {
            self.phy[register] = value;
        }
    }

    fn get(&self, register: usize) -> u32 {
        self.registers[register / 4]
    }

    fn set(&mut self, register: usize, value: u32) {
        self.registers[register / 4] = value;
    }

    pub fn irq(&self) -> bool {
        self.get(ICR) & self.get(IMS) != 0
    }

    fn raise(&mut self, causes: u32) {
        self.set(ICR, self.get(ICR) | causes);
    }

    pub fn read(&mut self, offset: u64) -> u32 {
        let register = offset as usize & !3;
        if offset >= REGISTERS as u64 {
            return 0;
        }
        let value = match register {
            EECD => self.eeprom.read(),
            ICS | IMC => 0,
            _ => self.get(register),
        };
        // Reading takes the causes and the counters.
        if register == ICR || STATISTICS.contains(&register) {
            self.set(register, 0);
        }
        value
    }

    pub fn write(&mut self, offset: u64, value: u32) {
        if offset >= REGISTERS as u64 || offset % 4 != 0 {
            return;
        }
        match offset as usize {
            CTRL if value & CTRL_RESET != 0 => self.reset(),
            CTRL => {
                if value & CTRL_PHY_RESET != 0 {
                    self.reset_phy();
                }
                // The link is there as soon as the driver asks for it. A
                // change is reported once, not whenever interrupts return.
                if value & !self.get(CTRL) & CTRL_LINK_UP != 0 {
                    self.raise(LINK_CHANGED);
                }
                self.set(CTRL, value & !(CTRL_RESET | CTRL_PHY_RESET));
            }
            STATUS => {}
            EECD => {
                let mac = self.mac;
                self.eeprom.write(value, mac);
            }
            EERD => {
                let word = eeprom_word(&self.mac, (value >> 8) as u8);
                if value & 1 != 0 {
                    self.set(EERD, u32::from(word) << 16 | value & 0xff00 | 0x10);
                }
            }
            MDIC => self.phy_access(value),
            ICR => self.set(ICR, self.get(ICR) & !value),
            ICS => self.raise(value),
            IMS => self.set(IMS, self.get(IMS) | value),
            IMC => self.set(IMS, self.get(IMS) & !value),
            register if STATISTICS.contains(&register) => {}
            register => self.set(register, value),
        }
    }

    /// The I/O ports reach the same registers: an index, then the value.
    pub fn io(&mut self, offset: u16, value: Option<u32>) -> u32 {
        match (offset & !3, value) {
            (0, Some(value)) => self.port = value,
            (0, None) => return self.port,
            (4, Some(value)) => self.write(self.port.into(), value),
            (4, None) => return self.read(self.port.into()),
            _ => {}
        }
        0
    }

    fn phy_access(&mut self, value: u32) {
        let register = (value >> 16) as usize & 31;
        let mut result = value | 1 << 28;
        match ((value >> 21) & 31, (value >> 26) & 3) {
            (1, 1) => {
                let data = value as u16;
                match register {
                    0 if data & 0x8000 != 0 => self.reset_phy(),
                    // A restarted negotiation is finished at once.
                    0 => {
                        self.phy[0] = data & !0x0200;
                        if data & 0x0200 != 0 {
                            self.raise(LINK_CHANGED);
                        }
                    }
                    4 | 9 | 16 | 18 | 20 | 29 | 30 => self.phy[register] = data,
                    _ => {}
                }
            }
            (1, 2) => result = result & !0xffff | u32::from(self.phy[register]),
            _ => result |= 1 << 30,
        }
        self.set(MDIC, result);
    }

    /// Takes a frame from the network. False if there is no room.
    pub fn receive(&mut self, frame: Vec<u8>) -> bool {
        if self.get(RCTL) & ENABLE == 0 || !(14..=LARGEST_FRAME).contains(&frame.len()) {
            return true;
        }
        let room = self.incoming.len() < QUEUE;
        if room {
            self.incoming.push_back(frame);
        }
        room
    }

    pub fn room(&self) -> usize {
        QUEUE - self.incoming.len()
    }

    /// Works on both rings. `memory` is what the card may access.
    pub fn tick(&mut self, memory: &mut [u8]) {
        if self.get(TCTL) & ENABLE != 0 {
            self.send(memory);
        }
        if self.get(RCTL) & ENABLE != 0 {
            self.deliver(memory);
        }
    }

    fn send(&mut self, memory: &mut [u8]) {
        let Some(ring) = self.ring(TDBAL, TDBAH, TDLEN) else { return };
        let tail = self.get(TDT) & 0xffff;
        let mut head = self.get(TDH) & 0xffff;
        if head >= ring.count || tail >= ring.count || head == tail {
            return;
        }
        let mut causes = 0;
        for _ in 0..BUDGET {
            if head == tail || self.outgoing.len() >= QUEUE {
                break;
            }
            let at = ring.base + u64::from(head) * 16;
            let Some(descriptor) = bytes(memory, at, 16) else { break };
            let descriptor: [u8; 16] = descriptor.try_into().unwrap();
            self.descriptor(&descriptor, memory);
            if descriptor[11] & REPORT_STATUS != 0 {
                if let Some(status) = bytes(memory, at + 12, 1) {
                    status[0] |= DONE;
                }
                causes |= SENT;
            }
            head = (head + 1) % ring.count;
        }
        self.set(TDH, head);
        if head == tail {
            causes |= SEND_RING_EMPTY;
        }
        self.raise(causes);
    }

    fn descriptor(&mut self, d: &[u8; 16], memory: &mut [u8]) {
        let address = u64::from_le_bytes(d[..8].try_into().unwrap());
        let command = d[11];
        let extended = command & EXTENDED != 0;
        let half = |at: usize| usize::from(u16::from_le_bytes([d[at], d[at + 1]]));
        if extended && d[10] >> 4 == 0 {
            self.context = Context {
                ip_start: d[0].into(),
                ip_sum: d[1].into(),
                ip_end: half(2),
                start: d[4].into(),
                sum: d[5].into(),
                end: half(6),
                header: d[13].into(),
                segment: half(14),
                tcp: command & 1 != 0,
                ipv4: command & 2 != 0,
            };
            return;
        }
        if self.sending.is_empty() {
            self.offload = Offload {
                ip: extended && d[13] & 1 != 0,
                transport: extended && d[13] & 2 != 0,
                segments: extended && command & 4 != 0,
            };
        }
        let length = half(8) | if extended { usize::from(d[10] & 15) << 16 } else { 0 };
        match bytes(memory, address, length) {
            Some(part) if self.sending.len() + length <= LARGEST_SEND => {
                self.sending.extend_from_slice(part)
            }
            _ => self.oversized = true,
        }
        if command & END_OF_PACKET == 0 {
            return;
        }
        let mut frame = core::mem::take(&mut self.sending);
        if core::mem::take(&mut self.oversized) {
            return;
        }
        if !extended && command & 4 != 0 {
            // One checksum from a start position to the end of the frame.
            fill_sum(&mut frame, d[13].into(), d[10].into(), 0);
        }
        if self.offload.segments {
            self.segment(&frame);
        } else {
            let (c, o) = (self.context, self.offload);
            if o.ip {
                fill_sum(&mut frame, c.ip_start, c.ip_sum, c.ip_end);
            }
            if o.transport {
                fill_sum(&mut frame, c.start, c.sum, c.end);
            }
            self.queue(frame);
        }
    }

    fn queue(&mut self, mut frame: Vec<u8>) {
        if (14..=LARGEST_FRAME).contains(&frame.len()) {
            frame.resize(frame.len().max(60), 0);
            self.outgoing.push_back(frame);
        }
    }

    /// Splits a large send into frames, each with its own headers.
    fn segment(&mut self, data: &[u8]) {
        let c = self.context;
        let transport = if c.tcp { 20 } else { 8 };
        let network = if c.ipv4 { 20 } else { 40 };
        if c.segment == 0
            || c.header > data.len()
            || c.ip_start + network > c.header
            || c.start + transport > c.header
            || c.start < c.ip_start + network
            || c.header + c.segment > LARGEST_FRAME
            || (data.len() - c.header) / c.segment > QUEUE
        {
            return;
        }
        let (header, payload) = data.split_at(c.header);
        let last = payload.len().saturating_sub(1) / c.segment;
        for (index, part) in payload.chunks(c.segment).enumerate() {
            let mut frame = header.to_vec();
            frame.extend_from_slice(part);
            let below = frame.len() - c.start;
            if c.ipv4 {
                put(&mut frame, c.ip_start + 2, (below + c.start - c.ip_start) as u16);
                let id = short(header, c.ip_start + 4).wrapping_add(index as u16);
                put(&mut frame, c.ip_start + 4, id);
            } else {
                put(&mut frame, c.ip_start + 4, (below + c.start - c.ip_start - 40) as u16);
            }
            if c.tcp {
                let at = c.start + 4;
                let sequence = u32::from_be_bytes(header[at..at + 4].try_into().unwrap())
                    .wrapping_add((index * c.segment) as u32);
                frame[at..at + 4].copy_from_slice(&sequence.to_be_bytes());
                if index != last {
                    frame[c.start + 13] &= !9; // Only the last one ends or pushes
                }
            } else {
                put(&mut frame, c.start + 4, below as u16);
            }
            if self.offload.ip {
                fill_sum(&mut frame, c.ip_start, c.ip_sum, c.ip_end);
            }
            if self.offload.transport && c.sum + 2 <= frame.len() {
                // The driver leaves out the length, which differs per frame.
                let seed = add(short(&frame, c.sum).into(), &(below as u16).to_be_bytes());
                put(&mut frame, c.sum, fold(seed));
                fill_sum(&mut frame, c.start, c.sum, 0);
            }
            self.queue(frame);
        }
    }

    fn deliver(&mut self, memory: &mut [u8]) {
        let Some(ring) = self.ring(RDBAL, RDBAH, RDLEN) else { return };
        let control = self.get(RCTL);
        let shift = (control >> 16) & 3;
        let size = match (control & 1 << 25 != 0, shift) {
            (true, 1..=3) => 32768usize >> shift,
            _ => 2048usize >> shift,
        };
        let tail = self.get(RDT) & 0xffff;
        let mut head = self.get(RDH) & 0xffff;
        if head >= ring.count || tail >= ring.count {
            return;
        }
        let mut delivered = false;
        while let Some(frame) = self.incoming.front() {
            let mut data = frame.clone();
            data.resize(data.len().max(60), 0);
            if control & RCTL_STRIP_CRC == 0 {
                data.extend_from_slice(&[0; 4]);
            }
            let free = (tail + ring.count - head) % ring.count;
            // A frame waits until the guest has room for all of it.
            if (free as usize) < data.len().div_ceil(size) {
                break;
            }
            self.incoming.pop_front();
            let parts = data.len().div_ceil(size);
            for (index, part) in data.chunks(size).enumerate() {
                let at = ring.base + u64::from(head) * 16;
                let Some(descriptor) = bytes(memory, at, 16) else { return };
                let address = u64::from_le_bytes(descriptor[..8].try_into().unwrap());
                descriptor[8..10].copy_from_slice(&(part.len() as u16).to_le_bytes());
                descriptor[10..12].fill(0);
                // The guest checks the sums itself.
                descriptor[12] = DONE | 4 | if index + 1 == parts { 2 } else { 0 };
                descriptor[13..].fill(0);
                if let Some(buffer) = bytes(memory, address, part.len()) {
                    buffer.copy_from_slice(part);
                }
                head = (head + 1) % ring.count;
            }
            delivered = true;
        }
        self.set(RDH, head);
        if delivered {
            self.raise(RECEIVED);
        }
    }

    fn ring(&self, low: usize, high: usize, length: usize) -> Option<Ring> {
        let base = u64::from(self.get(high)) << 32 | u64::from(self.get(low) & !15);
        let count = (self.get(length) & 0xf_ff80) / 16;
        // The end must not wrap around. Memory limits are checked per access.
        base.checked_add(u64::from(count) * 16)?;
        (count != 0).then_some(Ring { base, count })
    }
}

struct Ring {
    base: u64,
    count: u32,
}

impl Eeprom {
    /// Three-wire protocol: select, clock, data in and data out. A read is
    /// the bits 110 and a word number of 6 bits. 16 bits of data follow.
    fn write(&mut self, value: u32, mac: [u8; 6]) {
        const CLOCK: u32 = 1;
        const SELECT: u32 = 2;
        const DATA: u32 = 4;
        let before = core::mem::replace(&mut self.control, value & 0x47);
        if value & SELECT == 0 || before & SELECT == 0 {
            (self.command, self.bits, self.output) = (0, 0, None);
            return;
        }
        if value & CLOCK == 0 || before & CLOCK != 0 {
            return;
        }
        if let Some((_, shown)) = &mut self.output {
            *shown += 1;
            return;
        }
        let bit = (value & DATA != 0) as u32;
        // Zeros before the start bit are padding.
        if self.bits == 0 && bit == 0 {
            return;
        }
        self.command = self.command << 1 | bit;
        self.bits += 1;
        if self.bits == 9 && self.command >> 6 == 6 {
            self.output = Some((eeprom_word(&mac, self.command as u8 & 63), 0));
        }
    }

    fn read(&self) -> u32 {
        let out = match self.output {
            // A zero comes before the first bit.
            Some((_, 0)) => false,
            Some((word, shown)) => shown <= 16 && word >> (16 - shown) & 1 != 0,
            None => true,
        };
        // Present, and access is granted at once.
        self.control | 0x180 | if out { 8 } else { 0 }
    }
}

fn eeprom_word(mac: &[u8; 6], index: u8) -> u16 {
    let word = |index: u8| match index {
        0..=2 => u16::from_le_bytes([mac[index as usize * 2], mac[index as usize * 2 + 1]]),
        10 => 0x4408, // Defaults of the control register
        11 => 0x001e,
        12 | 14 => 0x8086,
        13 => 0x100e,
        _ => 0,
    };
    match index {
        // All 64 words together result in 0xbaba.
        63 => (0..63).fold(0xbabau16, |sum, index| sum.wrapping_sub(word(index))),
        _ => word(index),
    }
}

fn bytes(memory: &mut [u8], address: u64, length: usize) -> Option<&mut [u8]> {
    let start = usize::try_from(address).ok()?;
    memory.get_mut(start..start.checked_add(length)?)
}

fn short(data: &[u8], at: usize) -> u16 {
    u16::from_be_bytes([data[at], data[at + 1]])
}

fn put(data: &mut [u8], at: usize, value: u16) {
    data[at..at + 2].copy_from_slice(&value.to_be_bytes());
}

fn add(sum: u32, data: &[u8]) -> u32 {
    data.chunks(2).fold(sum, |sum, pair| {
        sum + (u32::from(pair[0]) << 8 | u32::from(*pair.get(1).unwrap_or(&0)))
    })
}

fn fold(sum: u32) -> u16 {
    let sum = (sum & 0xffff) + (sum >> 16);
    (sum + (sum >> 16)) as u16
}

/// Writes the checksum of `start` to `end` inclusive. 0 means everything.
fn fill_sum(frame: &mut [u8], start: usize, at: usize, end: usize) {
    let end = if end == 0 { frame.len() } else { (end + 1).min(frame.len()) };
    if start < end && at + 2 <= frame.len() {
        let value = !fold(add(0, &frame[start..end]));
        // For UDP, zero would mean that there is no checksum.
        put(frame, at, if value == 0 { 0xffff } else { value });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    const RX: usize = 0x1000;
    const TX: usize = 0x2000;
    const DATA: usize = 0x4000;

    fn card() -> (Card, Vec<u8>) {
        let mut card = Card::new([2, 0x41, 0x56, 0x4d, 0, 2]);
        for (register, value) in [
            (RDBAL, RX as u32),
            (RDLEN, 128),
            (RDT, 7),
            (RCTL, ENABLE | RCTL_STRIP_CRC),
            (TDBAL, TX as u32),
            (TDLEN, 128),
            (TCTL, ENABLE),
            (IMS, RECEIVED | SENT),
        ] {
            card.write(register as u64, value);
        }
        let mut memory = vec![0u8; 0x20000];
        for i in 0..8 {
            let address = (DATA + i * 2048) as u64;
            memory[RX + i * 16..][..8].copy_from_slice(&address.to_le_bytes());
        }
        (card, memory)
    }

    fn describe(memory: &mut [u8], index: usize, address: u64, low: u32, high: u32) {
        let at = TX + index * 16;
        memory[at..at + 8].copy_from_slice(&address.to_le_bytes());
        memory[at + 8..at + 12].copy_from_slice(&low.to_le_bytes());
        memory[at + 12..at + 16].copy_from_slice(&high.to_le_bytes());
    }

    #[test]
    fn the_address_is_readable_in_both_ways() {
        let mut card = Card::new([2, 0x41, 0x56, 0x4d, 0, 2]);
        let mut sum = 0u16;
        for index in 0..64u32 {
            card.write(EERD as u64, index << 8 | 1);
            let direct = card.read(EERD as u64);
            assert_ne!(direct & 0x10, 0);
            sum = sum.wrapping_add((direct >> 16) as u16);

            let mut clock = |bit: u32| {
                card.write(EECD as u64, 2 | bit << 2);
                card.write(EECD as u64, 3 | bit << 2);
                let out = card.read(EECD as u64) >> 3 & 1;
                card.write(EECD as u64, 2 | bit << 2);
                out
            };
            for i in (0..9).rev() {
                clock((6 << 6 | index) >> i & 1);
            }
            let serial = (0..16).fold(0, |word, _| word << 1 | clock(0));
            card.write(EECD as u64, 0);
            assert_eq!(serial, direct >> 16, "word {index}");
        }
        assert_eq!(sum, 0xbaba);
        assert_eq!(card.read(RAL as u64), 0x4d56_4102);
        assert_eq!(card.read(RAH as u64), 0x8000_0200);
    }

    #[test]
    fn the_transceiver_reports_a_gigabit_link() {
        let mut card = Card::new([2; 6]);
        let mut read = |register: u32| {
            card.write(MDIC as u64, 2 << 26 | 1 << 21 | register << 16);
            card.read(MDIC as u64)
        };
        assert_eq!(read(1) & 0x1000_ffff, 0x1000_796d);
        assert_eq!(read(17) & 0xffff, 0xac00);
        card.write(MDIC as u64, 2 << 26 | 2 << 21);
        assert_ne!(card.read(MDIC as u64) & 1 << 30, 0);
        assert_eq!(card.read(STATUS as u64) & LINK_UP, LINK_UP);
    }

    #[test]
    fn a_link_change_is_reported_once() {
        let mut card = Card::new([2; 6]);
        card.write(CTRL as u64, CTRL_LINK_UP);
        card.write(IMS as u64, LINK_CHANGED);
        assert!(card.irq());
        assert_eq!(card.read(ICR as u64), LINK_CHANGED);
        for _ in 0..3 {
            card.write(IMC as u64, !0);
            card.write(CTRL as u64, CTRL_LINK_UP);
            card.write(IMS as u64, LINK_CHANGED);
            assert!(!card.irq());
        }
        card.write(MDIC as u64, 1 << 26 | 1 << 21 | 0x1340);
        assert!(card.irq());
    }

    #[test]
    fn frames_arrive_and_leave_with_interrupts() {
        let (mut card, mut memory) = card();
        assert!(card.receive(vec![7; 1514]));
        card.tick(&mut memory);
        assert!(card.irq());
        assert_eq!(&memory[RX + 8..RX + 10], &1514u16.to_le_bytes());
        assert_eq!(memory[RX + 12], 7);
        assert_eq!(&memory[DATA..DATA + 1514], &[7; 1514]);
        assert_eq!(card.read(ICR as u64), RECEIVED);
        assert!(!card.irq());

        memory[DATA..DATA + 100].fill(9);
        describe(&mut memory, 0, DATA as u64, 40 | 8 << 24, 0);
        describe(&mut memory, 1, DATA as u64 + 40, 60 | 9 << 24, 0);
        card.write(TDT as u64, 2);
        card.tick(&mut memory);
        assert_eq!(card.outgoing.pop_front(), Some(vec![9; 100]));
        assert_eq!((memory[TX + 12], memory[TX + 28]), (DONE, DONE));
        assert_eq!(card.read(ICR as u64) & SENT, SENT);
    }

    #[test]
    fn a_full_ring_keeps_frames() {
        let (mut card, mut memory) = card();
        for i in 0..10 {
            assert!(card.receive(vec![i; 60]));
        }
        card.tick(&mut memory);
        assert_eq!((card.get(RDH), card.incoming.len()), (7, 3));
        card.write(RDT as u64, 2);
        card.tick(&mut memory);
        assert_eq!((card.get(RDH), card.incoming.len()), (2, 0));
        for _ in 0..QUEUE {
            assert!(card.receive(vec![0; 60]));
        }
        assert!(!card.receive(vec![0; 60]));
    }

    #[test]
    fn large_sends_become_valid_frames() {
        let (mut card, mut memory) = card();
        let mut packet = vec![0u8; 54];
        packet[12] = 8;
        packet[14] = 0x45;
        packet[18..20].copy_from_slice(&[1, 2]);
        packet[23] = 6;
        packet[26..34].copy_from_slice(&[10, 31, 0, 2, 9, 9, 9, 9]);
        packet[38..42].copy_from_slice(&[0, 0, 0xff, 0xff]);
        packet[46] = 0x50;
        packet[47] = 0x19;
        let seed = fold(add(6, &packet[26..34]));
        put(&mut packet, 50, seed);
        packet.extend((0..3000u32).map(|i| i as u8));
        memory[DATA..DATA + packet.len()].copy_from_slice(&packet);
        let offsets = u64::from_le_bytes([14, 24, 33, 0, 34, 50, 0, 0]);
        describe(&mut memory, 0, offsets, 3000 | 0x27 << 24, 54 << 8 | 1460 << 16);
        let length = packet.len() as u32;
        describe(&mut memory, 1, DATA as u64, length | 1 << 20 | 0x2d << 24, 3 << 8);
        card.write(TDT as u64, 2);
        card.tick(&mut memory);
        let frames: Vec<_> = card.outgoing.drain(..).collect();
        assert_eq!(frames.iter().map(Vec::len).collect::<Vec<_>>(), [1514, 1514, 134]);
        let mut data = Vec::new();
        for (i, frame) in frames.iter().enumerate() {
            assert_eq!(fold(add(0, &frame[14..34])), 0xffff);
            let below = frame.len() as u32 - 34;
            assert_eq!(fold(add(add(6 + below, &frame[26..34]), &frame[34..])), 0xffff);
            assert_eq!(short(frame, 16) as usize, frame.len() - 14);
            assert_eq!(short(frame, 18), 0x102 + i as u16);
            let sequence = u32::from_be_bytes(frame[38..42].try_into().unwrap());
            assert_eq!(sequence, 0xffff + i as u32 * 1460);
            assert_eq!(frame[47], if i == 2 { 0x19 } else { 0x10 });
            data.extend_from_slice(&frame[54..]);
        }
        assert_eq!(data, packet[54..]);
    }

    #[test]
    fn broken_values_stay_harmless() {
        let (mut card, mut memory) = card();
        // Buffers and rings outside of the memory
        describe(&mut memory, 0, u64::MAX - 3, 100 | 9 << 24, 0);
        describe(&mut memory, 1, DATA as u64, 0xffff | 1 << 20 | 0x2d << 24, 3 << 8);
        describe(&mut memory, 2, DATA as u64, 5 | 0xd << 24, 0xff << 8);
        card.write(TDT as u64, 3);
        card.tick(&mut memory);
        assert!(card.outgoing.is_empty());
        memory[RX..RX + 8].fill(0xff);
        card.receive(vec![1; 60]);
        card.tick(&mut memory);
        for (register, value) in [(RDH, 0xffff), (TDH, 0xffff), (RDBAH, !0), (TDBAH, !0)] {
            card.write(register as u64, value);
            card.receive(vec![1; 60]);
            card.write(TDT as u64, 5);
            card.tick(&mut memory);
        }
        // Every context value, with and without segmentation
        let mut state = 1u32;
        let mut random = || {
            state = state.wrapping_mul(1_103_515_245).wrapping_add(12345);
            state >> 8
        };
        for _ in 0..20_000 {
            let mut card = Card::new([2; 6]);
            card.write(TDBAL as u64, TX as u32);
            card.write(TDLEN as u64, 128);
            card.write(TCTL as u64, ENABLE);
            let offsets = u64::from(random() & 0x3f3f3f) | u64::from(random() & 0x3f3f3f) << 32;
            describe(&mut memory, 0, offsets, 0x2000_0000 | random() << 24, random() << 8);
            let length = random() & 0xfff;
            describe(&mut memory, 1, DATA as u64, length | 1 << 20 | 0x2d << 24, 3 << 8);
            card.write(TDT as u64, 2);
            card.tick(&mut memory);
            assert!(card.outgoing.iter().all(|f| (60..=LARGEST_FRAME).contains(&f.len())));
        }
        for offset in (0..BYTES + 8).step_by(4) {
            card.write(offset, !0);
            card.read(offset);
        }
        card.io(0, Some(!0));
        card.io(4, Some(!0));
        assert_eq!(card.io(4, None), 0);
        card.tick(&mut memory);
    }
}
