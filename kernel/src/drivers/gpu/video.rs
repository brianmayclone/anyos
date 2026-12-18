//! Native hardware video API. Devices are independent of the adapter doing
//! scanout. A vendor factory must produce a separate DMA lease per stream.
use crate::{drivers::pci::PciDevice, sync::mutex::Mutex};
use alloc::boxed::Box;
use libgpu_abi::{
    encode::*,
    video::{Caps, REQUIRED},
};

#[cfg(not(test))]
pub(crate) mod boot_layout;
#[cfg(not(test))]
pub(crate) mod dma;
#[cfg(not(test))]
pub(crate) mod handoff;
#[cfg(not(test))]
pub(crate) use crate::drivers::firmware as file;
#[path = "../../../../drivers/gpu/nvidia/encode.rs"]
pub(crate) mod nvenc;
pub(crate) mod nvenc_queue;
pub(crate) mod gsp_queue;
#[cfg(not(test))]
pub(crate) mod probe;
mod sessions;
#[cfg(not(test))]
mod vfct;
#[path = "../../../../drivers/gpu/amd/vcn.rs"]
pub(crate) mod vcn;
pub(crate) mod vcn_queue;

static ENGINES: Mutex<sessions::Registry> = Mutex::new(sessions::Registry::new());

fn identify(pci: &PciDevice) -> Info {
    let backend = match pci.vendor_id {
        0x1002 if vcn::supports(pci.device_id) => BACKEND_VCN,
        0x10de if nvenc::supports(pci.device_id) => BACKEND_NVENC,
        _ => BACKEND_NONE,
    };
    Info {
        backend,
        pci_id: pci.vendor_id as u32 | ((pci.device_id as u32) << 16),
        location: u32::from_le_bytes([pci.bus, pci.device, pci.function, pci.revision_id]),
        caps: Caps::default(),
        checks: 0,
    }
}

pub fn adapter(index: u32) -> Option<Info> {
    if index >= MAX_ADAPTERS {
        return None;
    }
    let devices = crate::drivers::pci::devices();
    let pci = devices
        .iter()
        .filter(|d| d.class_code == 3)
        .nth(index as usize)?;
    let mut info = identify(pci);
    #[cfg(not(test))]
    {
        info.checks = probe::status(info);
    }
    info.caps = ENGINES.lock().caps(info.pci_id, info.location);
    Some(info)
}

// Both engines have the same lifetime and failure rules, but completely
// different firmware packet formats and address-space setup.
macro_rules! bind_encoder {
    ($module:ident, $attach:ident, $kind:ident) => {
        impl<Q: $module::Queue + Send + 'static> sessions::Codec for $module::Encoder<Q> {
            fn submit(
                &mut self,
                pixels: &[u32],
                stride: usize,
                key: bool,
                out: &mut [u8],
            ) -> Option<usize> {
                self.encode(pixels, stride, key, out).ok()
            }
        }

        /// Called by the PCI device owner only after initializing the
        /// firmware and isolating the video engine from graphics queues.
        pub(crate) fn $attach<Q, F>(pci: &PciDevice, max: Shape, mut acquire: F) -> bool
        where
            Q: $module::Queue + Send + 'static,
            F: FnMut() -> Option<Q> + Send + 'static,
        {
            let mut info = identify(pci);
            if pci.class_code != 3 || info.backend != $kind {
                return false;
            }
            info.caps = Caps {
                flags: REQUIRED,
                max_width: max.width as u32,
                max_height: max.height as u32,
            };
            ENGINES.lock().attach(
                info,
                Box::new(move |shape| {
                    let queue = acquire()?;
                    let encoder = $module::Encoder::new(queue, shape.width, shape.height).ok()?;
                    Some(Box::new(encoder) as Box<dyn sessions::Codec>)
                }),
            )
        }
    };
}

bind_encoder!(vcn, attach_vcn, BACKEND_VCN);
bind_encoder!(nvenc, attach_nvenc, BACKEND_NVENC);

pub(crate) fn open(owner: u64, location: u32, shape: Shape) -> Option<u32> {
    let id = ENGINES.lock().open(owner, location, shape)?;
    super::register_3d_owner(owner);
    Some(id)
}

pub(crate) fn close(owner: u64, id: u32) -> bool {
    ENGINES.lock().close(owner, id)
}

pub(super) fn release(owner: u64) {
    ENGINES.lock().release(owner);
}

pub(crate) fn submit(
    owner: u64,
    id: u32,
    capacity: usize,
    key: bool,
    input: impl FnOnce(&mut [u32]) -> bool,
    output: impl FnOnce(&[u8]) -> bool,
) -> Option<u32> {
    let mut ctx = ENGINES.lock().take(owner, id, capacity)?;
    // An encode or copy failure invalidates the prediction history. Never
    // reuse that context with an unconfirmed reference picture.
    let result = if input(&mut ctx.pixels) {
        ctx.encode(key)
            .and_then(|packet| output(packet).then_some(packet.len() as u32))
    } else {
        None
    };
    if result.is_none() {
        close(owner, id);
        return None;
    }
    if !ENGINES.lock().put(owner, id, ctx) {
        return None;
    }
    result
}
