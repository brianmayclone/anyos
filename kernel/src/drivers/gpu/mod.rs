//! GPU driver trait and global GPU instance.
//!
//! Provides a unified [`GpuDriver`] trait for GPU drivers (Bochs VGA, VMware SVGA II, etc.)
//! with support for 2D acceleration, hardware cursor, double-buffering, and runtime
//! resolution changes. Drivers are registered dynamically via PCI detection in the HAL.

pub(crate) mod adapters;
pub(crate) mod wishes;
mod leftovers;
#[path = "../../../../drivers/gpu/routing.rs"]
mod routing;
mod contexts;
#[path = "../../../../drivers/gpu/displayport.rs"]
pub mod displayport;
pub(crate) mod fill;
pub(crate) mod firmware;
#[cfg(all(target_arch = "x86_64", not(test)))]
pub(crate) mod spare;
pub(crate) mod native;
#[cfg(target_arch = "x86_64")]
pub(crate) mod service;
pub(crate) mod service_fences;
pub(crate) mod service_start;
#[cfg(target_arch = "x86_64")]
pub(crate) mod video;
pub mod amd_fb;
pub mod bochs_vga;
pub(crate) mod damage;
pub(crate) mod surface;
#[path = "../../../../drivers/gpu/intel/display.rs"]
pub mod intel_fb;
#[cfg(target_arch = "x86_64")]
#[path = "../../../../drivers/gpu/intel/aux.rs"]
mod intel_aux;
#[cfg(target_arch = "x86_64")]
#[path = "../../../../drivers/gpu/intel/port.rs"]
mod intel_port;
pub mod nvidia_fb;
pub mod output;
#[cfg(all(target_arch = "x86_64", not(test)))]
pub(crate) mod picture;
mod svga_fifo;
pub mod vbox_vga;
pub mod virtio_gpu;
pub mod vmware_svga;

pub use output::{
    DisplayEvent, LayoutError, OutputInfo, OutputLayout, OutputLayoutEntry, OutputMode, MAX_OUTPUTS,
};

use crate::sync::mutex::Mutex;
use alloc::boxed::Box;
use core::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering};

// A short membership check keeps ordinary process teardown independent
// of GPU latency. Never wait for the GPU while holding the owners lock.
static GPU_OWNERS: crate::sync::spinlock::Spinlock<routing::Routes> =
    crate::sync::spinlock::Spinlock::new(routing::Routes::new());

#[cfg(target_arch = "x86_64")]
pub(crate) static READBACKS: crate::sync::spinlock::Spinlock<surface::Readbacks> =
    crate::sync::spinlock::Spinlock::new(surface::Readbacks::new());

fn register_3d_owner(owner: u64) {
    GPU_OWNERS.lock().track(owner);
}

/// Called only after the last thread left this address space, before CR3 reuse.
pub fn release_process(owner: u64) {
    crate::syscall::handlers::release_screen(owner);
    // The crash handler could not wait. Here another access ends soon.
    while !adapters::cut_off() {
        core::hint::spin_loop();
    }
    let Some(secondary) = GPU_OWNERS.lock().retire(owner) else { return; };
    #[cfg(target_arch = "x86_64")]
    {
        service::release(owner);
        video::release(owner);
        let retired = READBACKS.lock().take(owner);
        drop(retired);
    }
    let more = access(Some(secondary), false, |g| {
        g.release_3d_context(owner);
        g.has_leftovers()
    });
    if more == Some(true) {
        leftovers::start();
    }
}

/// Poisoned flag: set after force_unlock_gpu() to prevent use of potentially
/// corrupted GPU driver state. Cleared only by a full GPU re-init.
static GPU_POISONED: AtomicBool = AtomicBool::new(false);
static LAST_GPU_DRIVER_DATA: AtomicU32 = AtomicU32::new(0);
static LAST_GPU_DRIVER_VTABLE_LO: AtomicU32 = AtomicU32::new(0);
static LAST_GPU_DRIVER_VTABLE_HI: AtomicU32 = AtomicU32::new(0);

/// Validate a `&dyn GpuDriver` trait object's vtable pointer.
/// Returns false if data or vtable pointer is outside kernel higher-half,
/// indicating heap corruption of the `Box<dyn GpuDriver>`.
#[inline]
fn validate_gpu_vtable(driver: &dyn GpuDriver) -> bool {
    let fat: [usize; 2] = unsafe { core::mem::transmute_copy(&(driver as *const dyn GpuDriver)) };
    let data = fat[0] as u64;
    let vtable = fat[1] as u64;
    const KERNEL_HIGHER_HALF: u64 = 0xFFFF_FFFF_8000_0000;
    if data < KERNEL_HIGHER_HALF || vtable < KERNEL_HIGHER_HALF {
        unsafe {
            use crate::arch::x86::port::{inb, outb};
            let msg = b"\r\n!!! GPU VTABLE CORRUPT vtable=";
            for &c in msg {
                while inb(0x3FD) & 0x20 == 0 {}
                outb(0x3F8, c);
            }
            let mut v = vtable;
            let mut buf = [0u8; 16];
            for i in (0..16).rev() {
                let d = (v & 0xF) as u8;
                buf[i] = if d < 10 { b'0' + d } else { b'a' + d - 10 };
                v >>= 4;
            }
            for &c in &buf {
                while inb(0x3FD) & 0x20 == 0 {}
                outb(0x3F8, c);
            }
            let msg2 = b" -- GPU call SKIPPED\r\n";
            for &c in msg2 {
                while inb(0x3FD) & 0x20 == 0 {}
                outb(0x3F8, c);
            }
        }
        return false;
    }
    true
}

/// Preferred resolution set via boot params (res=WxH). 0 = not set.
static PREFERRED_WIDTH: AtomicU32 = AtomicU32::new(0);
static PREFERRED_HEIGHT: AtomicU32 = AtomicU32::new(0);

/// Set the preferred resolution from boot params.
pub fn set_preferred_resolution(width: u32, height: u32) {
    PREFERRED_WIDTH.store(width, Ordering::Relaxed);
    PREFERRED_HEIGHT.store(height, Ordering::Relaxed);
}

/// Get the preferred resolution, if set. Returns (width, height) or None.
pub fn preferred_resolution() -> Option<(u32, u32)> {
    let w = PREFERRED_WIDTH.load(Ordering::Relaxed);
    let h = PREFERRED_HEIGHT.load(Ordering::Relaxed);
    if w > 0 && h > 0 {
        Some((w, h))
    } else {
        None
    }
}

/// Common display resolutions supported by QEMU VGA devices
pub static COMMON_MODES: &[(u32, u32)] = &[
    (640, 480),
    (800, 600),
    (1024, 768),
    (1152, 864),
    (1280, 720),
    (1280, 1024),
    (1440, 900),
    (1600, 900),
    (1600, 1200),
    (1920, 1080),
];

