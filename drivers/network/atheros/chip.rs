//! Start sequence and port control of the AR816x and AR817x generation.
//!
//! Register programming follows FreeBSD's if_alc.c.
//
// Copyright (c) 2009, Pyun YongHyeon <yongari@FreeBSD.org>
// All rights reserved.
//
// Redistribution and use in source and binary forms, with or without
// modification, are permitted provided that the following conditions
// are met:
// 1. Redistributions of source code must retain the above copyright
//    notice unmodified, this list of conditions, and the following
//    disclaimer.
// 2. Redistributions in binary form must reproduce the above copyright
//    notice, this list of conditions and the following disclaimer in the
//    documentation and/or other materials provided with the distribution.
//
// THIS SOFTWARE IS PROVIDED BY THE AUTHOR AND CONTRIBUTORS ``AS IS'' AND
// ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE
// IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE
// ARE DISCLAIMED.  IN NO EVENT SHALL THE AUTHOR OR CONTRIBUTORS BE LIABLE
// FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL
// DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS
// OR SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION)
// HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT
// LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY
// OUT OF THE USE OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF
// SUCH DAMAGE.
use super::bus::{Bus, Result};

pub const ERROR_SEVERITY: u32 = 0x10c;
pub const SERIAL_LOAD: u32 = 0x218;
pub const EEPROM_LOAD: u32 = 0x204;
pub const PLL: u32 = 0x1104;
pub const LINK_POWER: u32 = 0x12f8;
pub const MASTER: u32 = 0x1400;
pub const MODERATION: u32 = 0x1408;
pub const PORT: u32 = 0x140c;
pub const IDLE: u32 = 0x1410;
pub const MDIO: u32 = 0x1414;
pub const SERDES: u32 = 0x1424;
pub const LOW_POWER_IDLE: u32 = 0x1440;
pub const MDIO_EXTENDED: u32 = 0x1448;
pub const IDLE_DECISION: u32 = 0x1474;
pub const MAC_CONFIG: u32 = 0x1480;
pub const ADDRESS: u32 = 0x1488;
pub const MULTICAST: u32 = 0x1490;
pub const FRAME_SIZE: u32 = 0x149c;
pub const WAKE: u32 = 0x14a0;
pub const RX_FIFO: u32 = 0x1524;
pub const LOAD_RINGS: u32 = 0x1534;
pub const RX_HIGH: u32 = 0x1540;
pub const TX_HIGH: u32 = 0x1544;
pub const STATS_HIGH: u32 = 0x1548;
pub const STATS: u32 = 0x154c;
pub const RX_RING: u32 = 0x1550;
pub const RX_COUNT: u32 = 0x1560;
pub const RX_BUFFER: u32 = 0x1564;
pub const DONE_RING: u32 = 0x1568;
pub const DONE_COUNT: u32 = 0x1578;
pub const TX_RING_HIGH_PRIORITY: u32 = 0x157c;
pub const TX_RING: u32 = 0x1580;
pub const TX_COUNT: u32 = 0x1584;
pub const TX_DONE_BLOCK: u32 = 0x1588;
pub const TX_QUEUE: u32 = 0x1590;
pub const OFFLOAD_LIMIT: u32 = 0x1594;
pub const RX_QUEUE: u32 = 0x15a0;
pub const PAUSE_LIMITS: u32 = 0x15a8;
pub const DMA: u32 = 0x15c0;
pub const STATS_TIMER: u32 = 0x15c4;
pub const TX_DONE_LIMIT: u32 = 0x15c8;
pub const TX_DONE_TIMER: u32 = 0x15cc;
pub const RX_FREE: u32 = 0x15e0;
pub const TX_NEXT: u32 = 0x15f2;
pub const TX_DONE: u32 = 0x15f6;
pub const STATUS: u32 = 0x1600;
pub const MASK: u32 = 0x1604;
pub const RETRIGGER: u32 = 0x1608;
pub const CLOCKS: u32 = 0x1814;
pub const WEIGHTS: u32 = 0x1938;
pub const HIGH_PRIORITY_BURST: u32 = 0x193c;
pub const MISC: u32 = 0x19c0;
pub const MISC2: u32 = 0x19c8;
pub const MISC3: u32 = 0x19cc;

