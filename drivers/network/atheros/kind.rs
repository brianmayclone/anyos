//! Both generations behind one face
use super::{
    bus::{Bus, Result},
    chip::{Bases, Chip, Link, TX_DONE, TX_NEXT},
    early::Early,
};

#[derive(Clone, Copy)]
pub enum Kind {
    Later(Chip),
    Early(Early),
}
use Kind::{Early as Old, Later};

impl Kind {
    pub fn start<B: Bus>(&self, bus: &mut B, rings: &Bases) -> Result<[u8; 6]> {
        match self {
            Later(chip) => chip.start(bus, rings),
            Old(chip) => chip.start(bus, rings),
        }
    }
    pub fn set_up<B: Bus>(&self, bus: &mut B, mac: [u8; 6], rings: &Bases) -> Result<()> {
        match self {
            Later(chip) => chip.set_up(bus, mac, rings),
            Old(chip) => chip.set_up(bus, mac, rings),
        }
    }
    pub fn stop<B: Bus>(&self, bus: &mut B) -> Result<()> {
        match self {
            Later(chip) => chip.stop(bus),
            Old(chip) => chip.stop(bus),
        }
    }
    pub fn link<B: Bus>(&self, bus: &mut B) -> Option<Link> {
        match self {
            Later(chip) => chip.link(bus),
            Old(chip) => chip.link(bus),
        }
    }
    pub fn follow<B: Bus>(&self, bus: &mut B, link: Option<Link>) -> Result<()> {
        match self {
            Later(chip) => chip.follow(bus, link),
            Old(chip) => chip.follow(bus, link),
        }
    }
    /// New end of the queue for sending
    pub fn send<B: Bus>(&self, bus: &mut B, next: u16) {
        match self {
            Later(_) => bus.write16(TX_NEXT, next),
            Old(chip) => chip.send(bus, next),
        }
    }
    /// How far the chip has sent
    pub fn sent<B: Bus>(&self, bus: &B) -> u16 {
        match self {
            Later(_) => bus.read16(TX_DONE),
            Old(chip) => chip.sent(bus),
        }
    }
}