/// Virtual displays can use a guest-selected scanout larger than their
/// initial window. Always check the device's limits before advertising it.
fn virtual_modes() -> impl Iterator<Item = (u32, u32)> {
    COMMON_MODES.iter().copied().chain([
        (1280, 800),
        (1360, 768),
        (1680, 1050),
        (1920, 1200),
        (2048, 1152),
        (2560, 1080),
        (2560, 1440),
        (2560, 1600),
        (3440, 1440),
        (3840, 2160),
    ])
}

fn virtual_modes_in(vram: u32) -> alloc::vec::Vec<(u32, u32)> {
    virtual_modes().filter(|&(w, h)| w * h * 4 <= vram).collect()
}

pub(crate) static PRIMARY_OUTPUT: AtomicU32 = AtomicU32::new(0);

/// GPU driver trait — implemented by Bochs VGA, VMware SVGA II, etc.
pub trait GpuDriver: Send {
    /// Human-readable driver name
    fn name(&self) -> &str;

    /// Driver type identifier for userspace .drv loading.
    /// Returns "svga3d", "virgl", "none", etc.
    /// libGL uses this to load `/Drivers/{type}.drv`.
    fn driver_type_name(&self) -> &str {
        "none"
    }

    /// The device lost its power and is on again. Show the same picture mode.
    fn power_back(&mut self) {}

    /// Set display resolution. Returns (width, height, pitch, fb_phys) on success.
    fn set_mode(&mut self, width: u32, height: u32, bpp: u32) -> Option<(u32, u32, u32, u32)>;

    /// Whether `set_mode` waits for the card. It then needs interrupts and
    /// none of the kernel's low mappings.
    fn set_mode_sleeps(&self) -> bool {
        false
    }

    /// The module that shows the picture has another monitor. False: not such
    /// a picture.
    fn new_modes(&mut self, _modes: picture::Modes) -> bool {
        false
    }

    /// Get current mode: (width, height, pitch, fb_phys).
    ///
    /// `fb_phys` is the address of the FIRST physical frame backing the
    /// framebuffer. Callers that need to map the entire framebuffer
    /// MUST NOT assume the rest of the pages are contiguous after this
    /// first one — modern resolutions easily exceed any practical
    /// contiguous allocation reach. Use [`framebuffer_pages`] instead.
    fn get_mode(&self) -> (u32, u32, u32, u32);

    /// The mapped framebuffer is cacheable guest RAM read only on explicit
    /// transfer, so the compositor may use it as its own back buffer.
    fn supports_direct_scanout(&self) -> bool {
        false
    }

    /// Writes to the mapped framebuffer reach the visible output after a
    /// store fence. No transfer or update notification is needed. The memory
    /// is live VRAM, unsuitable as a CPU blending back buffer.
    fn live_scanout(&self) -> bool {
        false
    }

    /// Called after the compositor has replaced its primary mapping.
    /// Return any retired RAM frames to free after the user TLB shootdown.
    fn compositor_remapped(&mut self) -> alloc::vec::Vec<u64> {
        alloc::vec::Vec::new()
    }

    /// Kernel-virtual address where CPU fallback drawing can access the
    /// active primary framebuffer linearly. For legacy physically-contiguous
    /// framebuffers this is the same numeric address as `get_mode().fb_phys`;
    /// scatter-gather drivers can return a permanent kernel vmap instead.
    fn framebuffer_kernel_addr(&self) -> u64 {
        let (_, _, _, fb_phys) = self.get_mode();
        fb_phys as u64
    }

    /// Linear read-only CPU mapping valid under the GPU lock, including
    /// when a user page table is active. Low identity addresses alone
    /// are insufficient. MMIO-backed drivers can use the page fallback.
    fn capture_mapping(&self) -> Option<*const u8> {
        None
    }

    /// Per-page physical addresses of the active primary framebuffer,
    /// in scanline order. Each frame has ceil(height * pitch / FRAME_SIZE)
    /// pages. Only scanout_page() drivers expose a second frame.
    /// Default returns a single-entry list synthesised from `get_mode`
    /// for legacy contiguous-only drivers; modern drivers (virtio-gpu)
    /// override this with the actual scatter-gather page list.
    fn framebuffer_pages(&self) -> alloc::vec::Vec<u64> {
        let (width, height, pitch, fb_phys) = self.get_mode();
        if fb_phys == 0 {
            return alloc::vec::Vec::new();
        }
        let bytes = (height as usize) * (pitch as usize);
        let n = (bytes + crate::memory::FRAME_SIZE - 1) / crate::memory::FRAME_SIZE;
        let mut v: alloc::vec::Vec<u64> = alloc::vec::Vec::with_capacity(n);
        let _ = width;
        let base = fb_phys as u64;
        for i in 0..n {
            v.push(base + (i as u64) * crate::memory::FRAME_SIZE as u64);
        }
        v
    }

    /// List supported resolutions.
    fn supported_modes(&self) -> &[(u32, u32)] {
        COMMON_MODES
    }

    // ── 2D Acceleration ──────────────────────────────────

    /// Returns true if hardware 2D acceleration is available.
    fn has_accel(&self) -> bool {
        false
    }

    /// Hardware-accelerated rectangle fill. Returns true if executed.
    fn accel_fill_rect(&mut self, _x: u32, _y: u32, _w: u32, _h: u32, _color: u32) -> bool {
        false
    }

    /// Hardware-accelerated rectangle copy. Returns true if executed.
    fn accel_copy_rect(
        &mut self,
        _sx: u32,
        _sy: u32,
        _dx: u32,
        _dy: u32,
        _w: u32,
        _h: u32,
    ) -> bool {
        false
    }

    /// Notify the GPU that a screen region has been updated (for SVGA FIFO).
    fn update_rect(&mut self, _x: u32, _y: u32, _w: u32, _h: u32) {}

    /// Transfer a dirty region to the GPU without flushing to display.
    /// Default: falls back to update_rect (transfer+flush combined).
    /// VirtIO GPU overrides this to only TRANSFER_TO_HOST_2D.
    fn transfer_rect(&mut self, x: u32, y: u32, w: u32, h: u32) {
        self.update_rect(x, y, w, h);
    }

    /// Flush accumulated transfers to the display as a single
    /// bounding-box region. Default: no-op (drivers that don't
    /// separate transfer/flush already did everything in transfer_rect).
    fn flush_display(&mut self, _x: u32, _y: u32, _w: u32, _h: u32) {}

    /// Synchronize: wait for GPU to process all pending FIFO commands.
    fn sync(&mut self) {}

    /// Total VRAM size in bytes (0 if unknown).
    fn vram_size(&self) -> u32 {
        0
    }

    /// Optional per-adapter telemetry under the device mutex.
    fn stats(&self) -> libgpu_abi::adapter::Stats {
        libgpu_abi::adapter::Stats::default()
    }

    // ── Hardware Cursor ──────────────────────────────────

    /// Returns true if hardware cursor is supported.
    fn has_hw_cursor(&self) -> bool {
        false
    }

    /// Define cursor bitmap (ARGB8888 pixels).
    fn define_cursor(&mut self, _w: u32, _h: u32, _hotx: u32, _hoty: u32, _pixels: &[u32]) {}

