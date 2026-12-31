// SPDX-License-Identifier: MIT
//! Address windows for driver images and contiguous memory for DMA.
use super::image::Image;
use crate::memory::{
    address::{PhysAddr, VirtAddr},
    physical, physmap, virtual_mem, FRAME_SIZE,
};
use crate::sync::spinlock::Spinlock;
use alloc::string::String;
use core::{
    alloc::Layout,
    sync::atomic::{AtomicPtr, AtomicU64, Ordering},
};

/// Kernel images of Windows live in this part of the address space too.
const BASE: u64 = 0xffff_f800_0000_0000;
const END: u64 = BASE + (1 << 30);
/// Read-only page with clocks and version numbers at a fixed address.
const SHARED: u64 = 0xffff_f780_0000_0000;
static NEXT: Spinlock<u64> = Spinlock::new(BASE + 0x1000);

/// Registers of a card, more than the window of the kernel for them holds.
/// In the same part of the top level as the images, so every address space
/// has it. Addresses are never handed out twice.
const REGISTERS: u64 = BASE + (64 << 30);
const REGISTERS_END: u64 = REGISTERS + (256 << 30);
/// Every page takes an entry, so a larger range would cost too much.
const REGISTERS_MOST: usize = 1 << 30;
static REGISTERS_NEXT: Spinlock<u64> = Spinlock::new(REGISTERS);

/// A large range of a device, not cached.
pub(super) struct Registers {
    pub(super) base: u64,
    bytes: usize,
}
impl Registers {
    /// Both values in whole pages
    pub(super) fn new(physical: u64, bytes: usize) -> Option<Self> {
        let end = physical.checked_add(bytes as u64)?;
        if bytes == 0 || bytes > REGISTERS_MOST || (physical | bytes as u64) & 4095 != 0 || end > 1 << 52 {
            return None;
        }
        // Never memory of the system
        if !crate::arch::x86::pad_host::device_range(physical, end) {
            return None;
        }
        let base = {
            let mut next = REGISTERS_NEXT.lock();
            let base = *next;
            // One page without memory follows.
            let end = base + bytes as u64 + FRAME_SIZE as u64;
            if end > REGISTERS_END {
                return None;
            }
            *next = end;
            base
        };
        let mut map = Self { base, bytes: 0 };
        // Present, writable, not cached
        let flags = 0x13 | virtual_mem::page_nx_flag();
        while map.bytes < bytes {
            let at = map.bytes as u64;
            if !virtual_mem::map_page(VirtAddr::new(base + at), PhysAddr::new(physical + at), flags) {
                return None;
            }
            map.bytes += FRAME_SIZE;
        }
        Some(map)
    }
}
impl Drop for Registers {
    fn drop(&mut self) {
        for at in (0..self.bytes).step_by(FRAME_SIZE) {
            virtual_mem::unmap_page(VirtAddr::new(self.base + at as u64));
        }
        if self.bytes != 0 {
            crate::arch::x86::smp::tlb_shootdown_full();
        }
    }
}

pub(super) fn in_image(address: u64) -> bool {
    (BASE..END).contains(&address)
}

fn map(at: u64, flags: u64) -> Option<*mut u8> {
    // Not from the small area for old devices: one image can take 100 MiB.
    let frame = physical::alloc_frame_with(physical::FrameAllocPolicy::Any)?;
    let Some(p) = physmap::phys_to_virt(frame) else {
        physical::free_frame(frame);
        return None;
    };
    unsafe { p.write_bytes(0, FRAME_SIZE) };
    if !virtual_mem::map_page(VirtAddr::new(at), frame, flags) {
        physical::free_frame(frame);
        return None;
    }
    Some(p)
}

/// Windows build that drivers see. WXE reports the same one to programs by
/// default (`child_nt_build` in the Windows syscalls); keep both equal.
pub(super) const BUILD: u32 = 19041;

/// Runs before the first process exists. Address spaces copy the top level
/// of the kernel half once, so both windows have to be present by then.
pub(super) fn prepare() -> bool {
    let nx = virtual_mem::page_nx_flag();
    let Some(shared) = map(SHARED, nx) else { return false };
    unsafe {
        shared.add(0x260).cast::<u32>().write(BUILD);
        shared.add(0x26c).cast::<u32>().write(10);
        shared.add(0x270).cast::<u32>().write(0);
    }
    // Seconds since 1601 in units of 100 ns
    let unix = crate::time::wall_clock_unix_ms() / 1000;
    let now = crate::arch::x86::pit::elapsed_100ns();
    EPOCH.store((unix + 11_644_473_600) * 10_000_000 - now, Ordering::Relaxed);
    unsafe { shared.add(0x04).cast::<u32>().write(0x0fa0_0000) };
    CLOCKS.store(shared, Ordering::Relaxed);
    // A readable page stands for the thread object.
    if map(BASE, nx).is_none() {
        return false;
    }
    crate::arch::x86::syscall_msr::set_nt_thread(BASE);
    true
}

/// Driver threads run without the low memory that the kernel sees one to
/// one. A null pointer in a driver then faults instead of changing it.
pub(super) fn leave_low_memory() -> bool {
    static VIEW: Spinlock<Option<PhysAddr>> = Spinlock::new(None);
    let view = {
        let mut view = VIEW.lock();
        if view.is_none() {
            *view = virtual_mem::create_user_page_directory_no_low_identity();
        }
        *view
    };
    view.map(crate::task::scheduler::set_kernel_thread_page_table).is_some()
}

pub(super) fn reserve(bytes: usize) -> Option<u64> {
    let mut next = NEXT.lock();
    let at = *next;
    // One unmapped page separates images.
    let end = at.checked_add(bytes as u64 + FRAME_SIZE as u64)?;
    if end > END {
        return None;
    }
    *next = end;
    Some(at)
}

