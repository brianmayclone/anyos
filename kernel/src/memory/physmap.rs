//! Direct physical memory mapping ("physmap").
//!
//! Maps every usable RAM page to a fixed kernel-virtual base so the
//! kernel can dereference any physical address by adding a constant
//! offset. Equivalent to Linux's `__va()` / `PAGE_OFFSET`.
//!
//! # Why
//!
//! The low identity window cannot reach all of RAM and is absent on
//! some user CR3s. Physmap lets the kernel copy user frames or inspect
//! inactive page tables without changing CR3 or using a temporary PTE.
//!
//! # Layout
//!
//! Address space slot:
//!
//! ```text
//!   PML4[384]  →  0xFFFF_C000_0000_0000  (start of physmap)
//! ```
//!
//! Out of the 256 PML4 entries available to the kernel half
//! (entries 256..511), entries 510 and 511 are taken (recursive
//! mapping and higher-half kernel image). 384 sits in the middle and
//! is unused by anything else, leaving plenty of headroom for the
//! upcoming heap rework that may also want a large kernel-virtual
//! window.
//!
//! CPUs with PDPE1GB can map entire aligned GiB of RAM in a single
//! entry. Smaller ranges and holes use 2 MiB leaves. Table frames come
//! from the low boot bitmap only when they are required.
//!
//! 2 MiB granularity is fine: physmap exists only to give the kernel
//! a way to read / write any physical address. Permissions inside
//! physmap are uniform (kernel-only, R/W, no-execute), so we don't
//! need 4 KiB granularity.
//!
//! # Caveats
//!
//! * This is a linear aperture. A successful translation alone says
//!   nothing about RAM ownership. Only allocate from E820 usable ranges.
//!   Drivers must use dedicated MMIO mappings for device access.
//! * **Aliases**: physmap creates a second virtual mapping for every
//!   RAM page (the first being the identity map / kernel-image
//!   mapping). Writes through one alias are visible through the
//!   other; that's intentional. PAT memory types must agree across
//!   aliases — physmap uses default WB, which matches identity-map.
//! * `init` must run AFTER `virtual_mem::init` has built the kernel
//!   PML4 (we install entries into it) but BEFORE any allocator
//!   tries to use physmap-backed addresses.

use crate::boot_info::{BootInfo, E820_TYPE_USABLE};
use crate::memory::address::PhysAddr;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

/// Kernel-virtual base where physmap starts.
///
/// PML4 index 384 = `0xFFFF_C000_0000_0000`. Each PML4 entry covers
/// 512 GiB. Four adjacent slots cover up to 2 TiB. Address space picked to:
///   * stay in the kernel half (PML4[256..511])
///   * not collide with PML4[510] (recursive) or PML4[511] (kernel image)
///   * leave room for future kernel windows (heap, vmap)
pub const PHYSMAP_BASE: u64 = 0xFFFF_C000_0000_0000;

/// One TiB of installed RAM can extend past physical address 1 TiB
/// due to PCI space and other gaps in the firmware memory map.
pub const MAX_PHYSMAP_BYTES: u64 = 2 << 40;

/// PML4 index for physmap.
const PHYSMAP_PML4_INDEX: usize = 384;

/// 2 MiB huge-page size.
const HUGE_PAGE_SIZE: u64 = 2 * 1024 * 1024;

/// Window that joins 2 MiB blocks of RAM to one range of addresses.
#[cfg(target_arch = "x86_64")]
const JOIN_PML4_INDEX: usize = 400;
#[cfg(target_arch = "x86_64")]
const JOIN_BASE: u64 = 0xFFFF_C800_0000_0000;
#[cfg(target_arch = "x86_64")]
const JOIN_BYTES: u64 = 256 << 30;
/// The other half of the same entry is for `map_device`, as offsets from JOIN_BASE.
#[cfg(target_arch = "x86_64")]
const DEVICES: core::ops::Range<u64> = JOIN_BYTES..512 << 30;
#[cfg(target_arch = "x86_64")]
static JOIN_PDPT: AtomicU64 = AtomicU64::new(0);
/// Bytes of the window already handed out.
#[cfg(target_arch = "x86_64")]
static JOIN_NEXT: crate::sync::spinlock::Spinlock<u64> = crate::sync::spinlock::Spinlock::new(0);