    /// Move hardware cursor to screen position.
    fn move_cursor(&mut self, _x: u32, _y: u32) {}

    /// Show or hide the hardware cursor.
    fn show_cursor(&mut self, _visible: bool) {}

    // ── DMA Back Buffer (GMR) ───────────────────────────

    /// Register userspace back_buffer physical pages as GPU-accessible memory.
    /// After registration, transfer_rect uses GPU DMA from this buffer
    /// instead of reading VRAM. `sub_page_offset` is the byte offset within
    /// the first page where pixel data starts (buf_ptr & 0xFFF).
    /// Returns true if successful.
    fn register_back_buffer(&mut self, _phys_pages: &[u64], _sub_page_offset: u32) -> bool {
        false
    }

    /// Wait for device access to a registered userspace buffer to finish.
    /// On failure the compositor must keep the original allocation alive.
    fn unregister_back_buffer(&mut self) -> bool {
        true
    }

    /// Whether DMA back_buffer mode is active (GMR registered).
    fn has_dma_back_buffer(&self) -> bool {
        false
    }

    // ── Double Buffering ─────────────────────────────────

    /// Returns true if hardware double-buffering is available.
    fn has_double_buffer(&self) -> bool {
        false
    }

    /// Flip front/back buffers (page flip).
    fn flip(&mut self) {}

    /// Some only for two adjacent, page-aligned frames in framebuffer_pages().
    /// Drivers opting in must support synchronous page selection without waiting.
    fn scanout_page(&self) -> Option<u32> { None }
    fn select_page(&mut self, _page: u32) -> bool { false }

    /// Get the physical address of the current back buffer.
    fn back_buffer_phys(&self) -> Option<u32> {
        None
    }

    /// Report only available execution paths. Display scanout, vendor ID
    /// and 3D support alone never imply compute support.
    fn compute_caps(&self) -> u32 { 0 }

    fn compute_info(&self) -> libgpu_abi::ComputeInfo {
        let caps = self.compute_caps();
        libgpu_abi::ComputeInfo {
            caps,
            max_upload_bytes: if caps == 0 { 0 } else { libgpu_abi::MAX_COMPUTE_UPLOAD },
            ..Default::default()
        }
    }

    /// The matching vendor driver supplies a verified device queue after
    /// firmware, memory management and context isolation are initialized.
    fn attach_glass(&mut self, _engine: Box<dyn native::GlassEngine>) -> bool { false }

    /// Fill and copy for a picture that the firmware set up.
    fn attach_blitter(&mut self, _blitter: Box<dyn firmware::Blitter>) -> bool { false }

    /// Mouse pointer over a picture that the firmware set up.
    fn attach_pointer(&mut self, _pointer: Box<dyn firmware::Pointer>) -> bool { false }

    fn render_glass(&mut self, _job: &libgpu_abi::glass::Job, _scene: &[u32], _frost: &mut [u32]) -> bool {
        false
    }

    fn attach_compute(&mut self, _engine: Box<dyn native::Engine>) -> bool { false }

    /// The caller has validated vector lengths. Drivers must resolve the
    /// resident resource in the caller's context and check its byte capacity.
    /// Return true only after the output is complete. Never emulate in ring 0.
    fn compute_gemv(&mut self, _job: libgpu_abi::Gemv, _x: &[u8], _out: &mut [u8]) -> bool {
        false
    }

    fn compute_fragment(&mut self, _words: &[u32]) -> bool { false }

    /// One validated invocation per word. Return only after readback.
    fn compute_grid(&mut self, _grid: libgpu_abi::Grid<'_>, _data: &mut [u8]) -> bool {
        false
    }

    fn dma_texel_bytes(&mut self, _sid: u32) -> Option<usize> { Some(4) }

    // ── 3D Acceleration ──────────────────────────────────

    /// Returns true if SVGA3D hardware acceleration is available.
    fn has_3d(&self) -> bool {
        false
    }

    /// Can the compositor render while other address spaces use 3D?
    fn isolated_3d(&self) -> bool {
        false
    }

    /// The card no longer answers. Programs that start to draw get another one.
    fn stopped(&self) -> bool {
        false
    }

    /// Maximum complete VirGL command stream, excluding the transport header.
    /// Zero means no support for extended VirGL submissions.
    fn virgl_submit_words(&self) -> u32 { 0 }

    /// The fixed-size VIRGL capset 1, version 1 (77 little-endian words).
    fn virgl_caps_v1(&mut self, _out: &mut [u8; 308]) -> bool {
        false
    }

    /// Device-reported Venus protocol data, independent of context support.
    fn venus_caps(&self) -> &[u8] {
        &[]
    }

    /// Fixed-size physical device records, including any software devices.
    fn venus_device_data(&self) -> &[u8] {
        &[]
    }

    /// Result of a completed vkEnumerateInstanceVersion, or zero.
    fn venus_version(&self) -> u32 {
        0
    }

    /// Run or retrieve the graphics queue diagnostic for this adapter.
    fn test_venus_queue(&mut self, _index: usize) -> bool {
        false
    }

    /// Allocate or retire a renderer for an additional Vulkan instance.
    fn venus_instance(&mut self, _destroy: u32) -> u32 {
        0
    }

    /// Attach an exported resource owned by this process to another renderer.
    fn venus_attach(&mut self, _instance: u32, _id: u32) -> bool {
        false
    }

    /// Allocate process-owned HOST3D storage and return its user VA and resource ID.
    fn venus_map(&mut self, _instance: u32, _bytes: u32, _memory: u64, _export: Option<bool>) -> Option<(u64, u32)> {
        None
    }

    /// Start to give storage back: its physical address and size. The caller
    /// removes the pages without the GPU lock and calls `venus_drop`.
    fn venus_leave(&mut self, _instance: u32, _id: u32, _address: u64) -> Option<(u64, u64)> {
        None
    }

    /// Physical address of the storage that the current program got at this
    /// address, and how many bytes follow.
    fn venus_place(&mut self, _address: u64) -> Option<(u64, u64)> {
        None
    }

    /// Finish it. `gone`: the program has no page of it left.
    fn venus_drop(&mut self, _id: u32, _gone: bool) -> bool {
        false
    }

    /// Submit validated ring management packets for the current process.
    fn venus_control(&mut self, _instance: u32, _words: &[u32]) -> bool {
        false
    }

    /// Ensure an independent Venus context exists for the current process.
    fn open_venus(&mut self) -> bool {
        false
    }

    /// Variable-size VIRGL2, length in bytes. Zero means unavailable.
    fn virgl_caps_v2(&mut self, _out: &mut [u8; 2048]) -> usize {
        0
    }

    fn release_3d_context(&mut self, _owner: u64) {}

    /// Whether ended programs still have memory on the card.
    fn has_leftovers(&self) -> bool {
        false
    }

    /// Take back a part of that, for some milliseconds. Returns whether there
    /// may be more.
    fn release_leftovers(&mut self) -> bool {
        false
    }

    /// Get the 3D hardware version (0 if no 3D support).
    fn hw_version_3d(&self) -> u32 {
        0
    }

