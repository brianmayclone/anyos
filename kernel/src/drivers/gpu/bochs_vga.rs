//! Bochs VGA / QEMU Standard VGA driver.
//!
//! Uses DISPI (Display Interface) registers via I/O ports 0x01CE/0x01CF
//! for mode switching and double-buffering via virtual height + Y offset.
//! Loaded dynamically via PCI detection (vendor 0x1234, device 0x1111).

use super::GpuDriver;
use alloc::boxed::Box;

// DISPI I/O ports
const VBE_DISPI_IOPORT_INDEX: u16 = 0x01CE;
const VBE_DISPI_IOPORT_DATA: u16 = 0x01CF;

// DISPI register indices
const VBE_DISPI_INDEX_ID: u16 = 0x00;
const VBE_DISPI_INDEX_XRES: u16 = 0x01;
const VBE_DISPI_INDEX_YRES: u16 = 0x02;
const VBE_DISPI_INDEX_BPP: u16 = 0x03;
const VBE_DISPI_INDEX_ENABLE: u16 = 0x04;
const VBE_DISPI_INDEX_VIRT_WIDTH: u16 = 0x06;
const VBE_DISPI_INDEX_VIRT_HEIGHT: u16 = 0x07;
const VBE_DISPI_INDEX_Y_OFFSET: u16 = 0x09;
const VBE_DISPI_INDEX_VIDEO_MEMORY_64K: u16 = 0x0A;

// DISPI enable flags
const VBE_DISPI_ENABLED: u16 = 0x01;
const VBE_DISPI_LFB_ENABLED: u16 = 0x40;
const VBE_DISPI_NOCLEARMEM: u16 = 0x80;

fn dispi_write(index: u16, value: u16) {
    unsafe {
        crate::arch::x86::port::outw(VBE_DISPI_IOPORT_INDEX, index);
        crate::arch::x86::port::outw(VBE_DISPI_IOPORT_DATA, value);
    }
}

fn dispi_read(index: u16) -> u16 {
    unsafe {
        crate::arch::x86::port::outw(VBE_DISPI_IOPORT_INDEX, index);
        crate::arch::x86::port::inw(VBE_DISPI_IOPORT_DATA)
    }
}

/// Set while the card shows another part of its memory than the first page.
pub(super) static MOVED: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// Show the first page, where the crash screen is drawn. Takes no lock, since
/// the crash can have happened while the driver held it.
pub fn show_first_page() {
    if MOVED.swap(false, core::sync::atomic::Ordering::AcqRel) {
        dispi_write(VBE_DISPI_INDEX_Y_OFFSET, 0);
    }
}

/// Whether the interface is there. On most real computers nothing answers at
/// its ports, and every register reads as ones.
pub fn present() -> bool {
    dispi_read(VBE_DISPI_INDEX_ID) & 0xFFF0 == 0xB0C0
}

/// Bochs VGA GPU driver state, tracking framebuffer address and double-buffer page.
pub struct BochsVgaGpu {
    fb_phys: u64,
    vram: u32,
    reported_vram: bool,
    owns_aperture: bool,
    supported: alloc::vec::Vec<(u32, u32)>,
    width: u32,
    height: u32,
    pitch: u32,
    double_buffered: bool,
    front_page: u32, // 0 or 1
}