pub const MASTER_RESET: u32 = 1;
pub const WAKEN_25M: u32 = 1 << 5;
pub const CLOCK_SELECT_OFF: u32 = 1 << 12;
pub const OSCILLATOR_OPEN: u32 = 1 << 3;
pub const ISOLATION: u32 = 1 << 12;
pub const LINK_SLEEP: u32 = 1 << 12 | 1 << 3; // L0s and L1

pub const MAC_ON: u32 = 3;
pub const FULL_DUPLEX: u32 = 1 << 5;
pub const SPEED: u32 = 3 << 20;
pub const SPEED_100: u32 = 1 << 20;
pub const SPEED_1000: u32 = 2 << 20;
pub const RX_QUEUE_ON: u32 = 1 << 31;
pub const TX_QUEUE_ON: u32 = 1 << 5;
/// Receive and send parts of the chip that are still working
pub const BUSY_MACS: u32 = 3;
pub const BUSY_QUEUES: u32 = 3 << 2;

/// The largest frame the chip writes into one buffer
pub const FRAME: u32 = 1536;
/// Reading, writing or sending got stuck and needs a reset.
pub const FAULTS: u32 = 1 << 9 | 1 << 10 | 1 << 14;
/// A frame, no free entry, buffer full
pub const RECEIVED: u32 = 1 << 16 | 1 << 4 | 1 << 3;
pub const EVENTS: u32 = FAULTS | RECEIVED;

pub struct Bases {
    pub rx: u64,
    pub done: u64,
    pub tx: u64,
    pub count: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Link {
    pub gigabit: bool,
    pub full: bool,
}

pub fn read_address<B: Bus>(bus: &B) -> Result<[u8; 6]> {
    let (low, high) = (bus.read32(ADDRESS).to_be_bytes(), bus.read32(ADDRESS + 4).to_be_bytes());
    let mac = [high[2], high[3], low[0], low[1], low[2], low[3]];
    if mac[0] & 1 != 0 || mac == [0; 6] {
        return Err("no usable hardware address");
    }
    Ok(mac)
}

#[derive(Clone, Copy)]
pub struct Chip {
    pub revision: u8,
    /// Up to 100 Mbit/s
    pub fast_only: bool,
    /// Early boards that miss a partner on short cables
    pub patch: bool,
    /// PCI Express read request size: 128 bytes shifted by this
    pub read_burst: u32,
}

impl Chip {
    fn generation(&self) -> u8 {
        self.revision >> 3
    }
    fn early(&self) -> bool {
        self.generation() <= 1
    }
    /// These lose their clock when it is switched automatically.
    fn fixed_clock(&self) -> bool {
        self.early() && self.revision & 1 != 0
    }

    // ── Port ──

    fn mdio<B: Bus>(&self, bus: &mut B, command: u32) -> u16 {
        bus.write32(MDIO, command | 1 << 23 | 1 << 22);
        if !bus.until(100, 5, |b| b.read32(MDIO) & 1 << 27 == 0) {
            return 0;
        }
        bus.read32(MDIO) as u16
    }
    pub fn port_read<B: Bus>(&self, bus: &mut B, reg: u32) -> u16 {
        self.mdio(bus, reg << 16 | 1 << 21)
    }
    pub fn port_write<B: Bus>(&self, bus: &mut B, reg: u32, value: u16) {
        self.mdio(bus, reg << 16 | u32::from(value));
    }
    fn debug_read<B: Bus>(&self, bus: &mut B, reg: u16) -> u16 {
        self.port_write(bus, 0x1d, reg);
        self.port_read(bus, 0x1e)
    }
    fn debug_write<B: Bus>(&self, bus: &mut B, reg: u16, value: u16) {
        self.port_write(bus, 0x1d, reg);
        self.port_write(bus, 0x1e, value);
    }
    fn extended_read<B: Bus>(&self, bus: &mut B, device: u32, reg: u32) -> u16 {
        bus.write32(MDIO_EXTENDED, device << 16 | reg);
        self.mdio(bus, 1 << 30 | 1 << 21)
    }
    fn extended_write<B: Bus>(&self, bus: &mut B, device: u32, reg: u32, value: u16) {
        bus.write32(MDIO_EXTENDED, device << 16 | reg);
        self.mdio(bus, 1 << 30 | u32::from(value));
    }

