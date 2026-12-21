//! Keep the Intel panel on its firmware mode. Plane surface registers are
//! GPU addresses. They cannot stand in for the CPU-visible framebuffer.
//! Keep pitch, ownership and the full physical address supplied at boot.
use crate::drivers::pci::PciDevice;
use alloc::boxed::Box;
#[cfg(target_arch = "x86_64")]
#[path = "blt.rs"]
mod blt;

/// A render-only adapter may have no connection to the panel. Require
/// explicit GOP ownership before the HAL tries a non-VGA display.
pub fn owns_non_vga_display(pci: &PciDevice) -> bool {
    pci.vendor_id == 0x8086
        && pci.class_code == 3
        && matches!(pci.subclass, 0x02 | 0x80)
        && crate::drivers::framebuffer::info().and_then(|fb| fb.gop_owner)
            == Some((pci.bus, pci.device, pci.function))
}

pub fn init_and_register(pci: &PciDevice) -> bool {
    pci.vendor_id == 0x8086
        && (pci.subclass == 0 || owns_non_vga_display(pci))
        && super::firmware::register(pci, "Intel firmware framebuffer", "intel", "Intel")
}

pub fn probe(pci: &PciDevice) -> Option<Box<dyn crate::drivers::hal::Driver>> {
    if init_and_register(pci) {
        super::create_hal_driver("Intel firmware display")
    } else {
        None
    }
}
