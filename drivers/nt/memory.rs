// SPDX-License-Identifier: MIT
//! Address windows for driver images and contiguous memory for DMA.
use super::image::Image;
use crate::memory::{
    address::{PhysAddr, VirtAddr},
    physical, physmap, virtual_mem, FRAME_SIZE,
};
use crate::sync::spinlock::Spinlock;
use alloc::{boxed::Box, collections::VecDeque, string::String, vec::Vec};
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

/// Registers or memory of a card, more than the window of the kernel for them
/// holds. Every address space has it.
pub(super) struct Registers {
    pub(super) base: u64,
    bytes: u64,
}
impl Registers {
    /// Both values in whole pages. `combine`: writes may arrive together and in
    /// another order, for pictures and other memory of a card, never for registers.
    pub(super) fn new(physical: u64, bytes: usize, combine: bool) -> Option<Self> {
        let bytes = bytes as u64;
        // Never memory of the system
        if !crate::arch::x86::pad_host::device_range(physical, physical.checked_add(bytes)?) {
            return None;
        }
        // Present and writable, then PWT, which `pat::init` has made write
        // combining, or PCD for no cache
        let flags = if combine { 0x0b } else { 0x13 };
        let base = physmap::map_device(physical, bytes, flags | virtual_mem::page_nx_flag())?;
        Some(Self { base, bytes })
    }
}
impl Drop for Registers {
    fn drop(&mut self) {
        physmap::unmap_device(self.base, self.bytes);
    }
}

pub(super) fn in_image(address: u64) -> bool {
    (BASE..END).contains(&address)
}

