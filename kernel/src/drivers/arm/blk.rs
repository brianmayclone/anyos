//! VirtIO Block Device driver (DeviceID = 2) over MMIO transport.
//!
//! Implements sector-level read/write using a single requestq (VirtQueue 0).
//! Each I/O operation uses one descriptor chain: header → data → status. The
//! data has a descriptor for each page, as its frames can lie anywhere.

use crate::arch::hal::device::write_register;
use core::ptr;

use crate::memory::address::VirtAddr;
use crate::memory::{physical, FRAME_SIZE};
use crate::sync::spinlock::Spinlock;

use super::virtqueue::{VirtQueue, DEFAULT_QUEUE_SIZE, VRING_DESC_F_WRITE};
use super::VirtioMmioDevice;

// ---------------------------------------------------------------------------
// VirtIO Block request types
// ---------------------------------------------------------------------------

const VIRTIO_BLK_T_IN: u32 = 0; // Read
const VIRTIO_BLK_T_OUT: u32 = 1; // Write
const VIRTIO_BLK_T_FLUSH: u32 = 4; // Everything written goes to the medium

/// The device may hold writes back and knows the flush request. Without this
/// bit it must not hold back what it reports as written.
const VIRTIO_BLK_F_FLUSH: u32 = 1 << 9;

/// A flush can take seconds if the host has much to write.
const TIMEOUT_SECONDS: u64 = 30;

/// Status byte values returned by the device.
const VIRTIO_BLK_S_OK: u8 = 0;

// ---------------------------------------------------------------------------
// Request header (16 bytes, matches VirtIO spec 5.2.6)
// ---------------------------------------------------------------------------

#[repr(C)]
struct VirtioBlkReqHeader {
    type_: u32,
    reserved: u32,
    sector: u64,
}

// ---------------------------------------------------------------------------
// VirtIO Block Device state
// ---------------------------------------------------------------------------

struct VirtioBlk {
    /// MMIO device base address (for notify + interrupt ack).
    base: usize,
    /// The request virtqueue.
    queue: VirtQueue,
    /// Disk capacity in 512-byte sectors.
    capacity: u64,
    /// Block size (typically 512).
    blk_size: u32,
    /// The device can hold writes back, and has some since the last flush.
    can_flush: bool,
    unflushed: bool,
}

static BLK_DEVICE: Spinlock<Option<VirtioBlk>> = Spinlock::new(None);

// ---------------------------------------------------------------------------
// Initialization
// ---------------------------------------------------------------------------

/// Initialize the VirtIO block device.
pub fn init(dev: &VirtioMmioDevice) {
    let Some(features) = dev.init_device(VIRTIO_BLK_F_FLUSH) else {
        crate::serial_verbose_println!("  virtio-blk: feature negotiation failed");
        return;
    };

    // Read device config
    let capacity = dev.read_config_u64(0); // offset 0: capacity (u64)
    let blk_size = if capacity > 0 {
        dev.read_config_u32(20)
    } else {
        512
    }; // offset 20: blk_size
    let blk_size = if blk_size == 0 { 512 } else { blk_size };

    crate::serial_verbose_println!(
        "  virtio-blk: capacity={} sectors, blk_size={}",
        capacity,
        blk_size
    );

    // Set up requestq (queue 0)
    let queue = match VirtQueue::new(0, DEFAULT_QUEUE_SIZE) {
        Some(q) => q,
        None => {
            crate::serial_verbose_println!("  virtio-blk: failed to allocate virtqueue");
            return;
        }
    };

    let (desc_phys, avail_phys, used_phys) = queue.phys_addrs();
    crate::serial_verbose_println!(
        "  virtio-blk: queue phys: desc={:#x} avail={:#x} used={:#x}",
        desc_phys,
        avail_phys,
        used_phys
    );
    if !dev.setup_queue_raw(0, DEFAULT_QUEUE_SIZE, desc_phys, avail_phys, used_phys) {
        crate::serial_verbose_println!("  virtio-blk: failed to setup queue");
        return;
    }

    crate::serial_verbose_println!("  virtio-blk: status after setup={:#x}", dev.get_status());

    // Mark device ready
    dev.driver_ok();
    crate::serial_verbose_println!(
        "  virtio-blk: status after driver_ok={:#x}",
        dev.get_status()
    );

    let blk = VirtioBlk {
        base: dev.base(),
        queue,
        capacity,
        blk_size,
        can_flush: features & VIRTIO_BLK_F_FLUSH != 0,
        unflushed: false,
    };

    *BLK_DEVICE.lock() = Some(blk);
}

// ---------------------------------------------------------------------------
// I/O operations
// ---------------------------------------------------------------------------

/// Read sectors from the VirtIO block device.
///
/// `sector`: starting sector (512-byte units).
/// `count`: number of sectors to read.
/// `buf`: output buffer, must be at least `count * 512` bytes.
pub fn read_sectors(sector: u64, count: u32, buf: &mut [u8]) -> bool {
    do_io(VIRTIO_BLK_T_IN, sector, count, buf)
}

/// Write sectors to the VirtIO block device.
pub fn write_sectors(sector: u64, count: u32, buf: &[u8]) -> bool {
    // Safe: write_sectors only reads from buf, the cast is for the shared do_io path
    let buf_mut = unsafe { core::slice::from_raw_parts_mut(buf.as_ptr() as *mut u8, buf.len()) };
    do_io(VIRTIO_BLK_T_OUT, sector, count, buf_mut)
}

/// Everything written so far is on the medium when this returns true. The
/// order in which the file system writes depends on it.
pub fn flush() -> bool {
    match BLK_DEVICE.lock().as_ref() {
        Some(blk) if !blk.can_flush || !blk.unflushed => return true,
        Some(_) => {}
        None => return false,
    }
    request(VIRTIO_BLK_T_FLUSH, 0, &mut [])
}

