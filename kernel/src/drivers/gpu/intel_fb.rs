//! Keep the Intel panel on its firmware mode. Plane surface registers are
//! GPU addresses. They cannot stand in for the CPU-visible framebuffer.
//! Keep pitch, ownership and the full physical address supplied at boot.
use crate::drivers::pci::PciDevice;
use alloc::boxed::Box;

pub fn init_and_register(pci: &PciDevice) -> bool {
    pci.vendor_id == 0x8086
        && super::firmware::register(pci, "Intel firmware framebuffer", "intel", "Intel")
}

pub fn probe(pci: &PciDevice) -> Option<Box<dyn crate::drivers::hal::Driver>> {
    if init_and_register(pci) {
        super::create_hal_driver("Intel firmware display")
    } else {
        None
    }
}
