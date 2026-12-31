//! VirtIO GPU driver (2D mode).
//!
//! PCI device: vendor 0x1AF4, device 0x1050 (modern VirtIO GPU).
//! Uses the VirtIO transport layer with two queues: controlq (display commands)
//! and cursorq (cursor updates). Supports damage-based display updates via
//! TRANSFER_TO_HOST_2D + RESOURCE_FLUSH, and full-color ARGB hardware cursor.
//!
//! QEMU: `-vga virtio` (virtio-vga with VGA BIOS compat) or `-device virtio-gpu-pci`.

mod grid;
mod venus;
use super::GpuDriver;
use crate::drivers::pci::PciDevice;
use crate::drivers::virtio::virtqueue::VirtQueue;
use crate::drivers::virtio::{self, VirtioDevice, VIRTIO_F_VERSION_1};
use crate::memory::address::{PhysAddr, VirtAddr};
use crate::memory::{physical, physmap, virtual_mem};
use alloc::boxed::Box;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU32, Ordering};

const PRIMARY_FB_VMAP_BASE: u64 = 0xFFFF_FFFF_C000_0000;
const PRIMARY_FB_VMAP_MAX_BYTES: usize = 128 * 1024 * 1024;

// ──────────────────────────────────────────────
// VirtIO GPU Command Types
// ──────────────────────────────────────────────

const VIRTIO_GPU_CMD_GET_DISPLAY_INFO: u32 = 0x0100;
const VIRTIO_GPU_CMD_RESOURCE_CREATE_2D: u32 = 0x0101;
const VIRTIO_GPU_CMD_RESOURCE_UNREF: u32 = 0x0102;
const VIRTIO_GPU_CMD_SET_SCANOUT: u32 = 0x0103;
const VIRTIO_GPU_CMD_RESOURCE_FLUSH: u32 = 0x0104;
const VIRTIO_GPU_CMD_TRANSFER_TO_HOST_2D: u32 = 0x0105;
const VIRTIO_GPU_CMD_RESOURCE_ATTACH_BACKING: u32 = 0x0106;
const VIRTIO_GPU_CMD_RESOURCE_DETACH_BACKING: u32 = 0x0107;

// 3D (virgl) commands
const VIRTIO_GPU_CMD_CTX_CREATE: u32 = 0x0200;
const VIRTIO_GPU_CMD_CTX_DESTROY: u32 = 0x0201;
const VIRTIO_GPU_CMD_CTX_ATTACH_RESOURCE: u32 = 0x0202;
const VIRTIO_GPU_CMD_CTX_DETACH_RESOURCE: u32 = 0x0203;
const VIRTIO_GPU_CMD_RESOURCE_CREATE_3D: u32 = 0x0204;
const VIRTIO_GPU_CMD_TRANSFER_TO_HOST_3D: u32 = 0x0205;
const VIRTIO_GPU_CMD_TRANSFER_FROM_HOST_3D: u32 = 0x0206;
const VIRTIO_GPU_CMD_SUBMIT_3D: u32 = 0x0207;

const VIRTIO_GPU_CMD_GET_CAPSET_INFO: u32 = 0x0108;
const VIRTIO_GPU_CMD_GET_CAPSET: u32 = 0x0109;

// EDID query (QEMU 3.1+, requires edid=on in device config)
const VIRTIO_GPU_CMD_GET_EDID: u32 = 0x010A;

const VIRTIO_GPU_CMD_UPDATE_CURSOR: u32 = 0x0300;
const VIRTIO_GPU_CMD_MOVE_CURSOR: u32 = 0x0301;

// Feature bits
const VIRTIO_GPU_F_VIRGL: u64 = 1 << 0;
const VIRTIO_GPU_F_EDID: u64 = 1 << 1;
const VIRTIO_GPU_F_RESOURCE_BLOB: u64 = 1 << 3;
const VIRTIO_GPU_F_CONTEXT_INIT: u64 = 1 << 4;
const VENUS_FEATURES: u64 = VIRTIO_GPU_F_RESOURCE_BLOB | VIRTIO_GPU_F_CONTEXT_INIT;
const VENUS_CAPSET: u32 = 4;

// ──────────────────────────────────────────────
// VirtIO GPU Response Types
// ──────────────────────────────────────────────

const VIRTIO_GPU_RESP_OK_NODATA: u32 = 0x1100;
const VIRTIO_GPU_RESP_OK_DISPLAY_INFO: u32 = 0x1101;
const VIRTIO_GPU_RESP_OK_CAPSET_INFO: u32 = 0x1102;
const VIRTIO_GPU_RESP_OK_CAPSET: u32 = 0x1103;
const VIRTIO_GPU_RESP_OK_EDID: u32 = 0x1104;

static LAST_CTRL_CMD_TYPE: AtomicU32 = AtomicU32::new(0);
static LAST_CURSOR_CMD_TYPE: AtomicU32 = AtomicU32::new(0);
static LAST_TRANSFER_RESOURCE_ID: AtomicU32 = AtomicU32::new(0);
static LAST_TRANSFER_X: AtomicU32 = AtomicU32::new(0);
static LAST_TRANSFER_Y: AtomicU32 = AtomicU32::new(0);
static LAST_TRANSFER_W: AtomicU32 = AtomicU32::new(0);
static LAST_TRANSFER_H: AtomicU32 = AtomicU32::new(0);
static LAST_TRANSFER_OFFSET_LO: AtomicU32 = AtomicU32::new(0);
static LAST_TRANSFER_OFFSET_HI: AtomicU32 = AtomicU32::new(0);
static LAST_CONTROL_Q_QSIZE: AtomicU32 = AtomicU32::new(0);
static LAST_CONTROL_Q_AVAIL: AtomicU32 = AtomicU32::new(0);
static LAST_CONTROL_Q_USED: AtomicU32 = AtomicU32::new(0);
static LAST_CONTROL_Q_FREE: AtomicU32 = AtomicU32::new(0);
static LAST_CONTROL_Q_BROKEN: AtomicU32 = AtomicU32::new(0);
static LAST_CURSOR_Q_QSIZE: AtomicU32 = AtomicU32::new(0);
static LAST_CURSOR_Q_AVAIL: AtomicU32 = AtomicU32::new(0);
static LAST_CURSOR_Q_USED: AtomicU32 = AtomicU32::new(0);
static LAST_CURSOR_Q_FREE: AtomicU32 = AtomicU32::new(0);
static LAST_CURSOR_Q_BROKEN: AtomicU32 = AtomicU32::new(0);

// ──────────────────────────────────────────────
// VirtIO GPU Pixel Formats
// ──────────────────────────────────────────────

const VIRTIO_GPU_FORMAT_B8G8R8X8_UNORM: u32 = 2;
const VIRTIO_GPU_FORMAT_B8G8R8A8_UNORM: u32 = 1;

// ──────────────────────────────────────────────
// Command Structures (all repr(C), no padding)
// ──────────────────────────────────────────────

/// Common header for all VirtIO GPU commands and responses (24 bytes).
#[repr(C)]
#[derive(Clone, Copy)]
struct GpuCtrlHdr {
    type_: u32,
    flags: u32,
    fence_id: u64,
    ctx_id: u32,
    ring_idx: u8,
    padding: [u8; 3],
}

impl GpuCtrlHdr {
    fn new(type_: u32) -> Self {
        GpuCtrlHdr {
            type_,
            flags: 0,
            fence_id: 0,
            ctx_id: 0,
            ring_idx: 0,
            padding: [0; 3],
        }
    }
}

/// RESOURCE_CREATE_2D command (header + 4 fields).
#[repr(C)]
#[derive(Clone, Copy)]
struct ResourceCreate2d {
    hdr: GpuCtrlHdr,
    resource_id: u32,
    format: u32,
    width: u32,
    height: u32,
}

/// RESOURCE_UNREF command.
#[repr(C)]
#[derive(Clone, Copy)]
struct ResourceUnref {
    hdr: GpuCtrlHdr,
    resource_id: u32,
    padding: u32,
}

/// SET_SCANOUT command.
#[repr(C)]
#[derive(Clone, Copy)]
struct SetScanout {
    hdr: GpuCtrlHdr,
    r_x: u32,
    r_y: u32,
    r_width: u32,
    r_height: u32,
    scanout_id: u32,
    resource_id: u32,
}

/// TRANSFER_TO_HOST_2D command.
#[repr(C)]
#[derive(Clone, Copy)]
struct TransferToHost2d {
    hdr: GpuCtrlHdr,
    r_x: u32,
    r_y: u32,
    r_width: u32,
    r_height: u32,
    offset: u64,
    resource_id: u32,
    padding: u32,
}

/// RESOURCE_FLUSH command.
#[repr(C)]
#[derive(Clone, Copy)]
struct ResourceFlush {
    hdr: GpuCtrlHdr,
    r_x: u32,
    r_y: u32,
    r_width: u32,
    r_height: u32,
    resource_id: u32,
    padding: u32,
}

/// RESOURCE_ATTACH_BACKING command header.
#[repr(C)]
#[derive(Clone, Copy)]
struct ResourceAttachBacking {
    hdr: GpuCtrlHdr,
    resource_id: u32,
    nr_entries: u32,
}

/// Memory entry for ATTACH_BACKING scatter-gather list.
#[repr(C)]
#[derive(Clone, Copy)]
struct MemEntry {
    addr: u64,
    length: u32,
    padding: u32,
}

/// RESOURCE_DETACH_BACKING command.
#[repr(C)]
#[derive(Clone, Copy)]
struct ResourceDetachBacking {
    hdr: GpuCtrlHdr,
    resource_id: u32,
    padding: u32,
}

/// CTX_CREATE command.
#[repr(C)]
#[derive(Clone, Copy)]
struct CtxCreate {
    hdr: GpuCtrlHdr,
    nlen: u32,
    context_init: u32,
    debug_name: [u8; 64],
}

/// CTX_DESTROY command.
#[repr(C)]
#[derive(Clone, Copy)]
struct CtxDestroy {
    hdr: GpuCtrlHdr,
}

/// CTX_ATTACH_RESOURCE / CTX_DETACH_RESOURCE command.
#[repr(C)]
#[derive(Clone, Copy)]
struct CtxResource {
    hdr: GpuCtrlHdr,
    resource_id: u32,
    padding: u32,
}

/// RESOURCE_CREATE_3D command.
#[repr(C)]
#[derive(Clone, Copy)]
struct ResourceCreate3d {
    hdr: GpuCtrlHdr,
    resource_id: u32,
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
    padding: u32,
}

/// TRANSFER_TO_HOST_3D command.
#[repr(C)]
#[derive(Clone, Copy)]
struct TransferToHost3d {
    hdr: GpuCtrlHdr,
    box_x: u32,
    box_y: u32,
    box_z: u32,
    box_w: u32,
    box_h: u32,
    box_d: u32,
    offset: u64,
    resource_id: u32,
    level: u32,
    stride: u32,
    layer_stride: u32,
}

/// TRANSFER_FROM_HOST_3D command.
#[repr(C)]
#[derive(Clone, Copy)]
struct TransferFromHost3d {
    hdr: GpuCtrlHdr,
    box_x: u32,
    box_y: u32,
    box_z: u32,
    box_w: u32,
    box_h: u32,
    box_d: u32,
    offset: u64,
    resource_id: u32,
    level: u32,
    stride: u32,
    layer_stride: u32,
}

/// SUBMIT_3D command header (variable-length data follows).
#[repr(C)]
#[derive(Clone, Copy)]
struct Submit3d {
    hdr: GpuCtrlHdr,
    size: u32,
    padding: u32,
}

/// Display info for one scanout (from GET_DISPLAY_INFO response).
#[repr(C)]
#[derive(Clone, Copy)]
struct DisplayOne {
    r_x: u32,
    r_y: u32,
    r_width: u32,
    r_height: u32,
    enabled: u32,
    flags: u32,
}

/// GET_DISPLAY_INFO response (header + 16 scanouts).
#[repr(C)]
#[derive(Clone, Copy)]
struct RespDisplayInfo {
    hdr: GpuCtrlHdr,
    pmodes: [DisplayOne; 16],
}

/// GET_EDID command (QEMU 3.1+, requires `edid=on` in device config).
#[repr(C)]
#[derive(Clone, Copy)]
struct GetEdid {
    hdr: GpuCtrlHdr,
    scanout: u32,
    padding: u32,
}

/// GET_EDID response (header + size + 1024 bytes EDID data).
#[repr(C)]
#[derive(Clone, Copy)]
struct RespEdid {
    hdr: GpuCtrlHdr,
    size: u32,
    padding: u32,
    edid: [u8; 1024],
}

/// UPDATE_CURSOR / MOVE_CURSOR command.
#[repr(C)]
#[derive(Clone, Copy)]
struct CursorPos {
    scanout_id: u32,
    x: u32,
    y: u32,
    padding: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct UpdateCursor {
    hdr: GpuCtrlHdr,
    pos: CursorPos,
    resource_id: u32,
    hot_x: u32,
    hot_y: u32,
    padding: u32,
}

// ──────────────────────────────────────────────
// Per-scanout state (multi-monitor)
// ──────────────────────────────────────────────
//
// Output 0 ("primary") historically lives in the inline `width / height /
// pitch / fb_phys / fb_pages / scanout_resource_id` fields of `VirtioGpu`
// — we keep that representation untouched so the fast paths (DMA back-
// buffer, accel_fill_rect, hardware cursor, etc.) stay intact at the cost
// of zero refactoring risk. Outputs 1..num_scanouts live in
// `extra_scanouts` and are configured lazily on the first
// `set_mode_for_output(id, …)` call. A scanout entry with `mirror_of =
// Some(other)` shares its scanned-out resource_id with another output
// (per the virtio-gpu spec's "create one framebuffer, link to all
// displays" mirroring idiom) and owns no framebuffer pages of its own.

#[derive(Debug, Clone, Copy)]
struct ScanoutState {
    width: u32,
    height: u32,
    pitch: u32,
    /// Guest-physical base of this scanout's framebuffer. `0` when the
    /// scanout is currently a mirror (no own backing store).
    fb_phys: u64,
    /// virtio-gpu resource_id used for `SET_SCANOUT(id, resource_id, …)`.
    /// For mirror entries this is the *source* output's resource_id.
    /// `0` when this scanout is disabled.
    resource_id: u32,
    /// `Some(source_id)` when this scanout mirrors another output's
    /// framebuffer; `None` for own-framebuffer scanouts.
    mirror_of: Option<u32>,
    /// Image memory of this output, see `own_image`. It stays while the
    /// output is a mirror or off.
    own_phys: u64,
    own_pages: usize,
    /// Pages of smaller images that the compositor may still have mapped.
    outgrown_pages: usize,
}

impl ScanoutState {
    const fn empty() -> Self {
        Self {
            width: 0,
            height: 0,
            pitch: 0,
            fb_phys: 0,
            resource_id: 0,
            mirror_of: None,
            own_phys: 0,
            own_pages: 0,
            outgrown_pages: 0,
        }
    }
}

// ──────────────────────────────────────────────
// VirtIO GPU Driver State
// ──────────────────────────────────────────────

pub struct VirtioGpu {
    accepted_batches: u64,
    transferred: u64,
    // VirtIO device handle
    device: VirtioDevice,
    pci_id: u32,
    pci_location: u32,

    // Queues
    controlq: VirtQueue,
    cursorq: VirtQueue,
    control_notify: u64,
    cursor_notify: u64,

