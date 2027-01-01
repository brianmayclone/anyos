//! Start and link of the AQtion chips: the first generation, revisions B0 and
//! B1, and what the second has in common with it. The firmware comes from the
//! flash of the adapter. It also drives the port.
use super::{
    bus::{Bus, Result},
    registers::*,
    second,
};

/// Link speeds, as the firmware names them
const M100: u32 = 1 << 5;
const G1: u32 = 1 << 8;
const G2_5: u32 = 1 << 9;
const G5: u32 = 1 << 10;
const G10: u32 = 1 << 11;
const SPEEDS: u32 = M100 | G1 | G2_5 | G5 | G10;
/// In the upper half of the wanted link: both kinds of pause, saving power
/// at each speed, and no link at all
const PAUSE: u32 = 1 << 3 | 1 << 4;
const SAVING: u32 = 1 << 1 | 1 << 5 | 0xf << 8;
const LINK_DROP: u32 = 1 << 22;

/// The hardware address, counted from the start of the fuses
const ADDRESS_IN_FUSES: u32 = 40 * 4;
/// Interrupt of both rings
const RINGS: u32 = 1;
/// Of a ring in memory, in KiB
pub const RX_BUFFER_KIB: u32 = 2;

pub const IDS: [u16; 16] = [
    0x00b1, 0x07b1, 0x08b1, 0x09b1, 0x11b1, 0x12b1, 0x80b1, 0x87b1, 0x88b1, 0x89b1, 0x91b1, 0x92b1, 0xd100, 0xd107,
    0xd108, 0xd109,
];

fn speeds(id: u16) -> u32 {
    match id {
        0x08b1 | 0x88b1 | 0xd108 | 0x11b1 | 0x91b1 => SPEEDS & !G10,
        0x09b1 | 0x89b1 | 0xd109 | 0x12b1 | 0x92b1 => SPEEDS & !(G10 | G5),
        _ => SPEEDS,
    }
}

/// Addresses and number of entries of the rings
#[derive(Clone, Copy)]
pub struct Bases {
    pub rx: u64,
    pub tx: u64,
    pub rx_count: u32,
    pub tx_count: u32,
}

/// The rings begin where the chip stands.
#[derive(Debug, PartialEq)]
pub struct Started {
    pub mac: [u8; 6],
    pub rx: usize,
    pub tx: usize,
    /// Major, minor, build
    pub firmware: u32,
}

#[derive(Clone, Copy)]
pub struct Chip {
    pub id: u16,
    pub messages: bool,
}

impl Chip {
    pub fn second(self) -> bool {
        second::IDS.contains(&self.id)
    }

    /// How much of the registers is used, in pages of 4 KiB
    pub fn pages(self) -> usize {
        if self.second() { 32 } else { 16 }
    }

    /// Takes one to two seconds, as the firmware starts again.
    pub fn start<B: Bus>(self, b: &mut B, bases: &Bases) -> Result<Started> {
        let (firmware, mac) = if self.second() { self.wake_second(b) } else { wake_first(b) }?;
        if mac == [0; 6] || mac[0] & 1 != 0 {
            return Err("no hardware address");
        }
        self.set_up(b, mac)?;
        let (rx, tx) = rings(b, bases)?;
        b.set(TX_BUFFER_ON, 1);
        b.set(RX_BUFFER_ON, 1);
        self.want_link(b, if self.second() { second::speeds(self.id) } else { speeds(self.id) })?;
        Ok(Started { mac, rx, tx, firmware })
    }

    fn wake_second<B: Bus>(self, b: &mut B) -> Result<(u32, [u8; 6])> {
        let firmware = second::boot(b)?;
        reset_interrupts(b)?;
        second::greet(b)?;
        Ok((firmware, second::hardware_address(b)))
    }

    fn set_up<B: Bus>(self, b: &mut B, mac: [u8; 6]) -> Result<()> {
        let second = self.second();
        sending(b);
        receiving(b, mac);
        if second {
            second::sending(b);
            second::receiving(b)?;
        } else {
            // Reads of 2 KiB at most. More than 8 KiB on the way are too many.
            b.change32(PCI_CONTROL_6, 0x0707, 0x0404);
            b.write32(TX_REQUESTS, 24);
            b.write32(TX_SPLIT, 1 << 16);
            b.write32(RSS_HASH, 0xf << 16 | 0x1e);
            for i in 0..32 {
                b.change32(TYPE_FILTERS + i * 4, FILTER_ON, 0);
            }
        }
        self.want_link(b, 0)?;
        shares(b, second);
        b.write32(FORBID, u32::MAX);
        b.write32(INTERRUPTS, INTERRUPT_RESET_OFF | u32::from(self.messages));
        b.write32(MASK_ITSELF, u32::MAX);
        Ok(())
    }