/// Pages in one request.
const MAX_PAGES: usize = 30;
/// A descriptor of the chain: physical address, length, flags.
type Segment = (u64, u32, u16);

/// Perform a block I/O (read or write) with as many requests as it needs.
fn do_io(req_type: u32, sector: u64, count: u32, buf: &mut [u8]) -> bool {
    let byte_len = count as usize * 512;
    if buf.len() < byte_len {
        return false;
    }
    buf[..byte_len].chunks_mut(MAX_PAGES * FRAME_SIZE).enumerate().all(|(i, part)| {
        request(req_type, sector + (i * MAX_PAGES * FRAME_SIZE / 512) as u64, part)
    })
}

/// Describe `buf` page by page. The addresses come from the active page tables,
/// so buffers of the kernel and of programs work. Returns the number of
/// segments, None if a page is missing.
fn describe(buf: &[u8], flags: u16, segments: &mut [Segment]) -> Option<usize> {
    let (mut at, end) = (buf.as_ptr() as usize, buf.as_ptr() as usize + buf.len());
    let mut used = 0;
    while at < end {
        let len = (FRAME_SIZE - at % FRAME_SIZE).min(end - at);
        let phys = crate::memory::virtual_mem::virt_to_phys(VirtAddr::new(at as u64))?;
        *segments.get_mut(used)? = (phys, len as u32, flags);
        used += 1;
        at += len;
    }
    Some(used)
}

/// One request of at most `MAX_PAGES` pages of data.
fn request(req_type: u32, sector: u64, buf: &mut [u8]) -> bool {
    let count = (buf.len() / 512) as u32;

    let mut guard = BLK_DEVICE.lock();
    let blk = match guard.as_mut() {
        Some(b) => b,
        None => return false,
    };

    if sector + count as u64 > blk.capacity {
        return false;
    }

    // Allocate a temporary physical page for the request header + status.
    // Layout: header (16 bytes) at offset 0, status byte (1 byte) at offset 16.
    let hdr_frame = match physical::alloc_frame() {
        Some(f) => f,
        None => return false,
    };
    let hdr_phys = hdr_frame.0;
    let hdr_virt = (hdr_phys + 0xFFFF_0000_4000_0000) as usize;

    // Write request header
    let header = VirtioBlkReqHeader {
        type_: req_type,
        reserved: 0,
        sector,
    };
    unsafe {
        ptr::write(hdr_virt as *mut VirtioBlkReqHeader, header);
        // Zero status byte
        ptr::write_bytes((hdr_virt + 16) as *mut u8, 0xFF, 1);
    }

    let status_phys = hdr_phys + 16;

    // Build the chain: header(R) → data(R or W) → status(W)
    let data_flags = if req_type == VIRTIO_BLK_T_IN {
        VRING_DESC_F_WRITE // Device writes to buffer (read op)
    } else {
        0 // Device reads from buffer (write op)
    };

    // A buffer that starts inside a page touches one page more.
    let mut chain: [Segment; MAX_PAGES + 3] = [(0, 0, 0); MAX_PAGES + 3];
    chain[0] = (hdr_phys, 16, 0); // header (device-readable)
    let Some(pages) = describe(buf, data_flags, &mut chain[1..MAX_PAGES + 2]) else {
        physical::free_frame(hdr_frame);
        return false;
    };
    chain[pages + 1] = (status_phys, 1, VRING_DESC_F_WRITE); // status (device-writable)

    let head = match blk.queue.push_chain(&chain[..pages + 2]) {
        Some(h) => h,
        None => {
            physical::free_frame(hdr_frame);
            return false;
        }
    };

    if req_type == VIRTIO_BLK_T_OUT {
        blk.unflushed = true;
    }

    // Notify device (DSB + MMIO write)
    let dev_base = blk.base;
    unsafe {
        core::arch::asm!("dsb sy", options(nostack, preserves_flags));
        write_register((dev_base + 0x050) as *mut u32, 0);
    }

    // Poll for completion using a tick-based timeout.
    // A fixed spin count is too sensitive to QEMU/host speed and ARM64 timer
    // preemption, which can make healthy I/O look like a timeout.
    let start_tick = crate::arch::hal::timer_current_ticks();
    let max_wait_ticks = (crate::arch::hal::timer_frequency_hz() as u64 * TIMEOUT_SECONDS) as u32;
    // An answer to a request that was given up before can come first.
    while !matches!(blk.queue.pop_used(), Some((id, _)) if id as usize == head as usize) {
        core::hint::spin_loop();
        let now = crate::arch::hal::timer_current_ticks();
        if now.wrapping_sub(start_tick) >= max_wait_ticks {
            crate::serial_println!("  virtio-blk: request {} timed out, sector={} count={}", req_type, sector, count);
            // The device can still write to the header page, so it stays used.
            return false;
        }
    }

    // Check status byte
    let status = unsafe { ptr::read_volatile((hdr_virt + 16) as *const u8) };

    // Free header page
    physical::free_frame(hdr_frame);

    if req_type == VIRTIO_BLK_T_FLUSH && status == VIRTIO_BLK_S_OK {
        blk.unflushed = false;
    }
    status == VIRTIO_BLK_S_OK
}

/// Get the disk capacity in sectors, or 0 if no device.
pub fn capacity() -> u64 {
    BLK_DEVICE.lock().as_ref().map_or(0, |b| b.capacity)
}

/// Check if a VirtIO block device is available.
pub fn is_available() -> bool {
    BLK_DEVICE.lock().is_some()
}
