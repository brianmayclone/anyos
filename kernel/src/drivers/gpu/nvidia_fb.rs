//! NVIDIA firmware scanout. Engine support is advertised only after a
//! matching vendor driver attaches a native compute queue.
use crate::drivers::pci::PciDevice;
use alloc::boxed::Box;

#[cfg(target_arch = "x86_64")]
use super::native;

#[cfg(target_arch = "x86_64")]
#[path = "../../../../drivers/gpu/nvidia/identity.rs"]
pub(crate) mod identity;

#[cfg(all(target_arch = "x86_64", not(test)))]
#[path = "../../../../drivers/gpu/nvidia/gp108.rs"]
pub(crate) mod gp108;

#[cfg(target_arch = "x86_64")]
#[path = "../../../../drivers/gpu/nvidia/mod.rs"]
pub(crate) mod compute;

#[cfg(target_arch = "x86_64")]
#[path = "../../../../drivers/gpu/nvidia/gsp.rs"]
pub(crate) mod gsp;

#[cfg(all(target_arch = "x86_64", not(test)))]
use super::video::nvenc::rpc;

#[cfg(all(target_arch = "x86_64", not(test)))]
#[path = "../../../../drivers/gpu/nvidia/fsp.rs"]
mod fsp;

#[cfg(all(target_arch = "x86_64", not(test)))]
#[path = "../../../../drivers/gpu/nvidia/stage.rs"]
pub(crate) mod stage;

#[cfg(all(target_arch = "x86_64", not(test)))]
mod bootstrap;
#[cfg(all(target_arch = "x86_64", not(test)))]
pub(crate) use bootstrap::{probe_gsp, runtime, stage_gsp};

/// Only the GPU resource manager may hand us a live, isolated channel.
/// A firmware scanout alone cannot be used to discover any of its mappings.
#[cfg(target_arch = "x86_64")]
pub(crate) fn attach_compute(
    gpu: &mut dyn super::GpuDriver,
    channel: Box<dyn compute::ChannelLease>,
) -> bool {
    let info = gpu.compute_info();
    if gpu.driver_type_name() != "nvidia"
        || info.caps & libgpu_abi::NATIVE_OPS != 0
        || info.flags & libgpu_abi::INFO_PCI == 0
    {
        return false;
    }
    let adapter = native::Adapter {
        pci_id: info.pci_id,
        location: info.location,
    };
    compute::verified(adapter, channel).is_some_and(|engine| gpu.attach_compute(engine))
}

/// Consume a second private RM lease. Glass::open checks the compositor
/// probe before enabling this capability on the active adapter.
#[cfg(target_arch = "x86_64")]
pub(crate) fn attach_glass(
    gpu: &mut dyn super::GpuDriver,
    channel: Box<dyn compute::ChannelLease>,
) -> bool {
    let info = gpu.compute_info();
    if gpu.driver_type_name() != "nvidia"
        || info.caps & libgpu_abi::GPU_COMPUTE_GLASS != 0
        || info.flags & libgpu_abi::INFO_PCI == 0
    {
        return false;
    }
    let adapter = native::Adapter {
        pci_id: info.pci_id,
        location: info.location,
    };
    compute::glass::Glass::open(adapter, channel)
        .is_some_and(|engine| gpu.attach_glass(Box::new(engine)))
}

#[cfg(all(target_arch = "x86_64", not(test)))]
#[path = "../../../../drivers/gpu/nvidia/channel.rs"]
pub(crate) mod channel;

/// Only call after a successful GSP-RM boot with a private TSG on the
/// active function. Do not send RM commands to a secondary adapter.
#[cfg(all(target_arch = "x86_64", not(test)))]
pub(crate) fn attach_glass_rm<O: channel::Owner>(gpu: &mut dyn super::GpuDriver, owner: O) -> bool {
    let info = gpu.compute_info();
    if gpu.driver_type_name() != "nvidia"
        || info.caps & libgpu_abi::GPU_COMPUTE_GLASS != 0
        || info.flags & libgpu_abi::INFO_PCI == 0
    {
        return false;
    }
    let adapter = native::Adapter { pci_id: info.pci_id, location: info.location };
    channel::open_glass(adapter, owner).is_some_and(|lease| attach_glass(gpu, lease))
}

/// An NVENC channel must be allocated by the local resource manager.
/// It is independent of the GEMV channel and the firmware framebuffer.
#[cfg(all(target_arch = "x86_64", not(test)))]
pub(crate) fn attach_video<O, F>(
    pci: &PciDevice,
    max: libgpu_abi::encode::Shape,
    mut acquire: F,
) -> bool
where
    O: super::video::nvenc_queue::Owner,
    F: FnMut() -> Option<O> + Send + 'static,
{
    let device = pci.device_id;
    super::video::attach_nvenc(pci, max, move || {
        super::video::nvenc_queue::Mapped::new(acquire()?, device).ok()
    })
}

pub fn init_and_register(pci: &PciDevice) -> bool {
    pci.vendor_id == 0x10DE
        && super::firmware::register(pci, "NVIDIA firmware framebuffer", "nvidia", "NVIDIA")
}

pub fn probe(pci: &PciDevice) -> Option<Box<dyn crate::drivers::hal::Driver>> {
    if init_and_register(pci) {
        super::create_hal_driver("NVIDIA firmware display")
    } else {
        None
    }
}