    // Display state for output 0 (primary scanout). See ScanoutState
    // comment above for why these inline fields stay in place.
    //
    // `fb_phys` is the first physical frame's address. For contiguous
    // primary scanouts the whole framebuffer follows it physically; for
    // scatter-gather scanouts `fb_page_list` carries the exact page order and
    // `fb_kernel_virt` provides the linear CPU drawing address.
    width: u32,
    height: u32,
    pitch: u32,
    fb_phys: u64,
    fb_pages: usize,
    fb_page_list: alloc::vec::Vec<u64>,
    fb_kernel_virt: u64,
    // The compositor can still be drawing to the previous mode while it
    // waits for a display event. Retain at most that one borrowed image.
    mapped_resource_id: u32,
    retired_frames: Vec<u64>,
    /// Scanout state for outputs 1..num_scanouts_advertised. Index 0 in
    /// this Vec corresponds to output_id 1.
    extra_scanouts: alloc::vec::Vec<ScanoutState>,

    /// Number of scanouts the device advertises in its `virtio_gpu_config`
    /// (offset 8). Set during init from `device.device_cfg`. Never
    /// exceeds `output::MAX_OUTPUTS` (= 16, the spec's maximum).
    num_scanouts_advertised: u32,

    /// Pending hotplug / configuration events drained by the compositor
    /// via `SYS_DISPLAY_POLL_EVENT`. Pushed by the IRQ-driven `events_read`
    /// observer; popped by `poll_display_event()`.
    pending_events: alloc::collections::VecDeque<crate::drivers::gpu::output::DisplayEvent>,

    // Resource tracking
    scanout_resource_id: u32,
    cursor_resource_id: u32,
    next_resource_id: u32,

    // Cursor hotspot and position (saved from define_cursor/move_cursor)
    cursor_hot_x: u32,
    cursor_hot_y: u32,
    cursor_x: u32,
    cursor_y: u32,

    // Pre-allocated DMA buffers for commands/responses. The values stored here
    // are guest-physical DMA addresses for the virtqueue descriptors; CPU
    // accesses must translate them through physmap because GPU commands can be
    // submitted from syscalls while a user CR3 is active.
    cmd_buf: u64,  // First page of control commands
    // Additional DMA pages for fragmented RESOURCE_ATTACH_BACKING tables.
    // Reused under the GPU lock, separate from the 3D staging area.
    attach_pages: Vec<u64>,
    resp_buf: u64, // 1 page (4096 bytes) for response payloads

    // Pre-allocated cursor backing store (64x64x4 = 16 KiB = 4 pages).
    // Allocated during init and accessed by the CPU through physmap. Runtime
    // low-memory allocation can fail after boot if the identity window is
    // exhausted, so keep this permanent buffer here.
    cursor_buf_phys: u64,

    // Supported display modes (native first, then filtered COMMON_MODES)
    supported: Vec<(u32, u32)>,

    // Optional EDID support (negotiated via VIRTIO_GPU_F_EDID)
    edid_capable: bool,

    // Monitor detection: per-scanout display info cached from GET_DISPLAY_INFO
    display_infos: Vec<(u32, u32, bool)>, // (width, height, enabled) per scanout
    enabled_scanout_count: u32,

    // 3D (virgl) state
    virgl_capable: bool,
    venus_caps: Vec<u8>,
    venus_negotiated: bool,
    venus_version: u32,
    venus_aperture: u64,
    venus_transport: venus::Transport,
    venus_tested: u16,
    venus_passed: u16,
    venus_device_data: Vec<u8>,
    venus_contexts: super::contexts::Contexts,
    grid_capable: bool,
    grid_cache: Option<grid::CachedGrid>,
    contexts: super::contexts::Contexts,
    cmd_3d_buf: u64,   // Shared by synchronous 3D submission and surface DMA
    staging_pages: usize,

}

// VirtioGpu is accessed under the GPU Mutex (yields instead of spinning)
unsafe impl Send for VirtioGpu {}

impl VirtioGpu {
    /// Read only the protocol description, once at initialization. This does
    /// not establish a Venus context or indicate Vulkan hardware readiness.
    fn read_venus_caps(&mut self) -> Option<Vec<u8>> {
        if self.device.device_cfg == 0 {
            return None;
        }
        let count = unsafe { core::ptr::read_volatile((self.device.device_cfg + 12) as *const u32) };
        let payload = unsafe { self.resp_buf_ptr().add(24) };
        // Limit initialization time even if a device reports an invalid count.
        for index in 0..count.min(64) {
            let req = [VIRTIO_GPU_CMD_GET_CAPSET_INFO as u64, 0, 0, index as u64];
            let bytes = unsafe { core::slice::from_raw_parts(req.as_ptr().cast(), 32) };
            unsafe { core::ptr::write_bytes(payload, 0, 16) };
            if self.ctrl_reply(bytes) != (VIRTIO_GPU_RESP_OK_CAPSET_INFO, 40) {
                return None;
            }
            let info = unsafe { payload.cast::<[u32; 4]>().read_volatile() };
            // VIRTIO_GPU_CAPSET_VENUS is ID 4, not necessarily index 4.
            if info[0] != VENUS_CAPSET {
                continue;
            }
            let len = info[2] as usize;
            if !(16..=256).contains(&len) || len % 4 != 0 {
                return None;
            }
            let req = [VIRTIO_GPU_CMD_GET_CAPSET as u64, 0, 0, VENUS_CAPSET as u64 | ((info[1] as u64) << 32)];
            let bytes = unsafe { core::slice::from_raw_parts(req.as_ptr().cast(), 32) };
            unsafe { core::ptr::write_bytes(payload, 0, len) };
            if self.ctrl_reply(bytes) != (VIRTIO_GPU_RESP_OK_CAPSET, 24 + info[2]) {
                return None;
            }
            let caps = unsafe { core::slice::from_raw_parts(payload, len) };
            return Some(caps.to_vec());
        }
        None
    }

    #[inline]
    fn dma_ptr(phys: u64) -> *mut u8 {
        physmap::phys_to_virt_or_identity(PhysAddr::new(phys))
    }

    #[inline]
    fn cmd_buf_ptr(&self) -> *mut u8 {
        Self::dma_ptr(self.cmd_buf)
    }

    #[inline]
    fn resp_buf_ptr(&self) -> *mut u8 {
        Self::dma_ptr(self.resp_buf)
    }

    #[inline]
    fn cmd_3d_buf_ptr(&self) -> *mut u8 {
        Self::dma_ptr(self.cmd_3d_buf)
    }

    fn free_page_list(pages: &[u64]) {
        for &p in pages {
            physical::free_frame(PhysAddr::new(p));
        }
    }

    fn zero_page_list(pages: &[u64]) {
        for &p in pages {
            let ptr = physmap::phys_to_virt_or_identity(PhysAddr::new(p));
            unsafe {
                core::ptr::write_bytes(ptr, 0, crate::memory::FRAME_SIZE);
            }
        }
    }

    fn map_primary_fb_pages(base: u64, pages: &[u64]) -> Option<u64> {
        if pages.is_empty() {
            return None;
        }
        let bytes = pages.len().checked_mul(crate::memory::FRAME_SIZE)?;
        if bytes > PRIMARY_FB_VMAP_MAX_BYTES {
            return None;
        }

        for (i, &phys) in pages.iter().enumerate() {
            let virt = VirtAddr::new(base + (i * crate::memory::FRAME_SIZE) as u64);
            if !virtual_mem::map_page(virt, PhysAddr::new(phys), 0x03) {
                for j in 0..i {
                    virtual_mem::unmap_page(VirtAddr::new(
                        base + (j * crate::memory::FRAME_SIZE) as u64,
                    ));
                }
                return None;
            }
        }

        Some(base)
    }

    fn unmap_primary_fb_pages(base: u64, count: usize) {
        let count = count.min(PRIMARY_FB_VMAP_MAX_BYTES / crate::memory::FRAME_SIZE);
        for i in 0..count {
            virtual_mem::unmap_page(VirtAddr::new(
                base + (i * crate::memory::FRAME_SIZE) as u64,
            ));
        }
    }

    fn alloc_scatter_gather_fb(num_pages: usize) -> Option<alloc::vec::Vec<u64>> {
        let mut pages = alloc::vec::Vec::with_capacity(num_pages);
        // Try 2 MiB runs first, dropping to single pages on fragmented
        // guests. This avoids thousands of calls into the frame allocator
        // on a normal 4K mode change while retaining the full fallback.
        let mut chunk = 512;
        while pages.len() < num_pages {
            chunk = chunk.min(num_pages - pages.len());
            match physical::alloc_contiguous_with(chunk, physical::FrameAllocPolicy::Any) {
                Some(base) => {
                    pages.extend((0..chunk).map(|i| base.as_u64() + (i * 4096) as u64));
                }
                None if chunk > 1 => chunk /= 2,
                None => {
                    Self::free_page_list(&pages);
                    return None;
                }
            }
        }
        Some(pages)
    }

    pub fn last_command_types() -> (u32, u32) {
        (
            LAST_CTRL_CMD_TYPE.load(Ordering::Relaxed),
            LAST_CURSOR_CMD_TYPE.load(Ordering::Relaxed),
        )
    }

    pub fn last_transfer_info() -> (u32, u32, u32, u32, u32, u64) {
        let off_lo = LAST_TRANSFER_OFFSET_LO.load(Ordering::Relaxed) as u64;
        let off_hi = LAST_TRANSFER_OFFSET_HI.load(Ordering::Relaxed) as u64;
        (
            LAST_TRANSFER_RESOURCE_ID.load(Ordering::Relaxed),
            LAST_TRANSFER_X.load(Ordering::Relaxed),
            LAST_TRANSFER_Y.load(Ordering::Relaxed),
            LAST_TRANSFER_W.load(Ordering::Relaxed),
            LAST_TRANSFER_H.load(Ordering::Relaxed),
            off_lo | (off_hi << 32),
        )
    }

    pub fn queue_debug_info() -> ((u16, u16, u16, u16, bool), (u16, u16, u16, u16, bool)) {
        (
            (
                LAST_CONTROL_Q_QSIZE.load(Ordering::Relaxed) as u16,
                LAST_CONTROL_Q_AVAIL.load(Ordering::Relaxed) as u16,
                LAST_CONTROL_Q_USED.load(Ordering::Relaxed) as u16,
                LAST_CONTROL_Q_FREE.load(Ordering::Relaxed) as u16,
                LAST_CONTROL_Q_BROKEN.load(Ordering::Relaxed) != 0,
            ),
            (
                LAST_CURSOR_Q_QSIZE.load(Ordering::Relaxed) as u16,
                LAST_CURSOR_Q_AVAIL.load(Ordering::Relaxed) as u16,
                LAST_CURSOR_Q_USED.load(Ordering::Relaxed) as u16,
                LAST_CURSOR_Q_FREE.load(Ordering::Relaxed) as u16,
                LAST_CURSOR_Q_BROKEN.load(Ordering::Relaxed) != 0,
            ),
        )
    }

    fn snapshot_controlq(&self) {
        let (qs, avail, used, free, broken) = self.controlq.debug_state();
        LAST_CONTROL_Q_QSIZE.store(qs as u32, Ordering::Relaxed);
        LAST_CONTROL_Q_AVAIL.store(avail as u32, Ordering::Relaxed);
        LAST_CONTROL_Q_USED.store(used as u32, Ordering::Relaxed);
        LAST_CONTROL_Q_FREE.store(free as u32, Ordering::Relaxed);
        LAST_CONTROL_Q_BROKEN.store(broken as u32, Ordering::Relaxed);
    }

    fn snapshot_cursorq(&self) {
        let (qs, avail, used, free, broken) = self.cursorq.debug_state();
        LAST_CURSOR_Q_QSIZE.store(qs as u32, Ordering::Relaxed);
        LAST_CURSOR_Q_AVAIL.store(avail as u32, Ordering::Relaxed);
        LAST_CURSOR_Q_USED.store(used as u32, Ordering::Relaxed);
        LAST_CURSOR_Q_FREE.store(free as u32, Ordering::Relaxed);
        LAST_CURSOR_Q_BROKEN.store(broken as u32, Ordering::Relaxed);
    }

    // ── Command execution helpers ──

    /// Send a control command and wait for response.
    /// Returns the response type code.
    fn send_ctrl_cmd(&mut self, cmd: &[u8]) -> u32 {
        self.ctrl_reply(cmd).0
    }

    fn ctrl_reply(&mut self, cmd: &[u8]) -> (u32, u32) {
        let cmd_len = cmd.len();
        if cmd_len > 4096 {
            crate::serial_verbose_println!("  VirtIO GPU: command too large ({} bytes)", cmd_len);
            return (0, 0);
        }
        if cmd_len >= core::mem::size_of::<GpuCtrlHdr>() {
            let hdr = unsafe { &*(cmd.as_ptr() as *const GpuCtrlHdr) };
            LAST_CTRL_CMD_TYPE.store(hdr.type_, Ordering::Relaxed);
        }

        // Copy command to DMA buffer
        unsafe {
            core::ptr::copy_nonoverlapping(cmd.as_ptr(), self.cmd_buf_ptr(), cmd_len);
        }

        // Zero response buffer header
        unsafe {
            core::ptr::write_bytes(self.resp_buf_ptr(), 0, 24);
        }

        // Execute: cmd_buf (readable) → resp_buf (writable, enough for any response)
        let resp_len = 4096u32; // Capset 2 can exceed the display info reply.
        let notify_virt = self.control_notify;
        let result = self.controlq.execute_sync(
            &[(self.cmd_buf, cmd_len as u32)],
            &[(self.resp_buf, resp_len)],
            || {
                virtio::mmio_write16(notify_virt, 0);
            },
        );
        self.snapshot_controlq();

        if result.is_none() {
            crate::serial_println!("[gpu] VirtIO GPU: control queue failed (type={:#x})", {
                let hdr = unsafe { &*(cmd.as_ptr() as *const GpuCtrlHdr) };
                hdr.type_
            });
            return (0, 0);
        }

        // Read ISR status to deassert any pending level-triggered PCI interrupt
        let _ = virtio::mmio_read8(self.device.isr_addr);

        // Read response type
        let resp_type = unsafe { core::ptr::read_volatile(self.resp_buf_ptr() as *const u32) };
        (resp_type, result.unwrap_or(0))
    }

    /// Send a cursor command via the cursor queue.
    fn send_cursor_cmd(&mut self, cmd: &[u8]) {
        let cmd_len = cmd.len();
        if cmd_len >= core::mem::size_of::<GpuCtrlHdr>() {
            let hdr = unsafe { &*(cmd.as_ptr() as *const GpuCtrlHdr) };
            LAST_CURSOR_CMD_TYPE.store(hdr.type_, Ordering::Relaxed);
        }
        // Use second half of cmd_buf for cursor commands to avoid overlap
        let cursor_buf = self.cmd_buf + 2048;
        let cursor_buf_ptr = Self::dma_ptr(cursor_buf);

        unsafe {
            core::ptr::copy_nonoverlapping(cmd.as_ptr(), cursor_buf_ptr, cmd_len);
        }

        // Zero response area
        let cursor_resp = self.resp_buf + 2048;
        let cursor_resp_ptr = Self::dma_ptr(cursor_resp);
        unsafe {
            core::ptr::write_bytes(cursor_resp_ptr, 0, 24);
        }

        let notify_virt = self.cursor_notify;
        let result = self.cursorq.execute_sync(
            &[(cursor_buf, cmd_len as u32)],
            &[(cursor_resp, 24)],
            || {
                virtio::mmio_write16(notify_virt, 1);
            },
        );
        self.snapshot_cursorq();

        if result.is_none() {
            crate::serial_println!("[gpu] VirtIO GPU: cursor queue failed");
            return;
        }

        // Read ISR status to deassert any pending level-triggered PCI interrupt
        let _ = virtio::mmio_read8(self.device.isr_addr);
    }