    fn reset_port<B: Bus>(&self, bus: &mut B) {
        // Out of reset and power down, without the port's own sleep.
        let clear = 1 | 1 << 2 | 1 << 5 | 1 << 7 | 1 << 10 | 1 << 11 | 1 << 13 | 1 << 14 | 1 << 17;
        bus.change32(PORT, clear, 1 << 12);
        bus.wait_us(10);
        bus.change32(PORT, 0, 1);
        bus.wait_us(800);

        self.debug_write(bus, 0x29, 0x129d);
        self.debug_write(bus, 0x0b, 0xbc40 & !0x9000);
        self.debug_write(bus, 0x3b, 0x7078);
        // No Energy Efficient Ethernet
        bus.change32(LOW_POWER_IDLE, 1, 0);
        self.extended_write(bus, 7, 0x3c, 0);
        self.debug_write(bus, 0x12, 0x4c04);
        self.debug_write(bus, 0x05, 0x2c46);
        self.debug_write(bus, 0x36, 0xe12c);
        self.debug_write(bus, 0x00, 0x02ef);
        let green = self.debug_read(bus, 0x3d);
        self.debug_write(bus, 0x3d, green & !0x0080);
        self.extended_write(bus, 7, 0x8027, 0x8a05);
        self.extended_write(bus, 7, 0x8023, 0);
        if self.patch {
            let v = self.extended_read(bus, 3, 0x8003);
            self.extended_write(bus, 3, 0x8003, v | 0x8000);
            let v = self.debug_read(bus, 0x3d);
            self.debug_write(bus, 0x3d, v | 0x8000);
            let v = self.extended_read(bus, 3, 0x8005);
            self.extended_write(bus, 3, 0x8005, v | 0x4000);
        }
    }

    /// Offer every speed the port has and look for a partner.
    fn negotiate<B: Bus>(&self, bus: &mut B) {
        self.port_write(bus, 4, 0x01e1);
        self.port_write(bus, 9, if self.fast_only { 0 } else { 0x0200 });
        self.port_write(bus, 0, 0x9200);
    }

    pub fn link<B: Bus>(&self, bus: &mut B) -> Option<Link> {
        // The first answer still reports an interruption in the past.
        self.port_read(bus, 1);
        let status = self.port_read(bus, 1);
        let agreed = self.port_read(bus, 0x11);
        if status == u16::MAX || status & 1 << 2 == 0 || agreed & 1 << 11 == 0 {
            return None;
        }
        Some(Link { gigabit: agreed >> 14 == 2, full: agreed & 1 << 13 != 0 })
    }

    /// The chip does not follow the port by itself.
    pub fn follow<B: Bus>(&self, bus: &mut B, link: Option<Link>) -> Result<()> {
        self.stop_traffic(bus)?;
        if let Some(link) = link {
            bus.change32(RX_QUEUE, 0, RX_QUEUE_ON);
            bus.change32(TX_QUEUE, 0, TX_QUEUE_ON);
            let speed = if link.gigabit { SPEED_1000 } else { SPEED_100 };
            let duplex = if link.full { FULL_DUPLEX } else { 0 };
            bus.change32(MAC_CONFIG, SPEED | FULL_DUPLEX, speed | duplex);
            bus.change32(MAC_CONFIG, 0, MAC_ON);
        }
        Ok(())
    }

    // ── Chip ──

    fn stop_traffic<B: Bus>(&self, bus: &mut B) -> Result<()> {
        bus.change32(RX_QUEUE, RX_QUEUE_ON, 0);
        bus.change32(TX_QUEUE, TX_QUEUE_ON, 0);
        bus.wait_us(40);
        let queues = bus.until(100, 10, |b| b.read32(IDLE) & BUSY_QUEUES == 0);
        bus.change32(MAC_CONFIG, MAC_ON, 0);
        let macs = bus.until(100, 10, |b| b.read32(IDLE) & BUSY_MACS == 0);
        if queues && macs {
            Ok(())
        } else {
            Err("the chip does not stop")
        }
    }

