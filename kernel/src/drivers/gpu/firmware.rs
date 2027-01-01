//! GOP/VBE 32-bit firmware scanout shared by AMD, Intel and NVIDIA display functions.
//! The CPU aperture can be above 4 GiB, shared memory, or offset from a BAR.
//! The display engine's device address cannot replace this physical address.
//! Compute requires a distinct, verified engine for this exact PCI function.
use super::native::{Adapter, Engine, Queue};
use super::GpuDriver;
use crate::drivers::framebuffer::FramebufferInfo;
use crate::drivers::pci::PciDevice;
use crate::memory::FRAME_SIZE;
use alloc::boxed::Box;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU32, Ordering};
use libgpu_abi::{
    ComputeInfo, Gemv, WEIGHT_BUFFER_BIND, WEIGHT_BUFFER_FORMAT, WEIGHT_BUFFER_TARGET,
};

/// Optional vendor engine operating on the fixed, live firmware surface.
/// The GPU lock serializes submissions. Each call waits for completion.
pub trait Blitter: Send {
    fn ready(&self) -> bool;
    fn fill(&mut self, x: u32, y: u32, w: u32, h: u32, color: u32) -> bool;
    fn copy(&mut self, sx: u32, sy: u32, dx: u32, dy: u32, w: u32, h: u32) -> bool;
}

/// Mouse pointer that the display engine lays over the firmware picture.
pub trait Pointer: Send {
    /// Pixels are ARGB with straight alpha, `hot` is the point that points.
    fn define(&mut self, width: u32, height: u32, hot: (u32, u32), pixels: &[u32]);
    fn place(&mut self, x: i32, y: i32);
    fn show(&mut self, visible: bool);
}

/// The card whose acceleration ended while the desktop used it, or 0: bus,
/// device and function from the lowest byte up, and 1 in the highest. It does
/// not come back before the next start.
static LOST: AtomicU32 = AtomicU32::new(0);

pub(crate) fn note_lost((bus, device, function): (u8, u8, u8)) {
    LOST.store(u32::from_le_bytes([bus, device, function, 1]), Ordering::Relaxed);
}
pub(crate) fn lost((bus, device, function): (u8, u8, u8)) -> bool {
    LOST.load(Ordering::Relaxed) == u32::from_le_bytes([bus, device, function, 1])
}

struct FirmwareGpu {
    pointer: Option<Box<dyn Pointer>>,
    #[cfg(target_arch = "x86_64")]
    ports: Option<super::intel_port::Ports>,
    queue: Queue,
    blitter: Option<Box<dyn Blitter>>,
    completed_blits: u64,
    name: &'static str,
    driver_type: &'static str,
    fb_phys: u64,
    modes: [(u32, u32); 1],
    pitch: u32,
    pages: usize,
}

impl FirmwareGpu {
    fn blit(&mut self, submit: impl FnOnce(&mut dyn Blitter) -> bool) -> bool {
        let Some(blitter) = self.blitter.as_deref_mut() else { return false };
        let ok = blitter.ready() && submit(blitter);
        if ok { self.completed_blits = self.completed_blits.wrapping_add(1); }
        // A rejected rectangle can still fall back for one operation.
        // On permanent loss release the queue and its power lease now.
        if !ok && !blitter.ready() {
            self.blitter = None;
            let [bus, device, function, _] = self.queue.info().location.to_le_bytes();
            note_lost((bus, device, function));
        }
        ok
    }

    fn from_firmware(
        fb: &FramebufferInfo,
        pci: Option<&PciDevice>,
        name: &'static str,
        driver_type: &'static str,
    ) -> Option<Self> {
        // Match the compositor mapping window and the kernel's lower-half
        // identity map. The hardware pitch can include padding after each row.
        let bytes = fb.pitch.checked_mul(fb.height)?;
        if fb.width == 0
            || bytes == 0
            || bytes > 64 * 1024 * 1024
            || fb.bpp != 32
            || fb.pitch % 4 != 0
            || fb.pitch < fb.width.checked_mul(4)?
            || fb.addr == 0
            || fb.addr % FRAME_SIZE as u64 != 0
            || fb.addr.checked_add(bytes as u64)? > 1u64 << 47
        {
            return None;
        }
        let adapter = pci.map_or(Adapter { pci_id: 0, location: 0 }, |pci| Adapter {
            pci_id: pci.vendor_id as u32 | ((pci.device_id as u32) << 16),
            location: u32::from_le_bytes([pci.bus, pci.device, pci.function, pci.revision_id]),
        });
        Some(Self {
            name,
            driver_type,
            #[cfg(target_arch = "x86_64")]
            ports: pci.and_then(|pci| super::intel_port::Ports::map(pci, fb.gop_owner)),
            queue: Queue::new(adapter),
            blitter: None,
            pointer: None,
            completed_blits: 0,
            fb_phys: fb.addr,
            modes: [(fb.width, fb.height)],
            pitch: fb.pitch,
            pages: (bytes as usize).div_ceil(FRAME_SIZE),
        })
    }
}

