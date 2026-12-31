//! Registers and order of steps of the Intel I210, I211, I220, I221, I225 and
//! I226, and of the 82576 they come from. Order after FreeBSD's igc driver.
//!
//! Knows nothing about memory or PCI, so tests can put a model in its place.
use super::super::bus::{Bus, Result};

const CTRL: u32 = 0x0000;
pub const STATUS: u32 = 0x0008;
const EECD: u32 = 0x0010;
const PORT: u32 = 0x0020;
const RCTL: u32 = 0x0100;
const TCTL: u32 = 0x0400;
const EITR: u32 = 0x1680;
const RXPBS: u32 = 0x2404;
const TXPBS: u32 = 0x3404;
const RX: u32 = 0x2800;
const TX: u32 = 0x3800;
const MULTICAST: u32 = 0x5200;
const ADDRESS: u32 = 0x5400;
/// Bits 16 and up tell what the firmware is using.
const SHARED: u32 = 0x5b5c;
const EERD: u32 = 0x12014;

// Registers of one queue, from RX or TX on.
const BASE: u32 = 0x00;
const LENGTH: u32 = 0x08;
const SPLIT: u32 = 0x0c;
const HEAD: u32 = 0x10;
const TAIL: u32 = 0x18;
const QUEUE: u32 = 0x28;
pub const RX_TAIL: u32 = RX + TAIL;
pub const TX_TAIL: u32 = TX + TAIL;

/// Where a chip has its interrupt registers. Elsewhere, writing does nothing and
/// reading gives 0, so frames would only be found by looking for them.
#[derive(Clone, Copy)]
pub struct Interrupts {
    /// What happened. Reading acknowledges it.
    cause: u32,
    allow: u32,
    forbid: u32,
}
/// `old` is the 82576.
pub const fn interrupts(old: bool) -> Interrupts {
    if old {
        Interrupts { cause: 0xc0, allow: 0xd0, forbid: 0xd8 }
    } else {
        Interrupts { cause: 0x1500, allow: 0x1508, forbid: 0x150c }
    }
}

const NO_MASTER: u32 = 1 << 2;
const LINK_UP: u32 = 1 << 6;
const FORCED: u32 = 1 << 11 | 1 << 12;
const RESET: u32 = 1 << 26;
const MASTER: u32 = 1 << 19;
const SETTINGS_READ: u32 = 1 << 9;
const QUEUE_ON: u32 = 1 << 25;
/// One buffer of 2048 bytes for each frame, descriptors in the newer format.
const ONE_BUFFER: u32 = 0x0200_0000 | 2;
const RECEIVED: u32 = 1 << 7;
/// Received, few buffers left, overrun, link change.
const EVENTS: u32 = RECEIVED | 1 << 4 | 1 << 6 | 1 << 2;
/// At most 20,000 interrupts each second, as on Linux.
const PACE: u32 = 1 << 31 | 196;

fn usable(mac: [u8; 6]) -> bool {
    mac != [0; 6] && mac[0] & 1 == 0
}

/// End all memory accesses. What the firmware or a previous system set up is
/// gone afterwards.
pub fn stop<B: Bus>(bus: &mut B, at: Interrupts) {
    bus.change32(CTRL, 0, NO_MASTER);
    bus.until(800, 100, |b| b.read32(STATUS) & MASTER == 0);
    bus.write32(at.forbid, u32::MAX);
    bus.write32(RCTL, 0);
    bus.write32(TCTL, 1 << 3);
    bus.read32(STATUS);
    bus.wait_us(10_000);
    bus.change32(CTRL, 0, RESET);
    // Until then the chip may not be touched, and it reads its settings anew.
    // Without a memory for them it never reports the end.
    bus.wait_us(20_000);
    bus.until(10, 1000, |b| b.read32(EECD) & SETTINGS_READ != 0);
    bus.write32(at.forbid, u32::MAX);
    bus.read32(at.cause);
}

fn address<B: Bus>(bus: &mut B) -> Option<[u8; 6]> {
    let (low, high) = (bus.read32(ADDRESS).to_le_bytes(), bus.read32(ADDRESS + 4).to_le_bytes());
    let mac = [low[0], low[1], low[2], low[3], high[0], high[1]];
    if usable(mac) {
        return Some(mac);
    }
    let mut mac = [0; 6];
    for word in 0..3 {
        bus.write32(EERD, word << 2 | 1);
        if !bus.until(200, 5, |b| b.read32(EERD) & 2 != 0) {
            return None;
        }
        let data = (bus.read32(EERD) >> 16) as u16;
        mac[word as usize * 2..][..2].copy_from_slice(&data.to_le_bytes());
    }
    usable(mac).then_some(mac)
}

/// Register 0 of the port. The value stays the same without `value`.
fn port<B: Bus>(bus: &mut B, number: u32, value: Option<u16>) -> Option<u16> {
    let command = value.map_or(1 << 27, |v| 1 << 26 | u32::from(v));
    bus.write32(PORT, number << 21 | command);
    let ready = bus.until(200, 50, |b| b.read32(PORT) & 1 << 28 != 0);
    let answer = bus.read32(PORT);
    (ready && answer & 1 << 30 == 0).then_some(answer as u16)
}

