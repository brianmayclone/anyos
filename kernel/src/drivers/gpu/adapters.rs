//! Serialize all display and render work under the original GPU mutex. Only
//! the display driver may program modes, expose a framebuffer or move a cursor.
use super::{routing, GpuDriver, GPU, GPU_OWNERS, GPU_POISONED};
use crate::drivers::pci::PciDevice;
use alloc::boxed::Box;
use core::sync::atomic::Ordering;
use libgpu_abi::adapter::*;

pub struct Devices {
    pub display: Option<Box<dyn GpuDriver>>,
    pub display_id: Option<u16>,
    pub offload: Option<Box<dyn GpuDriver>>,
    pub offload_id: Option<u16>,
}

impl Devices {
    pub const fn new() -> Self {
        Self {
            display: None,
            display_id: None,
            offload: None,
            offload_id: None,
        }
    }

    pub fn target(&mut self, secondary: bool) -> Option<&mut Box<dyn GpuDriver>> {
        if secondary {
            self.offload.as_mut()
        } else {
            self.display.as_mut()
        }
    }

    pub fn auto(&self) -> bool {
        self.offload.is_some()
    }
}

// Existing emergency, boot and cursor paths intentionally see scanout only.
impl core::ops::Deref for Devices {
    type Target = Option<Box<dyn GpuDriver>>;
    fn deref(&self) -> &Self::Target {
        &self.display
    }
}
impl core::ops::DerefMut for Devices {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.display
    }
}

pub fn id(pci: &PciDevice) -> u16 {
    routing::bdf(pci.bus, pci.device, pci.function)
}

pub fn owner() -> u64 {
    crate::memory::virtual_mem::current_cr3() & !0xfff
}

pub fn display_owner() -> Option<u16> {
    crate::drivers::framebuffer::info()?
        .gop_owner
        .map(|(b, d, f)| routing::bdf(b, d, f))
}

pub fn render_only(pci: &PciDevice) -> bool {
    if super::is_available() {
        return true;
    }
    if let Some(owner) = display_owner() {
        return id(pci) != owner;
    }
    // With legacy firmware a non-VGA function must not replace a VGA console.
    pci.subclass != 0
        && crate::drivers::pci::devices()
            .iter()
            .any(|d| d.class_code == 3 && d.subclass == 0)
}

pub fn attach(pci: &PciDevice, driver: Box<dyn GpuDriver>) -> bool {
    let mut devices = GPU.lock();
    if GPU_POISONED.load(Ordering::Acquire)
        || devices.offload.is_some()
        || devices.display_id == Some(id(pci))
        || !driver.has_3d()
        || !driver.isolated_3d()
    {
        return false;
    }
    devices.offload_id = Some(id(pci));
    devices.offload = Some(driver);
    crate::serial_println!(
        "[OK] GPU: offscreen renderer {:02x}:{:02x}.{}",
        pci.bus,
        pci.device,
        pci.function
    );
    true
}

pub fn select(target: u64) -> bool {
    let devices = GPU.lock();
    if GPU_POISONED.load(Ordering::Acquire) {
        return false;
    }
    let choice = if target == AUTO as u64 {
        None
    } else {
        let Ok(bdf) = u16::try_from(target) else {
            return false;
        };
        if devices.display_id == Some(bdf) && devices.display.is_some() {
            Some(false)
        } else if devices.offload_id == Some(bdf) && devices.offload.is_some() {
            Some(true)
        } else {
            return false;
        }
    };
    // Unlock before `devices`, which lets interrupts in again
    let chosen = GPU_OWNERS.lock().choose(owner(), choice);
    chosen
}

pub fn info(index: u16) -> Option<AdapterInfo> {
    let mut pci = crate::drivers::pci::devices();
    pci.retain(|d| d.class_code == 3);
    pci.sort_unstable_by_key(id);
    let p = pci.get(index as usize)?;
    let mut info = AdapterInfo {
        bdf: id(p),
        vendor: p.vendor_id,
        device: p.device_id,
        revision: p.revision_id,
        subclass: p.subclass,
        ..AdapterInfo::default()
    };
    let devices = GPU.lock();
    if GPU_POISONED.load(Ordering::Acquire) {
        return Some(info);
    }
    let secondary = devices.offload_id == Some(info.bdf);
    let driver = if secondary {
        devices.offload.as_ref()
    } else if devices.display_id == Some(info.bdf) {
        info.flags |= DISPLAY;
        devices.display.as_ref()
    } else {
        None
    };
    if let Some(g) = driver {
        if !super::validate_gpu_vtable(g.as_ref()) {
            return Some(info);
        }
        let (choice, pinned) = GPU_OWNERS.lock().get(owner(), devices.auto());
        if choice == secondary {
            info.flags |= RENDER;
            if pinned {
                info.flags |= PINNED;
            }
        }
        if g.has_3d() {
            info.flags |= HAS_3D;
        }
        if g.isolated_3d() {
            info.flags |= ISOLATED;
        }
        let bytes = g.name().as_bytes();
        let n = bytes.len().min(info.driver.len());
        info.driver[..n].copy_from_slice(&bytes[..n]);
    }
    Some(info)
}

pub fn stats(bdf: u16) -> Option<Stats> {
    let devices = GPU.lock();
    if GPU_POISONED.load(Ordering::Acquire) {
        return None;
    }
    let driver = if devices.offload_id == Some(bdf) {
        devices.offload.as_ref()?
    } else if devices.display_id == Some(bdf) {
        devices.display.as_ref()?
    } else {
        // A measured capacity is useful even without a render driver.
        // Leave the driver version and all utilization counters unknown.
        #[cfg(all(target_arch = "x86_64", not(test)))]
        {
            drop(devices);
            let p = crate::drivers::pci::devices().into_iter().find(|p| {
                id(p) == bdf && (p.vendor_id, p.device_id, p.class_code) == (0x10de, 0x1d34, 3)
            })?;
            let loc = u32::from_le_bytes([p.bus, p.device, p.function, p.revision_id]);
            let size = super::video::probe::nvidia_memory(0x1d34_10de, loc)?;
            return Some(Stats { vram_total: size, ..Stats::default() });
        }
        #[cfg(any(not(target_arch = "x86_64"), test))]
        return None;
    };
    if !super::validate_gpu_vtable(driver.as_ref()) {
        return None;
    }
    let mut stats = driver.stats();
    // Bound drivers here are built into the kernel. A separately packaged
    // driver must supply its own version rather than using the OS build.
    if let Some(version) = option_env!("ANYOS_VERSION") {
        let n = version.len().min(stats.version.len());
        stats.version[..n].copy_from_slice(&version.as_bytes()[..n]);
    }
    Some(stats)
}