/// Frames in each block passed to join().
#[cfg(target_arch = "x86_64")]
pub const JOIN_FRAMES: usize = (HUGE_PAGE_SIZE / 4096) as usize;

/// Map naturally aligned 2 MiB blocks one after the other, for data larger
/// than the frame allocator's largest run. Addresses are never handed out
/// twice, so a mapping may outlive its blocks without a TLB shootdown. The
/// caller must not use it after freeing them. There are only 256 GiB of addresses
/// for the whole run of the system: this is for few and large things.
#[cfg(target_arch = "x86_64")]
pub fn join(blocks: &[PhysAddr]) -> Option<*mut u8> {
    use crate::memory::physical;
    let table = JOIN_PDPT.load(Ordering::Acquire);
    let pdpt = phys_to_virt(PhysAddr::new(table))? as *mut u64;
    if table == 0
        || blocks.iter().any(|b| b.as_u64() % HUGE_PAGE_SIZE != 0 || b.as_u64() >= limit())
    {
        return None;
    }
    let mut next = JOIN_NEXT.lock();
    let start = *next;
    let end = start.checked_add(blocks.len() as u64 * HUGE_PAGE_SIZE)?;
    if end > JOIN_BYTES {
        return None;
    }
    // Also if this fails on the way: some entries are there by then.
    *next = end;
    for (i, block) in blocks.iter().enumerate() {
        let index = start / HUGE_PAGE_SIZE + i as u64;
        // SAFETY: the lock serializes changes to these tables, which are
        // shared by all address spaces and stay allocated.
        unsafe {
            let slot = pdpt.add((index / 512) as usize);
            if slot.read_volatile() & PAGE_PRESENT == 0 {
                let pd = physical::alloc_frame_with(physical::FrameAllocPolicy::Any)?;
                let Some(table) = phys_to_virt(pd) else {
                    physical::free_frame(pd);
                    return None;
                };
                core::ptr::write_bytes(table, 0, 4096);
                slot.write_volatile(pd.as_u64() | PAGE_PRESENT | PAGE_WRITABLE);
            }
            let pd = phys_to_virt(PhysAddr::new(slot.read_volatile() & 0x000F_FFFF_FFFF_F000))? as *mut u64;
            // Not global: another CPU sees at most an absent entry before.
            pd.add((index % 512) as usize)
                .write_volatile(block.as_u64() | PAGE_PRESENT | PAGE_WRITABLE | PAGE_HUGE);
        }
    }
    Some((JOIN_BASE + start) as *mut u8)
}

/// A table below `slot`, made if there is none yet. None if a large page is there.
#[cfg(target_arch = "x86_64")]
unsafe fn table_below(slot: *mut u64) -> Option<*mut u64> {
    use crate::memory::physical;
    if slot.read_volatile() & PAGE_PRESENT == 0 {
        let frame = physical::alloc_frame_with(physical::FrameAllocPolicy::Any)?;
        let Some(table) = phys_to_virt(frame) else {
            physical::free_frame(frame);
            return None;
        };
        core::ptr::write_bytes(table, 0, 4096);
        slot.write_volatile(frame.as_u64() | PAGE_PRESENT | PAGE_WRITABLE);
    }
    let entry = slot.read_volatile();
    if entry & PAGE_HUGE != 0 {
        return None;
    }
    phys_to_virt(PhysAddr::new(entry & 0x000F_FFFF_FFFF_F000)).map(|t| t.cast())
}

/// Free addresses for devices: start and end of each part
#[cfg(target_arch = "x86_64")]
static DEVICES_FREE: crate::sync::spinlock::Spinlock<alloc::vec::Vec<(u64, u64)>> =
    crate::sync::spinlock::Spinlock::new(alloc::vec::Vec::new());
/// Whether the list above was filled
#[cfg(target_arch = "x86_64")]
static DEVICES_READY: AtomicBool = AtomicBool::new(false);

