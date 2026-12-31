//! Start and stop of the Broadcom NetXtreme and NetLink chips from the 5755 on,
//! without those that have a second processor for remote management.
//!
//! The order of the steps and the known faults were taken from the behaviour
//! that the BSD and Linux drivers document. No code comes from there.
use super::{
    port::{self, Link},
    registers::*,
};
use crate::drivers::network::bus::{Bus, Result};

/// Registers and configuration space, so tests can take their place
pub trait Chip: Bus {
    fn config(&self, at: u8) -> u32;
    fn set_config(&mut self, at: u8, value: u32);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    Bcm5755,
    Bcm5787,
    Bcm5784,
    Bcm57780,
    /// Also 57766
    Bcm57765,
}

#[derive(Clone, Copy, Debug)]
pub struct Kind {
    pub family: Family,
    pub number: u32,
    /// 100 Mbit/s at most
    pub slow: bool,
    pub jitter: bool,
    pub trim: bool,
}

/// Bus addresses
#[derive(Clone, Copy)]
pub struct Places {
    /// 512 entries of 32 bytes
    pub free: u64,
    /// `Kind::returned` entries of 32 bytes
    pub returned: u64,
    /// 512 entries of 16 bytes
    pub send: u64,
    pub report: u64,
}

impl Kind {
    /// Entries in the ring of received frames
    pub fn returned(&self) -> usize {
        if self.family == Family::Bcm57765 { 1024 } else { 512 }
    }
    /// A unit that manages clocks and power by itself
    fn clocks(&self) -> bool {
        !matches!(self.family, Family::Bcm5755 | Family::Bcm5787)
    }
}

pub const IDS_57765: &[u16] =
    &[0x1682, 0x1686, 0x16b0, 0x16b1, 0x16b2, 0x16b3, 0x16b4, 0x16b5, 0x16b6, 0x16b7];

pub fn identify<C: Chip>(chip: &C, device: u16) -> Result<Kind> {
    let mut number = chip.config(config::HOST) >> 16;
    if number >> 12 == 0xf {
        let at = if IDS_57765.contains(&device) { config::CHIP_57765 } else { config::CHIP };
        number = chip.config(at);
    }
    let family = match number >> 12 {
        0x0a => Family::Bcm5755,
        0x0b => Family::Bcm5787,
        0x5784 => Family::Bcm5784,
        0x57780 => Family::Bcm57780,
        0x57785 | 0x57766 => Family::Bcm57765,
        _ => return Err("this version of the chip is not supported"),
    };
    let jitter = matches!(family, Family::Bcm5755 | Family::Bcm5787 | Family::Bcm5784);
    Ok(Kind {
        family,
        number,
        slow: matches!(device, 0x167f | 0x1694 | 0x16b2 | 0x16b6),
        jitter: jitter && !matches!(device, 0x165a | 0x1674),
        trim: device == 0x1673,
    })
}

/// Pulled out, or without power
pub fn gone<B: Bus>(bus: &B) -> bool {
    bus.read32(GENERAL) == u32::MAX
}

fn memory<C: Chip>(chip: &mut C, at: u32) -> u32 {
    chip.set_config(config::WINDOW, at);
    let value = chip.config(config::WINDOW_DATA);
    chip.set_config(config::WINDOW, 0);
    value
}

fn capability<C: Chip>(chip: &C, wanted: u8) -> Option<u8> {
    let mut at = chip.config(0x34) as u8 & 0xfc;
    for _ in 0..48 {
        if at < 0x40 {
            return None;
        }
        let head = chip.config(at);
        if head as u8 == wanted {
            return Some(at);
        }
        at = (head >> 8) as u8 & 0xfc;
    }
    None
}

/// Every unit in the order of the data, those that receive first
const UNITS: [u32; 15] = [
    RX_MODE, RECEIVE_ENTRY, LIST, RECEIVE_BOTH, RECEIVE_DATA_DONE, RECEIVE_ENTRY_DONE,
    SEND_SELECT, SEND_ENTRY, SEND_DATA, READER, SEND_DATA_DONE, SEND_ENTRY_DONE,
    TX_MODE, REPORT, WRITER,
];

