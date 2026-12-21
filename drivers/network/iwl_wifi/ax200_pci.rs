// SPDX-License-Identifier: MIT
//! Explicit AX200 firmware-start diagnostic. Only a quiescent PCI function
//! with a known identity DMA domain may enter the loader.
use super::{
    ax200,
    pages::Pages,
    preflight::{self, Result, Sections},
    Radio,
};
use crate::{
    arch::x86::{acpi::AcpiInfo, pad_host::DeviceMapping, pit},
    drivers::pci,
};

struct Mmio {
    regs: DeviceMapping,
    location: (u8, u8, u8),
    command: u16,
}
impl ax200::Bus for Mmio {
    fn read(&self, reg: u32) -> u32 {
        assert!(reg < 0x2000 && reg & 3 == 0);
        unsafe { ((self.regs.base() + u64::from(reg)) as *const u32).read_volatile() }
    }
    fn write(&mut self, reg: u32, val: u32) {
        assert!(reg < 0x2000 && reg & 3 == 0);
        unsafe { ((self.regs.base() + u64::from(reg)) as *mut u32).write_volatile(val) }
    }
    fn delay(&self, us: u64) {
        let start = pit::elapsed_100ns();
        for _ in 0..us * 1000 {
            if pit::elapsed_100ns().wrapping_sub(start) >= us * 10 {
                break;
            }
            core::hint::spin_loop();
        }
    }
    fn master(&mut self, on: bool) -> bool {
        let (b, d, f) = self.location;
        let command = self.command | 0x400 | if on { 4 } else { 0 };
        pci::pci_config_write32(b, d, f, 4, u32::from(command));
        pci::pci_config_read16(b, d, f, 4) == command
    }
}

pub(super) fn run(radio: &Radio, acpi: Option<&AcpiInfo>, sections: &Sections<'_>) -> Result<()> {
    use ax200::Bus;
    let (b, d, f) = radio.location;
    let config = |off| pci::pci_config_read32(b, d, f, off);
    if radio.device != 0x2723
        || preflight::candidate(radio.device, config)? != radio.candidate
        || radio.candidate.base & 0x3fff != 0
    {
        return Err("AX200 PCI identity changed");
    }
    let command = config(4) as u16;
    if command & 4 != 0 || !super::super::dma_domain::identity_dma_available(acpi) {
        return Err("AX200 DMA busy or remapped");
    }
    // The preflight above validates the capability list. Bound a second
    // walk in case firmware or device state changed between reads.
    let mut at = config(0x34) as u8;
    for _ in 0..48 {
        if at == 0 {
            break;
        }
        if at < 64 || at & 3 != 0 {
            return Err("AX200 invalid capability");
        }
        let cap = config(at);
        match cap as u8 {
            5 if cap & (1 << 16) != 0 => return Err("AX200 MSI active"),
            0x11 if cap & (1 << 31) != 0 => return Err("AX200 MSI-X active"),
            _ => {}
        }
        at = (cap >> 8) as u8;
    }
    if at != 0 {
        return Err("AX200 capability cycle");
    }
    let regs = DeviceMapping::new(radio.candidate.base, 8192).ok_or("AX200 register aperture")?;
    let mut bus = Mmio {
        regs,
        location: radio.location,
        command,
    };
    preflight::identify(radio.candidate, |reg| bus.read(reg))?;
    if preflight::radio_blocked(|reg| bus.read(reg)) != Some(false) {
        return Err("AX200 switch blocked");
    }
    let context = ax200::Context::build(bus.read(0x28), sections, Pages::allocate)?;
    crate::serial_verbose_println!("Intel AX200: {} pinned DMA blocks", context.blocks());
    if preflight::candidate(radio.device, config)? != radio.candidate || config(4) as u16 != command
    {
        return Err("AX200 device changed during staging");
    }
    let result = ax200::diagnose(&mut bus, context);
    if config(4) as u16 == command | 0x400 {
        pci::pci_config_write32(b, d, f, 4, u32::from(command));
    }
    result
}