    /// Submit raw SVGA3D command words to the GPU FIFO.
    /// The buffer must contain correctly formatted 3D command sequences.
    fn submit_3d_commands(&mut self, _words: &[u32]) -> bool {
        false
    }

    /// Upload data from kernel buffer to a GPU surface via DMA (GMR).
    /// `sid`: target surface ID. `data`: raw bytes to upload.
    /// `width`, `height`: surface dimensions (for DMA copy box).
    /// Returns true on success.
    fn dma_surface_upload(&mut self, _sid: u32, _data: &[u8], _width: u32, _height: u32) -> bool {
        false
    }

    /// Shape of a surface of the calling program, if this driver can write
    /// rectangles of it. Programs use `dma_surface_upload` otherwise.
    fn surface_shape(&mut self, _sid: u32) -> Option<libgpu_abi::texture::Shape> {
        None
    }

    /// Largest piece `write_surface` accepts.
    fn surface_piece_bytes(&self) -> usize {
        surface::PIECE_BYTES
    }

    /// Write one packed piece of a surface. The caller releases the device
    /// between pieces, so nothing may be kept from one call to the next.
    fn write_surface(&mut self, _write: &libgpu_abi::SurfaceWrite, _data: &[u8]) -> bool {
        false
    }

    /// Download data from a GPU surface to a kernel buffer via DMA (GMR).
    /// `sid`: source surface ID. `buf`: destination buffer for pixel data.
    /// `width`, `height`: surface dimensions (for DMA copy box).
    /// Returns true on success.
    fn dma_surface_download(
        &mut self,
        _sid: u32,
        _buf: &mut [u8],
        _width: u32,
        _height: u32,
    ) -> bool {
        false
    }

    /// Create a 3D resource via the control plane (virgl).
    /// Returns the allocated resource ID, or None on failure.
    fn create_3d_resource(
        &mut self,
        _target: u32,
        _format: u32,
        _bind: u32,
        _width: u32,
        _height: u32,
        _depth: u32,
        _array_size: u32,
        _last_level: u32,
        _nr_samples: u32,
        _flags: u32,
    ) -> Option<u32> {
        None
    }

    /// Destroy a 3D resource. Returns true on success.
    fn destroy_3d_resource(&mut self, _resource_id: u32) -> bool {
        false
    }

    // ── Monitor / EDID ──

    /// Number of display outputs (scanouts) this GPU supports.
    fn display_count(&self) -> u32 {
        1
    }

    /// Read the 128-byte EDID base block for the given output index.
    /// Returns `None` if EDID is not available for this output.
    fn read_edid(&mut self, _output: u32) -> Option<[u8; 128]> {
        None
    }

    /// Read the 128-byte EDID extension block (bytes 128-255) for the given output.
    /// Returns `None` if no extension block is available.
    fn read_edid_ext(&mut self, _output: u32) -> Option<[u8; 128]> {
        None
    }

    /// Return a handle to an already powered and routed SST port.
    /// No AUX transaction may run under the global GPU lock. The handle
    /// owns its per-port reservation until dropped.
    fn displayport_aux(&mut self, _output: u32) -> Option<Box<dyn displayport::Aux>> {
        None
    }

    /// Drivers with a single combined response override this to avoid
    /// requesting the same EDID twice.
    fn monitor_edid(&mut self, output: u32) -> Option<displayport::Edid> {
        let base = self.read_edid(output)?;
        let mut bytes = [0; 256];
        bytes[..128].copy_from_slice(&base);
        if base[126] != 0 {
            if let Some(ext) = self.read_edid_ext(output) {
                bytes[128..].copy_from_slice(&ext);
            }
        }
        displayport::Edid::from_bytes(&bytes)
    }

    /// Query display info for a given output: (width, height, enabled).
    /// Returns `None` if the output index is out of range.
    fn display_info(&self, _output: u32) -> Option<(u32, u32, bool)> {
        None
    }

    /// Re-query display info from hardware (not cached).
    /// Call this after boot has progressed to get up-to-date display dimensions.
    fn refresh_display_info(&mut self) {}

    // ── Per-output mode / framebuffer (multi-monitor) ──
    //
    // The single-output `set_mode`, `get_mode`, `update_rect`, `transfer_rect`,
    // `flush_display` operate on output 0. The `*_for_output` variants take an
    // explicit output index and let drivers expose multiple independent
    // scanouts. Drivers without multi-output support fall through to the
    // single-output path for `output == 0` and report `None` / no-op for
    // other indices.

    /// Activate a mode on output `output_id`. Returns (width, height, pitch,
    /// fb_phys) on success. For output 0, default delegates to `set_mode`.
    fn set_mode_for_output(
        &mut self,
        output_id: u32,
        width: u32,
        height: u32,
        bpp: u32,
    ) -> Option<(u32, u32, u32, u32)> {
        if output_id == 0 {
            self.set_mode(width, height, bpp)
        } else {
            None
        }
    }

    /// Current mode of output `output_id` as (width, height, pitch, fb_phys).
    /// Returns `None` if the output is not active.
    fn mode_for_output(&self, output_id: u32) -> Option<(u32, u32, u32, u32)> {
        if output_id == 0 {
            let (w, h, p, fb) = self.get_mode();
            if w > 0 && h > 0 {
                Some((w, h, p, fb))
            } else {
                None
            }
        } else {
            None
        }
    }

    /// Transfer a dirty region of output `output_id` from guest RAM to GPU.
    /// Default: delegates to `transfer_rect` for output 0.
    fn transfer_rect_for_output(&mut self, output_id: u32, x: u32, y: u32, w: u32, h: u32) {
        if output_id == 0 {
            self.transfer_rect(x, y, w, h);
        }
    }

    /// Flush a region of output `output_id` to the host display.
    /// Default: delegates to `flush_display` for output 0.
    fn flush_for_output(&mut self, output_id: u32, x: u32, y: u32, w: u32, h: u32) {
        if output_id == 0 {
            self.flush_display(x, y, w, h);
        }
    }

    /// Combined transfer + flush for output `output_id` (legacy update_rect
    /// fast-path). Default: delegates to `update_rect` for output 0.
    fn update_rect_for_output(&mut self, output_id: u32, x: u32, y: u32, w: u32, h: u32) {
        if output_id == 0 {
            self.update_rect(x, y, w, h);
        }
    }