/// No events, no access to memory. A unit that hangs is left to the reset.
fn halt<C: Chip>(chip: &mut C) {
    silence(chip);
    if gone(chip) {
        return;
    }
    for unit in UNITS {
        if chip.read32(unit) & ON != 0 {
            chip.change32(unit, ON, 0);
            chip.until(100, 100, |c| c.read32(unit) & ON == 0);
        }
    }
    chip.write32(QUEUES, u32::MAX);
    chip.write32(QUEUES, 0);
}

fn reset<C: Chip>(chip: &mut C, kind: &Kind) -> Result<()> {
    let new = kind.family == Family::Bcm57765;
    // The program of the chip may be reading its flash. The reset returns it.
    chip.write32(FLASH_LOCK, 1 << 1);
    chip.until(8000, 20, |c| c.read32(FLASH_LOCK) & 1 << 9 != 0);
    let (command, line) = (chip.config(config::COMMAND), chip.config(config::CACHE_LINE));
    let express = capability(chip, 0x10).map(|at| (at, chip.config(at + 8), chip.config(at + 0x10)));
    let message = capability(chip, 0x05).map(|at| (at, chip.config(at)));

    const HOST: u32 = HOST_INDIRECT | HOST_MASK | HOST_WORD_SWAP | HOST_STATE_WRITE;
    chip.set_config(config::HOST, HOST);
    chip.write32(FAST_BOOT, 0);
    chip.set_config(config::WINDOW, memory::GREETING);
    chip.set_config(config::WINDOW_DATA, GREETING);
    chip.set_config(config::WINDOW, 0);
    if !new && chip.read32(EXPRESS_TEST) == 0x60 {
        chip.write32(EXPRESS_TEST, 0x20);
    }
    // The link to the board stays up.
    chip.write32(GENERAL, GENERAL_KEEP_LINK);
    let port = if kind.clocks() { 0 } else { GENERAL_KEEP_PORT };
    chip.write32(GENERAL, GENERAL_KEEP_LINK | GENERAL_RESET | GENERAL_TIMER | port);
    chip.wait_us(100_000);

    if chip.config(config::COMMAND) == u32::MAX {
        return Err("the chip did not come back from its reset");
    }
    if let Some((at, device, link)) = express {
        // No reordering. The older ones take 128 bytes at once only.
        let clear = if kind.clocks() { 0x0810 } else { 0x08f0 };
        chip.set_config(at + 8, device & 0xffff & !clear | 0xf << 16);
        chip.set_config(at + 0x10, link & 0xffff);
    }
    chip.set_config(config::HOST, HOST);
    chip.set_config(config::STATE, 0x60);
    chip.set_config(config::CACHE_LINE, line);
    chip.set_config(config::COMMAND, command & 0xffff & !0x10);
    if let Some((at, head)) = message {
        chip.set_config(at, head);
    }
    chip.write32(ARBITER, ON);
    chip.write32(MODE, MODE_ORDER);
    chip.write32(MAC_MODE, 0);
    chip.wait_us(40);
    // Without an answer there is no program, which some boards do without.
    for _ in 0..10_000 {
        if memory(chip, memory::GREETING) == !GREETING || gone(chip) {
            break;
        }
        chip.wait_us(100);
    }
    if kind.number == 0x5778_5000 {
        chip.wait_us(10_000);
    }
    if gone(chip) {
        return Err("the chip did not come back from its reset");
    }
    if !new {
        chip.change32(EXPRESS, 0, EXPRESS_GUARD);
    }
    Ok(())
}

fn usable(mac: [u8; 6]) -> bool {
    mac[0] & 1 == 0 && mac != [0; 6]
}

fn join(high: u32, low: u32) -> [u8; 6] {
    let (high, low) = (high.to_be_bytes(), low.to_be_bytes());
    [high[2], high[3], low[0], low[1], low[2], low[3]]
}