    fn want_link<B: Bus>(self, b: &mut B, speeds: u32) -> Result<()> {
        if self.second() {
            return second::want_link(b, speeds);
        }
        b.change32(WANTED + 4, PAUSE | SAVING | LINK_DROP, 0);
        b.change32(WANTED, SPEEDS, speeds);
        Ok(())
    }

    /// Mbit/s
    pub fn link<B: Bus>(self, b: &B) -> Option<u32> {
        if self.second() {
            return second::link(b);
        }
        match b.read32(PRESENT) {
            u32::MAX => None,
            now if now & G10 != 0 => Some(10_000),
            now if now & G5 != 0 => Some(5_000),
            now if now & G2_5 != 0 => Some(2_500),
            now if now & G1 != 0 => Some(1_000),
            now if now & M100 != 0 => Some(100),
            _ => None,
        }
    }

    pub fn listen<B: Bus>(b: &mut B) {
        b.write32(EVENTS_CLEAR, u32::MAX);
        b.write32(ALLOW, RINGS);
    }
    /// True if the interrupt came from here. The chip forbids an interrupt
    /// when it announces it.
    pub fn events<B: Bus>(b: &mut B) -> bool {
        let events = b.read32(EVENTS);
        if events == u32::MAX || events & RINGS == 0 {
            return false;
        }
        Self::listen(b);
        true
    }

    /// The caller must also keep the chip from memory before it frees the
    /// rings: there is no sign for the end of the last access.
    pub fn stop<B: Bus>(self, b: &mut B) {
        b.write32(FORBID, u32::MAX);
        // It is stopped below, also if its firmware does not listen.
        let _ = self.want_link(b, 0);
        b.set(RX_BUFFER_ON, 0);
        b.set(TX_BUFFER_ON, 0);
        b.change32(RX_RING, RING_ON, 0);
        b.change32(TX_RING, RING_ON, 0);
        flush_cache(b);
        b.wait_us(1000);
    }
}

fn wake_first<B: Bus>(b: &mut B) -> Result<(u32, [u8; 6])> {
    boot(b)?;
    let firmware = b.read32(FIRMWARE);
    // Older ones are driven in another way.
    if !(2..=3).contains(&(firmware >> 24)) {
        return Err("firmware that is not supported");
    }
    let moves_on = match b.read32(REVISION) & 0xf {
        0x2 => false,
        0xa => true,
        _ => return Err("revision that is not supported"),
    };
    reset_interrupts(b)?;
    Ok((firmware, hardware_address(b, moves_on)?))
}

fn reset_all<B: Bus>(b: &mut B) {
    b.set(RX_RESET_OFF, 0);
    b.set(TX_RESET_OFF, 0);
    b.set(FIRMWARE_RESET_OFF, 0);
    b.change32(SOFT_RESET, RESET_OFF, RESET);
}

/// Start the firmware again. One of two programs does this, depending on the
/// adapter.
fn boot<B: Bus>(b: &mut B) -> Result<()> {
    if b.read32(REVISION) == u32::MAX {
        return Err("the chip does not answer");
    }
    if !b.until(1000, 10, |b| b.read32(CHAIN) != 0x0600_0000 || b.read32(BOOT_RESULT) != 0) {
        return Err("no program starts the firmware");
    }
    if b.read32(BOOT_RESULT) != 0 {
        boot_from_rom(b)?;
    } else {
        boot_from_flash(b)?;
    }
    if !b.until(10_000, 1000, |b| b.read32(FIRMWARE) != 0) {
        return Err("the firmware does not start");
    }
    Ok(())
}

fn boot_from_rom<B: Bus>(b: &mut B) -> Result<()> {
    const PENDING: u32 = 0xdead;
    b.write32(PROCESSOR, 0x40e1);
    b.write32(PROCESSOR_LOCK, 1);
    b.write32(MAILBOX_POWER, 0);
    b.write32(BOOT_RESULT, PENDING);
    reset_all(b);
    b.write32(PROCESSOR, 0x40e0);
    let result = |b: &B| b.read32(BOOT_RESULT) & 0xffff;
    if !b.until(10_000, 1000, |b| !matches!(result(b), 0 | PENDING)) {
        return Err("the firmware does not come back");
    }
    match result(b) {
        0xabba => Ok(()),
        0xf1a7 => Err("no firmware in the flash"),
        _ => Err("the firmware could not be loaded"),
    }
}