    /// Structured per-output information (modes, EDID, physical size).
    ///
    /// Default builds an [`OutputInfo`] from the legacy `display_info` /
    /// `read_edid` / `get_mode` methods so existing single-output drivers
    /// (Bochs, VMware, VirtualBox) automatically report a sane single-entry
    /// list without modification. Multi-output drivers should override this
    /// to fill in the per-scanout mode list and EDID metadata.
    fn output_info(&mut self, output_id: u32) -> Option<output::OutputInfo> {
        if output_id >= self.display_count() {
            return None;
        }
        let mut info = output::OutputInfo::placeholder(output_id);
        if let Some((w, h, enabled)) = self.display_info(output_id) {
            info.connected = enabled;
            if w > 0 && h > 0 {
                info.preferred_mode = Some(output::OutputMode::new(w, h));
            }
        } else if output_id == 0 {
            // Legacy single-output driver: synthesise from get_mode.
            let (w, h, _, _) = self.get_mode();
            info.connected = w > 0 && h > 0;
            if info.connected {
                info.preferred_mode = Some(output::OutputMode::new(w, h));
            }
        }
        if output_id == 0 {
            let (w, h, _, _) = self.get_mode();
            info.modes.extend(
                self.supported_modes().iter().map(|&(w, h)| output::OutputMode::new(w, h)),
            );
            if w > 0 && h > 0 {
                let current = output::OutputMode::new(w, h);
                info.current_mode = Some(current);
                if !info.modes.iter().any(|m| (m.width, m.height) == (w, h)) {
                    info.modes.push(current);
                }
            }
        }
        // Hash whichever EDID block we can read — used by displayd to
        // identify the same monitor across hotplug.
        if let Some(edid) = self.read_edid(output_id) {
            info.edid_hash = output::edid_hash(&edid);
            // PNPID is encoded in EDID bytes 8-9, big-endian, 5-bit
            // letters with bias 'A'-1.
            let raw = ((edid[8] as u16) << 8) | (edid[9] as u16);
            info.manufacturer[0] = b'A' + (((raw >> 10) & 0x1F) as u8).saturating_sub(1);
            info.manufacturer[1] = b'A' + (((raw >> 5) & 0x1F) as u8).saturating_sub(1);
            info.manufacturer[2] = b'A' + ((raw & 0x1F) as u8).saturating_sub(1);
            info.manufacturer[3] = 0;
            // Physical size: EDID bytes 21 (h cm) and 22 (v cm). Convert to mm.
            info.physical_mm = ((edid[21] as u16) * 10, (edid[22] as u16) * 10);
        }
        Some(info)
    }

    /// Configure scanout `output_id` to mirror `source_output_id`'s
    /// framebuffer (zero-copy mirror via shared resource_id, per the
    /// virtio-gpu spec's "create a single framebuffer, link it to all
    /// displays" idiom).
    ///
    /// Default returns `false` — single-output drivers cannot mirror.
    /// Multi-output drivers override this with `SET_SCANOUT(output_id,
    /// shared_resource_id, source_rect)`.
    ///
    /// The compositor's per-output flush walks `mirror_of` so that damage
    /// delivered to the source output also reaches the mirror outputs.
    fn set_output_mirror(&mut self, _output_id: u32, _source_output_id: u32) -> bool {
        false
    }

    /// Atomically apply a complete display layout.
    ///
    /// Default implementation pre-validates against the currently reported
    /// outputs and then walks the entries in three passes (disable removed
    /// outputs first, reconfigure existing modes, finally enable new
    /// outputs) to minimise visible glitches — the same ordering DRM uses
    /// for atomic commits. Drivers that need a more native primitive
    /// (e.g. virtio-gpu can batch SET_SCANOUTs in the control queue) may
    /// override this.
    ///
    /// Validation errors leave the previous layout untouched. A runtime
    /// device error can occur after earlier outputs have changed.
    fn apply_layout(&mut self, layout: &output::OutputLayout) -> Result<(), output::LayoutError> {
        // Build the "currently present" snapshot to validate against.
        let total = self.display_count();
        let mut present = alloc::vec::Vec::with_capacity(total as usize);
        for id in 0..total {
            if let Some(info) = self.output_info(id) {
                present.push(info);
            }
        }
        layout.validate(&present)?;

        // Pass 1: disable outputs that are present but not in the new layout.
        for id in 0..total {
            if !layout.entries.iter().any(|e| e.id == id) {
                // Disable by setting a zero-size mode. Drivers that don't
                // support per-output disable will simply no-op here.
                self.set_mode_for_output(id, 0, 0, 32);
            }
        }

        // Pass 2: reconfigure / enable own-framebuffer outputs.
        let mut remap = false;
        for entry in layout.entries.iter().filter(|e| e.mirror_of.is_none()) {
            let (width, height) = (entry.mode.width, entry.mode.height);
            // A DPI-only change must not reset a scanout or its front page.
            if present.iter().any(|info| {
                info.id == entry.id
                    && info.mirror_of.is_none()
                    && info.current_mode.map(|m| (m.width, m.height)) == Some((width, height))
            }) {
                continue;
            }
            remap |= entry.id == 0;
            let actual = self.set_mode_for_output(entry.id, width, height, entry.mode.bpp as u32);
            if actual.map(|(w, h, _, _)| (w, h)) != Some((width, height)) {
                return Err(output::LayoutError::ModeUnsupported {
                    output: entry.id,
                    width,
                    height,
                });
            }
        }

        // Pass 3: wire up mirrors. Source outputs are guaranteed to be
        // configured by pass 2 because validate() rejects mirror chains.
        for entry in layout.entries.iter().filter(|e| e.mirror_of.is_some()) {
            let source = entry.mirror_of.unwrap();
            if !self.set_output_mirror(entry.id, source) {
                return Err(output::LayoutError::MirrorUnsupported {
                    output: entry.id,
                    target: source,
                });
            }
        }

        // Cache per-output rotation for sys_display_get_rotation. Outputs
        // not present in the new layout are reset to 0 (landscape).
        for id in 0..total {
            let rot = layout
                .entries
                .iter()
                .find(|e| e.id == id)
                .map(|e| e.rotation)
                .unwrap_or(0);
            remap |= id == 0 && output_rotation(id) != rot as u32;
            set_output_rotation(id, rot);
        }

        // Wake the compositor: it polls SYS_DISPLAY_POLL_EVENT and
        // refreshes per-output state (back buffer dimensions, etc.) when
        // it sees a layout-level change. Without this the compositor
        // never learns that an output just rotated.
        if let Some(primary) = layout.primary() {
            PRIMARY_OUTPUT.store(primary.id, Ordering::Relaxed);
            push_display_event(output::DisplayEvent::LayoutApplied {
                scale: primary.scale,
                remap,
            });
        }

        Ok(())
    }

    /// Drain one [`DisplayEvent`] from the driver's hotplug queue, if any.
    ///
    /// Polled by the compositor (via `SYS_DISPLAY_POLL_EVENT`) to discover
    /// connector changes. The kernel display subsystem also fans out a
    /// `LayoutApplied` event after a successful `apply_layout`. Drivers
    /// that override this to surface their own (hotplug IRQ etc.) events
    /// should also drain the global queue via `pop_display_event` so
    /// kernel-emitted events aren't swallowed.
    fn poll_display_event(&mut self) -> Option<output::DisplayEvent> {
        pop_display_event()
    }