fn flash<B: Bus>(bus: &mut B, at: u32) -> Option<u32> {
    bus.write32(FLASH_ADDRESS, at);
    // Start, first and last word
    bus.write32(FLASH, 0x198);
    bus.until(5000, 10, |b| b.read32(FLASH) & 1 << 3 != 0).then(|| bus.read32(FLASH_DATA))
}

fn address<C: Chip>(chip: &mut C) -> Result<[u8; 6]> {
    let high = memory(chip, memory::ADDRESS);
    let mac = join(high, memory(chip, memory::ADDRESS + 4));
    if high >> 16 == 0x484b && usable(mac) {
        return Ok(mac);
    }
    chip.write32(FLASH_LOCK, 1 << 1);
    if chip.until(8000, 20, |c| c.read32(FLASH_LOCK) & 1 << 9 != 0) {
        let access = chip.read32(FLASH_ACCESS);
        chip.write32(FLASH_ACCESS, access | 1);
        let words = flash(chip, 0x7c).zip(flash(chip, 0x80));
        chip.write32(FLASH_ACCESS, access);
        chip.write32(FLASH_LOCK, 1 << 5);
        if let Some(mac) = words.map(|(high, low)| join(high, low)).filter(|m| usable(*m)) {
            return Ok(mac);
        }
    }
    let mac = join(chip.read32(ADDRESS), chip.read32(ADDRESS + 4));
    if usable(mac) { Ok(mac) } else { Err("no usable address") }
}

/// Clocks, byte order and access to memory
fn prepare<C: Chip>(chip: &mut C, kind: &Kind) {
    chip.set_config(config::HOST, HOST_INDIRECT | HOST_WORD_SWAP | HOST_CLEAR | HOST_MASK | HOST_TAGGED);
    chip.set_config(config::WINDOW, 0);
    for at in (memory::COUNTERS..memory::COUNTERS_END).step_by(4) {
        chip.write32(MEMORY + at, 0);
    }
    let slow = |chip: &mut C, at| chip.change32(at, CLOCK_MASK, CLOCK_6_25);
    // Commands for reading and writing
    const COMMANDS: u32 = 0x7600_0000;
    match kind.family {
        Family::Bcm57765 => {
            if kind.number >> 8 != 0x57_7850 {
                // Sending would hang now and then.
                chip.change32(PADS, 0, PADS_DIVIDE);
                let mode = chip.read32(MODE);
                chip.write32(MODE, mode & !MODE_EXPRESS | MODE_EXPRESS_LINK);
                chip.change32(EXPRESS + 0xc, 0xff, 0x2c);
                chip.write32(MODE, mode);
            }
            slow(chip, CLOCK_10);
            chip.change32(SAVING, SAVING_ON, 0);
            let clear = if kind.number == 0x5778_5000 { 0x381 } else { 1 };
            let value = chip.config(config::DMA) & !clear | COMMANDS;
            chip.set_config(config::DMA, value);
        }
        Family::Bcm5784 => {
            if kind.number >> 8 == 0x5_7840 {
                chip.change32(CLOCKS, 3 << 9, 0);
                for at in [CLOCK_10, CLOCK_AWARE, CLOCK_HOST] {
                    slow(chip, at);
                }
            }
        }
        _ => chip.set_config(config::DMA, COMMANDS | 3 << 19),
    }
    chip.write32(MODE, MODE_ORDER | MODE_ATTENTION | MODE_HOST_RING | MODE_NO_PSEUDO);
    chip.change32(GENERAL, 0xff, GENERAL_TIMER);
}

/// Address high and low, size and flags, place in the memory of the chip
fn ring<B: Bus>(bus: &mut B, at: u32, address: u64, size: u32, place: u32) {
    bus.write32(at, (address >> 32) as u32);
    bus.write32(at + 4, address as u32);
    bus.write32(at + 8, size);
    bus.write32(at + 12, place);
}