/// Less than a quarter is left.
pub(super) fn scarce() -> bool {
    END - *NEXT.lock() < (END - BASE) / 4
}

/// Pages stay for the lifetime of the system: a driver has no safe unload
/// while an interrupt or a thread may still execute its code.
pub(super) fn install(image: &Image, base: u64) -> Result<(), String> {
    let nx = virtual_mem::page_nx_flag();
    for (i, page) in image.bytes.chunks_exact(FRAME_SIZE).enumerate() {
        let at = i * FRAME_SIZE;
        let section = image.sections.iter().find(|s| (s.start..s.end).contains(&at));
        let flags = match section {
            None => nx,
            Some(s) => (if s.execute { 0 } else { nx }) | (u64::from(s.write) << 1),
        };
        let Some(target) = map(base + at as u64, flags) else {
            for page in 0..i {
                let page = VirtAddr::new(base + (page * FRAME_SIZE) as u64);
                let frame = virtual_mem::virt_to_phys(page);
                virtual_mem::unmap_page(page);
                if let Some(frame) = frame {
                    physical::free_frame(PhysAddr::new(frame));
                }
            }
            return Err("no memory for the driver image".into());
        };
        unsafe { target.copy_from_nonoverlapping(page.as_ptr(), FRAME_SIZE) };
    }
    Ok(())
}

/// Clocks on the shared page: interrupt time, system time and tick count.
pub(crate) fn tick() {
    let page = CLOCKS.load(Ordering::Relaxed);
    if page.is_null() {
        return;
    }
    let now = crate::arch::x86::pit::elapsed_100ns();
    // KSYSTEM_TIME: low, high, high again. Readers compare both high parts.
    let set = |at: usize, value: u64| unsafe {
        let p = page.add(at).cast::<u32>();
        p.add(2).write_volatile((value >> 32) as u32);
        p.write_volatile(value as u32);
        p.add(1).write_volatile((value >> 32) as u32);
    };
    set(0x08, now);
    set(0x14, EPOCH.load(Ordering::Relaxed) + now);
    set(0x320, now / 156_250);
}
static CLOCKS: AtomicPtr<u8> = AtomicPtr::new(core::ptr::null_mut());
static EPOCH: AtomicU64 = AtomicU64::new(0);

/// 100 ns since 1601
pub(super) fn system_time() -> u64 {
    EPOCH.load(Ordering::Relaxed) + crate::arch::x86::pit::elapsed_100ns()
}

const PAGE: usize = 4096;
/// Bytes in front of a block, for its size and alignment
fn front(align: usize) -> usize {
    if align == PAGE { PAGE } else { 16 }
}
/// Cleared kernel memory. As drivers may expect, a block of a page or more
/// starts at a page, and a smaller one lies within one page.
pub(super) fn allocate(bytes: usize) -> *mut u8 {
    let small = bytes.checked_add(16).filter(|n| *n < PAGE);
    let align = small.map_or(PAGE, usize::next_power_of_two).max(16);
    let layout = bytes.checked_add(front(align)).and_then(|n| Layout::from_size_align(n, align).ok());
    let Some(layout) = layout.filter(|l| l.size() <= 192 << 20) else {
        crate::serial_println!("NT driver: refused {} bytes of memory", bytes);
        return core::ptr::null_mut();
    };
    unsafe {
        let p = alloc::alloc::alloc_zeroed(layout);
        if p.is_null() {
            crate::serial_println!("NT driver: no memory for {} bytes", bytes);
            return p;
        }
        let block = p.add(front(align));
        block.sub(16).cast::<[usize; 2]>().write([layout.size(), align]);
        block
    }
}
pub(super) unsafe fn free(p: *mut u8) {
    if !p.is_null() {
        let [size, align] = p.sub(16).cast::<[usize; 2]>().read();
        let base = p.sub(front(align));
        alloc::alloc::dealloc(base, Layout::from_size_align_unchecked(size, align));
    }
}

pub(super) fn physical(address: u64) -> Option<u64> {
    // The kernel heap and driver images lie above the direct map, so its real
    // end counts.
    let offset = address.wrapping_sub(physmap::PHYSMAP_BASE);
    if offset < physmap::limit() {
        return Some(offset);
    }
    virtual_mem::virt_to_phys(VirtAddr::new(address))
}

/// Physically contiguous, cleared, and never moved.
pub(super) struct Run {
    pub(super) ptr: *mut u8,
    pub(super) bytes: usize,
}
unsafe impl Send for Run {}
impl Run {
    pub(super) fn new(bytes: usize) -> Option<Self> {
        let pages = bytes.div_ceil(FRAME_SIZE).max(1);
        let base = physical::alloc_contiguous_with(pages, physical::FrameAllocPolicy::Any)?;
        let last = PhysAddr::new(base.as_u64() + (pages * FRAME_SIZE) as u64 - 1);
        let run = physmap::phys_to_virt(last).and_then(|_| physmap::phys_to_virt(base));
        let Some(ptr) = run else {
            for i in 0..pages {
                physical::free_frame(PhysAddr::new(base.as_u64() + (i * FRAME_SIZE) as u64));
            }
            return None;
        };
        unsafe { ptr.write_bytes(0, pages * FRAME_SIZE) };
        Some(Self { ptr, bytes: pages * FRAME_SIZE })
    }
    pub(super) fn physical(&self) -> u64 {
        physical(self.ptr as u64).unwrap_or(0)
    }
}
impl Drop for Run {
    fn drop(&mut self) {
        let base = self.physical();
        for i in 0..self.bytes / FRAME_SIZE {
            physical::free_frame(PhysAddr::new(base + (i * FRAME_SIZE) as u64));
        }
    }
}
