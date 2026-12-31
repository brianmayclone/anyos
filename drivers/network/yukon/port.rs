//! The port of the Yukon 2, for cables of copper
use super::{chip::{Family, Kind}, registers::*};
use crate::drivers::network::bus::{Bus, Result};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Link {
    pub speed: u16,
    pub full: bool,
}

const BASIC: u32 = 0;
const STATUS: u32 = 1;
const IDENTITY: u32 = 2;
const OFFER: u32 = 4;
const OFFER_GIGABIT: u32 = 9;
const SPECIAL: u32 = 16;
const RESULT: u32 = 17;
const EVENT_MASK: u32 = 18;
const CLOCK: u32 = 20;
const PAGE: u32 = 22;

/// Models by the number in the third register
const MODEL_3082: u16 = 0x08;
const MODEL_3016: u16 = 0x26;
const MODEL_1111: u16 = 0x0c;
const MODELS_1116: [u16; 4] = [0x21, 0x22, 0x24, 0x29];
const MODELS_1149: [u16; 2] = [0x0b, 0x25];

fn read<B: Bus>(bus: &mut B, reg: u32) -> Option<u16> {
    bus.write16(PORT_COMMAND, (reg << 6) as u16 | 1 << 5);
    let done = |b: &B| matches!(b.read16(PORT_COMMAND), v if v != u16::MAX && v & 1 << 4 != 0);
    bus.until(1000, 1, done).then(|| bus.read16(PORT_DATA))
}
fn write<B: Bus>(bus: &mut B, reg: u32, value: u16) -> Option<()> {
    bus.write16(PORT_DATA, value);
    bus.write16(PORT_COMMAND, (reg << 6) as u16);
    bus.until(1000, 1, |b| b.read16(PORT_COMMAND) & 1 << 3 == 0).then_some(())
}
fn change<B: Bus>(bus: &mut B, reg: u32, clear: u16, set: u16) -> Option<()> {
    let value = read(bus, reg)?;
    write(bus, reg, value & !clear | set)
}

fn set_up<B: Bus>(bus: &mut B, kind: &Kind) -> Option<()> {
    let model = read(bus, IDENTITY + 1)? >> 4 & 0x3f;
    let paged = MODELS_1116.contains(&model) || MODELS_1149.contains(&model);
    if paged {
        // Some start with the registers of another medium.
        write(bus, PAGE, 0)?;
    }
    change(bus, BASIC, 1 << 11 | 1 << 10, 0)?; // On, and connected
    // Crossed cables of any kind, polarity corrected, carrier while sending
    match model {
        MODEL_3016 => {
            change(bus, SPECIAL, 1 << 14 | 1 << 9, 0x1030)?;
            if kind.unsure() {
                change(bus, 28, 0, 1)?;
                // Calibration that the first ones do not get right
                write(bus, 29, 17)?;
                write(bus, 30, 0x3f60)?;
            }
        }
        MODEL_3082 => change(bus, SPECIAL, 0x0002, 0x0830)?,
        // The paged ones take a lower speed after three tries without success.
        _ if paged => change(bus, SPECIAL, 0x7306, 0x2860)?,
        _ => change(bus, SPECIAL, 0x0302, 0x0860)?,
    }
    if paged {
        // The side of the MAC needs power as well.
        write(bus, PAGE, 2)?;
        change(bus, SPECIAL, 0, 1 << 3)?;
        write(bus, PAGE, 0)?;
    }
    if model == MODEL_1111 {
        // The same here
        change(bus, CLOCK, 0x0f00, 0x0570)?;
    } else if MODELS_1149.contains(&model) {
        change(bus, CLOCK, 0, 0x0070)?;
    }
    // Levels on the cable that are wrong from the factory: value, place
    let levels: &[(u16, u16)] = match kind.family {
        Family::EcUltra => &[(0xaa99, 0x2011), (0xa204, 0x2002)],
        Family::Ultra2 => &[(0xaa99, 0x2011)],
        Family::Optima if kind.revision == 0 => &[(0x2800, 0x2001)],
        _ => &[],
    };
    if !levels.is_empty() {
        write(bus, PAGE, 0xff)?;
        for &(value, place) in levels {
            write(bus, 24, value)?;
            write(bus, 23, place)?;
        }
        write(bus, PAGE, 0)?;
    }
    // Only a reset applies all this.
    change(bus, BASIC, 0, 1 << 15)?;
    if !(0..100).any(|_| {
        bus.wait_us(1000);
        read(bus, BASIC).is_some_and(|v| v & 1 << 15 == 0)
    }) {
        return None;
    }
    write(bus, EVENT_MASK, 0)?;
    write(bus, OFFER, 0x01e1)?;
    if !kind.slow() {
        write(bus, OFFER_GIGABIT, 0x0300)?;
    }
    write(bus, BASIC, 0x1200)
}

pub fn start<B: Bus>(bus: &mut B, kind: &Kind) -> Result<()> {
    set_up(bus, kind).ok_or("the port does not answer")
}

pub fn link<B: Bus>(bus: &mut B, kind: &Kind) -> Option<Link> {
    // The first answer may be about the past.
    read(bus, STATUS)?;
    if read(bus, STATUS)? & 1 << 2 == 0 {
        return None;
    }
    let result = read(bus, RESULT)?;
    let speed = match result >> 14 & if kind.slow() { 1 } else { 3 } {
        0 => 10,
        1 => 100,
        2 => 1000,
        _ => return None,
    };
    (result & 1 << 11 != 0).then_some(Link { speed, full: result & 1 << 13 != 0 })
}
