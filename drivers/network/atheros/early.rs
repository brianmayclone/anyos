//! Start sequence and port control of the generation before: AR8131, AR8132,
//! AR8151 and AR8152. Rings and most registers are the same as later.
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
use super::{
    bus::{Bus, Result},
    chip::*,
};

const FORCE_DETECT: u32 = 0x1000;
const LINK_TUNING: u32 = 0x1004;
const MEMORY_THERE: u32 = 0x1108;
const MEMORY_CLOCK: u32 = 0x12f0;
const LINK_STATE: u32 = 0x12fc;
const GAPS: u32 = 0x1484;
const HALF_DUPLEX: u32 = 0x1498;
const SPREAD: u32 = 0x14e0;
const FETCH: u32 = 0x15a4;
const SPREAD_CPU: u32 = 0x15b8;
/// 32 bits: the queue for ordinary frames is in the upper half.
const TX_NEXT_BOTH: u32 = 0x15f0;
const TX_DONE_BOTH: u32 = 0x15f4;
const SPLIT: u32 = 0x160c;

/// All four queues
const RX_QUEUES_ON: u32 = RX_QUEUE_ON | 7 << 4;

const AR8132: u16 = 0x1062;
const AR8131: u16 = 0x1063;
const AR8151: u16 = 0x1073;
const AR8151_2: u16 = 0x1083;
const AR8152: u16 = 0x2060;
const AR8152_2: u16 = 0x2062;
pub const IDS: [u16; 6] = [AR8132, AR8131, AR8151, AR8151_2, AR8152, AR8152_2];

#[derive(Clone, Copy)]
pub struct Early {
    pub device: u16,
    pub revision: u8,
    /// PCI Express read request and payload: 128 bytes shifted by these
    pub read_burst: u32,
    pub write_burst: u32,
}

impl Early {
    /// Up to 100 Mbit/s. The port of the AR8132 claims more.
    pub fn fast_only(&self) -> bool {
        matches!(self.device, AR8132 | AR8152 | AR8152_2)
    }
    fn first(&self) -> bool {
        matches!(self.device, AR8131 | AR8132)
    }

    // ── Port ──

    fn mdio<B: Bus>(&self, bus: &mut B, command: u32) -> u16 {
        bus.write32(MDIO, command | 1 << 23 | 1 << 22);
        if !bus.until(100, 5, |b| b.read32(MDIO) & (1 << 27 | 1 << 23) == 0) {
            return 0;
        }
        bus.read32(MDIO) as u16
    }
    fn port_read<B: Bus>(&self, bus: &mut B, reg: u32) -> u16 {
        self.mdio(bus, reg << 16 | 1 << 21)
    }
    fn port_write<B: Bus>(&self, bus: &mut B, reg: u32, value: u16) {
        self.mdio(bus, reg << 16 | u32::from(value));
    }
    fn debug<B: Bus>(&self, bus: &mut B, reg: u16, value: u16) {
        self.port_write(bus, 0x1d, reg);
        self.port_write(bus, 0x1e, value);
    }
    fn debug_change<B: Bus>(&self, bus: &mut B, reg: u16, clear: u16, set: u16) {
        self.port_write(bus, 0x1d, reg);
        let value = self.port_read(bus, 0x1e);
        self.debug(bus, reg, value & !clear | set);
    }

    fn reset_port<B: Bus>(&self, bus: &mut B) {
        bus.write16(PORT, 1 << 12);
        bus.read16(PORT);
        bus.wait_us(10_000);
        bus.write16(PORT, 1 << 12 | 1);
        bus.read16(PORT);
        bus.wait_us(10_000);
        if self.device == AR8152 {
            self.debug_change(bus, 0x0a, 0x2000, 0);
        }
        if !self.first() {
            self.debug_change(bus, 0x3b, 0x0008, 0);
            bus.wait_us(20_000);
        }
        match self.device {
            AR8151 => self.debug(bus, 0x29, 0x929d),
            AR8152 => {}
            _ => self.debug(bus, 0x29, 0xb6dd),
        }
        for (reg, value) in [(0x12, 0x4c04), (0x05, 0x2c42), (0x36, 0xe12c), (0x04, 0x88bb), (0x00, 0x02ef)] {
            self.debug(bus, reg, value);
        }
        bus.wait_us(1000);
        // The port does not go to sleep.
        self.debug_change(bus, 0x29, 0x8000, 0);
        self.debug_change(bus, 0x0b, 0x8000, 0);
    }