fn units<C: Chip>(chip: &mut C, kind: &Kind, mac: [u8; 6], at: Places) -> Result<()> {
    const UNUSED: u32 = 1 << 1;
    let new = kind.family == Family::Bcm57765;
    let (low, high) = if new { (0x2a, 0xa0) } else { (0x10, 0x60) };
    chip.write32(BUFFERS_DMA_LOW, 0);
    chip.write32(BUFFERS_RX_LOW, low);
    chip.write32(BUFFERS_HIGH, high);
    chip.write32(ENTRIES_LOW, 5);
    chip.write32(ENTRIES_HIGH, 10);
    chip.write32(BUFFERS, ON | 1 << 4);
    if !chip.until(2000, 10, |c| c.read32(BUFFERS) & ON != 0) {
        return Err("the buffers of the chip did not start");
    }
    chip.write32(QUEUES, u32::MAX);
    chip.write32(QUEUES, 0);
    if !chip.until(2000, 10, |c| c.read32(QUEUES) == 0) {
        return Err("the queues of the chip did not start");
    }

    let largest = if new { 1518 << 2 } else { 0 };
    ring(chip, FREE_RING, at.free, 512 << 16 | largest, memory::FREE_ENTRIES);
    chip.write32(BOX_FREE, 0);
    chip.write32(FREE_THRESHOLD, 8);
    if new {
        chip.write32(FREE_LOW, 4);
    }
    let count = if new { 2 } else { 1 };
    for i in 1..count {
        ring(chip, MEMORY + memory::SEND_RING + i * 16, 0, UNUSED, 0);
    }
    ring(chip, MEMORY + memory::SEND_RING, at.send, 512 << 16, memory::SEND_ENTRIES);
    let returned = (kind.returned() as u32) << 16;
    let count = if new || kind.family == Family::Bcm5755 { 4 } else { 1 };
    for i in 1..count {
        ring(chip, MEMORY + memory::RETURN_RING + i * 16, 0, returned | UNUSED, 0);
        chip.write32(BOX_TAKEN + i * 8, 0);
    }
    ring(chip, MEMORY + memory::RETURN_RING, at.returned, returned, 0);
    chip.write32(BOX_TAKEN, 0);
    chip.write32(BOX_SEND, 0);
    chip.write32(BOX_SEND_CHIP, 0);

    chip.write32(BACKOFF, mac.iter().map(|b| u32::from(*b)).sum::<u32>() & 0x3ff);
    chip.write32(TX_LENGTHS, 0x2620);
    chip.write32(RX_RULES, 8);
    chip.write32(LIST_CONFIG, 0x181);
    chip.write32(LIST_COUNT_MASK, 0x007b_ffff);
    chip.write32(LIST_COUNT, 1);

    chip.write32(REPORT, 0);
    if !chip.until(2000, 10, |c| c.read32(REPORT) & ON == 0) {
        return Err("the reports of the chip did not stop");
    }
    // Microseconds and frames until an event
    chip.write32(REPORT_RX_TIME, 40);
    chip.write32(REPORT_RX_COUNT, 16);
    chip.write32(REPORT_TX_TIME, 150);
    chip.write32(REPORT_TX_COUNT, 32);
    chip.write32(REPORT_RX_BUSY, 0);
    chip.write32(REPORT_TX_BUSY, 0);
    chip.write32(REPORT_ADDRESS, (at.report >> 32) as u32);
    chip.write32(REPORT_ADDRESS + 4, at.report as u32);
    chip.write32(REPORT, ON | REPORT_SHORT);

    chip.write32(RECEIVE_ENTRY_DONE, ON | 1 << 2);
    chip.write32(LIST, ON);
    chip.write32(MAC_MODE, MAC_ON | MAC_MII);
    chip.wait_us(40);
    chip.change32(LOCAL, 0, LOCAL_ATTENTION);
    // Reports must not overtake the frames.
    chip.write32(WRITER, ON | DMA_ERRORS | 1 << 29);
    chip.wait_us(40);
    let mut reader = ON | DMA_ERRORS | 3 << 16;
    if matches!(kind.family, Family::Bcm5784 | Family::Bcm57780) {
        reader |= 7 << 11;
    }
    if kind.clocks() {
        // Its buffer would overflow.
        chip.change32(READER_LIMIT, 0, 1 << 2);
    }
    chip.write32(READER, reader);
    chip.wait_us(40);
    for unit in [
        RECEIVE_DATA_DONE, RECEIVE_ENTRY, RECEIVE_BOTH, SEND_ENTRY_DONE, SEND_DATA_DONE,
        SEND_DATA, SEND_ENTRY, SEND_SELECT,
    ] {
        chip.write32(unit, ON);
    }
    chip.write32(SEND_COUNT_MASK, 0x007b_ffff);
    chip.write32(SEND_COUNT, 3);
    chip.write32(MAC_STATUS, MAC_CHANGES);
    // Speed of the access to the port, which this driver asks by itself
    chip.write32(PORT_MODE, if kind.clocks() { 1 << 15 } else { 0xc << 16 });
    chip.wait_us(80);
    Ok(())
}