impl BochsVgaGpu {
    fn new(fb_phys: u64, width: u32, height: u32, pitch: u32) -> Self {
        // Try to set up double buffering via virtual height
        let virt_height = dispi_read(VBE_DISPI_INDEX_VIRT_HEIGHT) as u32;
        let units = dispi_read(VBE_DISPI_INDEX_VIDEO_MEMORY_64K);
        let vram = match units {
            // Older DISPI implementations lack the VRAM register.
            0 | u16::MAX => pitch.saturating_mul(virt_height.max(height)),
            units => (units as u32) << 16,
        };
        let double_buffered = virt_height >= height * 2 && height * pitch <= vram / 2;

        if double_buffered {
            crate::serial_verbose_println!(
                "  Bochs VGA: double-buffering available (virt_height={})",
                virt_height
            );
        }

        // The firmware may display on another adapter even if DISPI ports
        // respond. Only extend a mapping for the unique matching VGA BAR.
        let owner = crate::drivers::framebuffer::info().and_then(|fb| fb.gop_owner);
        let mut cards = crate::drivers::pci::devices().into_iter()
            .filter(|p| (p.vendor_id, p.device_id) == (0x1234, 0x1111));
        let owns_aperture = cards.next().is_some_and(|p| {
            (p.class_code, p.subclass) == (3, 0) && p.bars[0] & 7 == 0
                && (p.bars[0] & !15) as u64 == fb_phys && fb_phys != 0
                && owner.is_none_or(|id| id == (p.bus, p.device, p.function))
        }) && cards.next().is_none();

        BochsVgaGpu {
            owns_aperture,
            fb_phys,
            vram,
            reported_vram: !matches!(units, 0 | u16::MAX),
            supported: super::virtual_modes_in(vram),
            width,
            height,
            pitch,
            double_buffered,
            front_page: 0,
        }
    }
}

impl GpuDriver for BochsVgaGpu {
    fn name(&self) -> &str {
        "Bochs/QEMU VGA"
    }

    fn supported_modes(&self) -> &[(u32, u32)] {
        &self.supported
    }

    fn stats(&self) -> libgpu_abi::adapter::Stats {
        let mut stats = libgpu_abi::adapter::Stats::default();
        if self.reported_vram {
            stats.vram_total = self.vram as u64;
            // DISPI exposes only the linear framebuffer to this driver.
            let pages = 1 + self.double_buffered as u64;
            let reserved = pages * self.pitch as u64 * self.height as u64;
            if reserved <= stats.vram_total {
                stats.vram_used = reserved;
            }
        }
        stats
    }

    fn vram_size(&self) -> u32 {
        self.vram
    }

    fn power_back(&mut self) {
        let page = self.front_page;
        if self.set_mode(self.width, self.height, 32).is_some() && page != 0 {
            self.flip();
        }
    }

    fn set_mode(&mut self, width: u32, height: u32, bpp: u32) -> Option<(u32, u32, u32, u32)> {
        if bpp != 32 || !(8..=4096).contains(&width) || width % 8 != 0
            || !(1..=4096).contains(&height) || width * height * 4 > self.vram
        {
            return None;
        }
        // Disable VBE
        dispi_write(VBE_DISPI_INDEX_ENABLE, 0);

        // Set new resolution
        dispi_write(VBE_DISPI_INDEX_XRES, width as u16);
        dispi_write(VBE_DISPI_INDEX_YRES, height as u16);
        dispi_write(VBE_DISPI_INDEX_BPP, bpp as u16);
        dispi_write(VBE_DISPI_INDEX_VIRT_WIDTH, width as u16);
        dispi_write(VBE_DISPI_INDEX_VIRT_HEIGHT, (height * 2) as u16);

        // Re-enable with LFB
        dispi_write(
            VBE_DISPI_INDEX_ENABLE,
            VBE_DISPI_ENABLED | VBE_DISPI_LFB_ENABLED | VBE_DISPI_NOCLEARMEM,
        );

        // Read back actual values
        let actual_w = dispi_read(VBE_DISPI_INDEX_XRES) as u32;
        let actual_h = dispi_read(VBE_DISPI_INDEX_YRES) as u32;
        let actual_bpp = dispi_read(VBE_DISPI_INDEX_BPP) as u32;
        let actual_virt_h = dispi_read(VBE_DISPI_INDEX_VIRT_HEIGHT) as u32;

        let pitch = actual_w * (actual_bpp / 8);

        self.width = actual_w;
        self.height = actual_h;
        self.pitch = pitch;
        self.double_buffered = actual_virt_h >= actual_h * 2 && actual_h * pitch <= self.vram / 2;
        self.front_page = 0;

        // Reset Y offset
        dispi_write(VBE_DISPI_INDEX_Y_OFFSET, 0);

        crate::serial_verbose_println!(
            "  Bochs VGA: mode set to {}x{}x{} (pitch={}, dblbuf={})",
            actual_w,
            actual_h,
            actual_bpp,
            pitch,
            self.double_buffered
        );

        Some((actual_w, actual_h, pitch, self.fb_phys as u32))
    }

