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
    if gpu.driver_type_name() != "amd"
        || info.caps & libgpu_abi::NATIVE_OPS != 0
        || info.flags & libgpu_abi::INFO_PCI == 0
    {
        return false;
    }
    let adapter = native::Adapter {
        pci_id: info.pci_id,
        location: info.location,
    };
    #[cfg(all(target_arch = "x86_64", not(test)))]
    if adapter.pci_id != 0x13c01002
        && !boot::queue_device(adapter).is_some_and(|chip| chip.matches(lease.binding()))
    {
        return false;
    }
    compute::verified(adapter, lease).is_some_and(|engine| gpu.attach_compute(engine))
}

#[cfg(all(target_arch = "x86_64", not(test)))]
mod boot;
#[cfg(all(target_arch = "x86_64", not(test)))]
#[path = "amd_fb/compute.rs"]
pub(crate) mod granite;
#[cfg(all(target_arch = "x86_64", not(test)))]
pub(crate) use boot::{boot_video, inventory, load_graphics, probe_inventory, stage_vcn, GraphicsAuthority};

/// Build only the v10 image for a GC 10.3 card with matching MEC.
#[cfg(all(target_arch = "x86_64", not(test)))]
pub(crate) fn prepare_gfx103_glass(
    arena: &mut [u8],
    resources: compute::glass_queue::Resources,
) -> Result<(compute::Binding, u64), compute::glass_queue::Error> {
    let device=boot::queue_device(resources.adapter).ok_or(compute::glass_queue::Error::Device)?;
    compute::gfx1036::queue::prepare_glass(arena, device, resources)
}

/// Prepare a single unpublished graphics queue for an assigned PCI
/// function. No firmware or BAR operation is authorized by this step.
#[cfg(all(target_arch = "x86_64", not(test)))]
pub(crate) fn prepare_gfx11_glass(
    arena: &mut [u8],
    resources: compute::glass_queue::Resources,
    vmid: u8,
    context: compute::gfx11::mes::Context,
) -> Result<compute::gfx11::mes::Queue, compute::glass_queue::Error> {
    let device = boot::queue_device(resources.adapter).ok_or(compute::glass_queue::Error::Device)?;
    compute::gfx11::mes::Queue::prepare(arena, device, resources, vmid, context)
}

/// A dedicated queue keeps graphics and GEMV lifetimes independent.
/// Probe the exact Glassy shader before publishing its capability.
pub(crate) fn attach_glass(
    gpu: &mut dyn super::GpuDriver,
    lease: Box<dyn compute::AqlLease>,
) -> bool {
    let info = gpu.compute_info();
    if gpu.driver_type_name() != "amd"
        || info.caps & libgpu_abi::GPU_COMPUTE_GLASS != 0
        || info.flags & (libgpu_abi::INFO_PCI | libgpu_abi::INFO_VIRTUAL) != libgpu_abi::INFO_PCI
    {
        return false;
    }
    let adapter = native::Adapter {
        pci_id: info.pci_id,
        location: info.location,
    };
    #[cfg(all(target_arch = "x86_64", not(test)))]
    if adapter.pci_id != 0x13c01002
        && !boot::queue_device(adapter).is_some_and(|chip| chip.matches(lease.binding()))
    {
        return false;
    }
    compute::glass::verified(adapter, lease).is_some_and(|engine| gpu.attach_glass(engine))
}

/// Bind a provisioned VCN engine separately from compute and scanout.
/// Each open (including the readiness probe) gets a fresh ring lease.
#[cfg(all(target_arch = "x86_64", not(test)))]
pub(crate) fn attach_video<O, F>(
    pci: &PciDevice,
    max: libgpu_abi::encode::Shape,
    mut acquire: F,
) -> bool
where
    O: super::video::vcn_queue::Owner + 'static,
    F: FnMut() -> Option<O> + Send + 'static,
{
    super::video::attach_vcn(pci, max, move || {
        acquire().map(super::video::vcn_queue::Mapped::queue)
    })
}

pub fn init_and_register(pci: &PciDevice) -> bool {
    pci.vendor_id == 0x1002
        && super::firmware::register_2d(
            pci,
            compute::radeon::family(pci.device_id)
                .map_or("AMD/ATI firmware framebuffer", |family| family.name),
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