/// Wake the port and let it look for a partner, unless the link is up. Without
/// an answer the adapter goes on, as the port may do that by itself.
fn connect<B: Bus>(bus: &mut B, number: u32) {
    if bus.read32(STATUS) & 2 != 0 || !bus.until(100, 1000, |b| b.read32(SHARED) & 1 << 17 == 0) {
        return;
    }
    if let Some(control) = port(bus, number, None) {
        // Neither asleep nor cut off; negotiate, and start with that now.
        port(bus, number, Some(control & !0x0c00 | 0x1200));
    }
}

fn queue<B: Bus>(bus: &mut B, at: u32, base: u64, bytes: u32) -> Result<()> {
    bus.write32(at + QUEUE, 0);
    bus.write32(at + BASE, base as u32);
    bus.write32(at + BASE + 4, (base >> 32) as u32);
    bus.write32(at + LENGTH, bytes);
    bus.write32(at + HEAD, 0);
    bus.write32(at + TAIL, 0);
    if at == RX {
        bus.write32(at + SPLIT, ONE_BUFFER);
    }
    // Fetch 8 descriptors ahead. The end of each frame is written at once.
    bus.write32(at + QUEUE, QUEUE_ON | 1 << 16 | 8 << 8 | 8);
    if bus.until(100, 100, |b| b.read32(at + QUEUE) & QUEUE_ON != 0) {
        Ok(())
    } else {
        Err("a queue does not start")
    }
}

/// `number` is the one of the port. `old` is the 82576, whose buffers are divided
/// differently.
pub fn start<B: Bus>(bus: &mut B, old: bool, number: u32, rx: u64, tx: u64, entries: u32) -> Result<[u8; 6]> {
    if bus.read32(STATUS) == u32::MAX {
        return Err("the chip does not answer");
    }
    if !old {
        // Only power off resets the division of the buffers. With the one of
        // another system no frame gets through.
        bus.write32(RXPBS, 0x0000_00a2);
        bus.write32(TXPBS, 0x0400_0014);
    }
    stop(bus, interrupts(old));
    let mac = address(bus).ok_or("no network address")?;
    bus.write32(ADDRESS, u32::from_le_bytes([mac[0], mac[1], mac[2], mac[3]]));
    bus.write32(ADDRESS + 4, 1 << 31 | u32::from(mac[5]) << 8 | u32::from(mac[4]));
    for i in 0..128 {
        bus.write32(MULTICAST + i * 4, 0);
    }
    bus.change32(CTRL, NO_MASTER | FORCED, LINK_UP);
    queue(bus, TX, tx, entries * 16)?;
    queue(bus, RX, rx, entries * 16)?;
    // Pad short frames, send again after a late collision, 15 attempts.
    bus.change32(TCTL, 0xff << 4, 1 << 24 | 15 << 4 | 1 << 3 | 1 << 1);
    // Broadcast and all multicast frames, without the checksum at the end.
    bus.write32(RCTL, 1 << 26 | 1 << 15 | 1 << 4 | 1 << 1);
    // The chip only takes buffers while its queue is on.
    bus.write32(RX_TAIL, entries - 1);
    bus.write32(EITR, PACE);
    connect(bus, number);
    Ok(mac)
}

/// Both directions are switched on.
pub fn works<B: Bus>(bus: &B) -> bool {
    bus.read32(RCTL) & bus.read32(TCTL) & 2 != 0 && bus.read32(TX + QUEUE) & QUEUE_ON != 0
}

/// Let the chip announce events. One that is waiting is announced at once.
pub fn listen<B: Bus>(bus: &mut B, at: Interrupts) {
    bus.write32(at.allow, EVENTS);
}

pub fn silence<B: Bus>(bus: &mut B, at: Interrupts) {
    bus.write32(at.forbid, u32::MAX);
}

/// Acknowledge what happened. True if frames may be waiting. A message is only
/// sent when the first event comes up, so they are allowed anew each time.
pub fn events<B: Bus>(bus: &mut B, at: Interrupts) -> Option<bool> {
    let happened = bus.read32(at.cause);
    if happened == 0 || happened == u32::MAX {
        return None;
    }
    silence(bus, at);
    listen(bus, at);
    Some(happened & (EVENTS & !(1 << 2)) != 0)
}

/// Received frame: length, or `None` while the chip still owns the entry.
/// Damaged and divided frames have the length 0.
pub fn received(state: u32, length: u16) -> Option<usize> {
    if state & 1 == 0 {
        return None;
    }
    Some(if state & 2 != 0 && state >> 31 == 0 { length.into() } else { 0 })
}

/// Command and length for a whole frame in one buffer: newer format, checksum
/// at the end by the chip, report when it has been sent.
pub fn sending(length: usize) -> (u32, u32) {
    (0x2b30_0000 | length as u32, (length as u32) << 14)
}