    /// Move the hardware cursor on a specific output (multi-monitor
    /// HW-cursor routing). `x` / `y` are coordinates *local* to the
    /// scanout — the compositor subtracts the output's virtual_x/y
    /// before calling. Default routes output 0 to the legacy
    /// `move_cursor`; other outputs are silently no-op on drivers
    /// that don't expose per-scanout cursors. virtio-gpu overrides
    /// this to emit `MOVE_CURSOR` with the right `scanout_id`.
    fn move_cursor_for_output(&mut self, output_id: u32, x: u32, y: u32) {
        if output_id == 0 {
            self.move_cursor(x, y);
        }
    }

    /// Show or hide the hardware cursor on a specific output. The
    /// compositor uses this to make the HW cursor "follow" the user
    /// across output boundaries: hide on the previous output, show
    /// on the new one. Default delegates to the single-cursor
    /// `show_cursor` for output 0.
    fn show_cursor_for_output(&mut self, output_id: u32, visible: bool) {
        if output_id == 0 {
            self.show_cursor(visible);
        }
    }
}

// ──────────────────────────────────────────────
// Global GPU instance
// ──────────────────────────────────────────────

/// Global GPU driver instance, set during PCI probe.
///
/// Uses a yielding [`Mutex`] (not a spinlock) so that long-running DMA
/// operations inside the driver (VirtIO virtqueue polling, VMware SVGA FIFO
/// sync) do **not** hold interrupts disabled. The timer IRQ keeps firing,
/// other threads keep running, and the scheduler cannot deadlock.
///
/// Rule: never acquire this lock from an interrupt handler. IRQ-context code
/// that needs GPU state must use [`try_lock_gpu`] (non-blocking) and handle
/// the `None` case gracefully.
static GPU: Mutex<adapters::Devices> = Mutex::new(adapters::Devices::new());

// Only accessed under the GPU mutex. Never hold this lock across driver I/O.
static SETTINGS_KEYS: crate::sync::spinlock::Spinlock<output::SettingsKeys> =
    crate::sync::spinlock::Spinlock::new(output::SettingsKeys::new());

pub(crate) fn settings_keys(outputs: &[(u32, u64)]) -> [u64; MAX_OUTPUTS] {
    SETTINGS_KEYS.lock().assign(outputs)
}

/// Per-output rotation table, in 90° steps (0..=3). 0 = native landscape
/// (the boot default). Updated by `apply_layout` whenever a layout is
/// committed; read by `sys_display_get_rotation` so the compositor can
/// learn whether to apply software rotation when blitting.
static OUTPUT_ROTATION: [AtomicU32; output::MAX_OUTPUTS] = [
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
];

/// Global queue of layout-level display events, fanned out from
/// `apply_layout` (and any other place that wants to wake the
/// compositor's poll loop). The driver's own `poll_display_event`
/// drains this queue first; only when it's empty does the driver
/// surface its hardware-level events. Bounded to a small size — we
/// only ever signal "something changed", repeats coalesce into one.
static GLOBAL_DISPLAY_EVENTS: Mutex<alloc::collections::VecDeque<output::DisplayEvent>> =
    Mutex::new(alloc::collections::VecDeque::new());

/// Push a display event onto the kernel-global queue. Called from
/// `apply_layout` after a successful commit so the compositor learns
/// to re-derive its per-output state (back buffer dimensions when an
/// orientation toggles, virtual rect on a layout change, etc.).
pub fn push_display_event(ev: output::DisplayEvent) {
    let mut q = GLOBAL_DISPLAY_EVENTS.lock();
    use output::DisplayEvent::{HotplugChanged, LayoutApplied};
    for pending in q.iter_mut() {
        match (pending, &ev) {
            (LayoutApplied { scale, remap }, LayoutApplied { scale: new_scale, remap: changed }) => {
                // Latest scale wins, but never forget an earlier mode
                // switch even if the final edit changed only the DPI.
                *scale = *new_scale;
                *remap |= *changed;
                return;
            }
            (HotplugChanged, HotplugChanged) => return,
            _ => {}
        }
    }
    q.push_back(ev);
}

/// Drain one event from the global queue. Drivers call this from
/// their `poll_display_event` so user-space sees both kernel-emitted
/// events (layout change) and driver-emitted ones (hotplug IRQ).
pub fn pop_display_event() -> Option<output::DisplayEvent> {
    GLOBAL_DISPLAY_EVENTS.lock().pop_front()
}

/// Read the rotation cached for `output_id`, or 0 if the id is out of
/// range. Cheap atomic load; safe to call from any context.
pub fn output_rotation(output_id: u32) -> u32 {
    let idx = output_id as usize;
    if idx >= output::MAX_OUTPUTS {
        return 0;
    }
    OUTPUT_ROTATION[idx].load(core::sync::atomic::Ordering::Relaxed)
}

/// Update the cached rotation for `output_id`. Called by `apply_layout`
/// after a successful layout commit.
pub fn set_output_rotation(output_id: u32, rotation: u8) {
    let idx = output_id as usize;
    if idx >= output::MAX_OUTPUTS {
        return;
    }
    OUTPUT_ROTATION[idx].store(rotation as u32, core::sync::atomic::Ordering::Relaxed);
}

/// Register a GPU driver (called from HAL driver factory during PCI probe).
/// Clears the poison flag if set from a previous crash.
pub fn register(driver: Box<dyn GpuDriver>, display_id: Option<u16>) {
    crate::serial_verbose_println!("  GPU: registered '{}'", driver.name());
    let card = display_id.and_then(adapters::card_at);
    let mut gpu = GPU.lock();
    gpu.show(driver, display_id, card);
    *SETTINGS_KEYS.lock() = output::SettingsKeys::new();
    // Replacing scanout alone cannot recover a poisoned render queue.
    if gpu.offload.is_none() {
        GPU_POISONED.store(false, Ordering::Release);
    }
}

/// Access the registered GPU driver within a closure.
///
/// Acquires the GPU [`Mutex`] with interrupts **enabled** — safe to hold
/// across long operations (DMA, FIFO sync, VirtIO polling). Returns `None`
/// if no driver is registered, poisoned after a crash, or the vtable appears
/// corrupted.
pub fn with_gpu<F, R>(f: F) -> Option<R>
where
    F: FnOnce(&mut dyn GpuDriver) -> R,
{
    access(Some(false), false, f)
}

/// After a sleep without power
pub(crate) fn power_back() {
    with_gpu(|gpu| gpu.power_back());
}

/// Render resources belong to one address space and one device for life.
pub fn with_renderer<R>(f: impl FnOnce(&mut dyn GpuDriver) -> R) -> Option<R> {
    access(None, true, f)
}

/// Probing capability sets must not prevent a later explicit selection.
pub fn probe_renderer<R>(f: impl FnOnce(&mut dyn GpuDriver) -> R) -> Option<R> {
    access(None, false, f)
}

