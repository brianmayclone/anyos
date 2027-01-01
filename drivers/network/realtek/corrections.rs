//! Which corrections of the maker belong to which chip, and how their steps
//! reach the registers. Only the chips from the 8168G on, whose port has wide
//! addresses. The older ones need more settings with their files.
use super::{
    bus::{Bus, Result},
    patch::{Patch, Target, Unit},
};

const MAC: u32 = 0xb0;
const PORT: u32 = 0xb8;
const BUSY: u32 = 1 << 31;
/// The usual registers of a port
const COMMON: u32 = 0xa400;

/// `slow` is a chip without gigabit, which shares its version with another.
pub fn file(version: u32, slow: bool) -> Option<&'static str> {
    Some(match (version >> 20 & 0x7cf, slow) {
        (0x4c0, _) => "rtl8168g-2.fw",
        (0x509, false) => "rtl8168g-3.fw",
        (0x509, true) => "rtl8106e-2.fw",
        (0x5c8, _) => "rtl8411-2.fw",
        (0x541 | 0x6c0, false) => "rtl8168h-2.fw",
        (0x541, true) => "rtl8107e-2.fw",
        (0x54a, _) => "rtl8168fp-3.fw",
        (0x609, _) => "rtl8125a-3.fw",
        (0x641, _) => "rtl8125b-2.fw",
        (0x681, _) => "rtl8125bp-2.fw",
        (0x688, _) => "rtl8125d-1.fw",
        (0x689, _) => "rtl8125d-2.fw",
        (0x649, _) => "rtl8126a-2.fw",
        (0x64a, _) => "rtl8126a-3.fw",
        (0x6c9, _) => "rtl8127a-1.fw",
        _ => return None,
    })
}

struct Registers<'a, B> {
    bus: &'a mut B,
    /// Set through register 31, for both units
    page: u32,
    failed: bool,
}

impl<B: Bus> Registers<'_, B> {
    fn at(&mut self, unit: Unit, reg: u16) -> Option<u32> {
        let reg = u32::from(reg);
        let at = match unit {
            Unit::Mac => Some(self.page + reg),
            Unit::Port if self.page == COMMON => Some(COMMON + reg * 2),
            Unit::Port => reg.checked_sub(16).map(|reg| self.page + reg * 2),
        };
        let at = at.filter(|at| at & !0xfffe == 0);
        self.failed |= at.is_none();
        at
    }
}
impl<B: Bus> Target for Registers<'_, B> {
    fn read(&mut self, unit: Unit, reg: u16) -> u16 {
        if reg == 31 {
            return if self.page == COMMON { 0 } else { (self.page >> 4) as u16 };
        }
        let Some(at) = self.at(unit, reg) else { return 0 };
        let window = if unit == Unit::Mac { MAC } else { PORT };
        self.bus.write32(window, at << 15);
        if unit == Unit::Port && !self.bus.until(200, 10, |b| b.read32(PORT) & BUSY != 0) {
            self.failed = true;
        }
        self.bus.read32(window) as u16
    }
    fn write(&mut self, unit: Unit, reg: u16, value: u16) {
        if reg == 31 {
            self.page = if unit == Unit::Port && value == 0 { COMMON } else { u32::from(value) << 4 };
            return;
        }
        let Some(at) = self.at(unit, reg) else { return };
        let window = if unit == Unit::Mac { MAC } else { PORT };
        self.bus.write32(window, BUSY | at << 15 | u32::from(value));
        if unit == Unit::Port && !self.bus.until(200, 10, |b| b.read32(PORT) & BUSY == 0) {
            self.failed = true;
        }
    }
    fn wait_ms(&mut self, ms: u16) {
        self.bus.wait_us(u64::from(ms) * 1000);
    }
    fn failed(&self) -> bool {
        self.failed
    }
}

/// With the engines off. The chip must be started again afterwards, also if
/// this fails: then the port is reset and works with what it has.
pub fn apply<B: Bus>(bus: &mut B, patch: &Patch) -> Result<()> {
    let mut registers = Registers { bus, page: COMMON, failed: false };
    let failed = !patch.apply(&mut registers);
    registers.page = COMMON;
    if failed {
        registers.write(Unit::Port, 0, 0x9200);
    }
    for _ in 0..600 {
        if registers.read(Unit::Port, 0) & 0x8000 == 0 {
            return if failed { Err("the port did not take the corrections") } else { Ok(()) };
        }
        registers.wait_ms(1);
    }
    Err("the port does not come back")
}