impl GpuDriver for FirmwareGpu {
    #[cfg(target_arch = "x86_64")]
    fn displayport_aux(&mut self, output: u32) -> Option<Box<dyn super::displayport::Aux>> {
        if output != 0 {
            return None;
        }
        self.ports?.open()
    }

    fn name(&self) -> &str {
        self.name
    }

    fn driver_type_name(&self) -> &str {
        self.driver_type
    }

    fn set_mode(&mut self, width: u32, height: u32, bpp: u32) -> Option<(u32, u32, u32, u32)> {
        (bpp == 32 && (width, height) == self.modes[0]).then(|| self.get_mode())
    }

    fn get_mode(&self) -> (u32, u32, u32, u32) {
        let (w, h) = self.modes[0];
        // Preserve the legacy tuple without exposing a truncated low address.
        (w, h, self.pitch, u32::try_from(self.fb_phys).unwrap_or(0))
    }

    fn supported_modes(&self) -> &[(u32, u32)] {
        &self.modes
    }

    fn framebuffer_kernel_addr(&self) -> u64 {
        self.fb_phys
    }

    fn framebuffer_pages(&self) -> Vec<u64> {
        let mut pages = Vec::new();
        if pages.try_reserve_exact(self.pages).is_ok() {
            for i in 0..self.pages {
                pages.push(self.fb_phys + (i * FRAME_SIZE) as u64);
            }
        }
        pages
    }

    fn live_scanout(&self) -> bool {
        true
    }

    fn stats(&self) -> libgpu_abi::adapter::Stats {
        let mut stats = libgpu_abi::adapter::Stats::default();
        if self.driver_type == "intel" {
            // Live scanout including row padding, not the PCI aperture or dedicated VRAM.
            stats.shared_buffers = u64::from(self.pitch) * u64::from(self.modes[0].1);
        }
        if self.has_accel() { stats.submissions = self.completed_blits; }
        #[cfg(all(target_arch = "x86_64", not(test)))]
        if self.driver_type == "amd" {
            let info = self.queue.info();
            let id = Adapter { pci_id: info.pci_id, location: info.location };
            if let Some(size) = super::amd_fb::inventory(id)
                .and_then(|(chip, mib)| chip.dedicated_bytes(mib))
            {
                stats.vram_total = size;
            }
        }
        #[cfg(all(target_arch = "x86_64", not(test)))]
        if self.driver_type == "nvidia" {
            let info = self.queue.info();
            if let Some(size) = super::video::probe::nvidia_memory(info.pci_id, info.location) {
                stats.vram_total = size;
            }
        }
        stats
    }

    fn has_accel(&self) -> bool {
        self.blitter.as_ref().is_some_and(|b| b.ready())
    }

    fn accel_fill_rect(&mut self, x: u32, y: u32, w: u32, h: u32, color: u32) -> bool {
        self.blit(|b| b.fill(x, y, w, h, color))
    }

    fn accel_copy_rect(&mut self, sx: u32, sy: u32, dx: u32, dy: u32, w: u32, h: u32) -> bool {
        self.blit(|b| b.copy(sx, sy, dx, dy, w, h))
    }

    fn has_hw_cursor(&self) -> bool {
        self.pointer.is_some()
    }

    fn define_cursor(&mut self, w: u32, h: u32, hotx: u32, hoty: u32, pixels: &[u32]) {
        if let Some(pointer) = &mut self.pointer {
            pointer.define(w, h, (hotx, hoty), pixels);
        }
    }

    fn move_cursor(&mut self, x: u32, y: u32) {
        if let Some(pointer) = &mut self.pointer {
            pointer.place(x as i32, y as i32);
        }
    }

    fn show_cursor(&mut self, visible: bool) {
        if let Some(pointer) = &mut self.pointer {
            pointer.show(visible);
        }
    }

    fn attach_pointer(&mut self, pointer: Box<dyn Pointer>) -> bool {
        let free = self.pointer.is_none();
        if free {
            self.pointer = Some(pointer);
        }
        free
    }

    fn compute_caps(&self) -> u32 {
        self.queue.caps()
    }

    fn compute_info(&self) -> ComputeInfo {
        self.queue.info()
    }

    fn attach_blitter(&mut self, blitter: Box<dyn Blitter>) -> bool {
        if self.blitter.is_some() || !blitter.ready() {
            return false;
        }
        self.blitter = Some(blitter);
        true
    }

    fn attach_glass(&mut self, engine: Box<dyn super::native::GlassEngine>) -> bool {
        self.queue.attach_glass(engine)
    }

