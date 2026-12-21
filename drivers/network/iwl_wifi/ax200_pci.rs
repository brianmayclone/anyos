// SPDX-License-Identifier: MIT
//! Explicit Intel Wi-Fi 6 firmware-start diagnostic. Only a quiescent PCI function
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
    radio: Radio,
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
        let (b, d, f) = self.radio.location;
        if on {
            let config = |off| pci::pci_config_read32(b, d, f, off);
            if config(4) as u16 != self.command | 0x400
                || preflight::loader_candidate(self.radio.device, config)
                    != Ok(self.radio.candidate)
                || preflight::identify(self.radio.candidate, |reg| self.read(reg))
                    != Ok(self.radio.family)
                || preflight::radio_blocked(|reg| self.read(reg)) != Some(false)
            {
                return false;
            }
        }
        let command = self.command | 0x400 | if on { 4 } else { 0 };
        pci::pci_config_write32(b, d, f, 4, u32::from(command));
        pci::pci_config_read16(b, d, f, 4) == command
    }
}

pub(super) fn run(
    radio: &Radio,
    acpi: Option<&AcpiInfo>,
    sections: &Sections<'_>,
    extra: Option<(&[u8], &[u8])>,
) -> Result<Option<ax200::Info>> {
    use ax200::Bus;
    let (b, d, f) = radio.location;
    let config = |off| pci::pci_config_read32(b, d, f, off);
    if preflight::loader_candidate(radio.device, config)? != radio.candidate
        || matches!(
            radio.family,
            preflight::Family::Ax210 | preflight::Family::Ax211
        ) != extra.is_some()
    {
        return Err("Intel WLAN PCI identity or loader changed");
    }
    let command = config(4) as u16;
    if command & 4 != 0 || !super::super::dma_domain::identity_dma_available(acpi) {
        return Err("Intel WLAN DMA busy or remapped");
    }
    let regs =
        DeviceMapping::new(radio.candidate.base, 8192).ok_or("Intel WLAN register aperture")?;
    let mut bus = Mmio {
        regs,
        radio: *radio,
        command,
    };
    preflight::identify(radio.candidate, |reg| bus.read(reg))?;
    if preflight::radio_blocked(|reg| bus.read(reg)) != Some(false) {
        return Err("Intel WLAN switch blocked");
    }
    let revision = bus.read(0x28);
    if (revision == 0x351) != (radio.family == preflight::Family::Ax201) {
        return Err("Intel WLAN transport changed");
    }
    let context = match extra {
        Some(boot) => ax200::Context::prepare(revision, sections, Some(boot), Pages::allocate)?,
        None => ax200::Context::build(revision, sections, Pages::allocate)?,
    };
    crate::serial_verbose_println!("Intel WLAN: {} pinned DMA blocks", context.blocks());
    if preflight::loader_candidate(radio.device, config)? != radio.candidate
        || config(4) as u16 != command
    {
        return Err("Intel WLAN device changed during staging");
    }
    preflight::identify(radio.candidate, |reg| bus.read(reg))?;
    if !super::super::dma_domain::identity_dma_available(acpi) {
        return Err("Intel WLAN DMA remapping changed during staging");
    }
    // Mask INTx before the first reset, not just at bus-master enable.
    let result = if bus.master(false) {
        ax200::diagnose(&mut bus, context)
    } else {
        Err("Intel WLAN INTx masking failed")
    };
    if config(4) as u16 == command | 0x400 {
        pci::pci_config_write32(b, d, f, 4, u32::from(command));
    }
    result
}
