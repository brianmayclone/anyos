//! AMD/ATI firmware scanout. Engine support is advertised only after a
//! matching vendor driver attaches a native compute queue.
use crate::drivers::pci::PciDevice;
use alloc::boxed::Box;

#[path = "amd_rv100.rs"]
mod rv100;

use super::native;

#[path = "../../../../drivers/gpu/amd/mod.rs"]
pub(crate) mod compute;

/// Called by a device manager with a provisioned AQL queue. Firmware
/// scanout and the fixed-function RV100 engine never imply compute support.
pub(crate) fn attach_compute(
    gpu: &mut dyn super::GpuDriver,
    lease: Box<dyn compute::AqlLease>,
) -> bool {
    let info = gpu.compute_info();
    if gpu.driver_type_name() != "amd" || info.caps != 0 || info.flags & libgpu_abi::INFO_PCI == 0 {
        return false;
    }
    let adapter = native::Adapter {
        pci_id: info.pci_id,
        location: info.location,
    };
    compute::verified(adapter, lease).is_some_and(|engine| gpu.attach_compute(engine))
}

pub fn init_and_register(pci: &PciDevice) -> bool {
    pci.vendor_id == 0x1002
        && super::firmware::register_2d(
            pci,
            "AMD/ATI firmware framebuffer",
            "amd",
            "AMD/ATI",
            rv100::probe,
        )
}

pub fn probe(pci: &PciDevice) -> Option<Box<dyn crate::drivers::hal::Driver>> {
    if init_and_register(pci) {
        super::create_hal_driver("AMD/ATI firmware display")
    } else {
        None
    }
}