fn boot_from_flash<B: Bus>(b: &mut B) -> Result<()> {
    const PAUSE: u64 = 50_000;
    b.write32(PROCESSOR, 0x40e1);
    b.wait_us(PAUSE);
    // An access to the flash may have been cut off, which a reset keeps.
    b.write32(FLASH_SETTING, 0x00a0);
    b.write32(FLASH_COMMAND, 0x009f);
    b.write32(FLASH_COMMAND, 0x809f);
    b.wait_us(PAUSE);
    b.change32(SOFT_RESET, RESET_OFF, RESET);
    b.write32(PROCESSOR, 0x80e0);
    b.write32(MAILBOX_POWER, 0);
    b.write32(PROVISIONING_9, 1);
    b.wait_us(PAUSE);
    b.write32(PROCESSOR, 0x180e0);
    if !b.until(1000, 1000, |b| b.read32(CHAIN) & 0x10 != 0) {
        return Err("the start from the flash fails");
    }
    b.write32(PROCESSOR, 0x80e0);
    b.wait_us(PAUSE);
    b.write32(PROCESSOR_LOCK, 1);
    reset_all(b);
    Ok(())
}

fn reset_interrupts<B: Bus>(b: &mut B) -> Result<()> {
    b.change32(INTERRUPTS, INTERRUPT_RESET_OFF, 0);
    b.change32(INTERRUPTS, 0, INTERRUPT_RESET);
    if b.until(10, 1000, |b| b.read32(INTERRUPTS) & INTERRUPT_RESET == 0) {
        Ok(())
    } else {
        Err("the interrupts cannot be reset")
    }
}

/// Two words from the memory of the firmware. B1 shows with the address that
/// it `moves_on`, B0 with a bit.
fn memory<B: Bus>(b: &mut B, address: u32, moves_on: bool) -> Result<[u32; 2]> {
    if !b.until(10_000, 1, |b| b.read32(MEMORY_LOCK) == 1) {
        // Left behind by whoever had the chip before
        b.write32(MEMORY_LOCK, 1);
        if b.read32(MEMORY_LOCK) == 0 {
            return Err("the memory of the firmware is locked");
        }
    }
    b.write32(MEMORY_ADDRESS, address);
    let mut words = [0; 2];
    let mut works = true;
    for (word, at) in words.iter_mut().zip([address, address + 4]) {
        b.change32(MEMORY_COMMAND, 0, EXECUTE);
        works &= b.until(1000, 1, |b| match moves_on {
            true => b.read32(MEMORY_ADDRESS) != at,
            false => b.read32(MEMORY_COMMAND) & BUSY == 0,
        });
        *word = b.read32(MEMORY_VALUE);
    }
    b.write32(MEMORY_LOCK, 1);
    works.then_some(words).ok_or("the memory of the firmware does not answer")
}

fn hardware_address<B: Bus>(b: &mut B, moves_on: bool) -> Result<[u8; 6]> {
    // The firmware tells the place a little after its version.
    if !b.until(100, 1000, |b| b.read32(FUSES) != 0) {
        return Err("no hardware address");
    }
    let fuses = b.read32(FUSES);
    let [first, second] = memory(b, fuses.wrapping_add(ADDRESS_IN_FUSES), moves_on)?;
    let ([a, c, d, e], [f, g, ..]) = (first.to_be_bytes(), second.to_be_bytes());
    Ok([a, c, d, e, f, g])
}

fn sending<B: Bus>(b: &mut B) {
    // Classes on, tags on, clock never off
    b.change32(TX_BUFFER, 1 << 5, 1 << 8 | 1 << 2);
    b.change32(BURST_FLAGS, 0x0fff_0fff, 0x0ff6_0ff6);
    b.set(BURST_LAST_FLAGS, 0xf7f);
    b.write32(TX_SPLIT, 0);
    b.change32(TX_HINTS_ON, 1 << 31 | 0xf, 0);
    b.write32(TX_SUMS, 0);
}

