//! The port at an nForce chip, which comes from several makers
use super::{chip::Chip, registers::*};
use crate::drivers::network::bus::Bus;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Link {
    pub speed: u16,
    pub full: bool,
    /// The partner has negotiated.
    pub agreed: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Port {
    pub address: u32,
    maker: u16,
    model: u16,
    pub gigabit: bool,
}

const BASIC: u32 = 0;
const STATUS: u32 = 1;
const IDENTITY: u32 = 2;
const OFFER: u32 = 4;
const PARTNER: u32 = 5;
const EXPANSION: u32 = 6;
const OFFER_GIGABIT: u32 = 9;
const PARTNER_GIGABIT: u32 = 10;
const PAGE: u32 = 31;

const RESTART: u16 = 1 << 12 | 1 << 9;
const MARVELL: u16 = 0x5043;
const REALTEK: u16 = 0x0732;
/// Some do not tell the whole number.
const REALTEK_SHORT: u16 = 0x0020;
const E3016: u16 = 0x22;
const RTL8211: u16 = 0x11;
const RTL8201: u16 = 0x20;

/// Value of the speed register. Without a link it waits at 10 Mbit/s.
pub fn word(link: Option<Link>) -> u32 {
    1 << 16 | match link.map(|l| l.speed) { Some(1000) => 50, Some(100) => 100, _ => 1000 }
}

fn command<B: Bus>(bus: &mut B, address: u32, reg: u32, value: Option<u16>) -> Option<u16> {
    bus.write32(PORT_EVENTS, 7);
    if bus.read32(PORT_COMMAND) & PORT_BUSY != 0 {
        bus.write32(PORT_COMMAND, PORT_BUSY);
        bus.wait_us(50);
    }
    if let Some(value) = value {
        bus.write32(PORT_DATA, value.into());
    }
    bus.write32(PORT_COMMAND, address << 5 | reg | u32::from(value.is_some()) << 10);
    if !bus.until(1000, 10, |b| b.read32(PORT_COMMAND) & PORT_BUSY == 0) {
        return None;
    }
    match value {
        Some(value) => Some(value),
        None if bus.read32(PORT_EVENTS) & 1 != 0 => None,
        None => Some(bus.read32(PORT_DATA) as u16),
    }
}

impl Port {
    fn read<B: Bus>(&self, bus: &mut B, reg: u32) -> Option<u16> {
        command(bus, self.address, reg, None)
    }
    fn write<B: Bus>(&self, bus: &mut B, reg: u32, value: u16) -> Option<()> {
        command(bus, self.address, reg, Some(value)).map(|_| ())
    }
    fn change<B: Bus>(&self, bus: &mut B, reg: u32, clear: u16, set: u16) -> Option<()> {
        let value = self.read(bus, reg)?;
        self.write(bus, reg, value & !clear | set)
    }
}

pub fn find<B: Bus>(bus: &mut B) -> Option<Port> {
    // 0 is the address for all, so it comes last.
    (1..=32).map(|i| i & 31).find_map(|address| {
        let mut id = [0; 2];
        for (half, reg) in id.iter_mut().zip(IDENTITY..) {
            *half = command(bus, address, reg, None).filter(|v| *v != u16::MAX)?;
        }
        if id == [0; 2] {
            return None;
        }
        let maker = match (id[0] & 0x3ff) << 6 | id[1] >> 10 {
            REALTEK_SHORT => REALTEK,
            other => other,
        };
        let status = command(bus, address, STATUS, None)?;
        Some(Port { address, maker, model: id[1] >> 4 & 0x3f, gigabit: status & 1 << 8 != 0 })
    })
}

/// Corrections before the reset, some of which it takes back
fn correct<B: Bus>(bus: &mut B, chip: &Chip) -> Option<()> {
    let port = &chip.port;
    match (port.maker, port.model) {
        (MARVELL, E3016) => port.change(bus, 28, 0x0300, 0),
        (REALTEK, RTL8211) if port.read(bus, 23)? & 1 == 0 => {
            let steps = [(PAGE, 0), (25, 0x8e00), (PAGE, 1), (19, 0xad17), (20, 0xfb54), (24, 0xf5c7), (PAGE, 0)];
            steps.into_iter().try_for_each(|(reg, value)| port.write(bus, reg, value))
        }
        (REALTEK, RTL8201) if chip.kind.helps_8201 => port.change(bus, 17, 0, 0x1000),
        _ => Some(()),
    }
}

pub fn set_up<B: Bus>(bus: &mut B, chip: &Chip) -> Option<()> {
    let port = &chip.port;
    let realtek = |model| port.maker == REALTEK && port.model == model;
    port.change(bus, BASIC, 1 << 11 | 1 << 10, 0)?; // On, and connected
    let by_wire = realtek(RTL8211) && port.read(bus, 23)? & 1 == 1;
    if by_wire {
        // This one only starts well after a reset from outside.
        for (clear, set) in [(0, 4), (4, 0)] {
            bus.change32(POWER_2, clear, set);
            bus.wait_us(25_000);
        }
        port.change(bus, 17, 0, 8)?;
        port.write(bus, PAGE, 5)?;
        port.change(bus, 1, 0, 0x0200)?;
        port.write(bus, PAGE, 0)?;
    } else {
        correct(bus, chip)?;
    }
    // All speeds, but no pauses: a stopped sender would not survive them.
    port.change(bus, OFFER, 0x0c00, 0x01e1)?;
    if port.gigabit {
        let wired = bus.read32(PORT_KIND) & RGMII != 0;
        port.change(bus, OFFER_GIGABIT, 0x0300, u16::from(wired) << 9)?;
    }
    if !by_wire {
        port.change(bus, BASIC, 0, 1 << 15 | 1 << 12)?;
        bus.wait_us(500_000);
        let mut ready = false;
        for _ in 0..100 {
            ready = port.read(bus, BASIC).is_some_and(|v| v & 1 << 15 == 0);
            if ready {
                break;
            }
            bus.wait_us(10_000);
        }
        if !ready {
            return None;
        }
        correct(bus, chip)?;
        if realtek(RTL8201) {
            // Its search for crossed cables loses the link.
            port.write(bus, PAGE, 1)?;
            port.change(bus, 25, 3, 1)?;
            port.write(bus, PAGE, 0)?;
        }
        port.change(bus, OFFER, 0x0c00, 0x01e1)?;
    }
    port.change(bus, BASIC, 0, RESTART)
}

pub fn link<B: Bus>(bus: &mut B, port: &Port) -> Option<Link> {
    // The first answer tells what was before.
    port.read(bus, STATUS)?;
    let status = port.read(bus, STATUS)?;
    if status == u16::MAX || status & 1 << 2 == 0 || status & 1 << 5 == 0 {
        return None;
    }
    let agreed = port.read(bus, EXPANSION)? & 1 != 0;
    if port.gigabit {
        let (ours, theirs) = (port.read(bus, OFFER_GIGABIT)?, port.read(bus, PARTNER_GIGABIT)?);
        if ours & 1 << 9 != 0 && theirs & 1 << 11 != 0 {
            return Some(Link { speed: 1000, full: true, agreed });
        }
    }
    let both = port.read(bus, OFFER)? & port.read(bus, PARTNER)?;
    let (speed, full) = match both {
        v if v & 1 << 8 != 0 => (100, true),
        v if v & 1 << 7 != 0 => (100, false),
        v if v & 1 << 6 != 0 => (10, true),
        _ => (10, false),
    };
    Some(Link { speed, full, agreed })
}