/// What a range takes: whole large pages, and an empty one behind them
#[cfg(target_arch = "x86_64")]
fn device_room(inset: u64, bytes: u64) -> Option<u64> {
    inset.checked_add(bytes)?.checked_next_multiple_of(HUGE_PAGE_SIZE)?.checked_add(HUGE_PAGE_SIZE)
}

/// Map registers or memory of a device, for ranges that are too large for the
/// window of `DeviceMapping`. Both numbers are whole pages. `flags` go into each
/// entry, such as those for caching. The caller knows that no RAM lies there.
/// Nothing is mapped right behind it.
#[cfg(target_arch = "x86_64")]
pub(crate) fn map_device(phys: u64, bytes: u64, flags: u64) -> Option<u64> {
    let table = JOIN_PDPT.load(Ordering::Acquire);
    let end = phys.checked_add(bytes)?;
    if table == 0 || bytes == 0 || (phys | bytes) % 4096 != 0 || end > 1 << 52 {
        return None;
    }
    let pdpt = phys_to_virt(PhysAddr::new(table))? as *mut u64;
    // The same place within 2 MiB, so that most of it takes large pages.
    let inset = phys % HUGE_PAGE_SIZE;
    let room = device_room(inset, bytes)?;
    let start = {
        let mut free = DEVICES_FREE.lock();
        if !DEVICES_READY.swap(true, Ordering::AcqRel) {
            free.push((DEVICES.start, DEVICES.end));
        }
        let part = free.iter_mut().find(|(start, end)| end - start >= room)?;
        let start = part.0;
        part.0 += room;
        free.retain(|(start, end)| start < end);
        let mut done = 0;
        while done < bytes {
            let (at, from) = (start + inset + done, phys + done);
            let index = at / HUGE_PAGE_SIZE;
            // SAFETY: the lock serializes changes to these tables, which are
            // shared by all address spaces. Nobody knows these addresses yet.
            let step = unsafe {
                table_below(pdpt.add((index / 512) as usize)).and_then(|pd| {
                    let slot = pd.add((index % 512) as usize);
                    let entry = from | flags | PAGE_PRESENT;
                    if from % HUGE_PAGE_SIZE == 0 && bytes - done >= HUGE_PAGE_SIZE {
                        slot.write_volatile(entry | PAGE_HUGE);
                        return Some(HUGE_PAGE_SIZE);
                    }
                    table_below(slot)?.add((at / 4096 % 512) as usize).write_volatile(entry);
                    Some(4096)
                })
            };
            let Some(step) = step else { break };
            done += step;
        }
        if done >= bytes {
            return Some(JOIN_BASE + start + inset);
        }
        start
    };
    unmap_device(JOIN_BASE + start + inset, bytes);
    None
}

/// Takes back what `map_device` has returned, with the same size. Waits until all
/// processors have forgotten the addresses, so never call it with interrupts off.
#[cfg(target_arch = "x86_64")]
pub(crate) fn unmap_device(address: u64, bytes: u64) {
    use crate::memory::physical;
    let Some(start) = address.checked_sub(JOIN_BASE).filter(|s| DEVICES.contains(s)) else { return };
    let Some(pdpt) = phys_to_virt(PhysAddr::new(JOIN_PDPT.load(Ordering::Acquire))) else { return };
    let mut tables = alloc::vec::Vec::new();
    {
        let _lock = DEVICES_FREE.lock();
        for index in start / HUGE_PAGE_SIZE..(start + bytes).div_ceil(HUGE_PAGE_SIZE) {
            // SAFETY: only this mapping uses these entries.
            unsafe {
                let below = pdpt.cast::<u64>().add((index / 512) as usize).read_volatile();
                if below & PAGE_PRESENT == 0 {
                    continue;
                }
                let Some(pd) = phys_to_virt(PhysAddr::new(below & 0x000F_FFFF_FFFF_F000)) else { continue };
                let slot = pd.cast::<u64>().add((index % 512) as usize);
                let entry = slot.read_volatile();
                slot.write_volatile(0);
                if entry & PAGE_PRESENT != 0 && entry & PAGE_HUGE == 0 {
                    tables.push(PhysAddr::new(entry & 0x000F_FFFF_FFFF_F000));
                }
            }
        }
    }
    // Processors may still walk these tables until they have forgotten them.
    crate::arch::x86::smp::flush_shared_kernel_mappings();
    tables.into_iter().for_each(physical::free_frame);
    // Only now may somebody else get the addresses.
    let inset = start % HUGE_PAGE_SIZE;
    let Some(room) = device_room(inset, bytes) else { return };
    let (mut low, mut high) = (start - inset, start - inset + room);
    let mut free = DEVICES_FREE.lock();
    free.retain(|&(from, to)| {
        let beside = to == low || from == high;
        if beside {
            (low, high) = (low.min(from), high.max(to));
        }
        !beside
    });
    free.push((low, high));
}