    // ── GPU operations ──

    fn cmd_get_display_info(&mut self) -> Option<(u32, u32)> {
        let hdr = GpuCtrlHdr::new(VIRTIO_GPU_CMD_GET_DISPLAY_INFO);
        let cmd_bytes = unsafe {
            core::slice::from_raw_parts(
                &hdr as *const _ as *const u8,
                core::mem::size_of::<GpuCtrlHdr>(),
            )
        };

        let resp_type = self.send_ctrl_cmd(cmd_bytes);
        if resp_type != VIRTIO_GPU_RESP_OK_DISPLAY_INFO {
            crate::serial_verbose_println!(
                "  VirtIO GPU: GET_DISPLAY_INFO failed (resp={:#x})",
                resp_type
            );
            return None;
        }

        // Parse response
        let resp = unsafe { &*(self.resp_buf_ptr() as *const RespDisplayInfo) };
        for i in 0..16 {
            if resp.pmodes[i].enabled != 0 {
                let w = resp.pmodes[i].r_width;
                let h = resp.pmodes[i].r_height;
                crate::serial_verbose_println!("  VirtIO GPU: scanout {} enabled: {}x{}", i, w, h);
                if w > 0 && h > 0 {
                    return Some((w, h));
                }
            }
        }

        // Default if no enabled scanout found
        Some((1024, 768))
    }

    /// Query GET_DISPLAY_INFO and cache all scanout infos.
    fn query_all_display_infos(&mut self) {
        let hdr = GpuCtrlHdr::new(VIRTIO_GPU_CMD_GET_DISPLAY_INFO);
        let cmd_bytes = unsafe {
            core::slice::from_raw_parts(
                &hdr as *const _ as *const u8,
                core::mem::size_of::<GpuCtrlHdr>(),
            )
        };
        let resp_type = self.send_ctrl_cmd(cmd_bytes);
        if resp_type != VIRTIO_GPU_RESP_OK_DISPLAY_INFO {
            return;
        }
        let resp = unsafe { &*(self.resp_buf_ptr() as *const RespDisplayInfo) };
        self.display_infos.clear();
        self.enabled_scanout_count = 0;
        for i in 0..16 {
            let d = &resp.pmodes[i];
            let enabled = d.enabled != 0 && d.r_width > 0 && d.r_height > 0;
            self.display_infos.push((d.r_width, d.r_height, enabled));
            if enabled {
                self.enabled_scanout_count += 1;
            }
        }
    }

    /// Read EDID for a scanout via VIRTIO_GPU_CMD_GET_EDID (QEMU 3.1+, edid=on).
    fn cmd_get_edid(&mut self, scanout: u32) -> Option<[u8; 128]> {
        self.get_monitor_edid(scanout)?.data[..128].try_into().ok()
    }

    fn get_monitor_edid(&mut self, scanout: u32) -> Option<super::displayport::Edid> {
        if !self.edid_capable {
            return None;
        }
        let cmd = GetEdid {
            hdr: GpuCtrlHdr::new(VIRTIO_GPU_CMD_GET_EDID),
            scanout,
            padding: 0,
        };
        let bytes = unsafe {
            core::slice::from_raw_parts(
                &cmd as *const _ as *const u8,
                core::mem::size_of::<GetEdid>(),
            )
        };
        let resp_type = self.send_ctrl_cmd(bytes);
        if resp_type != VIRTIO_GPU_RESP_OK_EDID {
            return None;
        }
        let resp = unsafe { &*(self.resp_buf_ptr() as *const RespEdid) };
        if resp.size < 128 {
            return None;
        }
        super::displayport::Edid::from_bytes(resp.edid.get(..resp.size as usize)?)
    }

    fn cmd_resource_create_2d(
        &mut self,
        resource_id: u32,
        format: u32,
        width: u32,
        height: u32,
    ) -> bool {
        let cmd = ResourceCreate2d {
            hdr: GpuCtrlHdr::new(VIRTIO_GPU_CMD_RESOURCE_CREATE_2D),
            resource_id,
            format,
            width,
            height,
        };
        let bytes = unsafe {
            core::slice::from_raw_parts(
                &cmd as *const _ as *const u8,
                core::mem::size_of::<ResourceCreate2d>(),
            )
        };
        let resp = self.send_ctrl_cmd(bytes);
        resp == VIRTIO_GPU_RESP_OK_NODATA
    }

    fn cmd_resource_unref(&mut self, resource_id: u32) -> bool {
        let cmd = ResourceUnref {
            hdr: GpuCtrlHdr::new(VIRTIO_GPU_CMD_RESOURCE_UNREF),
            resource_id,
            padding: 0,
        };
        let bytes = unsafe {
            core::slice::from_raw_parts(
                &cmd as *const _ as *const u8,
                core::mem::size_of::<ResourceUnref>(),
            )
        };
        self.send_ctrl_cmd(bytes) == VIRTIO_GPU_RESP_OK_NODATA
    }

    /// Attach one contiguous range as the backing store. Used by all
    /// the existing callers (cursor buffer, 3D context buffer, etc.)
    /// that already had a contiguous allocation. New scatter-gather
    /// callers should use [`cmd_attach_backing_pages`] directly.
    fn cmd_attach_backing(&mut self, resource_id: u32, pages_phys: u64, num_pages: usize) -> bool {
        // A contiguous range always coalesces to exactly one entry.
        // Avoid allocating per-page addresses and rebuilding that same run
        // while the GPU lock is held for each readback or upload.
        let Some(length) = num_pages.checked_mul(4096).and_then(|n| u32::try_from(n).ok())
        else { return false; };
        if length == 0 || pages_phys.checked_add(length as u64).is_none() {
            return false;
        }
        #[repr(C)]
        struct Attach {
            request: ResourceAttachBacking,
            entry: MemEntry,
        }
        const _: () = assert!(core::mem::size_of::<Attach>() == 48);
        let cmd = Attach {
            request: ResourceAttachBacking {
                hdr: GpuCtrlHdr::new(VIRTIO_GPU_CMD_RESOURCE_ATTACH_BACKING),
                resource_id,
                nr_entries: 1,
            },
            entry: MemEntry { addr: pages_phys, length, padding: 0 },
        };
        // SAFETY: the C layout has no implicit padding and every field is
        // initialized. send_ctrl_cmd copies the request synchronously.
        let bytes = unsafe {
            core::slice::from_raw_parts(
                core::ptr::addr_of!(cmd).cast::<u8>(), core::mem::size_of::<Attach>(),
            )
        };
        self.send_ctrl_cmd(bytes) == VIRTIO_GPU_RESP_OK_NODATA
    }

    /// Attach a list of physical pages as the backing store for a
    /// virtio-gpu 2D resource. Each page is announced as its own
    /// MemEntry, and physically-adjacent pages get coalesced into one
    /// entry with `length = adjacent_count * 4096` to save command-
    /// buffer space — modern resolutions allocate hundreds of pages
    /// and a 4 KiB cmd buffer doesn't fit them as separate entries.
    ///
    /// `pages` lists the guest-physical address of each 4 KiB page
    /// in scanline order. Caller is responsible for ensuring the
    /// pages stay live until cmd_detach_backing is issued.
    fn cmd_attach_backing_pages(&mut self, resource_id: u32, pages: &[u64]) -> bool {
        if pages.is_empty() {
            return false;
        }

        // First, coalesce physically-adjacent pages into runs.
        let mut runs: alloc::vec::Vec<(u64, u32)> = alloc::vec::Vec::new();
        let mut run_addr = pages[0];
        let mut run_len: u32 = 4096;
        for i in 1..pages.len() {
            if pages[i] == run_addr + run_len as u64 {
                run_len = run_len.saturating_add(4096);
            } else {
                runs.push((run_addr, run_len));
                run_addr = pages[i];
                run_len = 4096;
            }
        }
        runs.push((run_addr, run_len));

        let hdr_size = core::mem::size_of::<ResourceAttachBacking>();
        let entry_size = core::mem::size_of::<MemEntry>();

        // A 4K scanout alone may span 8100 disjoint physical pages.
        // Chain readable virtqueue descriptors instead of assuming that
        // all coalesced runs fit into the 4 KiB command page. Keep DMA
        // pages owned by the device even if a queue operation times out.
        const PAGE: usize = crate::memory::FRAME_SIZE;
        const _: () = assert!(core::mem::size_of::<ResourceAttachBacking>() == 32);
        const _: () = assert!(core::mem::size_of::<MemEntry>() == 16);
        let total = hdr_size + runs.len() * entry_size;
        let count = total.div_ceil(PAGE);
        let (_, _, _, free, broken) = self.controlq.debug_state();
        if broken || count + 1 > free as usize {
            return false;
        }
        while self.attach_pages.len() < count - 1 {
            let Some(frame) = physical::alloc_frame_with(physical::FrameAllocPolicy::Any) else {
                return false;
            };
            self.attach_pages.push(frame.as_u64());
        }
        let mut readable = Vec::with_capacity(count);
        for i in 0..count {
            let page = if i == 0 { self.cmd_buf } else { self.attach_pages[i - 1] };
            readable.push((page, (total - i * PAGE).min(PAGE) as u32));
        }

        let hdr = ResourceAttachBacking {
            hdr: GpuCtrlHdr::new(VIRTIO_GPU_CMD_RESOURCE_ATTACH_BACKING),
            resource_id,
            nr_entries: runs.len() as u32,
        };

        unsafe {
            let dst = self.cmd_buf_ptr();
            core::ptr::copy_nonoverlapping(&hdr as *const _ as *const u8, dst, hdr_size);
            for (i, &(addr, length)) in runs.iter().enumerate() {
                let entry = MemEntry {
                    addr,
                    length,
                    padding: 0,
                };
                // Entries are aligned and cannot straddle descriptors.
                let offset = hdr_size + i * entry_size;
                let dst = Self::dma_ptr(readable[offset / PAGE].0).add(offset % PAGE);
                core::ptr::copy_nonoverlapping(
                    &entry as *const _ as *const u8,
                    dst,
                    entry_size,
                );
            }
            core::ptr::write_bytes(self.resp_buf_ptr(), 0, 24);
        }

        let notify_virt = self.control_notify;
        let result = self.controlq.execute_sync(
            &readable,
            &[(self.resp_buf, 24)],
            || {
                virtio::mmio_write16(notify_virt, 0);
            },
        );

        let _ = virtio::mmio_read8(self.device.isr_addr);
        if result.is_none() {
            return false;
        }
        let resp = unsafe { core::ptr::read_volatile(self.resp_buf_ptr() as *const u32) };
        if resp != VIRTIO_GPU_RESP_OK_NODATA {
            crate::serial_verbose_println!("VirtIO GPU: attach failed resource={} runs={} response={:#x}", resource_id, runs.len(), resp);
        }
        resp == VIRTIO_GPU_RESP_OK_NODATA
    }

    fn cmd_set_scanout(
        &mut self,
        scanout_id: u32,
        resource_id: u32,
        width: u32,
        height: u32,
    ) -> bool {
        let cmd = SetScanout {
            hdr: GpuCtrlHdr::new(VIRTIO_GPU_CMD_SET_SCANOUT),
            r_x: 0,
            r_y: 0,
            r_width: width,
            r_height: height,
            scanout_id,
            resource_id,
        };
        let bytes = unsafe {
            core::slice::from_raw_parts(
                &cmd as *const _ as *const u8,
                core::mem::size_of::<SetScanout>(),
            )
        };
        let resp = self.send_ctrl_cmd(bytes);
        resp == VIRTIO_GPU_RESP_OK_NODATA
    }

    fn cmd_transfer_to_host_2d(
        &mut self,
        resource_id: u32,
        x: u32,
        y: u32,
        w: u32,
        h: u32,
    ) -> bool {
        // A 2D resource retains its full row stride for a subrectangle.
        // The byte offset is the first source pixel in the kernel backing.
        let (r_x, r_y, r_width) = (x, y, w);
        let offset = if resource_id == self.scanout_resource_id {
            super::damage::scanout_offset(self.pitch, x, y)
        } else {
            // Cursor and new scanouts are uploaded in full from byte 0.
            0
        };
        LAST_TRANSFER_RESOURCE_ID.store(resource_id, Ordering::Relaxed);
        LAST_TRANSFER_X.store(r_x, Ordering::Relaxed);
        LAST_TRANSFER_Y.store(r_y, Ordering::Relaxed);
        LAST_TRANSFER_W.store(r_width, Ordering::Relaxed);
        LAST_TRANSFER_H.store(h, Ordering::Relaxed);
        LAST_TRANSFER_OFFSET_LO.store(offset as u32, Ordering::Relaxed);
        LAST_TRANSFER_OFFSET_HI.store((offset >> 32) as u32, Ordering::Relaxed);
        let cmd = TransferToHost2d {
            hdr: GpuCtrlHdr::new(VIRTIO_GPU_CMD_TRANSFER_TO_HOST_2D),
            r_x,
            r_y,
            r_width,
            r_height: h,
            offset,
            resource_id,
            padding: 0,
        };
        let bytes = unsafe {
            core::slice::from_raw_parts(
                &cmd as *const _ as *const u8,
                core::mem::size_of::<TransferToHost2d>(),
            )
        };
        let resp = self.send_ctrl_cmd(bytes);
        if resp == VIRTIO_GPU_RESP_OK_NODATA {
            self.transferred = self.transferred.wrapping_add(w as u64 * h as u64 * 4);
        }
        resp == VIRTIO_GPU_RESP_OK_NODATA
    }

    fn cmd_resource_flush(&mut self, resource_id: u32, x: u32, y: u32, w: u32, h: u32) -> bool {
        let cmd = ResourceFlush {
            hdr: GpuCtrlHdr::new(VIRTIO_GPU_CMD_RESOURCE_FLUSH),
            r_x: x,
            r_y: y,
            r_width: w,
            r_height: h,
            resource_id,
            padding: 0,
        };
        let bytes = unsafe {
            core::slice::from_raw_parts(
                &cmd as *const _ as *const u8,
                core::mem::size_of::<ResourceFlush>(),
            )
        };
        let resp = self.send_ctrl_cmd(bytes);
        resp == VIRTIO_GPU_RESP_OK_NODATA
    }

    fn cmd_detach_backing(&mut self, resource_id: u32) -> bool {
        let cmd = ResourceDetachBacking {
            hdr: GpuCtrlHdr::new(VIRTIO_GPU_CMD_RESOURCE_DETACH_BACKING),
            resource_id,
            padding: 0,
        };
        let bytes = unsafe {
            core::slice::from_raw_parts(
                &cmd as *const _ as *const u8,
                core::mem::size_of::<ResourceDetachBacking>(),
            )
        };
        self.send_ctrl_cmd(bytes) == VIRTIO_GPU_RESP_OK_NODATA
    }

    // ── 3D (virgl) operations ──