    fn reset<B: Bus>(&self, bus: &mut B) -> Result<()> {
        // The chip clears this when the reset has arrived everywhere.
        bus.write32(RX_FREE, 1);
        bus.change32(MASTER, 0, 1 << 6 | MASTER_RESET);
        let done = bus.until(1000, 10, |b| b.read32(RX_FREE) == 0)
            && bus.until(1000, 10, |b| b.read32(MASTER) & MASTER_RESET == 0)
            && bus.until(1000, 10, |b| b.read32(IDLE) & (BUSY_MACS | BUSY_QUEUES) == 0);
        if !done {
            return Err("the chip does not leave its reset");
        }
        if self.fixed_clock() {
            bus.change32(MASTER, 0, CLOCK_SELECT_OFF);
        }
        // Back to the external clock, then calibrate the internal one.
        bus.change32(MISC3, 2, 1);
        if self.early() {
            bus.change32(MISC, ISOLATION, OSCILLATOR_OPEN);
        } else {
            bus.change32(MISC, OSCILLATOR_OPEN, 7 << 21);
            bus.change32(MISC, 0, OSCILLATOR_OPEN);
            bus.change32(MISC2, 1, 0);
            bus.change32(MISC2, 0, 1);
        }
        bus.wait_us(20);
        bus.change32(MISC, OSCILLATOR_OPEN | if self.early() { ISOLATION } else { 0 }, 0);
        bus.wait_us(20);
        bus.change32(SERDES, 0, 3 << 17);
        Ok(())
    }

    fn prepare_pci<B: Bus>(&self, bus: &mut B) {
        bus.change32(ERROR_SEVERITY, 1 << 4 | 1 << 13, 0);
        bus.change32(PLL, 1 << 11, 0);
        let clock = if self.fixed_clock() { CLOCK_SELECT_OFF } else { 0 };
        bus.change32(MASTER, CLOCK_SELECT_OFF, WAKEN_25M | clock);
        // The link stays awake: its sleep states cost frames on many boards.
        let serdes = if self.fixed_clock() { 1 << 4 | 1 << 5 } else { 0 };
        bus.change32(
            LINK_POWER,
            LINK_SLEEP | 0x0ff0_0000 | 0xf << 16 | 1 << 11 | 7 << 4 | 1 << 7 | 7 << 29,
            12 << 24 | 15 << 20 | 4 << 16 | 1 << 6 | 1 << 13 | 1 << 15 | serdes,
        );
    }

    /// The address from the board's memory. Firmware may have changed it.
    fn address<B: Bus>(&self, bus: &mut B) -> Result<[u8; 6]> {
        const START: u32 = 1 << 11;
        let load = |bus: &mut B, reg: u32, start: u32, busy: u32| {
            bus.until(100, 1000, |b| b.read32(reg) & (start | busy) == 0) && {
                bus.change32(reg, 0, start);
                bus.until(100, 1000, |b| b.read32(reg) & start == 0)
            }
        };
        if !load(bus, SERIAL_LOAD, START, 1 << 12) && bus.read32(EEPROM_LOAD) & 3 << 9 != 0 {
            load(bus, EEPROM_LOAD, 1, 1 << 5);
        }
        read_address(bus)
    }

    /// From an unknown state to one that waits for a partner on the cable
    pub fn start<B: Bus>(&self, bus: &mut B, rings: &Bases) -> Result<[u8; 6]> {
        bus.write32(MASK, 0);
        self.prepare_pci(bus);
        self.reset_port(bus);
        // Whatever still runs ends with the reset at the latest.
        let _ = self.stop_traffic(bus);
        self.reset(bus)?;
        let mac = self.address(bus)?;
        self.set_up(bus, mac, rings)?;
        self.negotiate(bus);
        Ok(mac)
    }

