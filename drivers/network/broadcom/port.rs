//! The port of the Broadcom chips: speed, duplex and known faults.
use super::{
    chip::{Family, Kind},
    registers::*,
};
use crate::drivers::network::bus::{Bus, Result};

const BUSY: u32 = 1 << 29;
const FAILED: u32 = 1 << 28;
const READ: u32 = 2 << 26;
const WRITE: u32 = 1 << 26;
/// The only one inside these chips
const NUMBER: u32 = 1 << 21;

const CONTROL: u32 = 0;
const STATUS: u32 = 1;
const NAME: u32 = 2;
const OFFER: u32 = 4;
const OFFER_GIGABIT: u32 = 9;
const FAR: u32 = 13;
const FAR_DATA: u32 = 14;
const TUNE_DATA: u32 = 0x15;
const TUNE: u32 = 0x17;
const EXTRA: u32 = 0x18;
const RESULT: u32 = 0x19;
const TEST: u32 = 0x1e;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Link {
    pub gigabit: bool,
    pub full: bool,
}

fn access<B: Bus>(bus: &mut B, command: u32) -> Option<u16> {
    bus.write32(PORT_ACCESS, command | BUSY | NUMBER);
    if !bus.until(200, 10, |b| b.read32(PORT_ACCESS) & BUSY == 0) {
        return None;
    }
    let value = bus.read32(PORT_ACCESS);
    (value & FAILED == 0).then_some(value as u16)
}

pub fn read<B: Bus>(bus: &mut B, register: u32) -> Option<u16> {
    access(bus, READ | register << 16)
}

pub fn write<B: Bus>(bus: &mut B, register: u32, value: u16) {
    access(bus, WRITE | register << 16 | u32::from(value));
}

/// Reset, corrections, then negotiation. Pause frames are not offered.
pub fn start<B: Bus>(bus: &mut B, kind: &Kind) -> Result<()> {
    match read(bus, NAME) {
        None | Some(0 | 0xffff) => return Err("the port does not answer"),
        _ => {}
    }
    write(bus, CONTROL, 1 << 15);
    if !(0..500).any(|_| {
        bus.wait_us(1000);
        read(bus, CONTROL).is_some_and(|v| v & 1 << 15 == 0)
    }) {
        return Err("the port did not finish its reset");
    }
    if kind.jitter {
        write(bus, EXTRA, 0x0c00);
        write(bus, TUNE, 0x000a);
        if kind.trim {
            write(bus, TUNE_DATA, 0x110b);
            write(bus, TEST, 0x0014);
        } else {
            write(bus, TUNE_DATA, 0x010b);
        }
        write(bus, EXTRA, 0x0400);
    }
    if kind.family == Family::Bcm57765 {
        // No Energy Efficient Ethernet: device 7, register 60
        for (register, value) in [(FAR, 7), (FAR_DATA, 60), (FAR, 0x4007), (FAR_DATA, 0)] {
            write(bus, register, value);
        }
    } else {
        // A cable with broken wires gets a lower speed instead of none.
        write(bus, EXTRA, 0x7007);
        if let Some(value) = read(bus, EXTRA) {
            write(bus, EXTRA, 0x8007 | value & 0x7ff8 | 0x10);
        }
    }
    write(bus, OFFER, 0x01e1);
    write(bus, OFFER_GIGABIT, if kind.slow { 0 } else { 0x300 });
    write(bus, CONTROL, 0x1200);
    Ok(())
}

pub fn link<B: Bus>(bus: &mut B) -> Option<Link> {
    // The first answer may be about the past.
    read(bus, STATUS)?;
    if read(bus, STATUS)? & 0x24 != 0x24 {
        return None;
    }
    let (gigabit, full) = match read(bus, RESULT)? >> 8 & 7 {
        7 => (true, true),
        6 => (true, false),
        5 | 2 => (false, true),
        3 | 1 => (false, false),
        _ => return None,
    };
    Some(Link { gigabit, full })
}