    fn negotiate<B: Bus>(&self, bus: &mut B) {
        self.port_write(bus, 4, 0x01e1);
        self.port_write(bus, 9, if self.fast_only() { 0 } else { 0x0200 });
        self.port_write(bus, 0, 0x9200);
    }

    pub fn link<B: Bus>(&self, bus: &mut B) -> Option<Link> {
        // The first answer still reports an interruption in the past.
        self.port_read(bus, 1);
        let status = self.port_read(bus, 1);
        let agreed = self.port_read(bus, 0x11);
        let gigabit = agreed >> 14 == 2;
        if status == u16::MAX || status & 1 << 2 == 0 || agreed & 1 << 11 == 0 || gigabit && self.fast_only() {
            return None;
        }
        Some(Link { gigabit, full: agreed & 1 << 13 != 0 })
    }

    pub fn follow<B: Bus>(&self, bus: &mut B, link: Option<Link>) -> Result<()> {
        self.stop_traffic(bus)?;
        if let Some(link) = link {
            bus.change32(RX_QUEUE, RX_QUEUES_ON, RX_QUEUE_ON);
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
        bus.change32(RX_QUEUE, RX_QUEUES_ON, 0);
        bus.change32(TX_QUEUE, TX_QUEUE_ON, 0);
        bus.wait_us(40);
        let queues = bus.until(100, 10, |b| b.read32(IDLE) & BUSY_QUEUES == 0);
        bus.change32(MAC_CONFIG, MAC_ON, 0);
        let macs = bus.until(100, 10, |b| b.read32(IDLE) & BUSY_MACS == 0);
        if queues && macs { Ok(()) } else { Err("the chip does not stop") }
    }

    fn reset<B: Bus>(&self, bus: &mut B) -> Result<()> {
        bus.change32(MASTER, 0, 1 << 6 | MASTER_RESET);
        let done = bus.until(1000, 10, |b| b.read32(MASTER) & MASTER_RESET == 0)
            && bus.until(1000, 10, |b| b.read32(IDLE) & (BUSY_MACS | BUSY_QUEUES) == 0);
        if !done {
            return Err("the chip does not leave its reset");
        }
        if matches!(self.device, AR8152 | AR8151_2) {
            bus.change32(SERDES, 0, 3 << 17);
        }
        Ok(())
    }

    fn prepare_pci<B: Bus>(&self, bus: &mut B) {
        bus.change32(ERROR_SEVERITY, 1 << 4 | 1 << 13, 0);
        bus.change32(LINK_STATE, 1 << 12, 0);
        bus.change32(FORCE_DETECT, 0, 1 << 2);
        if self.device == AR8152 && self.revision == 0xc0 {
            bus.change32(LINK_TUNING, 0, 0xf << 16);
        }
        // The link stays awake.
        bus.change32(LINK_POWER, LINK_SLEEP | 0xf << 16 | 1 << 13 | 1 << 30 | 1 << 6, 1 << 7 | 1 << 5 | 1 << 4);
    }

    /// Have the chip read the memory of the board again, if there is one.
    fn load_address<B: Bus>(&self, bus: &mut B) {
        if bus.read32(MASTER) & 1 << 31 == 0 || bus.read32(MEMORY_THERE) & 1 << 29 == 0 {
            return;
        }
        let clocked = self.first() && bus.read32(MEMORY_CLOCK) & 1 << 1 == 0;
        if clocked {
            bus.change32(MEMORY_CLOCK, 0, 1 << 1);
            bus.wait_us(1000);
        } else if !self.first() {
            self.debug_change(bus, 0x00, 0x0080, 0);
            self.debug_change(bus, 0x3b, 0, 0x0008);
            bus.wait_us(20);
        }
        bus.change32(LINK_STATE, 1 << 12, 0);
        bus.write32(WAKE, 0);
        bus.change32(SERIAL_LOAD, 0, 1 << 11);
        bus.until(100, 1000, |b| b.read32(SERIAL_LOAD) & 1 << 11 == 0);
        if self.first() {
            bus.change32(MEMORY_CLOCK, 1 << 1, 0);
            bus.wait_us(1000);
        } else {
            self.debug_change(bus, 0x00, 0, 0x0080);
            self.debug_change(bus, 0x3b, 0x0008, 0);
            bus.wait_us(20);
        }
    }

    /// From an unknown state to one that waits for a partner on the cable
    pub fn start<B: Bus>(&self, bus: &mut B, rings: &Bases) -> Result<[u8; 6]> {
        bus.write32(MASK, 0);
        self.prepare_pci(bus);
        self.reset_port(bus);
        // Whatever still runs ends with the reset at the latest.
        let _ = self.stop_traffic(bus);
        self.reset(bus)?;
        self.load_address(bus);
        let mac = read_address(bus)?;
        self.set_up(bus, mac, rings)?;
        self.negotiate(bus);
        Ok(mac)
    }

    /// Reset everything but the port and hand the rings over.
    pub fn set_up<B: Bus>(&self, bus: &mut B, mac: [u8; 6], rings: &Bases) -> Result<()> {
        self.stop(bus)?;
        bus.write32(RX_FREE, rings.count - 1);
        bus.write32(CLOCKS, 0);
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
        // The three other queues are not used.
        for other in [4, 8, 12] {
            bus.write32(RX_RING + other, 0);
            bus.write32(DONE_RING + other, 0);
        }
        bus.write32(TX_DONE_BLOCK, 0);
        bus.write32(STATS_HIGH, 0);
        bus.write32(STATS, 0);
        if self.device == AR8152 {
            // Its memory is divided wrongly after a reset.
            for (at, value) in [
                (RX_FIFO, 0x2a0), (0x152c, 0x100), (0x1520, 0x029f_0000), (0x1500, 0x02bf_02a0),
                (0x1528, 0x03bf_02c0), (0x1518, 0x03df_03c0), (0x1598, 0), (0x15ac, 0),
            ] {
                bus.write32(at, value);
            }
        }
        bus.write32(LOAD_RINGS, 1);

        // One interrupt for all frames within 100 µs
        bus.write32(MODERATION, 50 << 16);
        bus.change32(MASTER, 3 << 10, 1 << 7 | 1 << 11);
        bus.write32(RETRIGGER, 0);
        bus.write32(TX_DONE_TIMER, 0);
        bus.write32(STATS_TIMER, 0);
        bus.write32(FRAME_SIZE, FRAME);
        bus.write32(SPLIT, 0);
        bus.write32(GAPS, 0x6040_5060);
        bus.write32(HALF_DUPLEX, 0x07a1_f037);
        bus.write32(OFFLOAD_LIMIT, FRAME >> 3);

        let burst = self.read_burst.min(3);
        let half = u32::from(matches!(self.device, AR8152 | AR8152_2));
        bus.write32(TX_QUEUE, (128 << burst >> half) << 16 | 5 | 1 << 4 | 1 << 7 | 1 << 6);
        bus.write32(FETCH, 8 << 6 | 16);
        if self.first() {
            let fifo = bus.read32(RX_FIFO) & 0xfff;
            bus.write32(PAUSE_LIMITS, fifo * 3 / 10 | (fifo * 8 / 10) << 16);
        }
        bus.write32(SPREAD, 0);
        bus.write32(SPREAD_CPU, 0);
        let limit = if self.fast_only() || self.device == AR8151_2 { 0 } else { 3 };
        bus.write32(RX_QUEUE, 8 << 20 | limit);
        let write = self.write_burst.min(3);
        bus.write32(DMA, 1 << 2 | 1 << 10 | 1 << 24 | burst << 4 | write << 7 | 15 << 11 | 4 << 16);

        let speed = if self.fast_only() { SPEED_100 } else { SPEED_1000 };
        // Speed set by us, common checksum for the filter: the first ones lack both.
        let own = if matches!(self.device, AR8151 | AR8151_2 | AR8152_2) { 1 << 29 | 1 << 30 } else { 0 };
        bus.write32(MULTICAST, u32::MAX);
        bus.write32(MULTICAST + 4, u32::MAX);
        bus.write32(MAC_CONFIG, 1 << 6 | 1 << 7 | FULL_DUPLEX | 7 << 10 | 1 << 26 | own | speed);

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

    pub fn send<B: Bus>(&self, bus: &mut B, next: u16) {
        bus.write32(TX_NEXT_BOTH, u32::from(next) << 16);
    }
    pub fn sent<B: Bus>(&self, bus: &B) -> u16 {
        (bus.read32(TX_DONE_BOTH) >> 16) as u16
    }

    /// Like `Chip::events`. These report again only after the second write.
    pub fn events<B: Bus>(bus: &mut B) -> Option<bool> {
        let status = bus.read32(STATUS);
        if status == u32::MAX || status & EVENTS == 0 {
            return None;
        }
        bus.write32(STATUS, status | 1 << 31);
        bus.write32(STATUS, 0);
        Some(status & FAULTS != 0)
    }
}