/// One ring gets everything for our address, for all and for groups.
fn receiving<B: Bus>(b: &mut B, mac: [u8; 6]) {
    b.change32(RX_BUFFER, 1 << 8 | 0x30, 0);
    b.write32(RSS_CONTROL, 0);
    for i in 0..ADDRESSES {
        b.change32(ADDRESS_HIGH + i * 8, FILTER_ON | 0x7_0000, TO_HOST);
    }
    let [a, c, d, e, f, g] = mac;
    b.write32(ADDRESS_LOW, u32::from_be_bytes([d, e, f, g]));
    b.change32(ADDRESS_HIGH, 0xffff, u32::from_be_bytes([0, 0, a, c]));
    b.change32(ADDRESS_HIGH, 0, FILTER_ON);
    b.write32(MULTICAST_MASK, 1 << 14);
    b.write32(MULTICAST, FILTER_ON | 0x0001_0fff);
    b.write32(VLAN_TYPES, 0x88a8_8100);
    // Any tag and none
    b.change32(VLAN_MODE, 0x38, 1 << 1 | 1 << 2 | 1 << 3);
    b.change32(BROADCAST, 0x7000 | 1 << 3, 0xffff_0000 | 1 << 12 | 1);
    b.change32(RX_HINTS_ON, 1 << 31 | 0xf, 0);
    b.write32(RX_SUMS, 0);
}

/// All of the memory on the chip belongs to the first class.
fn shares<B: Bus>(b: &mut B, second: bool) {
    // In KiB
    let (sending, receiving) = if second { (128, 192) } else { (160, 320) };
    // 66 and 50 percent, in units of 32 bytes
    let limits = |kib: u32| kib * 32 * 66 / 100 << 16 | kib * 32 / 2;
    b.change32(TX_RATE, 1 << 31 | 0x7ff, 0xa);
    b.set(TX_MACHINE_ORDER, 0);
    b.set(TX_CLASS_ORDER, 0);
    b.set(TX_DATA_ORDER, 0);
    if second {
        b.change32(TX_DATA_SHARE, 0xffff_7fff, 0xfff0_0640);
    } else {
        b.change32(TX_DATA_SHARE, 0x0fff_01ff, 0x0fff_0064);
    }
    b.change32(TX_CLASS_SHARE, 0x0fff_01ff, 0x0050_001e);
    b.set(TX_SIZE, sending);
    b.change32(TX_LIMITS, 0x1fff_1fff, limits(sending));
    b.set(RX_SIZE, receiving);
    b.change32(RX_PAUSE, 0xbfff_3fff, limits(receiving));
    b.change32(RX_CLASSES, 0x7777_7777, 0);
}

fn flush_cache<B: Bus>(b: &mut B) {
    let now = b.read32(RX_CACHE);
    b.write32(RX_CACHE, now ^ 1);
}

fn rings<B: Bus>(b: &mut B, bases: &Bases) -> Result<(usize, usize)> {
    flush_cache(b);
    b.change32(TX_RING, RING_ON, 0);
    b.write32(TX_BASE, bases.tx as u32);
    b.write32(TX_BASE + 4, (bases.tx >> 32) as u32);
    b.change32(TX_RING, 0xff8, bases.tx_count);
    b.write32(TX_THRESHOLD, 0);
    b.change32(TX_HINTS, 1 << 31 | 0x7f, 0);

    b.change32(RX_RING, RING_ON, 0);
    b.write32(RX_BASE, bases.rx as u32);
    b.write32(RX_BASE + 4, (bases.rx >> 32) as u32);
    // The number of entries. Head and tag stay in the frame.
    b.change32(RX_RING, 1 << 28 | 1 << 29 | 0x1ff8, bases.rx_count);
    b.change32(RX_BUFFER_SIZE, 0xfff, RX_BUFFER_KIB);
    b.change32(RX_HINTS, 7 << 29 | 0xff, 0);

    let (rx, tx) = (b.read32(RX_HEAD) & PLACE, b.read32(TX_HEAD) & PLACE);
    if rx >= bases.rx_count || tx >= bases.tx_count {
        return Err("the rings stand at a wrong place");
    }
    // Nothing is waiting. With another end the chip would send empty entries.
    if b.read32(TX_TAIL) & PLACE != tx {
        b.write32(TX_TAIL, tx);
        if b.read32(TX_TAIL) & PLACE != tx {
            return Err("the ring for sending cannot be emptied");
        }
    }
    b.write32(RX_TAIL, rx);
    // Both on line 0
    b.change32(RING_LINES, 0x1f << 24 | 0x1f << 8, 1 << 31 | 1 << 15);
    b.change32(TX_RING, 0, RING_ON);
    b.change32(RX_RING, 0, RING_ON);
    Ok((rx as usize, tx as usize))
}