    fn render_glass(&mut self, job: &libgpu_abi::glass::Job, scene: &[u32], frost: &mut [u32]) -> bool {
        self.queue.render_glass(job, scene, frost)
    }

    fn attach_compute(&mut self, engine: Box<dyn Engine>) -> bool {
        self.queue.attach(engine)
    }

    fn create_3d_resource(
        &mut self,
        target: u32,
        format: u32,
        bind: u32,
        width: u32,
        height: u32,
        depth: u32,
        array_size: u32,
        last_level: u32,
        nr_samples: u32,
        flags: u32,
    ) -> Option<u32> {
        if (target, format, bind)
            != (
                WEIGHT_BUFFER_TARGET,
                WEIGHT_BUFFER_FORMAT,
                WEIGHT_BUFFER_BIND,
            )
            || (height, depth, array_size, last_level, nr_samples, flags) != (1, 1, 1, 0, 0, 0)
        {
            return None;
        }
        let owner = owner();
        let id = self.queue.create(owner, width)?;
        super::register_3d_owner(owner);
        Some(id)
    }

    fn dma_surface_upload(&mut self, id: u32, data: &[u8], width: u32, height: u32) -> bool {
        height == 1 && width as usize == data.len() && self.queue.upload(owner(), id, data)
    }

    // Compute inputs have no image readback path.
    fn dma_texel_bytes(&mut self, _sid: u32) -> Option<usize> {
        None
    }

    fn compute_gemv(&mut self, job: Gemv, input: &[u8], output: &mut [u8]) -> bool {
        self.queue.dispatch(owner(), job, input, output)
    }

    fn compute_grid(&mut self, job: libgpu_abi::Grid<'_>, data: &mut [u8]) -> bool {
        self.queue.grid(job, data)
    }

    fn destroy_3d_resource(&mut self, id: u32) -> bool {
        self.queue.destroy(owner(), id)
    }

    fn release_3d_context(&mut self, owner: u64) {
        self.queue.release(owner)
    }
}

fn owner() -> u64 {
    crate::memory::virtual_mem::current_cr3() & !0xfff
}

/// The picture of a start where nobody knows which card shows it. It keeps its
/// one size, and no card is touched.
pub(crate) fn register_unowned(fb: &FramebufferInfo) -> bool {
    let Some(gpu) = FirmwareGpu::from_firmware(fb, None, "Firmware framebuffer", "firmware") else {
        return false;
    };
    super::register(Box::new(gpu), None);
    true
}

/// The same for a picture that the driver of its maker left behind on this card
pub(crate) fn left_behind(pci: &PciDevice, fb: &FramebufferInfo) -> Option<(Box<dyn GpuDriver>, Box<dyn crate::drivers::hal::Driver>)> {
    const NAME: &str = "Standard display";
    let gpu = FirmwareGpu::from_firmware(fb, Some(pci), NAME, "firmware")?;
    Some((Box::new(gpu), Box::new(super::GpuHalDriver { name: NAME, render_only: false })))
}

pub(super) fn register(
    pci: &PciDevice,
    name: &'static str,
    driver_type: &'static str,
    vendor: &str,
) -> bool {
    register_2d(pci, name, driver_type, vendor, |_, _| None)
}

pub(super) fn register_2d(
    pci: &PciDevice,
    name: &'static str,
    driver_type: &'static str,
    vendor: &str,
    probe: impl FnOnce(&PciDevice, &FramebufferInfo) -> Option<Box<dyn Blitter>>,
) -> bool {
    if super::is_available() {
        return false;
    }
    let Some(fb) = crate::drivers::framebuffer::info() else {
        return false;
    };
    // The first PCI display need not own the active GOP. On legacy
    // firmware only bind a vendor to a single, unambiguous display.
    #[cfg(target_arch = "x86_64")]
    {
        let owns = match fb.gop_owner {
            Some(bdf) => bdf == (pci.bus, pci.device, pci.function),
            None => crate::drivers::pci::devices()
                .iter()
                .filter(|d| d.class_code == 3)
                .count() == 1,
        };
        if !owns || pci.class_code != 3 {
            return false;
        }
    }
    let Some(mut gpu) = FirmwareGpu::from_firmware(fb, Some(pci), name, driver_type) else {
        crate::serial_println!("{}: no usable 32-bit firmware framebuffer", vendor);
        return false;
    };
    gpu.blitter = probe(pci, fb);
    let (width, height) = gpu.modes[0];
    crate::serial_println!(
        "[OK] {} {:#06x} firmware scanout {}x{} pitch={} fb={:#x} pages={} WC, {}",
        vendor,
        pci.device_id,
        width,
        height,
        gpu.pitch,
        gpu.fb_phys,
        gpu.pages,
        if gpu.has_accel() {
            "2D copy/fill"
        } else {
            "CPU rendering"
        }
    );
    super::register(Box::new(gpu), Some(super::adapters::id(pci)));
    true
}