    /// Zero selects legacy VirGL. Explicit protocols require CONTEXT_INIT.
    fn cmd_ctx_create(&mut self, ctx_id: u32, context_init: u32) -> bool {
        let mut cmd = CtxCreate {
            hdr: GpuCtrlHdr::new(VIRTIO_GPU_CMD_CTX_CREATE),
            nlen: 6,
            context_init,
            debug_name: [0u8; 64],
        };
        cmd.hdr.ctx_id = ctx_id;
        cmd.debug_name[..6].copy_from_slice(b"anyOS\0");
        let bytes = unsafe {
            core::slice::from_raw_parts(
                &cmd as *const _ as *const u8,
                core::mem::size_of::<CtxCreate>(),
            )
        };
        self.send_ctrl_cmd(bytes) == VIRTIO_GPU_RESP_OK_NODATA
    }

    /// Destroy a virgl rendering context.
    fn cmd_ctx_destroy(&mut self, ctx_id: u32) -> bool {
        let mut cmd = CtxDestroy {
            hdr: GpuCtrlHdr::new(VIRTIO_GPU_CMD_CTX_DESTROY),
        };
        cmd.hdr.ctx_id = ctx_id;
        let bytes = unsafe {
            core::slice::from_raw_parts(
                &cmd as *const _ as *const u8,
                core::mem::size_of::<CtxDestroy>(),
            )
        };
        self.send_ctrl_cmd(bytes) == VIRTIO_GPU_RESP_OK_NODATA
    }

    /// Attach a resource to a context.
    fn cmd_ctx_attach_resource(&mut self, ctx_id: u32, resource_id: u32) -> bool {
        let mut cmd = CtxResource {
            hdr: GpuCtrlHdr::new(VIRTIO_GPU_CMD_CTX_ATTACH_RESOURCE),
            resource_id,
            padding: 0,
        };
        cmd.hdr.ctx_id = ctx_id;
        let bytes = unsafe {
            core::slice::from_raw_parts(
                &cmd as *const _ as *const u8,
                core::mem::size_of::<CtxResource>(),
            )
        };
        self.send_ctrl_cmd(bytes) == VIRTIO_GPU_RESP_OK_NODATA
    }

    /// Detach a resource from a context.
    fn cmd_ctx_detach_resource(&mut self, ctx_id: u32, resource_id: u32) -> bool {
        let mut cmd = CtxResource {
            hdr: GpuCtrlHdr::new(VIRTIO_GPU_CMD_CTX_DETACH_RESOURCE),
            resource_id,
            padding: 0,
        };
        cmd.hdr.ctx_id = ctx_id;
        let bytes = unsafe {
            core::slice::from_raw_parts(
                &cmd as *const _ as *const u8,
                core::mem::size_of::<CtxResource>(),
            )
        };
        self.send_ctrl_cmd(bytes) == VIRTIO_GPU_RESP_OK_NODATA
    }

    /// Create a 3D resource (texture, buffer, etc.).
    fn cmd_resource_create_3d(
        &mut self,
        resource_id: u32,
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
    ) -> bool {
        let cmd = ResourceCreate3d {
            hdr: GpuCtrlHdr::new(VIRTIO_GPU_CMD_RESOURCE_CREATE_3D),
            resource_id,
            target,
            format,
            bind,
            width,
            height,
            depth,
            array_size,
            last_level,
            nr_samples,
            flags,
            padding: 0,
        };
        let bytes = unsafe {
            core::slice::from_raw_parts(
                &cmd as *const _ as *const u8,
                core::mem::size_of::<ResourceCreate3d>(),
            )
        };
        self.send_ctrl_cmd(bytes) == VIRTIO_GPU_RESP_OK_NODATA
    }

    /// Transfer data from guest to host for a 3D resource.
    fn cmd_transfer_to_host_3d(
        &mut self,
        resource_id: u32,
        x: u32,
        y: u32,
        z: u32,
        w: u32,
        h: u32,
        d: u32,
        offset: u64,
        level: u32,
        stride: u32,
        layer_stride: u32,
        ctx_id: u32,
    ) -> bool {
        let mut cmd = TransferToHost3d {
            hdr: GpuCtrlHdr::new(VIRTIO_GPU_CMD_TRANSFER_TO_HOST_3D),
            box_x: x,
            box_y: y,
            box_z: z,
            box_w: w,
            box_h: h,
            box_d: d,
            offset,
            resource_id,
            level,
            stride,
            layer_stride,
        };
        cmd.hdr.ctx_id = ctx_id;
        let bytes = unsafe {
            core::slice::from_raw_parts(
                &cmd as *const _ as *const u8,
                core::mem::size_of::<TransferToHost3d>(),
            )
        };
        self.send_ctrl_cmd(bytes) == VIRTIO_GPU_RESP_OK_NODATA
    }

    /// Transfer data from host to guest for a 3D resource.
    fn cmd_transfer_from_host_3d(
        &mut self,
        resource_id: u32,
        x: u32,
        y: u32,
        z: u32,
        w: u32,
        h: u32,
        d: u32,
        offset: u64,
        level: u32,
        stride: u32,
        layer_stride: u32,
        ctx_id: u32,
    ) -> bool {
        let mut cmd = TransferFromHost3d {
            hdr: GpuCtrlHdr::new(VIRTIO_GPU_CMD_TRANSFER_FROM_HOST_3D),
            box_x: x,
            box_y: y,
            box_z: z,
            box_w: w,
            box_h: h,
            box_d: d,
            offset,
            resource_id,
            level,
            stride,
            layer_stride,
        };
        cmd.hdr.ctx_id = ctx_id;
        let bytes = unsafe {
            core::slice::from_raw_parts(
                &cmd as *const _ as *const u8,
                core::mem::size_of::<TransferFromHost3d>(),
            )
        };
        self.send_ctrl_cmd(bytes) == VIRTIO_GPU_RESP_OK_NODATA
    }