fn access<R>(fixed: Option<bool>, bind: bool, f: impl FnOnce(&mut dyn GpuDriver) -> R) -> Option<R> {
    // Fast-path reject: if the GPU was force-unlocked after a crash, the driver
    // state is potentially corrupt. All further calls are blocked until re-init.
    if GPU_POISONED.load(Ordering::Relaxed) {
        return None;
    }
    let mut gpu = GPU.lock();
    if GPU_POISONED.load(Ordering::Acquire) { return None; }
    let secondary = match fixed {
        Some(secondary) => secondary,
        None if bind => GPU_OWNERS.lock().pin(adapters::owner(), gpu.auto())?,
        None => GPU_OWNERS.lock().get(adapters::owner(), gpu.auto()).0,
    };
    let boxed = gpu.target(secondary)?;
    let driver: &mut dyn GpuDriver = boxed.as_mut();
    let fat: [usize; 2] = unsafe { core::mem::transmute_copy(&(driver as *const dyn GpuDriver)) };
    LAST_GPU_DRIVER_DATA.store(fat[0] as u32, Ordering::Relaxed);
    LAST_GPU_DRIVER_VTABLE_LO.store(fat[1] as u32, Ordering::Relaxed);
    LAST_GPU_DRIVER_VTABLE_HI.store((fat[1] >> 32) as u32, Ordering::Relaxed);
    if !validate_gpu_vtable(driver) {
        return None;
    }
    adapters::working(secondary);
    let result = f(driver);
    adapters::working(false);
    Some(result)
}

/// Last observed GPU trait-object raw pointers for crash diagnostics.
pub fn last_driver_ptrs() -> (u32, u64) {
    let data = LAST_GPU_DRIVER_DATA.load(Ordering::Relaxed);
    let vtable_lo = LAST_GPU_DRIVER_VTABLE_LO.load(Ordering::Relaxed) as u64;
    let vtable_hi = LAST_GPU_DRIVER_VTABLE_HI.load(Ordering::Relaxed) as u64;
    (data, vtable_lo | (vtable_hi << 32))
}

/// Check if a GPU driver is registered and not poisoned.
pub fn is_available() -> bool {
    !GPU_POISONED.load(Ordering::Relaxed) && GPU.lock().is_some()
}

/// Check if the GPU was poisoned after a crash (force-unlock).
/// The compositor can use this to detect that a GPU re-init is needed.
pub fn is_gpu_poisoned() -> bool {
    GPU_POISONED.load(Ordering::Relaxed)
}

/// A fault on a different CPU must not poison an unrelated drawing operation.
pub fn is_gpu_locked_by(tid: u32) -> bool {
    GPU.is_owned_by_thread(tid)
}

/// The thread that draws, for messages.
pub(crate) fn lock_owner() -> Option<u32> {
    GPU.owner()
}

/// Force-release the GPU mutex from a crash/fault handler.
///
/// If the second card was at work, only that one is out of use. Otherwise this
/// poisons the GPU: all subsequent `with_gpu()` calls return `None` until
/// the GPU driver is re-registered. This prevents use of potentially corrupt
/// driver state (partially modified DMA buffers, inconsistent virtqueue, etc.)
/// that caused the original crash.
///
/// # Safety
/// Only call when the current thread is known to hold the GPU mutex and is
/// about to be terminated.
pub unsafe fn force_unlock_gpu() {
    if adapters::offload_crashed() {
        crate::serial_println!("  GPU: the second graphics card is out of use, the screen keeps working");
    } else {
        GPU_POISONED.store(true, Ordering::Release);
    }
    GPU.force_unlock();
}

/// Fast path for a single compositor blit. The caller still owns the
/// software frame and can copy it immediately if another GPU job is active.
pub(crate) fn try_scanout_blit(cmd: [u32; 9]) -> u32 {
    let Some(mut devices) = try_lock_gpu() else {
        return if is_gpu_poisoned() { u32::MAX } else { 0 };
    };
    let Some(driver) = devices.display.as_deref_mut() else {
        return u32::MAX;
    };
    if is_gpu_poisoned()
        || !validate_gpu_vtable(driver)
        || !driver.live_scanout()
    {
        return u32::MAX;
    }
    // Give the display owner a chance to release a lost power lease.
    // The driver validates readiness immediately before submission.
    let done = match cmd[0] {
        2 => driver.accel_fill_rect(cmd[1], cmd[2], cmd[3], cmd[4], cmd[5]),
        3 => driver.accel_copy_rect(cmd[1], cmd[2], cmd[3], cmd[4], cmd[5], cmd[6]),
        _ => false,
    };
    if !done && !driver.has_accel() {
        u32::MAX
    } else {
        done as u32
    }
}

/// The compositor holds its scene lock. Never block on another GPU operation.
pub(crate) fn try_select_page(page: u32, pitch: u32, height: u32) -> bool {
    let Some(mut devices) = try_lock_gpu() else { return false };
    let Some(g) = devices.display.as_deref_mut() else { return false };
    if is_gpu_poisoned() || !validate_gpu_vtable(g) || page > 1 {
        return false;
    }
    let (_, h, stride, _) = g.get_mode();
    (stride, h) == (pitch, height) && g.scanout_page().is_some() && g.select_page(page)
}

/// Non-blocking GPU access (for use during panic/RSOD where yielding is not safe).
///
/// Returns `Some(guard)` only if the mutex is currently free and not poisoned.
/// Callers **must** handle `None` gracefully — the GPU may be in use by another thread.
pub fn try_lock_gpu() -> Option<crate::sync::mutex::MutexGuard<'static, adapters::Devices>>
{
    if GPU_POISONED.load(Ordering::Relaxed) {
        return None;
    }
    GPU.try_lock()
}

// ──────────────────────────────────────────────
// Boot splash cursor: IRQ-time HW cursor updates
// ──────────────────────────────────────────────

static SPLASH_CURSOR_ACTIVE: AtomicBool = AtomicBool::new(false);
static SPLASH_CURSOR_X: AtomicI32 = AtomicI32::new(0);
static SPLASH_CURSOR_Y: AtomicI32 = AtomicI32::new(0);
static SPLASH_SCREEN_W: AtomicU32 = AtomicU32::new(1024);
static SPLASH_SCREEN_H: AtomicU32 = AtomicU32::new(768);

/// Enable boot-splash cursor mode. The mouse IRQ handler will directly
/// update the HW cursor position via GPU I/O registers, bypassing the
/// compositor. This ensures lag-free cursor movement during boot.
pub fn enable_splash_cursor(screen_w: u32, screen_h: u32) {
    SPLASH_SCREEN_W.store(screen_w, Ordering::Relaxed);
    SPLASH_SCREEN_H.store(screen_h, Ordering::Relaxed);
    SPLASH_CURSOR_X.store((screen_w / 2) as i32, Ordering::Relaxed);
    SPLASH_CURSOR_Y.store((screen_h / 2) as i32, Ordering::Relaxed);
    SPLASH_CURSOR_ACTIVE.store(true, Ordering::Release);
}

/// Disable kernel-side HW cursor tracking.
pub fn disable_splash_cursor() {
    SPLASH_CURSOR_ACTIVE.store(false, Ordering::Release);
}

/// Check if kernel-side cursor tracking is active.
pub fn is_splash_cursor_active() -> bool {
    SPLASH_CURSOR_ACTIVE.load(Ordering::Acquire)
}