/// Address filter, then both directions on
fn open<B: Bus>(bus: &mut B, kind: &Kind, mac: [u8; 6]) {
    bus.write32(RX_LARGEST, 1522);
    for i in 0..4 {
        bus.write32(ADDRESS + i * 8, u32::from(u16::from_be_bytes([mac[0], mac[1]])));
        bus.write32(ADDRESS + i * 8 + 4, u32::from_be_bytes([mac[2], mac[3], mac[4], mac[5]]));
        bus.write32(HASH + i * 4, u32::MAX);
    }
    bus.change32(TX_MODE, 0, ON | 1 << 8);
    bus.wait_us(100);
    // Tags of virtual networks stay in the frame.
    bus.change32(RX_MODE, 1 << 8, ON | 1 << 10 | 1 << 24);
    bus.wait_us(10);
    bus.write32(RX_LOW_FRAMES, if kind.family == Family::Bcm57765 { 1 } else { 2 });
    bus.change32(MODE, 0, MODE_HOST_UP);
}

/// The rings must be ready. Events stay unannounced until `listen`.
pub fn start<C: Chip>(chip: &mut C, kind: &Kind, at: Places) -> Result<[u8; 6]> {
    // Before that the registers may be in another order.
    chip.set_config(config::HOST, HOST_INDIRECT | HOST_WORD_SWAP | HOST_CLEAR | HOST_MASK);
    if gone(chip) {
        return Err("the chip does not answer");
    }
    halt(chip);
    reset(chip, kind)?;
    if memory(chip, memory::SETTINGS_MARK) == GREETING && memory(chip, memory::SETTINGS) >> 4 & 3 == 2 {
        return Err("ports for optical fibre are not supported");
    }
    let mac = address(chip)?;
    prepare(chip, kind);
    units(chip, kind, mac, at)?;
    open(chip, kind, mac);
    port::start(chip, kind)?;
    Ok(mac)
}

/// Afterwards the chip leaves the memory alone.
pub fn stop<C: Chip>(chip: &mut C, kind: &Kind) {
    halt(chip);
    if !gone(chip) {
        let _ = reset(chip, kind);
        silence(chip);
    }
}

/// `tag`: number of the last report seen
pub fn listen<C: Chip>(chip: &mut C, tag: u32) {
    let host = HOST_INDIRECT | HOST_WORD_SWAP | HOST_CLEAR | HOST_TAGGED;
    chip.set_config(config::HOST, host);
    chip.write32(BOX_EVENTS, tag << 24);
    // Whatever came up in the meantime
    chip.change32(REPORT, 0, 1 << 3);
}

pub fn silence<C: Chip>(chip: &mut C) {
    let host = chip.config(config::HOST) & 0xffff;
    chip.set_config(config::HOST, host | HOST_MASK);
    chip.write32(BOX_EVENTS, 1);
}

/// Every unit that sending and receiving need is on.
pub fn works<B: Bus>(bus: &B) -> bool {
    [RX_MODE, TX_MODE, READER, WRITER, REPORT, BUFFERS].iter().all(|at| bus.read32(*at) & ON != 0)
}

pub fn follow<B: Bus>(bus: &mut B, link: Link) {
    let port = if link.gigabit { MAC_GMII } else { MAC_MII };
    let half = if link.full { 0 } else { MAC_HALF };
    bus.change32(MAC_MODE, MAC_PORT | MAC_HALF, port | half);
    bus.wait_us(40);
}
