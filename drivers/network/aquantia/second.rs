//! What the second generation does in its own way: starting the firmware,
//! talking to it, and the rules for received frames.
use super::{
    bus::{Bus, Result},
    registers::*,
};

const ACKNOWLEDGE: u32 = 0x0e00;
const ACKNOWLEDGED: u32 = 0x0e04;
const REQUEST: u32 = 0x0f00;
const REQUEST_CLEAR: u32 = 0x0f08;
const BOOT: u32 = 0x3040;
const BOOT_BEGUN: u32 = 1 << 24;
const BOOT_FAILED: u32 = 1 << 29;
const BOOT_DONE: u32 = 1 << 31;

// What the firmware reads
const LONGEST: u32 = 0x12000;
const ADDRESS: u32 = 0x12008;
const MODE: Field = Field(0x12010, 0xf);
const ACTIVE: u32 = 1;
const SHUT_DOWN: u32 = 4;
const LINK_OPTIONS: u32 = 0x12018;
const LINK_UP: u32 = 1;
const PAUSE: u32 = 1 << 24 | 1 << 25;
const POLICY: u32 = 0x12a58;

// What it writes. The two halves of the counter differ while it does.
const COUNTER: u32 = 0x13000;
const VERSION: u32 = 0x13004;
const LINK: u32 = 0x13014;
const RULES_FROM: u32 = 0x1377c;

const RULES: u32 = 0x14000;
const RULES_LOCK: u32 = 0x03ac;
const DROP: u32 = 1;
/// To the first class, through the table of rings
const FIRST_CLASS: u32 = 1 << 8 | 1 << 7 | 1;
const OWN_OR_GROUP: u32 = 0x2f | 0x40;
const ANY_TAG: u32 = 0x3c00 | 0x4000;

const M10: u32 = 1 << 8 | 1 << 5;
const M100: u32 = 1 << 9 | 1 << 6;
const G1: u32 = 1 << 10 | 1 << 7;
const G2_5: u32 = 1 << 12 | 1 << 11;
const G5: u32 = 1 << 14 | 1 << 13;
const G10: u32 = 1 << 15;
const SPEEDS: u32 = M10 | M100 | G1 | G2_5 | G5 | G10;

pub const IDS: [u16; 7] = [0x04c0, 0x11c0, 0x12c0, 0x14c0, 0x34c0, 0x93c0, 0x94c0];

pub fn speeds(id: u16) -> u32 {
    match id {
        0x93c0 => SPEEDS & !G10,
        0x12c0 => SPEEDS & !(G10 | G5),
        0x11c0 => SPEEDS & !(G10 | G5 | G2_5),
        _ => SPEEDS,
    }
}

/// Start the firmware again. The result is its version as the first
/// generation writes it.
pub fn boot<B: Bus>(b: &mut B) -> Result<u32> {
    if b.read32(BOOT) == u32::MAX {
        return Err("the chip does not answer");
    }
    b.write32(REQUEST_CLEAR, 1);
    b.write32(BOOT, 1);
    if !b.until(200_000, 10, |b| b.read32(BOOT) & BOOT_BEGUN != 0) {
        return Err("no program starts the firmware");
    }
    if !b.until(1_000_000, 10, |b| b.read32(BOOT) & (BOOT_FAILED | BOOT_DONE) != 0 || b.read32(REQUEST) & 1 != 0) {
        return Err("the firmware does not start");
    }
    if b.read32(BOOT) & BOOT_FAILED != 0 {
        return Err("the firmware could not be loaded");
    }
    if b.read32(REQUEST) & 1 != 0 {
        return Err("no firmware in the flash");
    }
    let version = told(b, VERSION)?;
    Ok(version << 24 | (version >> 8 & 0xff) << 16 | version >> 16)
}