/// Update the screen dimensions for kernel-side cursor clamping.
/// Called on resolution change so the cursor stays within bounds.
pub fn update_cursor_bounds(screen_w: u32, screen_h: u32) {
    SPLASH_SCREEN_W.store(screen_w, Ordering::Relaxed);
    SPLASH_SCREEN_H.store(screen_h, Ordering::Relaxed);
    // Clamp current position to new bounds
    let x = SPLASH_CURSOR_X.load(Ordering::Relaxed);
    let y = SPLASH_CURSOR_Y.load(Ordering::Relaxed);
    SPLASH_CURSOR_X.store(x.min(screen_w as i32 - 1).max(0), Ordering::Relaxed);
    SPLASH_CURSOR_Y.store(y.min(screen_h as i32 - 1).max(0), Ordering::Relaxed);
}

/// Called from mouse IRQ handler when a complete packet is assembled.
/// Updates the HW cursor position directly at IRQ time if splash mode is active.
/// Returns true if handled (splash active), false otherwise (normal compositor path).
pub fn splash_cursor_move(dx: i32, dy: i32) -> bool {
    if !SPLASH_CURSOR_ACTIVE.load(Ordering::Acquire) {
        return false;
    }
    let sw = SPLASH_SCREEN_W.load(Ordering::Relaxed) as i32;
    let sh = SPLASH_SCREEN_H.load(Ordering::Relaxed) as i32;

    // Atomically update cursor position
    let old_x = SPLASH_CURSOR_X.load(Ordering::Relaxed);
    let old_y = SPLASH_CURSOR_Y.load(Ordering::Relaxed);
    let new_x = (old_x + dx).max(0).min(sw - 1);
    let new_y = (old_y + dy).max(0).min(sh - 1);
    SPLASH_CURSOR_X.store(new_x, Ordering::Relaxed);
    SPLASH_CURSOR_Y.store(new_y, Ordering::Relaxed);

    // Update HW cursor via GPU (try_lock to avoid deadlock from IRQ context)
    if let Some(mut gpu) = GPU.try_lock() {
        if let Some(g) = gpu.as_mut() {
            let driver: &mut dyn GpuDriver = g.as_mut();
            if validate_gpu_vtable(driver) {
                driver.move_cursor(new_x as u32, new_y as u32);
            }
        }
    }
    true
}

/// Get the current splash cursor position (used by compositor on transition).
pub fn splash_cursor_position() -> (i32, i32) {
    (
        SPLASH_CURSOR_X.load(Ordering::Relaxed),
        SPLASH_CURSOR_Y.load(Ordering::Relaxed),
    )
}

// ── HAL integration ─────────────────────────────────────────────────────────

use crate::drivers::hal::{
    Driver, DriverError, DriverType, IOCTL_DISPLAY_FLIP, IOCTL_DISPLAY_GET_MODE,
    IOCTL_DISPLAY_GET_PITCH, IOCTL_DISPLAY_HAS_ACCEL, IOCTL_DISPLAY_HAS_HW_CURSOR,
    IOCTL_DISPLAY_IS_DBLBUF, IOCTL_DISPLAY_LIST_MODES, IOCTL_DISPLAY_SET_MODE,
};
use crate::drivers::pci::PciDevice;

struct GpuHalDriver {
    name: &'static str,
    render_only: bool,
}

impl Driver for GpuHalDriver {
    fn name(&self) -> &str {
        self.name
    }
    fn driver_type(&self) -> DriverType {
        if self.render_only { DriverType::Char } else { DriverType::Display }
    }
    fn init(&mut self) -> Result<(), DriverError> {
        Ok(())
    }
    fn read(&self, _offset: usize, _buf: &mut [u8]) -> Result<usize, DriverError> {
        Err(DriverError::NotSupported)
    }
    fn write(&self, _offset: usize, _buf: &[u8]) -> Result<usize, DriverError> {
        Err(DriverError::NotSupported)
    }
    fn ioctl(&mut self, cmd: u32, arg: u32) -> Result<u32, DriverError> {
        if self.render_only || !is_available() {
            return Err(DriverError::NotSupported);
        }
        match cmd {
            IOCTL_DISPLAY_GET_MODE => with_gpu(|g| {
                let (w, h, _, _) = g.get_mode();
                w | (h << 16)
            })
            .ok_or(DriverError::IoError),
            IOCTL_DISPLAY_FLIP => {
                with_gpu(|g| g.flip());
                Ok(0)
            }
            IOCTL_DISPLAY_IS_DBLBUF => Ok(with_gpu(|g| g.has_double_buffer() as u32).unwrap_or(0)),
            IOCTL_DISPLAY_GET_PITCH => with_gpu(|g| {
                let (_, _, pitch, _) = g.get_mode();
                pitch
            })
            .ok_or(DriverError::IoError),
            IOCTL_DISPLAY_SET_MODE => {
                let w = arg & 0xFFFF;
                let h = (arg >> 16) & 0xFFFF;
                with_gpu(|g| g.set_mode(w, h, 32).map(|(w, h, _, _)| w | (h << 16)))
                    .flatten()
                    .ok_or(DriverError::IoError)
            }
            IOCTL_DISPLAY_LIST_MODES => {
                Ok(with_gpu(|g| g.supported_modes().len() as u32).unwrap_or(0))
            }
            IOCTL_DISPLAY_HAS_ACCEL => Ok(with_gpu(|g| g.has_accel() as u32).unwrap_or(0)),
            IOCTL_DISPLAY_HAS_HW_CURSOR => Ok(with_gpu(|g| g.has_hw_cursor() as u32).unwrap_or(0)),
            _ => Err(DriverError::NotSupported),
        }
    }
}

/// Create a HAL Driver wrapper for the GPU subsystem (called from driver probe).
pub(crate) fn create_hal_driver(name: &'static str) -> Option<Box<dyn Driver>> {
    Some(Box::new(GpuHalDriver { name, render_only: false }))
}

/// Auto-detect and initialize VirtualBox GPU (VBoxSVGA vs VBoxVGA based on BAR0).
pub fn vbox_probe(pci: &PciDevice) -> Option<Box<dyn Driver>> {
    if adapters::render_only(pci) { return None; }
    if pci.bars[0] & 1 != 0 {
        crate::serial_verbose_println!("  GPU: VBoxSVGA detected (SVGA II mode)");
        vmware_svga::init_and_register(pci);
        create_hal_driver("VBoxSVGA")
    } else {
        crate::serial_verbose_println!("  GPU: VBoxVGA detected (HGSMI mode)");
        vbox_vga::init_and_register(pci);
        create_hal_driver("VBoxVGA (HGSMI)")
    }
}

/// Probe for Bochs/QEMU VGA (already initialized via VBE during boot).
pub fn bochs_probe(_pci: &PciDevice) -> Option<Box<dyn Driver>> {
    create_hal_driver("Bochs/QEMU VGA")
}

/// Fallback probe for generic VGA-compatible controller.
pub fn generic_vga_probe(_pci: &PciDevice) -> Option<Box<dyn Driver>> {
    create_hal_driver("Generic VGA")
}