    /// Reset everything but the port and hand the rings over.
    pub fn set_up<B: Bus>(&self, bus: &mut B, mac: [u8; 6], rings: &Bases) -> Result<()> {
        self.stop(bus)?;
        bus.write32(RX_FREE, rings.count - 1);
        bus.write32(CLOCKS, 0x3f);
        if !self.early() {
            bus.write32(IDLE_DECISION, 0x400);
        }
        bus.write32(ADDRESS, u32::from_be_bytes([mac[2], mac[3], mac[4], mac[5]]));
        bus.write32(ADDRESS + 4, u32::from_be_bytes([0, 0, mac[0], mac[1]]));
        bus.read32(WAKE);
        bus.write32(WAKE, 0);

        // Both receive rings share the upper half of the address.
        bus.write32(TX_HIGH, (rings.tx >> 32) as u32);
        bus.write32(TX_RING, rings.tx as u32);
        bus.write32(TX_RING_HIGH_PRIORITY, 0);
        bus.write32(TX_COUNT, rings.count);
        bus.write32(RX_HIGH, (rings.rx >> 32) as u32);
        bus.write32(RX_RING, rings.rx as u32);
        bus.write32(RX_COUNT, rings.count);
        bus.write32(RX_BUFFER, FRAME);
        bus.write32(DONE_RING, rings.done as u32);
        bus.write32(DONE_COUNT, rings.count);
        bus.write32(TX_DONE_BLOCK, 0);
        bus.write32(STATS_HIGH, 0);
        bus.write32(STATS, 0);
        bus.write32(LOAD_RINGS, 1);

        // One interrupt for all frames within 100 µs
        bus.write32(MODERATION, 50 << 16);
        bus.change32(MASTER, 3 << 10, 1 << 7 | 1 << 11);
        bus.write32(RETRIGGER, 0);
        bus.write32(TX_DONE_LIMIT, rings.count / 3);
        bus.write32(TX_DONE_TIMER, 500);
        bus.write32(STATS_TIMER, 0);
        bus.write32(FRAME_SIZE, FRAME);
        bus.write32(OFFLOAD_LIMIT, FRAME >> 3 | 1 << 11);

        let burst = self.read_burst.min(3);
        bus.write32(TX_QUEUE, 128 << burst << 16 | 5 | 1 << 4 | 1 << 7 | 1 << 6);
        bus.write32(HIGH_PRIORITY_BURST, 0x8000_0555);
        bus.write32(WEIGHTS, 0x6404_0404);
        let fifo = (bus.read32(RX_FIFO) & 0xfff) * 8;
        let reserve = if fifo > 8 * 1024 { 3212 } else { FRAME };
        bus.write32(PAUSE_LIMITS, (fifo.saturating_sub(reserve) / 8) | (3212 / 8) << 16);
        let limit = if self.fast_only { 0 } else { 3 };
        bus.write32(RX_QUEUE, 8 << 20 | 0x100 << 8 | limit);
        // Writes of 128 bytes: longer ones end in errors on these chips.
        let channels = if self.early() { 1 << 26 } else { 3 << 26 };
        bus.write32(DMA, 1 << 2 | 1 << 10 | 1 << 24 | burst << 4 | 15 << 11 | 4 << 16 | channels);

        let speed = if self.fast_only { SPEED_100 } else { SPEED_1000 };
        // Checksum and padding by the chip, broadcast, speed set by us
        let config = 1 << 6 | 1 << 7 | FULL_DUPLEX | 7 << 10 | 1 << 29 | 1 << 30 | 1 << 26 | speed;
        bus.write32(MULTICAST, u32::MAX);
        bus.write32(MULTICAST + 4, u32::MAX);
        bus.write32(MAC_CONFIG, config);

        bus.write32(STATUS, u32::MAX);
        bus.write32(STATUS, 0);
        bus.write32(MASK, EVENTS);
        Ok(())
    }

    /// After this the chip no longer writes into the rings.
    pub fn stop<B: Bus>(&self, bus: &mut B) -> Result<()> {
        bus.write32(MASK, 0);
        bus.write32(STATUS, u32::MAX);
        let _ = self.stop_traffic(bus);
        self.reset(bus)
    }

    /// Acknowledge what happened. `Some(true)` if the chip needs a new start.
    pub fn events<B: Bus>(bus: &mut B) -> Option<bool> {
        let status = bus.read32(STATUS);
        if status == u32::MAX || status & EVENTS == 0 {
            return None;
        }
        // The top bit would keep interrupts off.
        bus.write32(STATUS, status & !(1 << 31));
        Some(status & FAULTS != 0)
    }
}