/// Where the images begin and end
static IMAGES: Spinlock<Vec<(u64, u64)>> = Spinlock::new(Vec::new());
/// The image with this address
pub(super) fn image_at(address: u64) -> Option<u64> {
    IMAGES.lock().iter().find(|(from, to)| (*from..*to).contains(&address)).map(|(from, _)| *from)
}
/// Beginning and end of every image in memory, the oldest first
pub(super) fn images() -> Vec<(u64, u64)> {
    IMAGES.lock().clone()
}
/// Eight bytes of the kernel's half, or nothing where no memory is
pub(super) fn look(at: u64) -> Option<u64> {
    let there = |at: u64| at >= 0xffff_8000_0000_0000 && physical(at).is_some();
    (there(at) && there(at.checked_add(7)?)).then(|| unsafe { (at as *const u64).read_unaligned() })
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
/// One more in the tick count that drivers read, in 100 ns. They multiply the count by
/// what `KeQueryTimeIncrement` gives, so both have to be the same.
pub(super) const TICK: u32 = 156_250;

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
    // A readable page stands for threads that have no object of their own.
    if map(BASE, nx).is_none() {
        return false;
    }
    crate::arch::x86::syscall_msr::set_usual_nt_thread(BASE);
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
/// Give this thread an object of its own.
pub(super) fn be_somebody() {
    let free = {
        let mut free = OBJECTS.lock();
        if free.len() > RESTS { free.pop_front() } else { None }
    };
    let object = free.unwrap_or_else(|| Box::leak(Box::new(Object([0; OBJECT / 8]))) as *mut Object as u64);
    let words = object as *mut u64;
    unsafe {
        // The former thread may have left something in it.
        words.write_bytes(0, OBJECT / 8);
        words.add(OBJECT / 8 - 1).write(OURS);
    }
    be(object);
}
/// Bytes of a thread object. Drivers know it only by its address, which has to be
/// another one for each thread: it tells who holds a lock of the driver.
pub(super) const OBJECT: usize = 0x1000;
#[repr(align(4096))]
struct Object([u64; OBJECT / 8]);
/// At the end of those that go from one thread to a later one. The object of a
/// thread that a driver started stays, as the driver may still wait for it.
const OURS: u64 = 0x5441_4552_4854_5941;
static OBJECTS: Spinlock<VecDeque<u64>> = Spinlock::new(VecDeque::new());
/// So many ended threads come first before a later one has the same object.
const RESTS: usize = 32;
/// This thread has another object from now on. With zero it runs no code of a driver
/// any more.
pub(super) fn be(object: u64) {
    let former = crate::task::scheduler::set_driver_thread(object);
    if former != 0 && unsafe { ((former as usize + OBJECT - 8) as *const u64).read() } == OURS {
        OBJECTS.lock().push_back(former);
    }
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

/// Map the pages of an image and fill them. `frames` is memory that an earlier image
/// left, and afterwards all that this one has, also after a failure. Nothing is mapped
/// then. What becomes of the pages later: see `images`. Those of other drivers stay for
/// the lifetime of the system.
pub(super) fn install(image: &Image, base: u64, frames: &mut Vec<PhysAddr>) -> Result<(), String> {
    let nx = virtual_mem::page_nx_flag();
    for (i, page) in image.bytes.chunks_exact(FRAME_SIZE).enumerate() {
        let at = i * FRAME_SIZE;
        let section = image.sections.iter().find(|s| (s.start..s.end).contains(&at));
        let flags = match section {
            None => nx,
            Some(s) => (if s.execute { 0 } else { nx }) | (u64::from(s.write) << 1),
        };
        if i == frames.len() {
            frames.extend(physical::alloc_frame_with(physical::FrameAllocPolicy::Any));
        }
        let frame = frames.get(i).copied();
        let target = frame.and_then(physmap::phys_to_virt);
        let (Some(frame), Some(target)) = (frame, target) else {
            hide(base, at);
            return Err("no memory for the driver image".into());
        };
        // First the content: nobody sees what was there before.
        unsafe { target.copy_from_nonoverlapping(page.as_ptr(), FRAME_SIZE) };
        if !virtual_mem::map_page(VirtAddr::new(base + at as u64), frame, flags) {
            hide(base, at);
            return Err("no memory for the driver image".into());
        }
    }
    IMAGES.lock().push((base, base + image.bytes.len() as u64));
    Ok(())
}
/// Take pages of an image out of the address space, on all processors. Their memory
/// stays with the caller.
pub(super) fn hide(base: u64, bytes: usize) {
    IMAGES.lock().retain(|(from, _)| *from != base);
    for at in (0..bytes).step_by(FRAME_SIZE) {
        virtual_mem::take_page(VirtAddr::new(base + at as u64));
    }
    crate::arch::x86::smp::flush_shared_kernel_mappings();
}
/// For a driver that did not start
pub(super) fn release(frames: Vec<PhysAddr>) {
    frames.into_iter().for_each(physical::free_frame);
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
    set(0x320, now / u64::from(TICK));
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
    if !p.is_null() && super::images::can_go(p) {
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

/// `MmCopyMemory`: what is there is copied, never registers of a device. An address of a
/// program counts as one without memory.
pub(super) unsafe extern "win64" fn copy_memory(
    to: *mut u8, from: u64, bytes: usize, flags: u32, moved: *mut usize,
) -> u32 {
    const PHYSICAL: u32 = 1;
    const VIRTUAL: u32 = 2;
    if moved.is_null() || !matches!(flags, PHYSICAL | VIRTUAL) {
        return 0xc000_000d; // STATUS_INVALID_PARAMETER
    }
    let mut done = 0;
    while done < bytes {
        let Some(at) = from.checked_add(done as u64) else { break };
        let n = (FRAME_SIZE - at as usize % FRAME_SIZE).min(bytes - done);
        let place = match flags {
            PHYSICAL => Some(at),
            _ if at < 0xffff_8000_0000_0000 => None,
            _ => physical(at),
        };
        let memory = |p: &u64| !crate::arch::x86::pad_host::device_range(*p, *p + n as u64);
        let ours = place.filter(|p| *p < physmap::limit()).filter(memory);
        let Some(source) = ours.and_then(|p| physmap::phys_to_virt(PhysAddr::new(p))) else { break };
        core::ptr::copy(source, to.add(done), n);
        done += n;
    }
    moved.write(done);
    if done == bytes { 0 } else { 0x8000_000d } // STATUS_PARTIAL_COPY
}

/// Physically contiguous, cleared, and never moved.
pub(super) struct Run {
    pub(super) ptr: *mut u8,
    pub(super) bytes: usize,
}
unsafe impl Send for Run {}
impl Run {
    pub(super) fn new(bytes: usize) -> Option<Self> {
        Self::from(bytes, |pages| physical::alloc_contiguous_with(pages, physical::FrameAllocPolicy::Any))
    }
    /// For devices that cannot address more than 4 GiB
    fn low(bytes: usize) -> Option<Self> {
        Self::from(bytes, physical::alloc_contiguous_below_4g)
    }
    /// From `lowest` to `highest`, and not across a multiple of `boundary` unless that is zero
    pub(super) fn within(bytes: usize, lowest: u64, highest: u64, boundary: u64) -> Option<Self> {
        /// How many pieces in the wrong place are put aside until one fits
        const MOST: usize = 8;
        let length = bytes.max(1) as u64;
        let fits = |run: &Self| {
            let first = run.physical();
            let last = first + (length - 1);
            first >= lowest && last <= highest && (boundary == 0 || first / boundary == last / boundary)
        };
        // None can fit.
        if length - 1 > highest || boundary != 0 && length > boundary {
            return None;
        }
        // While they are kept, the next one is somewhere else.
        let mut wrong = Vec::new();
        for low in [false, true] {
            for _ in 0..MOST {
                let Some(run) = (if low { Self::low(bytes) } else { Self::new(bytes) }) else { break };
                if fits(&run) {
                    return Some(run);
                }
                let above = run.physical() + (length - 1) > highest;
                wrong.push(run);
                if above && !low {
                    break;
                }
            }
        }
        // For devices with less than 32 bits: the scarce lowest memory
        Self::from(bytes, |pages| physical::alloc_contiguous_with(pages, physical::FrameAllocPolicy::LowIdentity)).filter(fits)
    }
    fn from(bytes: usize, find: impl Fn(usize) -> Option<PhysAddr>) -> Option<Self> {
        let pages = bytes.div_ceil(FRAME_SIZE).max(1);
        let base = find(pages)?;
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

/// What `MmCopyMemory` takes for memory comes from the list of the firmware, which is there
/// only after the unit tests.
#[cfg(feature = "kunit")]
pub(crate) fn test_copies(ctx: &mut crate::kunit::TestContext) {
    // A driver copies by both kinds of address, and only what is memory.
    let (source, target) = (allocate(9000), allocate(9000));
    unsafe {
        (0..9000).for_each(|i| source.add(i).write((i % 251) as u8));
        let mut moved = 0;
        let same = |n: usize| (0..n).all(|i| target.add(i).read() == (i % 251) as u8);
        let status = copy_memory(target, source as u64, 9000, 2, &mut moved);
        ctx.expect_true(status == 0 && moved == 9000 && same(9000), "copied by its address");
        target.write_bytes(0, 9000);
        let status = copy_memory(target, physical(source as u64).unwrap_or(0), 100, 1, &mut moved);
        ctx.expect_true(status == 0 && moved == 100 && same(100), "copied by its physical address");
        for (from, kind) in [(0x1000, 2), (0xfee0_0000, 1), (u64::MAX - 7, 2)] {
            let status = copy_memory(target, from, 8, kind, &mut moved);
            ctx.expect_true(status == 0x8000_000d && moved == 0, "nothing copied that is not memory");
        }
        free(source);
        free(target);
    }
}

/// A device gets memory where it can reach it, or none.
#[cfg(feature = "kunit")]
pub(crate) fn test_ranges(ctx: &mut crate::kunit::TestContext) {
    const LOW: u64 = (1 << 32) - 1;
    for (bytes, highest, boundary) in [(0x1000, LOW, 0), (0x2000, LOW >> 2, 0), (0x3000, LOW, 0x4000), (0x1_0000, LOW, 0x1_0000), (0x5000, u64::MAX, 0)] {
        let run = Run::within(bytes, 0, highest, boundary);
        let (first, last) = run.as_ref().map_or((1, 0), |r| (r.physical(), r.physical() + bytes as u64 - 1));
        ctx.expect_true(first < last && last <= highest, "within the limits");
        ctx.expect_true(boundary == 0 || first / boundary == last / boundary, "not across the boundary");
    }
    let before = physical::free_frame_count();
    for (bytes, lowest, highest, boundary) in [(0x2000, 0, 0xfff, 0), (0x2000, 0, LOW, 0x1000), (0x1000, u64::MAX - 0xffff, u64::MAX, 0)] {
        ctx.expect_true(Run::within(bytes, lowest, highest, boundary).is_none(), "nothing where nothing fits");
    }
    ctx.expect_true(physical::free_frame_count() + 8 > before, "pieces in the wrong place are given back");
}

/// Devices get the addresses that the page tables hold, for every size.
#[cfg(feature = "kunit")]
pub(crate) fn test_blocks(ctx: &mut crate::kunit::TestContext) {
    for bytes in [1, 100, 2040, 2049, 4080, 4095, 4096, 4097, 70_000] {
        let block = allocate(bytes);
        ctx.expect_true(!block.is_null(), "block");
        if block.is_null() {
            continue;
        }
        let start = block as usize;
        let fits = if bytes < PAGE { start % PAGE + bytes <= PAGE } else { start % PAGE == 0 };
        ctx.expect_true(fits, "within one page or at the start of one");
        for at in [0, bytes - 1] {
            let address = (start + at) as u64;
            let table = virtual_mem::virt_to_phys(VirtAddr::new(address));
            ctx.expect_true(table.is_some() && physical(address) == table, "address for devices");
            unsafe { block.add(at).write(0xa5) };
            let direct = physical(address).and_then(|p| physmap::phys_to_virt(PhysAddr::new(p)));
            let seen = direct.is_some_and(|p| unsafe { p.read_volatile() } == 0xa5);
            ctx.expect_true(seen, "same byte through the direct map");
        }
        unsafe { free(block) };
    }
    if let Some(run) = Run::new(8192) {
        let table = virtual_mem::virt_to_phys(VirtAddr::new(run.ptr as u64));
        ctx.expect_true(table == Some(run.physical()), "memory in the direct map");
    }
}

/// Code at a place of its own among the images of drivers
#[cfg(feature = "kunit")]
pub(super) fn test_code(code: &[u8]) -> Option<u64> {
    let at = {
        let mut next = NEXT.lock();
        let at = (*next + 0xfff) & !0xfff;
        *next = at + 0x1000;
        at
    };
    let page = map(at, 1)?;
    unsafe { page.copy_from_nonoverlapping(code.as_ptr(), code.len()) };
    Some(at)
}
