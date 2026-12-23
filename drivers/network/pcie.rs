//! Registers and power of PCI Express network chips.
use super::bus::Bus;
use crate::{
    arch::x86::pit,
    drivers::pci::{self, PciDevice},
};

#[derive(Clone, Copy)]
pub(super) struct Mmio(pub u64);

impl Bus for Mmio {
    fn read8(&self, reg: u32) -> u8 {
        unsafe { ((self.0 + u64::from(reg)) as *const u8).read_volatile() }
    }
    fn read16(&self, reg: u32) -> u16 {
        unsafe { ((self.0 + u64::from(reg)) as *const u16).read_volatile() }
    }
    fn read32(&self, reg: u32) -> u32 {
        unsafe { ((self.0 + u64::from(reg)) as *const u32).read_volatile() }
    }
    fn write8(&mut self, reg: u32, value: u8) {
        unsafe { ((self.0 + u64::from(reg)) as *mut u8).write_volatile(value) }
    }
    fn write16(&mut self, reg: u32, value: u16) {
        unsafe { ((self.0 + u64::from(reg)) as *mut u16).write_volatile(value) }
    }
    fn write32(&mut self, reg: u32, value: u32) {
        unsafe { ((self.0 + u64::from(reg)) as *mut u32).write_volatile(value) }
    }
    fn wait_us(&self, us: u64) {
        let start = pit::elapsed_100ns();
        for _ in 0..us * 1000 {
            if pit::elapsed_100ns().wrapping_sub(start) >= us * 10 {
                break;
            }
            core::hint::spin_loop();
        }
    }
}

/// Address of the memory window in this slot, or `None` if it is not one.
pub(super) fn window(bars: &[u32; 6], slot: usize) -> Option<u64> {
    let low = bars[slot];
    if low & 1 != 0 || low & !0xf == 0 {
        return None;
    }
    let high = if low & 6 == 4 { u64::from(*bars.get(slot + 1)?) << 32 } else { 0 };
    Some(high | u64::from(low & !0xf))
}

/// Full power, memory access on, no sleep states on the PCI Express link:
/// consumer network chips lose frames or hang with them on many boards. The
/// result is the Device Control register, 0 without PCI Express.
pub(super) fn wake(p: &PciDevice) -> u16 {
    let mut control = 0;
    let read = |at| pci::pci_config_read32(p.bus, p.device, p.function, at);
    let write = |at, value| pci::pci_config_write32(p.bus, p.device, p.function, at, value);
    let mut at = if read(4) >> 20 & 1 == 1 { read(0x34) as u8 & 0xfc } else { 0 };
    for _ in 0..48 {
        if at < 0x40 {
            break;
        }
        let head = read(at);
        match head as u8 {
            0x01 if at <= 0xf8 && read(at + 4) & 3 != 0 => {
                write(at + 4, read(at + 4) & !0x8003);
                pit::delay_ms(10);
            }
            0x10 if at <= 0xe8 => {
                control = read(at + 8) as u16;
                write(at + 0x10, read(at + 0x10) & 0xffff & !0x0103);
            }
            _ => {}
        }
        at = (head >> 8) as u8 & 0xfc;
    }
    write(4, read(4) & 0xffff & !0x400 | 0x06);
    control
}