/// A word that the firmware is not just changing
fn told<B: Bus>(b: &B, reg: u32) -> Result<u32> {
    for _ in 0..10_000 {
        let before = b.read32(COUNTER);
        let word = b.read32(reg);
        if before >> 16 == before & 0xffff && b.read32(COUNTER) == before {
            return Ok(word);
        }
        b.wait_us(10);
    }
    Err("the firmware does not answer")
}

/// Let the firmware read what was written for it.
fn tell<B: Bus>(b: &mut B) -> Result<()> {
    b.write32(ACKNOWLEDGE, 1);
    if b.until(10_000, 100, |b| b.read32(ACKNOWLEDGED) & 1 == 0) {
        Ok(())
    } else {
        Err("the firmware does not listen")
    }
}

/// Frames for groups and for all go to the first class.
pub fn greet<B: Bus>(b: &mut B) -> Result<()> {
    b.set(MODE, ACTIVE);
    b.write32(LONGEST, 2048 + 14);
    b.change32(POLICY, 0x007c_0000 | 0x7c00 | 0x7c, 1 << 23 | 1 << 16 | 1 << 15 | 1 << 8 | 1 << 7);
    tell(b)
}

pub fn hardware_address<B: Bus>(b: &B) -> [u8; 6] {
    let ([a, c, d, e], [f, g, ..]) = (b.read32(ADDRESS).to_le_bytes(), b.read32(ADDRESS + 4).to_le_bytes());
    [a, c, d, e, f, g]
}

pub fn want_link<B: Bus>(b: &mut B, speeds: u32) -> Result<()> {
    let up = speeds != 0;
    b.set(MODE, if up { ACTIVE } else { SHUT_DOWN });
    b.change32(LINK_OPTIONS, SPEEDS | PAUSE | LINK_UP, speeds | if up { LINK_UP } else { 0 });
    tell(b)
}

/// Mbit/s
pub fn link<B: Bus>(b: &B) -> Option<u32> {
    [10, 100, 1000, 2500, 5000, 10_000].get((b.read32(LINK) >> 4 & 0xf).checked_sub(1)? as usize).copied()
}

pub fn sending<B: Bus>(b: &mut B) {
    // The clock that frames wait for, by the version of the chip
    let ratio = match b.read32(0x00f4) {
        0..0x0100_0000 => 1,
        0x0100_8502.. => 2,
        _ => 4,
    };
    b.set(Field(0x7a1c, 0xff00), ratio);
    // Which class each ring belongs to
    b.change32(TX_BUFFER, 0, 1 << 9);
    for i in 0..8 {
        b.write32(0x799c + i * 4, i / 2 * 0x0101_0101);
    }
}

pub fn receiving<B: Bus>(b: &mut B) -> Result<()> {
    for i in 0..4 {
        b.write32(0x5900 + i * 4, i * 0x1111_1111);
    }
    b.set(Field(0x54c8, 0x1ff), 0x1ff);
    b.set(Field(0x6ff0, 0xffff), 0xffff);
    // The marks of our own address and of frames for all
    b.set(Field(ADDRESS_HIGH, 0x03c0_0000), 1);
    b.set(Field(0x50f0, 0x3f), 1);
    let first = (told(b, RULES_FROM)? >> 16 & 0xff) * 8;
    let mut rule = |i: u32, tag: u32, mask: u32, action: u32| {
        if !b.until(1000, 10, |b| b.read32(RULES_LOCK) == 1) {
            return Err("the rules are locked");
        }
        let at = RULES + (first + i) * 16;
        b.write32(at, tag);
        b.write32(at + 4, mask);
        b.write32(at + 8, action);
        b.write32(RULES_LOCK, 1);
        Ok(())
    };
    rule(0, 0, OWN_OR_GROUP, DROP)?;
    // With any tag and without one
    rule(1, 0, ANY_TAG, 0)?;
    for priority in 0..8 {
        rule(56 + priority, priority << 29, 7 << 29, FIRST_CLASS)?;
    }
    b.change32(0x5104, 0, 1 << 11);
    Ok(())
}