    /// Submit a virgl command buffer to the host renderer.
    /// `data` contains raw Gallium/virgl command words.
    fn cmd_submit_3d(&mut self, data: &[u8], ctx_id: u32) -> bool {
        if data.is_empty() || self.cmd_3d_buf == 0 {
            return false;
        }

        let hdr_size = core::mem::size_of::<Submit3d>();
        if data.len() > self.virgl_submit_words() as usize * 4 {
            return false;
        }

        let mut hdr = Submit3d {
            hdr: GpuCtrlHdr::new(VIRTIO_GPU_CMD_SUBMIT_3D),
            size: data.len() as u32,
            padding: 0,
        };
        hdr.hdr.ctx_id = ctx_id;

        // Copy header + data into the 3D DMA buffer
        unsafe {
            let dst = self.cmd_3d_buf_ptr();
            core::ptr::copy_nonoverlapping(&hdr as *const _ as *const u8, dst, hdr_size);
            core::ptr::copy_nonoverlapping(data.as_ptr(), dst.add(hdr_size), data.len());
        }

        let total_len = (hdr_size + data.len()) as u32;

        // Zero response
        unsafe {
            core::ptr::write_bytes(self.resp_buf_ptr(), 0, 24);
        }

        let notify_virt = self.control_notify;
        let result = self.controlq.execute_sync(
            &[(self.cmd_3d_buf, total_len)],
            &[(self.resp_buf, 24)],
            || {
                virtio::mmio_write16(notify_virt, 0);
            },
        );

        let _ = virtio::mmio_read8(self.device.isr_addr);
        if result.is_none() {
            return false;
        }
        let resp = unsafe { core::ptr::read_volatile(self.resp_buf_ptr() as *const u32) };
        if resp == VIRTIO_GPU_RESP_OK_NODATA {
            self.accepted_batches = self.accepted_batches.wrapping_add(1);
        }
        resp == VIRTIO_GPU_RESP_OK_NODATA
    }
}

// ──────────────────────────────────────────────
// GpuDriver Trait Implementation
// ──────────────────────────────────────────────

enum ColorDma<'a> {
    Upload(&'a [u8]),
    Download(&'a mut [u8]),
}

impl VirtioGpu {
    #[inline]
    fn current_owner() -> u64 {
        // All threads sharing user mappings use the same context. CR3 is
        // restored across scheduling, even if GPU.lock() had to yield.
        crate::memory::virtual_mem::current_cr3() & !0xfff
    }

    fn ensure_context(&mut self, owner: u64) -> Option<u32> {
        if let Some(ctx) = self.contexts.find(owner) {
            return Some(ctx.id);
        }
        let id = self.contexts.next_id()?;
        if !self.cmd_ctx_create(id, 0) {
            return None;
        }
        self.contexts.insert(owner, id);
        super::register_3d_owner(owner);
        Some(id)
    }

    /// Keep a single backing attachment for the whole transaction. The
    /// queue is synchronous and the caller holds the device lock, so the
    /// same backing can be reused at offset 0 for each following stripe.
    fn transfer_color(&mut self, sid: u32, width: u32, height: u32, mut dma: ColorDma<'_>) -> bool {
        let Some(context) = self.contexts.find(Self::current_owner()) else {
            return false;
        };
        let ctx = context.id;
        let Some(resource) = context.resources.iter().find(|r| r.id == sid) else {
            return false;
        };
        if width > resource.width || height > resource.height { return false; }
        let len = match &dma {
            ColorDma::Upload(src) => src.len(),
            ColorDma::Download(dst) => dst.len(),
        };
        // A byte-addressed buffer is one long row. Stripe along X when
        // that row exceeds DMA staging, including after fragmented boot.
        let staging_bytes = self.staging_pages * 4096;
        let linear = height == 1 && resource.texel == 1 && width as usize > staging_bytes;
        let (cols, lines) = if linear { (1, width) } else { (width, height) };
        let Some((stride, rows)) = super::surface::stripe_layout_for(
            cols, lines, resource.texel, len, staging_bytes,
        ) else {
            return false;
        };
        let pages = (stride * rows).div_ceil(4096);
        // Host memory resources, such as query results, move into the
        // backing when it is attached. Clear it before, never afterwards.
        if matches!(dma, ColorDma::Download(_)) {
            unsafe { core::ptr::write_bytes(self.cmd_3d_buf_ptr(), 0, stride * rows); }
        }
        if !self.cmd_attach_backing(sid, self.cmd_3d_buf, pages) {
            return false;
        }
        let mut ok = true;
        for y in (0..lines as usize).step_by(rows) {
            let h = rows.min(lines as usize - y);
            let (left, top, w, count, pitch) = if linear {
                (y as u32, 0, h as u32, 1, h as u32)
            } else {
                (0, y as u32, width, h as u32, stride as u32)
            };
            let start = y * stride;
            let end = start + stride * h;
            let staging = self.cmd_3d_buf_ptr();
            ok = match &mut dma {
                ColorDma::Upload(src) => {
                    unsafe {
                        core::ptr::copy_nonoverlapping(src[start..end].as_ptr(), staging, end - start);
                    }
                    self.cmd_transfer_to_host_3d(
                        sid, left, top, 0, w, count, 1, 0, 0, pitch, 0, ctx,
                    )
                }
                ColorDma::Download(dst) => {
                    let received = self.cmd_transfer_from_host_3d(
                        sid, left, top, 0, w, count, 1, 0, 0, pitch, 0, ctx,
                    );
                    if received {
                        unsafe {
                            core::ptr::copy_nonoverlapping(staging, dst[start..end].as_mut_ptr(), end - start);
                        }
                    }
                    received
                }
            };
            if !ok {
                break;
            }
            self.transferred = self.transferred.wrapping_add((end - start) as u64);
        }
        self.cmd_detach_backing(sid);
        ok
    }
}

impl GpuDriver for VirtioGpu {
    fn stats(&self) -> libgpu_abi::adapter::Stats {
        let mut stats = libgpu_abi::adapter::Stats::default();
        if self.virgl_capable { stats.submissions = self.accepted_batches; }
        stats.transfer_bytes = self.transferred;
        // The two command/response pages, four cursor pages, 3D staging
        // area and each distinct scanout backing are guest allocations.
        // Mirrored outputs keep their own image. Host texture residency is unknown.
        let pages = 6 + self.staging_pages + self.fb_pages + self.retired_frames.len()
            + self.extra_scanouts.iter().map(|output| output.own_pages + output.outgrown_pages).sum::<usize>();
        stats.shared_buffers = pages as u64 * 4096;
        stats
    }

    fn name(&self) -> &str {
        "VirtIO GPU"
    }

    fn driver_type_name(&self) -> &str {
        if self.virgl_capable {
            "virgl"
        } else {
            "none"
        }
    }

    fn has_3d(&self) -> bool {
        self.virgl_capable
    }

    fn dma_texel_bytes(&mut self, sid: u32) -> Option<usize> {
        self.contexts.find(Self::current_owner())?.resources.iter()
            .find(|r| r.id == sid).map(|r| r.texel)
    }

    fn compute_caps(&self) -> u32 {
        let mut caps = 0;
        if self.virgl_capable { caps |= libgpu_abi::GPU_COMPUTE_FRAGMENT; }
        if self.grid_capable { caps |= libgpu_abi::GPU_COMPUTE_GRID; }
        caps
    }

    fn compute_info(&self) -> libgpu_abi::ComputeInfo {
        let caps = self.compute_caps();
        libgpu_abi::ComputeInfo {
            caps,
            flags: libgpu_abi::INFO_PCI | libgpu_abi::INFO_VIRTUAL,
            pci_id: self.pci_id,
            location: self.pci_location,
            max_upload_bytes: if caps == 0 { 0 } else { libgpu_abi::MAX_COMPUTE_UPLOAD },
            process_budget_bytes: 0,
        }
    }

    fn compute_grid(&mut self, job: libgpu_abi::Grid<'_>, data: &mut [u8]) -> bool {
        self.grid_capable && self.run_grid(job, data)
    }

    fn compute_fragment(&mut self, words: &[u32]) -> bool {
        self.submit_3d_commands(words)
    }

    fn virgl_submit_words(&self) -> u32 {
        if !self.virgl_capable || self.cmd_3d_buf == 0 {
            return 0;
        }
        // Surface DMA and synchronous submissions share this allocation.
        // On fragmented systems it may be as small as 16 pages.
        let bytes = self.staging_pages * 4096;
        let payload = bytes.saturating_sub(core::mem::size_of::<Submit3d>());
        (payload / 4).min(65_536) as u32
    }

    fn venus_caps(&self) -> &[u8] {
        &self.venus_caps
    }

    fn virgl_caps_v1(&mut self, out: &mut [u8; 308]) -> bool {
        if !self.virgl_capable { return false; }
        // GET_CAPSET (0x109), capset ID 1, version 1. Clear the payload as
        // well as the header so a short reply never reveals previous DMA data.
        let mut request = [0u64; 4];
        request[0] = VIRTIO_GPU_CMD_GET_CAPSET as u64;
        request[3] = 1 | (1 << 32); // u32 capset_id, u32 capset_version
        let payload = unsafe { self.resp_buf_ptr().add(24) };
        unsafe { core::ptr::write_bytes(payload, 0, out.len()); }
        let bytes = unsafe { core::slice::from_raw_parts(request.as_ptr().cast(), 32) };
        if self.send_ctrl_cmd(bytes) != VIRTIO_GPU_RESP_OK_CAPSET {
            return false;
        }
        unsafe { core::ptr::copy_nonoverlapping(payload, out.as_mut_ptr(), out.len()); }
        out[0..4] == 1u32.to_le_bytes()
    }

    fn virgl_caps_v2(&mut self, out: &mut [u8; 2048]) -> usize {
        if !self.virgl_capable {
            return 0;
        }
        let mut request = [0u64; 4];
        request[0] = VIRTIO_GPU_CMD_GET_CAPSET as u64;
        request[3] = 2 | (2 << 32);
        let payload = unsafe { self.resp_buf_ptr().add(24) };
        unsafe { core::ptr::write_bytes(payload, 0, out.len()); }
        let bytes = unsafe { core::slice::from_raw_parts(request.as_ptr().cast(), 32) };
        let (ty, written) = self.ctrl_reply(bytes);
        let size = (written as usize).saturating_sub(24);
        let version = unsafe { payload.cast::<u32>().read_volatile() };
        crate::serial_verbose_println!("  VirtIO GPU: VIRGL2 response={:#x} bytes={} version={}", ty, size, version);
        if ty != VIRTIO_GPU_RESP_OK_CAPSET || !(396..=out.len()).contains(&size)
            || size % 4 != 0 || version != 2 {
            return 0;
        }
        unsafe { core::ptr::copy_nonoverlapping(payload, out.as_mut_ptr(), size); }
        size
    }

    fn isolated_3d(&self) -> bool {
        self.virgl_capable
    }

    fn stopped(&self) -> bool {
        self.controlq.debug_state().4
    }

    fn venus_device_data(&self) -> &[u8] {
        &self.venus_device_data
    }

    fn venus_version(&self) -> u32 {
        self.venus_version
    }

    fn test_venus_queue(&mut self, index: usize) -> bool {
        // The queue uses VkDeviceQueueTimelineInfoMESA, so require the
        // supports_multiple_timelines word from the protocol capset.
        if index >= self.venus_device_data.len() / 16
            || index >= 16
            || self.venus_aperture == 0
            || self.venus_caps.get(152..156) != Some(&1u32.to_le_bytes())
        {
            return false;
        }
        // Keep this potentially slow initialization check out of boot and
        // bound the work to one attempt per enumerated adapter per boot.
        let bit = 1u16 << index;
        if self.venus_tested & bit == 0 {
            self.venus_tested |= bit;
            if self.probe_venus(self.venus_aperture, Some(index)).is_some() {
                self.venus_passed |= bit;
            }
        }
        self.venus_passed & bit != 0
    }

    fn venus_instance(&mut self, destroy: u32) -> u32 {
        self.venus_renderer(destroy).unwrap_or(0)
    }
    fn venus_attach(&mut self, instance: u32, id: u32) -> bool {
        self.venus_share(instance, id).is_some()
    }
    fn venus_map(&mut self, instance: u32, bytes: u32, memory: u64, export: Option<bool>) -> Option<(u64, u32)> {
        self.venus_allocate(instance, bytes, memory, export)
    }
    fn venus_leave(&mut self, instance: u32, id: u32, address: u64) -> Option<(u64, u64)> {
        VirtioGpu::venus_leave(self, instance, id, address)
    }
    fn venus_place(&mut self, address: u64) -> Option<(u64, u64)> {
        VirtioGpu::venus_place(self, address)
    }
    fn venus_drop(&mut self, id: u32, gone: bool) -> bool {
        VirtioGpu::venus_drop(self, id, gone)
    }
    fn venus_control(&mut self, instance: u32, words: &[u32]) -> bool {
        self.venus_submit(instance, words)
    }

    fn open_venus(&mut self) -> bool {
        // CTX_CREATE alone can be acknowledged even with no render server.
        // Require a previously completed anonymous Vulkan version request.
        if self.venus_version == 0 {
            return false;
        }
        let owner = Self::current_owner();
        if self.venus_contexts.find(owner).is_some() {
            return true;
        }
        // IDs share one device namespace. Keep ownership and lookups separate
        // so VirGL submissions and surfaces never use a Venus context.
        let Some(id) = self.contexts.next_id() else { return false; };
        if !self.cmd_ctx_create(id, VENUS_CAPSET) {
            return false;
        }
        self.venus_contexts.insert(owner, id);
        super::register_3d_owner(owner);
        crate::serial_verbose_println!("  VirtIO GPU: opened Venus context {}", id);
        true
    }

    fn has_leftovers(&self) -> bool {
        self.venus_transport.has_leftovers()
    }

    fn release_leftovers(&mut self) -> bool {
        self.venus_leftovers()
    }

    fn release_3d_context(&mut self, owner: u64) {
        let mut ok = true;
        if let Some(ctx) = self.venus_contexts.take(owner) {
            let destroyed = self.cmd_ctx_destroy(ctx.id);
            ok = destroyed;
            crate::serial_verbose_println!("  VirtIO GPU: destroyed Venus context {} ok={}", ctx.id, destroyed);
        }
        self.venus_retire(owner, ok);
        self.release_grid(owner);
        if let Some(ctx) = self.contexts.take(owner) {
            for resource in ctx.resources {
                let id = resource.id;
                self.cmd_ctx_detach_resource(ctx.id, id);
                self.cmd_resource_unref(id);
            }
            self.cmd_ctx_destroy(ctx.id);
        }
    }

    fn sync(&mut self) {
        let Some(ctx) = self.contexts.find(Self::current_owner()).map(|c| c.id) else {
            return;
        };
        // Send a virgl NOP command (header only, length=0) and wait for the
        // synchronous response. This stalls until virglrenderer has processed
        // all previously submitted commands, ensuring rendered pixels are
        // committed before TRANSFER_FROM_HOST_3D reads them back.
        // Header: (length=0 << 16) | (obj=0 << 8) | cmd=0 = 0x00000000
        let nop_word: u32 = 0u32;
        let bytes = unsafe { core::slice::from_raw_parts(&nop_word as *const u32 as *const u8, 4) };
        self.cmd_submit_3d(bytes, ctx);
    }

    fn submit_3d_commands(&mut self, words: &[u32]) -> bool {
        if words.is_empty() || words.len() > self.virgl_submit_words() as usize {
            return false;
        }

        // VirGL is a sequence of one-word headers and N payload words.
        // Backend commands run in the same private context as the textures.
        let mut packets = words;
        while let Some(&header) = packets.first() {
            let count = 1 + (header >> 16) as usize;
            let Some(rest) = packets.get(count..) else { return false; };
            packets = rest;
        }

        let Some(ctx) = self.ensure_context(Self::current_owner()) else {
            return false;
        };

        // Submit raw virgl command words as bytes
        let bytes =
            unsafe { core::slice::from_raw_parts(words.as_ptr() as *const u8, words.len() * 4) };
        self.cmd_submit_3d(bytes, ctx)
    }

    fn dma_surface_upload(&mut self, sid: u32, data: &[u8], width: u32, height: u32) -> bool {
        self.transfer_color(sid, width, height, ColorDma::Upload(data))
    }

    fn surface_shape(&mut self, sid: u32) -> Option<libgpu_abi::texture::Shape> {
        self.contexts.find(Self::current_owner())?.resources.iter()
            .find(|r| r.id == sid)?.shape
    }

    fn write_surface(&mut self, write: &libgpu_abi::SurfaceWrite, data: &[u8]) -> bool {
        // Look the surface up again: another thread may have released it.
        if data.len() > self.staging_pages * 4096
            || self.surface_shape(write.resource).and_then(|s| write.bytes(&s)) != Some(data.len())
        {
            return false;
        }
        let Some(ctx) = self.contexts.find(Self::current_owner()).map(|c| c.id) else {
            return false;
        };
        unsafe {
            core::ptr::copy_nonoverlapping(data.as_ptr(), self.cmd_3d_buf_ptr(), data.len());
        }
        if !self.cmd_attach_backing(write.resource, self.cmd_3d_buf, data.len().div_ceil(4096)) {
            return false;
        }
        let ok = self.cmd_transfer_to_host_3d(
            write.resource, write.x, write.y, write.z, write.w, write.h, 1, 0, write.level,
            write.stride, 0, ctx,
        );
        self.cmd_detach_backing(write.resource);
        if ok {
            self.transferred = self.transferred.wrapping_add(data.len() as u64);
        }
        ok
    }

    fn surface_piece_bytes(&self) -> usize {
        (self.staging_pages * 4096).min(super::surface::PIECE_BYTES)
    }

    fn dma_surface_download(&mut self, sid: u32, buf: &mut [u8], width: u32, height: u32) -> bool {
        self.transfer_color(sid, width, height, ColorDma::Download(buf))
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
        if !self.virgl_capable {
            return None;
        }

        let owner = Self::current_owner();
        let ctx = self.ensure_context(owner)?;
        let resource_id = self.next_resource_id;
        self.next_resource_id = resource_id.checked_add(1)?;

        if !self.cmd_resource_create_3d(
            resource_id,
            target,
            format,
            bind,
            width,
            height,
            depth,
            array_size,
            last_level,
            nr_samples,
            flags,
        ) {
            return None;
        }

        // Attach resource to the virgl rendering context
        if !self.cmd_ctx_attach_resource(ctx, resource_id) {
            self.cmd_resource_unref(resource_id);
            return None;
        }

        self.contexts.find(owner)?.resources.push(super::contexts::Resource {
            id: resource_id, width, height,
            texel: libgpu_abi::virgl_texel_bytes(target, format).unwrap_or(4) as usize,
            // Samples have no byte layout a program could write.
            shape: libgpu_abi::texture::block(target, format).filter(|_| nr_samples <= 1).map(|block| {
                libgpu_abi::texture::Shape {
                    width, height, depth, layers: array_size, last_level, block, volume: target == 3,
                }
            }),
        });
        Some(resource_id)
    }

    fn destroy_3d_resource(&mut self, resource_id: u32) -> bool {
        if !self.virgl_capable {
            return false;
        }
        let Some(ctx) = self.contexts.find(Self::current_owner()) else {
            return false;
        };
        if !ctx.forget(resource_id) {
            return false;
        }
        let id = ctx.id;
        self.cmd_ctx_detach_resource(id, resource_id);
        self.cmd_resource_unref(resource_id);
        true
    }

    fn set_mode(&mut self, width: u32, height: u32, _bpp: u32) -> Option<(u32, u32, u32, u32)> {
        // A primary output owns a 64 MiB user mapping. The kernel window
        // has room for two such slots while a mode change is in flight.
        let size = (width as usize).checked_mul(height as usize)?.checked_mul(4)?;
        if size == 0 || size > PRIMARY_FB_VMAP_MAX_BYTES / 2 {
            return None;
        }
        if self.scanout_resource_id != 0
            && self.width == width
            && self.height == height
            && self.fb_phys != 0
        {
            return Some((self.width, self.height, self.pitch, self.fb_phys as u32));
        }

        // Try to allocate the *new* framebuffer FIRST, before tearing
        // down the old one. If allocation fails (fragmentation, OOM)
        // the old scanout stays fully functional and we just report
        // failure to the caller.
        //
        // Prefer a contiguous primary framebuffer, but fall back to
        // scatter-gather when larger modes cannot get one big low-memory
        // block. `fb_kernel_virt` is the linear CPU drawing address in both
        // cases, and `framebuffer_pages()` exposes the true physical backing
        // to userspace/compositor mapping code.
        let num_pages = size.div_ceil(crate::memory::FRAME_SIZE);
        let mut new_fb_page_list = alloc::vec::Vec::new();
        let (new_fb_phys, new_fb_kernel_virt) = match physical::alloc_contiguous(num_pages) {
            Some(p) => {
                let phys = p.as_u64();
                unsafe {
                    core::ptr::write_bytes(Self::dma_ptr(phys), 0, num_pages * 4096);
                }
                (phys, phys)
            }
            None => {
                crate::serial_verbose_println!(
                    "  VirtIO GPU: contiguous fb alloc failed ({} pages, trying scatter-gather; current {}x{} stays active)",
                    num_pages,
                    self.width,
                    self.height
                );
                let pages = match Self::alloc_scatter_gather_fb(num_pages) {
                    Some(pages) => pages,
                    None => {
                        crate::serial_verbose_println!(
                            "  VirtIO GPU: scatter-gather fb alloc failed ({} pages)",
                            num_pages
                        );
                        return None;
                    }
                };
                Self::zero_page_list(&pages);
                // Keep the old vmap intact until SET_SCANOUT succeeds.
                let base = if self.fb_kernel_virt == PRIMARY_FB_VMAP_BASE {
                    PRIMARY_FB_VMAP_BASE + (PRIMARY_FB_VMAP_MAX_BYTES / 2) as u64
                } else {
                    PRIMARY_FB_VMAP_BASE
                };
                let kernel_virt = match Self::map_primary_fb_pages(base, &pages) {
                    Some(v) => v,
                    None => {
                        crate::serial_verbose_println!(
                            "  VirtIO GPU: failed to map scatter-gather fb ({} pages)",
                            num_pages
                        );
                        Self::free_page_list(&pages);
                        return None;
                    }
                };
                let first = pages[0];
                new_fb_page_list = pages;
                (first, kernel_virt)
            }
        };

        // Prepare the new resource without altering the active scanout.
        let res_id = self.next_resource_id;
        self.next_resource_id += 1;

        let mut ok = true;
        if !self.cmd_resource_create_2d(res_id, VIRTIO_GPU_FORMAT_B8G8R8X8_UNORM, width, height) {
            crate::serial_verbose_println!("  VirtIO GPU: RESOURCE_CREATE_2D failed");
            ok = false;
        }
        if ok {
            let attached = if new_fb_page_list.is_empty() {
                self.cmd_attach_backing(res_id, new_fb_phys, num_pages)
            } else {
                self.cmd_attach_backing_pages(res_id, &new_fb_page_list)
            };
            if !attached {
                crate::serial_verbose_println!("  VirtIO GPU: RESOURCE_ATTACH_BACKING failed");
                self.cmd_resource_unref(res_id);
                ok = false;
            }
        }

        // Upload the freshly-cleared backing store before switching the
        // visible scanout. This keeps the old mode on screen if the large
        // transfer fails or the host stalls during a resize.
        if ok && !self.cmd_transfer_to_host_2d(res_id, 0, 0, width, height) {
            crate::serial_println!(
                "[gpu] VirtIO initial mode-transfer failed before SET_SCANOUT ({}x{}, res={})",
                width,
                height,
                res_id
            );
            self.cmd_detach_backing(res_id);
            self.cmd_resource_unref(res_id);
            ok = false;
        }

        if ok && !self.cmd_set_scanout(0, res_id, width, height) {
            crate::serial_verbose_println!("  VirtIO GPU: SET_SCANOUT failed");
            self.cmd_detach_backing(res_id);
            self.cmd_resource_unref(res_id);
            ok = false;
        }

        if !ok {
            if new_fb_page_list.is_empty() {
                for i in 0..num_pages {
                    physical::free_frame(PhysAddr::new(new_fb_phys + i as u64 * 4096));
                }
            } else {
                Self::unmap_primary_fb_pages(new_fb_kernel_virt, new_fb_page_list.len());
                Self::free_page_list(&new_fb_page_list);
            }
            return None;
        }

        // SET_SCANOUT already switched to the new resource. Disable only
        // the old backing, never the active scanout itself.
        if self.scanout_resource_id != 0 {
            self.cmd_detach_backing(self.scanout_resource_id);
            self.cmd_resource_unref(self.scanout_resource_id);
            if !self.fb_page_list.is_empty() {
                Self::unmap_primary_fb_pages(self.fb_kernel_virt, self.fb_page_list.len());
            }
            let old = self.framebuffer_pages();
            if self.scanout_resource_id == self.mapped_resource_id {
                self.retired_frames = old;
            } else {
                // A second resize before the compositor reacts can discard
                // the intermediate mode immediately. It was never mapped.
                Self::free_page_list(&old);
            }
        }
        self.fb_phys = new_fb_phys;
        self.fb_pages = num_pages;
        self.fb_page_list = new_fb_page_list;
        self.fb_kernel_virt = new_fb_kernel_virt;
        self.width = width;
        self.height = height;
        self.pitch = width * 4;
        self.scanout_resource_id = res_id;

        crate::serial_verbose_println!(
            "  VirtIO GPU: display {}x{} resource={} fb={:#x} ({} pages, {})",
            width,
            height,
            res_id,
            self.fb_phys,
            num_pages,
            if self.fb_page_list.is_empty() {
                "contiguous"
            } else {
                "scatter-gather"
            }
        );

        // The transfer already happened before SET_SCANOUT; now expose the
        // uploaded resource on the display.
        if !self.cmd_resource_flush(self.scanout_resource_id, 0, 0, width, height) {
            crate::serial_println!(
                "[gpu] VirtIO initial mode-flush failed after SET_SCANOUT ({}x{}, res={})",
                width,
                height,
                self.scanout_resource_id
            );
        }

        Some((self.width, self.height, self.pitch, self.fb_phys as u32))
    }

    fn compositor_remapped(&mut self) -> Vec<u64> {
        self.mapped_resource_id = self.scanout_resource_id;
        core::mem::take(&mut self.retired_frames)
    }

    fn framebuffer_pages(&self) -> alloc::vec::Vec<u64> {
        // For scatter-gather modes return the exact list. For contiguous
        // modes synthesize a Vec from fb_phys + i*4096.
        if !self.fb_page_list.is_empty() {
            return self.fb_page_list.clone();
        }
        if self.fb_phys == 0 || self.fb_pages == 0 {
            return alloc::vec::Vec::new();
        }
        let mut v = alloc::vec::Vec::with_capacity(self.fb_pages);
        for i in 0..self.fb_pages {
            v.push(self.fb_phys + (i as u64) * 4096);
        }
        v
    }

    fn get_mode(&self) -> (u32, u32, u32, u32) {
        (self.width, self.height, self.pitch, self.fb_phys as u32)
    }

    fn capture_mapping(&self) -> Option<*const u8> {
        if self.fb_phys == 0 {
            return None;
        }
        if self.fb_page_list.is_empty() {
            return physmap::phys_to_virt(PhysAddr::new(self.fb_phys)).map(|p| p.cast_const());
        }
        (self.fb_kernel_virt != 0).then_some(self.fb_kernel_virt as *const u8)
    }

    fn framebuffer_kernel_addr(&self) -> u64 {
        if self.fb_kernel_virt != 0 {
            self.fb_kernel_virt
        } else {
            self.fb_phys
        }
    }

    fn supported_modes(&self) -> &[(u32, u32)] {
        &self.supported
    }

    fn has_accel(&self) -> bool {
        // VirtIO-GPU accelerates scanout transfer/flush, but this driver's
        // RECT_FILL/RECT_COPY helpers below are CPU writes into guest RAM.
        // Do not advertise compositor 2D acceleration for those paths.
        false
    }

    // Keep the driver-owned pages attached throughout this mode. They also
    // back screen capture and stay valid if the compositor exits or swaps.
    fn supports_direct_scanout(&self) -> bool {
        self.scanout_resource_id != 0 && self.pitch == self.width * 4
    }

    fn accel_fill_rect(&mut self, x: u32, y: u32, w: u32, h: u32, color: u32) -> bool {
        if self.fb_phys == 0 || w == 0 || h == 0 {
            return false;
        }
        // Clamp to display bounds
        let x = x.min(self.width);
        let y = y.min(self.height);
        let w = w.min(self.width - x);
        let h = h.min(self.height - y);
        if w == 0 || h == 0 {
            return false;
        }

        let fb = self.framebuffer_kernel_addr() as *mut u32;
        let pitch_u32 = (self.pitch / 4) as usize;
        for row in y..(y + h) {
            let offset = (row as usize) * pitch_u32 + (x as usize);
            unsafe {
                let dst = fb.add(offset);
                for col in 0..(w as usize) {
                    core::ptr::write_volatile(dst.add(col), color);
                }
            }
        }
        true
    }

    fn accel_copy_rect(&mut self, sx: u32, sy: u32, dx: u32, dy: u32, w: u32, h: u32) -> bool {
        if self.fb_phys == 0 || w == 0 || h == 0 {
            return false;
        }

        // Clip the source and destination together, before pointer arithmetic.
        let w = w.min(self.width.saturating_sub(sx.max(dx)));
        let h = h.min(self.height.saturating_sub(sy.max(dy)));
        if w == 0 || h == 0 { return false; }
        let fb = self.framebuffer_kernel_addr() as *mut u32;
        let pitch_u32 = (self.pitch / 4) as usize;

        // Copy bottom-to-top if destination is below source (avoid overwriting)
        if dy <= sy {
            for row in 0..(h as usize) {
                let src_off = (sy as usize + row) * pitch_u32 + sx as usize;
                let dst_off = (dy as usize + row) * pitch_u32 + dx as usize;
                unsafe {
                    core::ptr::copy(fb.add(src_off), fb.add(dst_off), w as usize);
                }
            }
        } else {
            for row in (0..(h as usize)).rev() {
                let src_off = (sy as usize + row) * pitch_u32 + sx as usize;
                let dst_off = (dy as usize + row) * pitch_u32 + dx as usize;
                unsafe {
                    core::ptr::copy(fb.add(src_off), fb.add(dst_off), w as usize);
                }
            }
        }
        true
    }

    fn update_rect(&mut self, x: u32, y: u32, w: u32, h: u32) {
        if self.scanout_resource_id == 0 || w == 0 || h == 0 {
            return;
        }

        // Clamp to display bounds
        let x = x.min(self.width);
        let y = y.min(self.height);
        let w = w.min(self.width - x);
        let h = h.min(self.height - y);

        if w == 0 || h == 0 {
            return;
        }

        // Transfer dirty region from guest RAM to device resource
        self.cmd_transfer_to_host_2d(self.scanout_resource_id, x, y, w, h);
        // Flush to display
        self.cmd_resource_flush(self.scanout_resource_id, x, y, w, h);
    }

    fn transfer_rect(&mut self, x: u32, y: u32, w: u32, h: u32) {
        if self.scanout_resource_id == 0 || w == 0 || h == 0 {
            return;
        }
        let x = x.min(self.width);
        let y = y.min(self.height);
        let w = w.min(self.width - x);
        let h = h.min(self.height - y);
        if w == 0 || h == 0 {
            return;
        }
        // Only transfer — no flush.
        // Keep this path single-shot and side-effect minimal: if the control queue
        // is already unhealthy, retry/drain logic tends to touch more queue state
        // and makes post-mortem diagnosis harder. One failed transfer is safer
        // than compounding corruption with a second in-flight command.
        if !self.cmd_transfer_to_host_2d(self.scanout_resource_id, x, y, w, h) {
            crate::serial_println!(
                "[gpu] VirtIO TRANSFER_TO_HOST_2D failed: ({},{} {}x{}) res={}",
                x,
                y,
                w,
                h,
                self.scanout_resource_id
            );
        }
    }

    fn flush_display(&mut self, x: u32, y: u32, w: u32, h: u32) {
        if self.scanout_resource_id == 0 || w == 0 || h == 0 {
            return;
        }
        let x = x.min(self.width);
        let y = y.min(self.height);
        let w = w.min(self.width - x);
        let h = h.min(self.height - y);
        if w == 0 || h == 0 {
            return;
        }
        // Only flush — all transfers already done.
        // Retry once on failure (same rationale and drain pattern as transfer_rect).
        if !self.cmd_resource_flush(self.scanout_resource_id, x, y, w, h) {
            for _ in 0..1_000_000u32 {
                core::hint::spin_loop();
            }
            while self.controlq.poll_used().is_some() {}
            if !self.cmd_resource_flush(self.scanout_resource_id, x, y, w, h) {
                crate::serial_println!(
                    "[gpu] VirtIO RESOURCE_FLUSH failed: ({},{} {}x{}) res={}",
                    x,
                    y,
                    w,
                    h,
                    self.scanout_resource_id
                );
            }
        }
    }

    fn has_hw_cursor(&self) -> bool {
        true
    }

    fn define_cursor(&mut self, w: u32, h: u32, hotx: u32, hoty: u32, pixels: &[u32]) {
        // VirtIO GPU cursor must be 64x64 — pad smaller cursors
        let cursor_w: u32 = 64;
        let cursor_h: u32 = 64;
        let cursor_pages: usize = 4; // 64*64*4 = 16384 bytes = 4 pages

        let cursor_phys = self.cursor_buf_phys;
        if cursor_phys == 0 {
            return;
        }

        // Detach + unref old cursor resource FIRST (before reusing backing buffer)
        if self.cursor_resource_id != 0 {
            self.cmd_detach_backing(self.cursor_resource_id);
            self.cmd_resource_unref(self.cursor_resource_id);
            self.cursor_resource_id = 0;
        }

        // Create a new cursor resource
        let cursor_res = self.next_resource_id;
        self.next_resource_id += 1;

        if !self.cmd_resource_create_2d(
            cursor_res,
            VIRTIO_GPU_FORMAT_B8G8R8A8_UNORM,
            cursor_w,
            cursor_h,
        ) {
            return;
        }

        // Zero the pre-allocated cursor buffer (transparent)
        unsafe {
            core::ptr::write_bytes(Self::dma_ptr(cursor_phys), 0, cursor_pages * 4096);
        }

        // Copy pixel data into 64x64 buffer (src may be smaller)
        unsafe {
            let dst = Self::dma_ptr(cursor_phys) as *mut u32;
            for row in 0..(h.min(cursor_h) as usize) {
                for col in 0..(w.min(cursor_w) as usize) {
                    let src_idx = row * (w as usize) + col;
                    let dst_idx = row * (cursor_w as usize) + col;
                    let pixel = if src_idx < pixels.len() {
                        pixels[src_idx]
                    } else {
                        0
                    };
                    core::ptr::write_volatile(dst.add(dst_idx), pixel);
                }
            }
        }

        // Attach pre-allocated backing
        if !self.cmd_attach_backing(cursor_res, cursor_phys, cursor_pages) {
            self.cmd_resource_unref(cursor_res);
            return;
        }

        // Transfer cursor pixels to host
        self.cmd_transfer_to_host_2d(cursor_res, 0, 0, cursor_w, cursor_h);

        self.cursor_resource_id = cursor_res;
        self.cursor_hot_x = hotx;
        self.cursor_hot_y = hoty;

        // Send UPDATE_CURSOR to set the cursor image at the current position
        let cmd = UpdateCursor {
            hdr: GpuCtrlHdr::new(VIRTIO_GPU_CMD_UPDATE_CURSOR),
            pos: CursorPos {
                scanout_id: 0,
                x: self.cursor_x,
                y: self.cursor_y,
                padding: 0,
            },
            resource_id: cursor_res,
            hot_x: hotx,
            hot_y: hoty,
            padding: 0,
        };
        let bytes = unsafe {
            core::slice::from_raw_parts(
                &cmd as *const _ as *const u8,
                core::mem::size_of::<UpdateCursor>(),
            )
        };
        self.send_cursor_cmd(bytes);
    }

    fn move_cursor(&mut self, x: u32, y: u32) {
        self.cursor_x = x;
        self.cursor_y = y;
        let cmd = UpdateCursor {
            hdr: GpuCtrlHdr::new(VIRTIO_GPU_CMD_MOVE_CURSOR),
            pos: CursorPos {
                scanout_id: 0,
                x,
                y,
                padding: 0,
            },
            resource_id: self.cursor_resource_id,
            hot_x: self.cursor_hot_x,
            hot_y: self.cursor_hot_y,
            padding: 0,
        };
        let bytes = unsafe {
            core::slice::from_raw_parts(
                &cmd as *const _ as *const u8,
                core::mem::size_of::<UpdateCursor>(),
            )
        };
        self.send_cursor_cmd(bytes);
    }

    fn show_cursor(&mut self, visible: bool) {
        let res_id = if visible { self.cursor_resource_id } else { 0 };
        let cmd = UpdateCursor {
            hdr: GpuCtrlHdr::new(VIRTIO_GPU_CMD_UPDATE_CURSOR),
            pos: CursorPos {
                scanout_id: 0,
                x: 0,
                y: 0,
                padding: 0,
            },
            resource_id: res_id,
            hot_x: self.cursor_hot_x,
            hot_y: self.cursor_hot_y,
            padding: 0,
        };
        let bytes = unsafe {
            core::slice::from_raw_parts(
                &cmd as *const _ as *const u8,
                core::mem::size_of::<UpdateCursor>(),
            )
        };
        self.send_cursor_cmd(bytes);
    }

    fn has_double_buffer(&self) -> bool {
        false
    }

    // ── Per-output cursor (multi-monitor) ──

    fn move_cursor_for_output(&mut self, output_id: u32, x: u32, y: u32) {
        if output_id >= self.num_scanouts_advertised {
            return;
        }
        self.cursor_x = x;
        self.cursor_y = y;
        let cmd = UpdateCursor {
            hdr: GpuCtrlHdr::new(VIRTIO_GPU_CMD_MOVE_CURSOR),
            pos: CursorPos {
                scanout_id: output_id,
                x,
                y,
                padding: 0,
            },
            resource_id: self.cursor_resource_id,
            hot_x: self.cursor_hot_x,
            hot_y: self.cursor_hot_y,
            padding: 0,
        };
        let bytes = unsafe {
            core::slice::from_raw_parts(
                &cmd as *const _ as *const u8,
                core::mem::size_of::<UpdateCursor>(),
            )
        };
        self.send_cursor_cmd(bytes);
    }

    fn show_cursor_for_output(&mut self, output_id: u32, visible: bool) {
        if output_id >= self.num_scanouts_advertised {
            return;
        }
        // resource_id == 0 hides the cursor on the targeted scanout
        // per virtio-gpu spec; we keep cursor_resource_id intact so
        // the next show call finds the same image.
        let res_id = if visible { self.cursor_resource_id } else { 0 };
        let cmd = UpdateCursor {
            hdr: GpuCtrlHdr::new(VIRTIO_GPU_CMD_UPDATE_CURSOR),
            pos: CursorPos {
                scanout_id: output_id,
                x: self.cursor_x,
                y: self.cursor_y,
                padding: 0,
            },
            resource_id: res_id,
            hot_x: self.cursor_hot_x,
            hot_y: self.cursor_hot_y,
            padding: 0,
        };
        let bytes = unsafe {
            core::slice::from_raw_parts(
                &cmd as *const _ as *const u8,
                core::mem::size_of::<UpdateCursor>(),
            )
        };
        self.send_cursor_cmd(bytes);
    }

    // ── Monitor / EDID ──

    fn display_count(&self) -> u32 {
        // Total scanouts the device advertises, regardless of how many
        // currently report a connected monitor. Multi-monitor user-space
        // (displayd, display-settings) iterates all advertised outputs to
        // distinguish "physically possible but disconnected" from "doesn't
        // exist at all".
        self.num_scanouts_advertised.max(1)
    }

    fn monitor_edid(&mut self, output: u32) -> Option<super::displayport::Edid> {
        self.get_monitor_edid(output)
    }

    fn read_edid(&mut self, output: u32) -> Option<[u8; 128]> {
        self.cmd_get_edid(output)
    }

    fn display_info(&self, output: u32) -> Option<(u32, u32, bool)> {
        self.display_infos.get(output as usize).copied()
    }

    fn refresh_display_info(&mut self) {
        self.query_all_display_infos();
    }

    // ── Multi-monitor (per-output) implementations ────────────────────

    fn set_mode_for_output(
        &mut self,
        output_id: u32,
        width: u32,
        height: u32,
        bpp: u32,
    ) -> Option<(u32, u32, u32, u32)> {
        if output_id >= self.num_scanouts_advertised {
            return None;
        }
        if output_id == 0 {
            return self.set_mode(width, height, bpp);
        }

        // width == 0 || height == 0 → disable scanout.
        if width == 0 || height == 0 {
            self.disable_extra_scanout(output_id);
            return Some((0, 0, 0, 0));
        }

        // Idempotent re-apply: when displayd pushes the same mode that
        // is already active (cold-boot layout matches the persisted
        // setup), reuse the existing scanout state instead of tearing
        // it down and re-allocating. The boot-time fb sits in the lower
        // 64 MiB identity-map region; freeing it and re-allocating now
        // (under user CR3 with the persisted layout call) can hand back
        // pages above that boundary, after which cmd_set_scanout fails
        // and mode_for_output returns None for the rest of the session.
        let idx = (output_id - 1) as usize;
        if let Some(s) = self.extra_scanouts.get(idx) {
            if s.resource_id != 0 && s.width == width && s.height == height && s.mirror_of.is_none()
            {
                return Some((s.width, s.height, s.pitch, s.fb_phys as u32));
            }
        }

        // Tear down whatever was on this scanout previously (mirror or own).
        self.disable_extra_scanout(output_id);

        // Take the image memory this output already owns, or a larger one.
        let pitch = width * 4;
        let fb_size = (width as usize) * (height as usize) * 4;
        let num_pages = (fb_size + 4095) / 4096;
        let Some(fb_phys) = self.own_image(idx, num_pages) else {
            crate::serial_verbose_println!(
                "  VirtIO GPU: scanout {} fb alloc failed ({} pages)",
                output_id,
                num_pages
            );
            return None;
        };
        unsafe {
            core::ptr::write_bytes(Self::dma_ptr(fb_phys), 0, num_pages * 4096);
        }
        // The memory stays with the output when one of these steps fails.
        let res_id = self.next_resource_id;
        self.next_resource_id += 1;
        if !self.cmd_resource_create_2d(res_id, VIRTIO_GPU_FORMAT_B8G8R8X8_UNORM, width, height) {
            return None;
        }
        if !self.cmd_attach_backing(res_id, fb_phys, num_pages) {
            self.cmd_resource_unref(res_id);
            return None;
        }
        if !self.cmd_set_scanout(output_id, res_id, width, height) {
            self.cmd_detach_backing(res_id);
            self.cmd_resource_unref(res_id);
            return None;
        }
        self.extra_scanouts[idx] = ScanoutState {
            width,
            height,
            pitch,
            fb_phys,
            resource_id: res_id,
            mirror_of: None,
            ..self.extra_scanouts[idx]
        };
        crate::serial_verbose_println!(
            "  VirtIO GPU: scanout {} active {}x{} resource={} fb={:#x}",
            output_id,
            width,
            height,
            res_id,
            fb_phys
        );
        // Initial transfer + flush so the host shows zeros instead of garbage.
        self.cmd_transfer_to_host_2d(res_id, 0, 0, width, height);
        self.cmd_resource_flush(res_id, 0, 0, width, height);
        Some((width, height, pitch, fb_phys as u32))
    }

    fn mode_for_output(&self, output_id: u32) -> Option<(u32, u32, u32, u32)> {
        if output_id == 0 {
            if self.width > 0 && self.height > 0 {
                Some((self.width, self.height, self.pitch, self.fb_phys as u32))
            } else {
                None
            }
        } else {
            let idx = (output_id - 1) as usize;
            let s = self.extra_scanouts.get(idx)?;
            if s.width == 0 || s.height == 0 {
                return None;
            }
            // Mirror entries report the source's fb_phys so callers can map it.
            let (fb_phys, pitch) = if let Some(src) = s.mirror_of {
                if src == 0 {
                    (self.fb_phys, self.pitch)
                } else {
                    let si = (src - 1) as usize;
                    let ss = &self.extra_scanouts[si];
                    (ss.fb_phys, ss.pitch)
                }
            } else {
                (s.fb_phys, s.pitch)
            };
            Some((s.width, s.height, pitch, fb_phys as u32))
        }
    }

    fn transfer_rect_for_output(&mut self, output_id: u32, x: u32, y: u32, w: u32, h: u32) {
        if output_id == 0 {
            self.transfer_rect(x, y, w, h);
            return;
        }
        let idx = (output_id - 1) as usize;
        let s = match self.extra_scanouts.get(idx) {
            Some(s) if s.resource_id != 0 && w > 0 && h > 0 => *s,
            _ => return,
        };
        // Mirror outputs share the source resource_id, so transfers were
        // already done when the source did its transfer. Only flush below.
        if s.mirror_of.is_some() {
            return;
        }
        let x = x.min(s.width);
        let y = y.min(s.height);
        let w = w.min(s.width - x);
        let h = h.min(s.height - y);
        if w == 0 || h == 0 {
            return;
        }
        let offset = super::damage::scanout_offset(s.pitch, x, y);
        let cmd = TransferToHost2d {
            hdr: GpuCtrlHdr::new(VIRTIO_GPU_CMD_TRANSFER_TO_HOST_2D),
            r_x: x,
            r_y: y,
            r_width: w,
            r_height: h,
            offset,
            resource_id: s.resource_id,
            padding: 0,
        };
        let bytes = unsafe {
            core::slice::from_raw_parts(
                &cmd as *const _ as *const u8,
                core::mem::size_of::<TransferToHost2d>(),
            )
        };
        let _ = self.send_ctrl_cmd(bytes);
    }

    fn flush_for_output(&mut self, output_id: u32, x: u32, y: u32, w: u32, h: u32) {
        if output_id == 0 {
            self.flush_display(x, y, w, h);
            return;
        }
        let idx = (output_id - 1) as usize;
        let s = match self.extra_scanouts.get(idx) {
            Some(s) if s.resource_id != 0 && w > 0 && h > 0 => *s,
            _ => return,
        };
        let x = x.min(s.width);
        let y = y.min(s.height);
        let w = w.min(s.width - x);
        let h = h.min(s.height - y);
        if w == 0 || h == 0 {
            return;
        }
        // For mirror entries, the resource_id belongs to the source —
        // RESOURCE_FLUSH against it shows the same pixels on this scanout
        // because SET_SCANOUT linked the resource to both outputs.
        let _ = self.cmd_resource_flush(s.resource_id, x, y, w, h);
    }

    fn update_rect_for_output(&mut self, output_id: u32, x: u32, y: u32, w: u32, h: u32) {
        // Combined transfer + flush. Mirror outputs skip the transfer
        // (already done by the source) but still need a per-scanout flush.
        self.transfer_rect_for_output(output_id, x, y, w, h);
        self.flush_for_output(output_id, x, y, w, h);
    }

    fn set_output_mirror(&mut self, output_id: u32, source_output_id: u32) -> bool {
        if output_id == 0 || output_id >= self.num_scanouts_advertised {
            // Output 0 is always own-framebuffer in this driver layout —
            // applying a mirror to it would invalidate the inline scanout
            // fields that the legacy single-output paths still rely on.
            return false;
        }
        if source_output_id == output_id {
            return false;
        }
        // Resolve source (resource_id, width, height).
        let (src_res, src_w, src_h, src_pitch, src_fb) = if source_output_id == 0 {
            if self.scanout_resource_id == 0 {
                return false;
            }
            (
                self.scanout_resource_id,
                self.width,
                self.height,
                self.pitch,
                self.fb_phys,
            )
        } else {
            let si = (source_output_id - 1) as usize;
            let ss = match self.extra_scanouts.get(si) {
                Some(s) if s.resource_id != 0 && s.mirror_of.is_none() => *s,
                _ => return false,
            };
            (ss.resource_id, ss.width, ss.height, ss.pitch, ss.fb_phys)
        };
        // Tear down whatever this scanout had so we don't leak frames.
        self.disable_extra_scanout(output_id);

        if !self.cmd_set_scanout(output_id, src_res, src_w, src_h) {
            return false;
        }
        let idx = (output_id - 1) as usize;
        self.extra_scanouts[idx] = ScanoutState {
            width: src_w,
            height: src_h,
            pitch: src_pitch,
            fb_phys: src_fb,
            resource_id: src_res,
            mirror_of: Some(source_output_id),
            ..self.extra_scanouts[idx]
        };
        true
    }

    fn output_info(&mut self, output_id: u32) -> Option<crate::drivers::gpu::output::OutputInfo> {
        use crate::drivers::gpu::output::{OutputInfo, OutputMode};
        if output_id >= self.num_scanouts_advertised {
            return None;
        }
        let mut info = OutputInfo::placeholder(output_id);
        // From cached GET_DISPLAY_INFO. Note: virtio-gpu reports `enabled=0`
        // for scanouts that have no resource attached yet, even when EDID
        // is valid and a host monitor is logically attached. Treat "has a
        // non-zero preferred mode" as the canonical "connected" signal so
        // user-space layout code (init_secondary_outputs, displayd) sees
        // the output before it has been activated for the first time.
        if let Some((w, h, _enabled)) = self.display_infos.get(output_id as usize).copied() {
            if w > 0 && h > 0 {
                info.preferred_mode = Some(OutputMode::new(w, h));
                info.connected = true;
            }
        }
        // Current mode (own state, more authoritative than the cached
        // GET_DISPLAY_INFO which may be stale after a mode change).
        if let Some((w, h, p, fb)) = self.mode_for_output(output_id) {
            let _ = (p, fb);
            if w > 0 && h > 0 {
                info.current_mode = Some(OutputMode::new(w, h));
            }
        }
        // Primary output (id 0) has no entry in `extra_scanouts` — it
        // never mirrors anything. Secondary outputs (id ≥ 1) live at
        // `extra_scanouts[id - 1]` per the convention used everywhere
        // else in this driver.
        if output_id >= 1 {
            if let Some(scanout) = self.extra_scanouts.get((output_id - 1) as usize) {
                info.mirror_of = scanout.mirror_of;
            }
        }
        // GET_DISPLAY_INFO gives the host's preferred window size, not
        // a scanout limit. The primary framebuffer can span 64 MiB.
        info.modes.extend(super::virtual_modes().map(|(w, h)| OutputMode::new(w, h)));
        // Preferred mode may not be in COMMON_MODES (e.g. 1280×800 laptop
        // panels, ultrawide 3440×1440). Layout validation requires an exact
        // match against `modes`, so make sure the preferred entry is always
        // present — otherwise displayd's first apply gets rejected with
        // ModeUnsupported on cold boot.
        if let Some(pref) = info.preferred_mode {
            if !info
                .modes
                .iter()
                .any(|m| m.width == pref.width && m.height == pref.height)
            {
                info.modes.push(pref);
            }
        }
        if let Some(cur) = info.current_mode {
            if !info
                .modes
                .iter()
                .any(|m| m.width == cur.width && m.height == cur.height)
            {
                info.modes.push(cur);
            }
        }
        // EDID-derived metadata (manufacturer, physical size, hash).
        if let Some(edid) = self.cmd_get_edid(output_id) {
            info.edid_hash = crate::drivers::gpu::output::edid_hash(&edid);
            let raw = ((edid[8] as u16) << 8) | (edid[9] as u16);
            info.manufacturer[0] = b'A' + (((raw >> 10) & 0x1F) as u8).saturating_sub(1);
            info.manufacturer[1] = b'A' + (((raw >> 5) & 0x1F) as u8).saturating_sub(1);
            info.manufacturer[2] = b'A' + ((raw & 0x1F) as u8).saturating_sub(1);
            info.manufacturer[3] = 0;
            info.physical_mm = ((edid[21] as u16) * 10, (edid[22] as u16) * 10);

            // Parse EDID detailed timing #1 (bytes 54..71) as a fallback
            // preferred_mode source. virtio-gpu reports r_width = 0 for
            // scanouts that have no host-side resource attached yet, even
            // when EDID is fully populated and the host monitor would
            // happily run the timing — without this fallback secondary
            // outputs look "disconnected" to user-space layout code on
            // the very first cold boot.
            if info.preferred_mode.is_none() {
                let h_active = (edid[56] as u32) | (((edid[58] as u32) >> 4) << 8);
                let v_active = (edid[59] as u32) | (((edid[61] as u32) >> 4) << 8);
                if h_active >= 640 && v_active >= 480 {
                    info.preferred_mode = Some(OutputMode::new(h_active, v_active));
                    info.connected = true;
                }
            }
        }
        Some(info)
    }

    fn poll_display_event(&mut self) -> Option<crate::drivers::gpu::output::DisplayEvent> {
        // Lazy hotplug check: read events_read from device config every
        // poll. A future revision can wire this to the virtio config-change
        // ISR instead, but polling is correct (the spec only requires
        // events_read to be sticky until events_clear is written).
        if self.device.device_cfg != 0 {
            let events = unsafe { core::ptr::read_volatile(self.device.device_cfg as *const u32) };
            const VIRTIO_GPU_EVENT_DISPLAY: u32 = 1 << 0;
            if events & VIRTIO_GPU_EVENT_DISPLAY != 0 {
                // Ack the bit (write same value to events_clear at +4).
                unsafe {
                    core::ptr::write_volatile(
                        (self.device.device_cfg + 4) as *mut u32,
                        VIRTIO_GPU_EVENT_DISPLAY,
                    );
                }
                self.query_all_display_infos();
                self.pending_events
                    .push_back(crate::drivers::gpu::output::DisplayEvent::HotplugChanged);
            }
        }
        // Drain hotplug events first, then fall back to the kernel-global
        // queue so layout-level events (LayoutApplied from apply_layout)
        // also reach user-space when this override is active.
        if let Some(ev) = self.pending_events.pop_front() {
            return Some(ev);
        }
        crate::drivers::gpu::pop_display_event()
    }
}

impl VirtioGpu {
    /// Tear down a non-primary scanout: disable the SET_SCANOUT, drop
    /// resource + backing if the scanout owned its framebuffer (mirror
    /// entries don't), free pages.
    fn disable_extra_scanout(&mut self, output_id: u32) {
        if output_id == 0 {
            return;
        }
        let idx = (output_id - 1) as usize;
        let prev = match self.extra_scanouts.get(idx) {
            Some(s) if s.resource_id != 0 => *s,
            _ => return,
        };
        // SET_SCANOUT(id, 0, 0,0) disables the scanout per spec.
        let _ = self.cmd_set_scanout(output_id, 0, 0, 0);
        if prev.mirror_of.is_none() {
            self.cmd_detach_backing(prev.resource_id);
            self.cmd_resource_unref(prev.resource_id);
        }
        self.extra_scanouts[idx] = ScanoutState {
            own_phys: prev.own_phys,
            own_pages: prev.own_pages,
            outgrown_pages: prev.outgrown_pages,
            ..ScanoutState::empty()
        };
    }

    /// Image memory of an extra scanout with room for `pages`.
    ///
    /// The compositor keeps its mapping while the output is a mirror, is off
    /// or changes its mode, so these pages are never given back. A larger
    /// mode gets new memory. Each one is larger than all before it, so only
    /// a few can come together.
    fn own_image(&mut self, idx: usize, pages: usize) -> Option<u64> {
        let state = self.extra_scanouts.get_mut(idx)?;
        if pages > state.own_pages {
            let phys = physical::alloc_contiguous(pages)?.as_u64();
            state.outgrown_pages += state.own_pages;
            state.own_phys = phys;
            state.own_pages = pages;
        }
        Some(state.own_phys)
    }
}

// ──────────────────────────────────────────────
// Initialization
// ──────────────────────────────────────────────

/// Initialize and register the VirtIO GPU driver.
/// Called from HAL factory during PCI probe.
pub fn init_and_register(pci_dev: &PciDevice) -> bool {
    crate::serial_verbose_println!(
        "  VirtIO GPU: initializing (PCI {:02x}:{:02x}.{})",
        pci_dev.bus,
        pci_dev.device,
        pci_dev.function
    );

    let render_only = super::adapters::render_only(pci_dev);
    if render_only && super::GPU.lock().offload.is_some() {
        return false;
    }

    // 1. Find PCI capabilities
    let caps = match virtio::find_capabilities(pci_dev) {
        Some(c) => c,
        None => return false,
    };

    // 2. Create device handle (maps BARs)
    let device = VirtioDevice::new(pci_dev, &caps);

    // 3-6. Initialize device (reset, negotiate features)
    let desired = VIRTIO_F_VERSION_1 | VIRTIO_GPU_F_VIRGL | VIRTIO_GPU_F_EDID | VENUS_FEATURES;
    let negotiated = match device.init_device(desired) {
        Ok(n) => {
            crate::serial_verbose_println!("  VirtIO GPU: features negotiated OK");
            n
        }
        Err(e) => {
            crate::serial_verbose_println!("  VirtIO GPU: init failed: {}", e);
            return false;
        }
    };
    let virgl_capable = (negotiated & VIRTIO_GPU_F_VIRGL) != 0;
    if render_only && !virgl_capable {
        device.write_device_status(0);
        return false;
    }
    let edid_capable = (negotiated & VIRTIO_GPU_F_EDID) != 0;
    if virgl_capable {
        crate::serial_verbose_println!("  VirtIO GPU: VIRGL 3D acceleration available");
    }
    if edid_capable {
        crate::serial_verbose_println!("  VirtIO GPU: EDID support available");
    }

    // 7. Set up virtqueues
    let controlq = match device.setup_queue(0) {
        Some(q) => q,
        None => {
            crate::serial_verbose_println!("  VirtIO GPU: failed to set up controlq");
            return false;
        }
    };

    let cursorq = match device.setup_queue(1) {
        Some(q) => q,
        None => {
            crate::serial_verbose_println!("  VirtIO GPU: failed to set up cursorq");
            return false;
        }
    };

    // Queue addresses stay valid until device reset. Cache them for
    // both 2D and 3D commands, avoiding a queue selector MMIO write and
    // a notification-offset MMIO read for every rectangle and draw.
    let notify_address = |queue| {
        device.select_queue(queue);
        device.notify_base + u64::from(device.read_queue_notify_off()) * u64::from(device.notify_off_mul)
    };
    let control_notify = notify_address(0);
    let cursor_notify = notify_address(1);

    // Allocate DMA buffers for commands and responses
    let cmd_buf = match physical::alloc_frame() {
        Some(p) => {
            unsafe {
                let ptr = physmap::phys_to_virt_or_identity(p);
                core::ptr::write_bytes(ptr, 0, 4096);
            }
            p.as_u64()
        }
        None => {
            crate::serial_verbose_println!("  VirtIO GPU: failed to allocate cmd buffer");
            return false;
        }
    };

    let resp_buf = match physical::alloc_frame() {
        Some(p) => {
            unsafe {
                let ptr = physmap::phys_to_virt_or_identity(p);
                core::ptr::write_bytes(ptr, 0, 4096);
            }
            p.as_u64()
        }
        None => {
            crate::serial_verbose_println!("  VirtIO GPU: failed to allocate resp buffer");
            return false;
        }
    };

    // 8. Set DRIVER_OK
    device.set_driver_ok();

    // Clear any pending interrupt from device initialization
    let _ = virtio::mmio_read8(device.isr_addr);

    crate::serial_verbose_println!("  VirtIO GPU: device ready (DRIVER_OK)");

    // Pre-allocate cursor backing store (64x64x4 = 16 KiB = 4 pages).
    // MUST be allocated here during boot. Runtime low-memory allocation can
    // fail after the identity window has been consumed by DMA/permanent buffers.
    let cursor_buf_phys = match physical::alloc_contiguous(4) {
        Some(p) => {
            unsafe {
                let ptr = physmap::phys_to_virt_or_identity(p);
                core::ptr::write_bytes(ptr, 0, 4 * 4096);
            }
            p.as_u64()
        }
        None => {
            crate::serial_verbose_println!("  VirtIO GPU: failed to allocate cursor buffer");
            0
        }
    };

    // Prefer a whole 1080p BGRA frame on machines with at least 1 GiB
    // free. Keep striped transfers for fragmented and low-memory guests.
    let (cmd_3d_buf, staging_pages) = if virgl_capable {
        let pages = super::surface::staging_candidates(physical::free_frame_count());
        pages.iter().copied().find_map(|pages| {
            let p = physical::alloc_contiguous_with(pages, physical::FrameAllocPolicy::Any)?;
            unsafe {
                core::ptr::write_bytes(physmap::phys_to_virt_or_identity(p), 0, pages * 4096);
            }
            Some((p.as_u64(), pages))
        }).unwrap_or((0, 0))
    } else {
        (0, 0)
    };
    let virgl_capable = virgl_capable && staging_pages != 0;

    // Read num_scanouts from device-specific config (virtio_gpu_config
    // layout: events_read u32 @ 0, events_clear u32 @ 4, num_scanouts u32 @ 8,
    // num_capsets u32 @ 12). Clamp to MAX_OUTPUTS — the spec already caps
    // it at 16 but defending against a misbehaving host is cheap.
    let num_scanouts_advertised = if device.device_cfg != 0 {
        let n = unsafe { core::ptr::read_volatile((device.device_cfg + 8) as *const u32) };
        n.clamp(1, super::output::MAX_OUTPUTS as u32)
    } else {
        1
    };
    crate::serial_verbose_println!(
        "  VirtIO GPU: device advertises {} scanout(s)",
        num_scanouts_advertised
    );

    let extra_count = num_scanouts_advertised.saturating_sub(1) as usize;
    let mut extra_scanouts = alloc::vec::Vec::with_capacity(extra_count);
    for _ in 0..extra_count {
        extra_scanouts.push(ScanoutState::empty());
    }

    let mut gpu = VirtioGpu {
        accepted_batches: 0,
        transferred: 0,
        device,
        pci_id: pci_dev.vendor_id as u32 | ((pci_dev.device_id as u32) << 16),
        pci_location: u32::from_le_bytes([
            pci_dev.bus, pci_dev.device, pci_dev.function, pci_dev.revision_id,
        ]),
        controlq,
        cursorq,
        control_notify,
        cursor_notify,
        width: 0,
        height: 0,
        pitch: 0,
        fb_phys: 0,
        fb_pages: 0,
        fb_page_list: alloc::vec::Vec::new(),
        fb_kernel_virt: 0,
        mapped_resource_id: 0,
        retired_frames: Vec::new(),
        extra_scanouts,
        num_scanouts_advertised,
        pending_events: alloc::collections::VecDeque::new(),
        scanout_resource_id: 0,
        cursor_resource_id: 0,
        next_resource_id: 1,
        cursor_hot_x: 0,
        cursor_hot_y: 0,
        cursor_x: 0,
        cursor_y: 0,
        cmd_buf,
        attach_pages: Vec::new(),
        resp_buf,
        cursor_buf_phys,
        supported: Vec::new(),
        edid_capable,
        virgl_capable,
        venus_caps: Vec::new(),
        venus_version: 0,
        venus_aperture: 0,
        venus_transport: venus::Transport::default(),
        venus_tested: 0,
        venus_passed: 0,
        venus_device_data: Vec::new(),
        venus_negotiated: negotiated & VENUS_FEATURES == VENUS_FEATURES,
        venus_contexts: super::contexts::Contexts::default(),
        grid_capable: false,
        grid_cache: None,
        contexts: super::contexts::Contexts::default(),
        cmd_3d_buf,
        staging_pages,
        display_infos: Vec::new(),
        enabled_scanout_count: 0,
    };

    if virgl_capable {
        gpu.venus_caps = gpu.read_venus_caps().unwrap_or_default();
        crate::serial_verbose_println!("  VirtIO GPU: Venus protocol capset bytes={}", gpu.venus_caps.len());
        if let Some(bar) = caps.shared_bar_1 {
            if gpu.venus_negotiated && gpu.venus_caps.get(16..20) == Some(&1u32.to_le_bytes()) {
                let base = virtio::map_bar(pci_dev, bar);
                if base != 0 {
                    if let Some((version, devices)) = gpu.probe_venus(base, None) {
                        gpu.venus_aperture = base;
                        gpu.venus_transport.bytes = caps.shared_bytes_1;
                        gpu.venus_version = version;
                        gpu.venus_device_data = devices;
                    }
                }
            }
        }
        crate::serial_verbose_println!("  VirtIO GPU: Venus instance version {:#x}", gpu.venus_version);
        gpu.grid_capable = gpu.probe_grid();
        crate::serial_println!("  VirtIO GPU: compute grid verified={}", gpu.grid_capable);
    }

    // A render-only adapter may serve guest-backed surfaces, but must never
    // change the active framebuffer, console, EDID, or scanout resources.
    if render_only {
        let mut caps = [0; 308];
        if !gpu.virgl_caps_v1(&mut caps) || caps.iter().all(|&b| b == 0) {
            crate::serial_println!("GPU: secondary GPU has no usable VirGL capset");
            gpu.device.write_device_status(0);
            return false;
        }
        return super::adapters::attach(pci_dev, Box::new(gpu));
    }

    // 9. Query native display resolution and build supported modes list.
    //
    // With hardware acceleration (KVM/HVF/WHPX), the guest boots so fast that
    // the EDID data from `edid=on,xres=...,yres=...` may not be ready when
    // GET_DISPLAY_INFO fires for the first time. The device then reports the
    // VGA-default 640x480 instead of the requested resolution.
    //
    // Retry up to 5 times with 50ms delays to give the host time to populate EDID.
    let mut native = gpu.cmd_get_display_info().unwrap_or((1024, 768));
    if native == (640, 480) {
        crate::serial_verbose_println!(
            "  VirtIO GPU: got 640x480 (VGA default), retrying for EDID..."
        );
        for attempt in 1..=5 {
            crate::arch::x86::pit::delay_ms(50);
            if let Some(res) = gpu.cmd_get_display_info() {
                if res != (640, 480) {
                    native = res;
                    crate::serial_verbose_println!(
                        "  VirtIO GPU: EDID ready after {}ms: {}x{}",
                        attempt * 50,
                        res.0,
                        res.1
                    );
                    break;
                }
            }
        }
    }
    // Enforce minimum 1024x768 — never start with a smaller resolution.
    if native.0 < 1024 || native.1 < 768 {
        crate::serial_verbose_println!(
            "  VirtIO GPU: {}x{} below minimum, forcing 1024x768",
            native.0,
            native.1
        );
        native = (1024, 768);
    }
    crate::serial_verbose_println!("  VirtIO GPU: native display {}x{}", native.0, native.1);

    // Cache all display/scanout info for monitor detection.
    gpu.query_all_display_infos();

    // Build supported modes: start with virtual modes, add native if not already present
    let mut modes: Vec<(u32, u32)> = super::virtual_modes().collect();
    if !modes.contains(&native) && native.0 > 0 && native.1 > 0 {
        modes.insert(0, native);
    }
    gpu.supported = modes;

    // Use VirtIO GPU's native display resolution (reported by host).
    // Unlike Bochs VGA / SVGA which inherit VBE boot resolution, VirtIO GPU
    // manages its own display pipeline and should use the native size.
    let (width, height) = native;

    // 10-13. Set up display pipeline
    if gpu.set_mode(width, height, 32).is_none() {
        crate::serial_verbose_println!("  VirtIO GPU: failed to set up display");
        return false;
    }

    // Update canonical framebuffer info to point at VirtIO's guest RAM buffer.
    // This triggers the boot_console change hook which re-renders the splash
    // logo centered for the new resolution — no manual copy needed.
    crate::drivers::framebuffer::update(gpu.fb_kernel_virt, gpu.pitch, width, height, 32);

    // Initial transfer + flush
    gpu.cmd_transfer_to_host_2d(gpu.scanout_resource_id, 0, 0, width, height);
    gpu.cmd_resource_flush(gpu.scanout_resource_id, 0, 0, width, height);

    crate::serial_verbose_println!(
        "[OK] VirtIO GPU: {}x{} (fb={:#x})",
        width,
        height,
        gpu.fb_phys
    );

    // Activate any additional advertised scanouts at their EDID-preferred
    // mode while low identity memory is still plentiful. Doing this lazily
    // later from SYS_DISPLAY_MAP_FB can fail once permanent DMA buffers have
    // consumed the low window. Same constraint as cursor_buf_phys above.
    if gpu.num_scanouts_advertised > 1 {
        for output_id in 1..gpu.num_scanouts_advertised {
            // Pick preferred mode: from cached GET_DISPLAY_INFO if set,
            // otherwise EDID detailed timing #1, otherwise skip.
            let (pw, ph) = match gpu.display_infos.get(output_id as usize).copied() {
                Some((w, h, _)) if w >= 640 && h >= 480 => (w, h),
                _ => match gpu.cmd_get_edid(output_id) {
                    Some(edid) => {
                        let h_active = (edid[56] as u32) | (((edid[58] as u32) >> 4) << 8);
                        let v_active = (edid[59] as u32) | (((edid[61] as u32) >> 4) << 8);
                        if h_active >= 640 && v_active >= 480 {
                            (h_active, v_active)
                        } else {
                            (0, 0)
                        }
                    }
                    None => (0, 0),
                },
            };
            if pw == 0 {
                crate::serial_verbose_println!(
                    "  VirtIO GPU: scanout {} has no usable mode at boot, skipping",
                    output_id
                );
                continue;
            }
            match gpu.set_mode_for_output(output_id, pw, ph, 32) {
                Some((aw, ah, _, fb)) => {
                    crate::serial_println!(
                        "[OK] VirtIO GPU: scanout {} active {}x{} fb={:#x}",
                        output_id,
                        aw,
                        ah,
                        fb
                    );
                }
                None => {
                    crate::serial_println!("[!] VirtIO GPU: scanout {} setup failed", output_id);
                }
            }
        }
    }

    // Register as the active GPU driver
    super::register(Box::new(gpu), Some(super::adapters::id(pci_dev)));
    true
}

/// Probe: initialize VirtIO GPU and return a HAL driver.
pub fn probe(pci: &PciDevice) -> Option<Box<dyn crate::drivers::hal::Driver>> {
    if !init_and_register(pci) { return None; }
    let render_only = super::GPU.lock().offload_id == Some(super::adapters::id(pci));
    Some(Box::new(super::GpuHalDriver { name: "VirtIO GPU", render_only }))
}