/// Page-table entry flags. Defined locally so this module is
/// self-contained — these match `virtual_mem.rs` exactly.
const PAGE_PRESENT: u64 = 1 << 0;
const PAGE_WRITABLE: u64 = 1 << 1;
/// Page Size bit on PD entries: when set, the entry is a leaf
/// pointing at a 2 MiB physical region instead of a PT.
const PAGE_HUGE: u64 = 1 << 7;
/// Global bit: TLB entry survives CR3 reload. Safe for kernel-only
/// mappings; gives a noticeable perf win for physmap because the
/// kernel touches it constantly.
const PAGE_GLOBAL: u64 = 1 << 8;
// The BSP enables NX before memory setup. Keep shared direct-map entries
// usable during AP startup too, before each AP has enabled EFER.NXE.

/// Highest physical address actually backed by physmap, set by
/// `init()`. Reads above this should fall through to the older
/// identity-map path; writes are a bug.
static PHYSMAP_LIMIT: AtomicU64 = AtomicU64::new(0);

/// Set once `init()` has installed the PD entries. Used to gate
/// `phys_to_virt` so callers running early in boot can detect
/// "physmap not ready yet" and fall back to identity-map access.
static PHYSMAP_READY: AtomicBool = AtomicBool::new(false);

/// True iff `init()` ran successfully and the physmap is usable.
#[inline]
pub fn is_ready() -> bool {
    PHYSMAP_READY.load(Ordering::Acquire)
}

/// Highest physical address the physmap covers, in bytes.
#[inline]
pub fn limit() -> u64 {
    PHYSMAP_LIMIT.load(Ordering::Acquire)
}

/// Translate a physical address to the kernel-virtual address that
/// maps it through physmap.
///
/// Returns `None` if physmap isn't initialised yet, or the physical
/// address is past the mapped limit. Callers that need to handle
/// either case (early-boot drivers, MMIO writers) should use the
/// returned Option; callers that operate strictly on RAM in the
/// post-init kernel can `.expect("physmap")`.
#[cfg(target_arch = "x86_64")]
#[inline]
pub fn phys_to_virt(phys: PhysAddr) -> Option<*mut u8> {
    let p = phys.as_u64();
    if !is_ready() {
        return None;
    }
    if p >= limit() {
        return None;
    }
    Some((PHYSMAP_BASE + p) as *mut u8)
}

/// ARM64 variant: the bootloader's 1 GiB TTBR1 block already maps
/// all RAM at KERNEL_VIRT_BASE, so physmap is just a bookkeeping
/// veneer over that mapping. Translation is `vaddr = phys + offset`
/// with the offset taken from the linker layout.
#[cfg(target_arch = "aarch64")]
#[inline]
pub fn phys_to_virt(phys: PhysAddr) -> Option<*mut u8> {
    const ARM64_PHYS_TO_VIRT_OFFSET: u64 = 0xFFFF_0000_0000_0000;
    let p = phys.as_u64();
    if !is_ready() {
        return None;
    }
    if p >= limit() {
        return None;
    }
    Some((p + ARM64_PHYS_TO_VIRT_OFFSET) as *mut u8)
}