    fn get_mode(&self) -> (u32, u32, u32, u32) {
        (self.width, self.height, self.pitch, self.fb_phys as u32)
    }

    fn framebuffer_kernel_addr(&self) -> u64 {
        self.fb_phys
    }

    fn framebuffer_pages(&self) -> alloc::vec::Vec<u64> {
        if self.fb_phys == 0 {
            return alloc::vec::Vec::new();
        }
        let bytes = (self.height as usize) * (self.pitch as usize);
        let bytes = if self.scanout_page().is_some() { bytes * 2 } else { bytes };
        let n = (bytes + crate::memory::FRAME_SIZE - 1) / crate::memory::FRAME_SIZE;
        let mut v = alloc::vec::Vec::with_capacity(n);
        for i in 0..n {
            v.push(self.fb_phys + (i as u64) * crate::memory::FRAME_SIZE as u64);
        }
        v
    }

    fn scanout_page(&self) -> Option<u32> {
        let bytes = self.pitch.checked_mul(self.height)?;
        // Capture maps whole frames. Do not extend the mapping using an
        // inferred VRAM size or beyond the compositor mapping limit.
        (self.owns_aperture && self.double_buffered && self.reported_vram && bytes != 0
            && bytes <= 0x0200_0000 && bytes <= self.vram / 2
            && bytes as usize % crate::memory::FRAME_SIZE == 0
            && self.fb_phys % crate::memory::FRAME_SIZE as u64 == 0
            && self.height <= u16::MAX as u32).then_some(self.front_page)
    }

    fn select_page(&mut self, page: u32) -> bool {
        if page > 1 || self.scanout_page().is_none() {
            return false;
        }
        let offset = (page * self.height) as u16;
        dispi_write(VBE_DISPI_INDEX_Y_OFFSET, offset);
        if dispi_read(VBE_DISPI_INDEX_Y_OFFSET) != offset {
            return false;
        }
        self.front_page = page;
        MOVED.store(page != 0, core::sync::atomic::Ordering::Release);
        true
    }

    fn has_double_buffer(&self) -> bool {
        self.double_buffered
    }

    fn flip(&mut self) {
        if !self.double_buffered {
            return;
        }
        // Toggle front page
        self.front_page ^= 1;
        let y_offset = self.front_page * self.height;
        MOVED.store(y_offset != 0, core::sync::atomic::Ordering::Release);
        dispi_write(VBE_DISPI_INDEX_Y_OFFSET, y_offset as u16);
    }

    fn back_buffer_phys(&self) -> Option<u32> {
        if !self.double_buffered {
            return None;
        }
        // Back buffer is the page NOT currently displayed
        let back_page = self.front_page ^ 1;
        let offset = back_page * self.height * self.pitch;
        Some((self.fb_phys + offset as u64) as u32)
    }
}

// ──────────────────────────────────────────────
// Public API (used by main.rs and compositor for backwards compat)
// ──────────────────────────────────────────────

/// Initialize and register the Bochs VGA GPU driver.
/// Called from HAL factory or main.rs during Phase 9.
pub fn init_and_register(fb_phys: u64, width: u32, height: u32, pitch: u32) -> bool {
    let gpu = BochsVgaGpu::new(fb_phys, width, height, pitch);
    super::register(Box::new(gpu), super::adapters::display_owner());
    true
}

/// Check if double-buffering is active (legacy API).
pub fn is_double_buffered() -> bool {
    super::with_gpu(|g| g.has_double_buffer()).unwrap_or(false)
}

/// Flip front/back buffers (legacy API).
pub fn flip() {
    super::with_gpu(|g| g.flip());
}

/// Get back buffer physical address (legacy API).
pub fn back_buffer_phys() -> Option<u32> {
    super::with_gpu(|g| g.back_buffer_phys()).flatten()
}

/// Get display info: (width, height, pitch, fb_phys) (legacy API).
pub fn display_info() -> Option<(u32, u32, u32, u32)> {
    super::with_gpu(|g| g.get_mode())
}
