//! Intel PCIe WLAN identification. Keep the primary Ethernet path and
//! the Wi-Fi radio slot unchanged until firmware ALIVE and real TX/RX.
mod preflight;

use crate::drivers::{
    firmware::File,
    pci::{self, PciDevice},
};
use crate::memory::{address::PhysAddr, virtual_mem};
use crate::sync::spinlock::Spinlock;
use alloc::{boxed::Box, vec::Vec};
use preflight::{Family, Layout};

type Location = (u8, u8, u8);
static PENDING: Spinlock<Vec<Family>> = Spinlock::new(Vec::new());
static PROBED: Spinlock<Vec<Location>> = Spinlock::new(Vec::new());

fn identify(p: &PciDevice) -> preflight::Result<Family> {
    let config = |at| pci::pci_config_read32(p.bus, p.device, p.function, at);
    let chip = preflight::candidate(p.device_id, config)?;
    if chip.revision != p.revision_id
        || config(0x10) != p.bars[0]
        || (p.bars[0] & 4 != 0 && config(0x14) != p.bars[1])
    {
        return Err("PCI configuration changed");
    }
    let base = virtual_mem::map_mmio(PhysAddr::new(chip.base), 1)
        .ok_or("CSR mapping unavailable")?
        .as_u64();
    preflight::identify(chip, |reg| {
        // Only aligned read-only CSR identity offsets in this single page.
        debug_assert!(matches!(reg, 0x28 | 0x9c));
        unsafe { core::ptr::read_volatile((base + u64::from(reg)) as *const u32) }
    })
}

pub fn probe(p: &PciDevice) -> Option<Box<dyn crate::drivers::hal::Driver>> {
    if p.vendor_id != 0x8086
        || p.class_code != 2
        || p.subclass != 0x80
        || !matches!(p.device_id, 0x2723 | 0x2526)
    {
        return None;
    }
    let location = (p.bus, p.device, p.function);
    {
        // Both vendor and generic class matches can reach this probe.
        let mut seen = PROBED.lock();
        if seen.contains(&location) || seen.len() >= 8 {
            return None;
        }
        seen.push(location);
    }
    match identify(p) {
        Ok(family) => PENDING.lock().push(family),
        Err(why) => crate::serial_verbose_println!(
            "Intel WLAN {:04x}: {}, radio inactive",
            p.device_id,
            why
        ),
    }
    None
}

fn check_image(family: Family) -> preflight::Result<Layout> {
    let name = family.file().0;
    let path = alloc::format!("/System/Drivers/wifi/{}", name);
    let f = File::open(&path).ok_or("firmware missing")?;
    if f.size != family.bytes() {
        return Err("unexpected file size");
    }
    let bytes = f.contents(family.bytes()).ok_or("firmware read failed")?;
    preflight::verify(family, &bytes)
}

/// Run once, after mounting the root filesystem. No lock is held for file
/// I/O or hashing. Never keep a firmware allocation alive after inspection.
pub(crate) fn inspect_installed() {
    let pending = core::mem::take(&mut *PENDING.lock());
    for family in pending {
        let filename = family.file().0;
        match check_image(family) {
            Ok(plan) => {
                crate::serial_println!(
                    "Intel WLAN {:?}: {} matches packaged digest, API {}, CPU sections {}/{} ({}+{} bytes), paging {} + CSS {} bytes, radio inactive",
                    family, filename, plan.image.api, plan.image.cpu_sections[0],
                    plan.image.cpu_sections[1], plan.cpu_bytes[0], plan.cpu_bytes[1],
                    plan.paging_bytes, plan.paging_css_bytes
                );
            }
            Err(why) => {
                crate::serial_println!(
                    "Intel WLAN {:?}: {} {}, radio inactive",
                    family,
                    filename,
                    why
                );
            }
        }
    }
}