/// Identity-map fallback: translate a phys addr using whichever map
/// is available. After init this is always physmap; before init it
/// falls back to the boot identity-map (which only covers the lower
/// 128 MiB on x86_64). The lower-128-MiB constraint is asserted in
/// debug builds.
#[inline]
pub fn phys_to_virt_or_identity(phys: PhysAddr) -> *mut u8 {
    if let Some(v) = phys_to_virt(phys) {
        return v;
    }
    let p = phys.as_u64();
    debug_assert!(
        p < 128 * 1024 * 1024,
        "phys_to_virt_or_identity: physmap missing for {:#x}",
        p
    );
    p as *mut u8
}

/// Pointer to memory of the kernel that a device knows by `phys`. Valid in
/// every process: Linux and Windows programs have no identity map, so there
/// `phys as *mut T` ends the program while it holds the lock of the device.
#[inline]
pub fn ptr<T>(phys: u64) -> *mut T {
    phys_to_virt_or_identity(PhysAddr::new(phys)) as *mut T
}

/// Stage one owns these identity-mapped frames until late_init. The
/// boot bitmap keeps them out of the buddy lists. Allocate one page per
/// table actually used and finish zeroing it before installing its entry.
#[cfg(target_arch = "x86_64")]
unsafe fn child_table(parent: *mut u64, index: usize) -> *mut u64 {
    assert!(index < 512);
    let slot = parent.add(index);
    let old = core::ptr::read_volatile(slot);
    if old & PAGE_PRESENT != 0 {
        assert_eq!(old & PAGE_HUGE, 0);
        return (old & 0x000F_FFFF_FFFF_F000) as *mut u64;
    }
    let pa = crate::memory::physical::alloc_frame_low()
        .expect("physmap needs a low page table frame")
        .as_u64();
    core::ptr::write_bytes(pa as *mut u8, 0, 4096);
    core::ptr::write_volatile(slot, pa | PAGE_PRESENT | PAGE_WRITABLE);
    pa as *mut u64
}

/// Install PD entries covering every USABLE E820 region (truncated
/// to the physmap limit) at PHYSMAP_BASE + phys.
///
/// SAFETY: must run after the kernel PML4 is in CR3. Idempotent —
/// calling twice is a no-op because the second call sees existing
/// PDPT/PD entries and reuses them.
#[cfg(target_arch = "x86_64")]
pub fn init(boot_info: &BootInfo) {
    use crate::memory::virtual_mem;

    if PHYSMAP_READY.load(Ordering::Relaxed) {
        return;
    }

    // Determine highest physical address worth mapping. We round up
    // to a 2 MiB boundary so partial trailing pages stay covered.
    let mem_map = unsafe { boot_info.memory_map() };
    let mut top_phys: u64 = 0;
    for entry in mem_map {
        if entry.entry_type == E820_TYPE_USABLE {
            let end = entry.base_addr.saturating_add(entry.length);
            if end > top_phys {
                top_phys = end;
            }
        }
    }
    if top_phys == 0 {
        crate::serial_verbose_println!("[physmap] no usable RAM in E820 — disabled");
        return;
    }
    if top_phys > MAX_PHYSMAP_BYTES {
        top_phys = MAX_PHYSMAP_BYTES;
    }
    // Round up to 2 MiB.
    let mapped_bytes = (top_phys + HUGE_PAGE_SIZE - 1) & !(HUGE_PAGE_SIZE - 1);
    let huge_pages = (mapped_bytes / HUGE_PAGE_SIZE) as usize;

    // Walk into the kernel PML4 and install our PML4 → PDPT → PDs.
    // The kernel PML4 lives at PML4_PHYS (set by virtual_mem::init);
    // all of its entries are reachable through identity-mapped low
    // memory because the bootloader already mapped the kernel image
    // and PML4 page low.
    let pml4_phys = virtual_mem::kernel_pml4_phys();
    if pml4_phys == 0 {
        crate::serial_verbose_println!(
            "[physmap] kernel PML4 not initialised yet — physmap init aborted"
        );
        return;
    }
    let pml4 = pml4_phys as *mut u64;

    let gib = 1u64 << 30;
    let num_pds = mapped_bytes.div_ceil(gib) as usize;
    use crate::arch::x86::cpuid::cpuid;
    let gigapages = cpuid(0x80000000, 0).0 >= 0x80000001 && cpuid(0x80000001, 0).3 & (1 << 26) != 0;
    let mut gigapage_count = 0;
    let mut huge_pages_left = huge_pages;
    for pdpt_i in 0..num_pds {
        let pdpt = unsafe { child_table(pml4, PHYSMAP_PML4_INDEX + pdpt_i / 512) };
        let pd_base_phys = (pdpt_i as u64) * gib;
        if gigapages
            && huge_pages_left >= 512
            && mem_map.iter().any(|e| {
                e.entry_type == E820_TYPE_USABLE
                    && e.base_addr <= pd_base_phys
                    && e.base_addr.saturating_add(e.length) >= pd_base_phys + gib
            })
        {
            let flags = PAGE_PRESENT | PAGE_WRITABLE | PAGE_HUGE | PAGE_GLOBAL;
            unsafe { pdpt.add(pdpt_i % 512).write_volatile(pd_base_phys | flags) };
            huge_pages_left -= 512;
            gigapage_count += 1;
            continue;
        }
        let pd = unsafe { child_table(pdpt, pdpt_i % 512) };

        // Install up to 512 huge-page entries in this PD, each
        // pointing at consecutive 2 MiB chunks of physical memory
        // starting at GiB boundary.
        let entries_in_this_pd = huge_pages_left.min(512);
        for pd_i in 0..entries_in_this_pd {
            let phys_addr = pd_base_phys + (pd_i as u64) * HUGE_PAGE_SIZE;
            let entry = phys_addr | PAGE_PRESENT | PAGE_WRITABLE | PAGE_HUGE | PAGE_GLOBAL;
            unsafe {
                core::ptr::write_volatile(pd.add(pd_i), entry);
            }
        }
        huge_pages_left -= entries_in_this_pd;
    }

    // Installed before the first process copies the kernel's PML4 entries.
    JOIN_PDPT.store(unsafe { child_table(pml4, JOIN_PML4_INDEX) } as u64, Ordering::Release);
    #[cfg(target_arch = "x86_64")]
    super::stacks::init(unsafe { child_table(pml4, super::stacks::PML4_INDEX) } as u64);

    // TLB flush is not strictly needed yet — nobody has touched
    // physmap addresses pre-init — but a CR3 reload is the cheapest
    // way to publish the new mappings on the boot CPU. Other CPUs
    // see them when they next switch CR3, which is fine because
    // physmap goes live before the user space starts.
    unsafe {
        let cr3: u64;
        core::arch::asm!("mov {}, cr3", out(reg) cr3, options(nomem, nostack));
        core::arch::asm!("mov cr3, {}", in(reg) cr3, options(nostack));
    }

    PHYSMAP_LIMIT.store(mapped_bytes, Ordering::Release);
    PHYSMAP_READY.store(true, Ordering::Release);

    crate::serial_verbose_println!(
        "[physmap] mapped {} MiB at VA {:#x} ({} x 1 GiB, {} x 2 MiB)",
        mapped_bytes / (1024 * 1024),
        PHYSMAP_BASE,
        gigapage_count,
        huge_pages - 512 * gigapage_count
    );
}

/// ARM64 init takes RAM extents directly; the kernel already maps
/// all RAM through TTBR1 at KERNEL_VIRT_BASE. We re-export that as
/// the physmap so the cross-arch buddy code can pretend physmap is
/// always available with the same `phys_to_virt` API.
///
/// The translation on ARM64 is `vaddr = phys + ARM64_PHYS_TO_VIRT`
/// where `ARM64_PHYS_TO_VIRT = 0xFFFF_0000_4000_0000 - 0x4000_0000`
/// (the offset baked into the boot.S 1 GiB block). Rather than
/// duplicate that constant here we ship a separate
/// `phys_to_virt_arm64` and have [`phys_to_virt`] dispatch.
#[cfg(target_arch = "aarch64")]
pub fn init_arm64(ram_base: u64, ram_size: u64) {
    PHYSMAP_LIMIT.store(ram_base + ram_size, Ordering::Release);
    PHYSMAP_READY.store(true, Ordering::Release);
    crate::serial_verbose_println!(
        "[physmap] ARM64: re-using TTBR1 block as physmap, {} MiB",
        ram_size / (1024 * 1024)
    );
}
