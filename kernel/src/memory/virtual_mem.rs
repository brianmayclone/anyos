//! Virtual memory manager using four-level x86-64 paging with recursive mapping.
//!
//! The bootloader sets up initial 2 MiB page mappings. This module takes over,
//! creating fine-grained 4 KiB page management with PML4 entry 510 as a recursive
//! self-map for in-place page table manipulation.
//!
//! Kernel space: PML4[256..511] (upper canonical half, 0xFFFF800000000000+)
//! User space:   PML4[0..255]   (lower canonical half, 0x0000000000000000+)

use crate::boot_info::BootInfo;
use crate::memory::address::{PhysAddr, VirtAddr};
use crate::memory::FRAME_SIZE;
use crate::memory::{physical, physmap};
use core::arch::asm;
use core::sync::atomic::{AtomicBool, AtomicU16, AtomicU64, Ordering};

/// Spinlock for serializing recursive page-table mutations.
///
/// `map_page()` and `unmap_page()` walk and modify the live recursive page table
/// hierarchy. Without a global writer lock, concurrent threads in the same
/// address space can race while creating intermediate tables and briefly expose
/// partially initialized paging structures to other CPUs.
static PAGE_TABLE_LOCK: AtomicBool = AtomicBool::new(false);

mod detached;
pub(crate) use detached::present_after_all;

// =============================================================================
// PCID (Process Context Identifier) support
// =============================================================================

/// Whether PCID is enabled (CR4.PCIDE=1). Read by context_switch.asm.
static PCID_ACTIVE: AtomicBool = AtomicBool::new(false);

/// Noflush mask for CR3 writes during context switch.
/// 0 when PCID disabled, (1 << 63) when PCID enabled.
/// Referenced by context_switch.asm to avoid flushing TLB on address-space switch.
#[no_mangle]
pub static mut PCID_NOFLUSH_MASK: u64 = 0;

/// Next PCID to allocate. 0 = kernel, 1-4095 = user processes.
static NEXT_PCID: AtomicU16 = AtomicU16::new(1);
static PCID_EXHAUSTED: AtomicBool = AtomicBool::new(false);

/// Allocate a PCID for a new user process. Returns 0 if PCID is disabled.
pub fn allocate_pcid() -> u16 {
    if !PCID_ACTIVE.load(Ordering::Relaxed) || PCID_EXHAUSTED.load(Ordering::Relaxed) {
        return 0;
    }
    let pcid = NEXT_PCID.fetch_add(1, Ordering::Relaxed);
    if pcid > 0 && pcid < 4096 {
        return pcid;
    }

    // Reusing a PCID without a global INVPCID/shootdown can resurrect stale
    // user translations on another CPU. Fall back to PCID 0 once the finite
    // hardware tag space is exhausted; context_switch flushes PCID 0 loads.
    PCID_EXHAUSTED.store(true, Ordering::Release);
    0
}

/// Check if PCID is active.
pub fn pcid_enabled() -> bool {
    PCID_ACTIVE.load(Ordering::Relaxed)
}

/// PCID of the currently active address space (CR3 bits 0-11).
#[cfg(target_arch = "x86_64")]
pub fn current_pcid() -> u16 {
    (current_cr3() & 0xFFF) as u16
}

/// Enable PCID if the CPU supports it.
///
/// Called on the BSP at the end of `init()` and on each AP during `ap_entry()`.
/// CR4.PCIDE is per-CPU — every core that participates in scheduling must have
/// it set, otherwise `context_switch` will #GP when loading CR3 with PCID bits.
///
/// Safe to call multiple times (idempotent): global state writes are the same
/// values the BSP already stored, and the CR4 write just ORs the bit in.
pub fn enable_pcid() {
    #[cfg(not(target_arch = "x86_64"))]
    return;
    #[cfg(target_arch = "x86_64")]
    if !crate::arch::x86::cpuid::features().pcid {
        return;
    }
    // CR4.PCIDE can only be set when CR3[11:0] = 0 (PCID 0).
    // Our kernel PML4 is page-aligned, so bits 0-11 are already 0.
    // APs use the kernel CR3 (set in trampoline), which also has PCID 0.
    unsafe {
        let cr4: u64;
        asm!("mov {}, cr4", out(reg) cr4, options(nostack, nomem, preserves_flags));
        asm!("mov cr4, {}", in(reg) cr4 | (1u64 << 17), options(nostack, nomem, preserves_flags));
        PCID_NOFLUSH_MASK = 1u64 << 63;
    }
    PCID_ACTIVE.store(true, Ordering::Release);
    crate::serial_verbose_println!(
        "[OK] PCID enabled (CR4.PCIDE=1) — TLB preserved across context switches"
    );
}

/// Page table entry flag: page is present in physical memory.
pub(crate) const PAGE_PRESENT: u64 = 1 << 0;
/// Page table entry flag: page is writable.
pub(crate) const PAGE_WRITABLE: u64 = 1 << 1;
/// Page table entry flag: page is accessible from Ring 3 (user mode).
pub(crate) const PAGE_USER: u64 = 1 << 2;
/// Page table entry flag: Page-level Write-Through.
/// With PAT1 reprogrammed to WC, PWT=1 selects Write-Combining.
pub(crate) const PAGE_PWT: u64 = 1 << 3;
/// Page directory/table flag: leaf entry maps a huge page.
const PAGE_HUGE: u64 = 1 << 7;

/// The registry or device owns this frame, never the address space.
/// Set at map time. Virtual addresses and identity PDEs cannot reliably
/// distinguish native DLL code from private Linux or Windows mappings.
pub const PTE_BORROWED: u64 = 1 << 9;
pub const PTE_VRAM: u64 = PTE_BORROWED;

/// OS-available PTE bit 10: kernel stack guard page marker.
///
/// Set by [`set_guard_page`] together with PRESENT=0.  The physical address is
/// retained in bits 12-51 so [`restore_guard_page`] can re-enable the page.
/// When the demand-page fault handler sees this bit it refuses to allocate a
/// new frame, letting the kernel page-fault handler report a stack overflow.
pub const PTE_GUARD: u64 = 1 << 10;

/// Page table entry flag: No-Execute (NX / Execute Disable).
/// Bit 63 of a leaf PTE. Requires EFER.NXE=1 (set in syscall_msr::setup_msrs).
/// Without EFER.NXE the CPU treats bit 63 as reserved and raises #GP on access.
/// Always use `page_nx_flag()` instead of this constant directly to avoid
/// setting NX on CPUs that don't support it.
pub const PAGE_NX: u64 = 1u64 << 63;

/// Returns `PAGE_NX` if the CPU supports No-Execute (NX/XD), or `0` otherwise.
/// Safe to OR into any PTE flags value.
#[inline]
pub fn page_nx_flag() -> u64 {
    #[cfg(target_arch = "x86_64")]
    {
        if crate::arch::x86::cpuid::features().nx {
            PAGE_NX
        } else {
            0
        }
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        PAGE_NX
    } // ARM64: NX always supported
}

/// Number of entries in a page table (512 for x86-64).
const ENTRIES_PER_TABLE: usize = 512;

/// Mask to extract the physical address from a page table entry (bits 12..51).
const ADDR_MASK: u64 = 0x000F_FFFF_FFFF_F000;
/// Mask to extract the physical base from a 2 MiB PDE leaf.
const ADDR_MASK_2M: u64 = 0x000F_FFFF_FFE0_0000;
/// Mask to extract the physical base from a 1 GiB PDPTE leaf.
const ADDR_MASK_1G: u64 = 0x000F_FFFF_C000_0000;

/// Kernel higher-half virtual base (must match link.ld).
const KERNEL_VIRT_BASE: u64 = 0xFFFF_FFFF_8000_0000;

/// Kernel link-time physical base (must match KERNEL_LMA in link.ld).
const KERNEL_LINK_PHYS_BASE: u64 = 0x0010_0000;

/// Recursive mapping index in PML4 (entry 510).
/// PML4[510] points to the PML4 itself, providing access to all page tables.
const RECURSIVE_INDEX: usize = 510;

// ---- Recursive mapping virtual address computation ----
//
// With PML4[510] = self-reference, we can construct virtual addresses that
// map to any level of the page table hierarchy:
//
// To access PTE for vaddr:
//   recursive_pt_addr(vaddr) = sign_extend(510 << 39 | pml4i << 30 | pdpti << 21 | pdi << 12) + pti*8
//
// To access PDE for vaddr:
//   recursive_pd_addr(vaddr) = sign_extend(510 << 39 | 510 << 30 | pml4i << 21 | pdpti << 12) + pdi*8
//
// To access PDPTE for vaddr:
//   recursive_pdpt_addr(vaddr) = sign_extend(510 << 39 | 510 << 30 | 510 << 21 | pml4i << 12) + pdpti*8
//
// To access PML4E:
//   recursive_pml4_addr = sign_extend(510 << 39 | 510 << 30 | 510 << 21 | 510 << 12) = 0xFFFF_FF7F_BFDF_E000

/// Base address for accessing the PML4 table via recursive mapping.
const RECURSIVE_PML4_BASE: u64 = 0xFFFF_FF7F_BFDF_E000;

/// Sign-extend a 48-bit address to 64-bit canonical form.
fn sign_extend(addr: u64) -> u64 {
    // If bit 47 is set, fill bits 48-63 with 1s
    if addr & (1u64 << 47) != 0 {
        addr | 0xFFFF_0000_0000_0000
    } else {
        addr & 0x0000_FFFF_FFFF_FFFF
    }
}

/// Compute virtual address to access the page table (level 1) entry for `vaddr`.
fn recursive_pt_base(vaddr: VirtAddr) -> u64 {
    let pml4i = vaddr.pml4_index() as u64;
    let pdpti = vaddr.pdpt_index() as u64;
    let pdi = vaddr.pd_index() as u64;
    sign_extend((RECURSIVE_INDEX as u64) << 39 | pml4i << 30 | pdpti << 21 | pdi << 12)
}

/// Compute virtual address to access the page directory (level 2) entry for `vaddr`.
fn recursive_pd_base(vaddr: VirtAddr) -> u64 {
    let pml4i = vaddr.pml4_index() as u64;
    let pdpti = vaddr.pdpt_index() as u64;
    sign_extend(
        (RECURSIVE_INDEX as u64) << 39 | (RECURSIVE_INDEX as u64) << 30 | pml4i << 21 | pdpti << 12,
    )
}

/// Compute virtual address to access the PDPT (level 3) entry for `vaddr`.
fn recursive_pdpt_base(vaddr: VirtAddr) -> u64 {
    let pml4i = vaddr.pml4_index() as u64;
    sign_extend(
        (RECURSIVE_INDEX as u64) << 39
            | (RECURSIVE_INDEX as u64) << 30
            | (RECURSIVE_INDEX as u64) << 21
            | pml4i << 12,
    )
}

/// Debug helper: get recursive PDPT base for a virtual address (used by page fault diagnostics).
pub fn debug_recursive_pdpt(vaddr: u64) -> u64 {
    let pml4i = ((vaddr >> 39) & 0x1FF) as u64;
    sign_extend(
        (RECURSIVE_INDEX as u64) << 39
            | (RECURSIVE_INDEX as u64) << 30
            | (RECURSIVE_INDEX as u64) << 21
            | pml4i << 12,
    )
}

/// Debug helper: get recursive PD base for a virtual address (used by page fault diagnostics).
pub fn debug_recursive_pd(vaddr: u64) -> u64 {
    let pml4i = ((vaddr >> 39) & 0x1FF) as u64;
    let pdpti = ((vaddr >> 30) & 0x1FF) as u64;
    sign_extend(
        (RECURSIVE_INDEX as u64) << 39 | (RECURSIVE_INDEX as u64) << 30 | pml4i << 21 | pdpti << 12,
    )
}

/// Debug helper: get recursive PT base for a virtual address (used by page fault diagnostics).
pub fn debug_recursive_pt(vaddr: u64) -> u64 {
    let pml4i = ((vaddr >> 39) & 0x1FF) as u64;
    let pdpti = ((vaddr >> 30) & 0x1FF) as u64;
    let pdi = ((vaddr >> 21) & 0x1FF) as u64;
    sign_extend((RECURSIVE_INDEX as u64) << 39 | pml4i << 30 | pdpti << 21 | pdi << 12)
}

// PML4 physical address (set during init, used for kernel_cr3)
static mut PML4_PHYS: u64 = 0;

/// Actual physical relocation offset for the kernel image.
///
/// BIOS loads at the link-time 1 MiB LMA, so this is zero there. UEFI may have
/// to load elsewhere because firmware owns 1 MiB; then every linker-derived
/// kernel physical address needs this offset added.
static KERNEL_PHYS_OFFSET: AtomicU64 = AtomicU64::new(0);

/// Initialize virtual memory: transition from bootloader's 2MB page tables to
/// fine-grained 4K pages with recursive mapping.
///
/// The bootloader already set up 4-level paging with 2MB pages. We:
/// 1. Allocate a new PML4 with recursive mapping at entry 510
/// 2. Re-map the kernel higher-half region with 4K pages
/// 3. Re-map identity-mapped low memory with 4K pages
/// 4. Map the framebuffer
/// 5. Switch CR3 to the new PML4
pub fn init(boot_info: &BootInfo) {
    let kernel_phys_start =
        unsafe { core::ptr::addr_of!((*boot_info).kernel_phys_start).read_unaligned() } as u64;
    let kernel_phys_offset = kernel_phys_start.saturating_sub(KERNEL_LINK_PHYS_BASE);
    KERNEL_PHYS_OFFSET.store(kernel_phys_offset, Ordering::Release);

    // Allocate new PML4
    let pml4_phys = physical::alloc_frame().expect("Failed to allocate PML4");
    // We're running with the bootloader's page tables, so boot-time page-table
    // frames must come from the low identity window while we touch them as raw
    // physical pointers.
    let pml4 = pml4_phys.as_u64() as *mut u64;

    // Zero the PML4
    for i in 0..ENTRIES_PER_TABLE {
        unsafe {
            pml4.add(i).write_volatile(0);
        }
    }

    // Identity-map first 128 MiB using 4K pages
    // Covers bootloader area, kernel, boot page tables, and DMA buffers
    for mb in 0..64u64 {
        let base = mb * 0x0020_0000; // 2 MiB per iteration
                                     // Each 2 MiB range needs: PDPT entry, PD entry, PT with 512 entries

        // Ensure PDPT exists for PML4[0]
        let pdpt_phys = ensure_table_entry(pml4, 0, PAGE_PRESENT | PAGE_WRITABLE)
            .expect("OOM: failed to allocate PDPT during init");
        let pdpt = pdpt_phys as *mut u64;

        // PD index for this 2MB chunk
        let pdpt_idx = (base >> 30) as usize; // Should be 0 for < 1 GiB
        let pd_phys = ensure_table_entry(pdpt, pdpt_idx, PAGE_PRESENT | PAGE_WRITABLE)
            .expect("OOM: failed to allocate PD during init");
        let pd = pd_phys as *mut u64;

        let pd_idx = ((base >> 21) & 0x1FF) as usize;
        let pt_phys = ensure_table_entry(pd, pd_idx, PAGE_PRESENT | PAGE_WRITABLE)
            .expect("OOM: failed to allocate PT during init");
        let pt = pt_phys as *mut u64;

        // Fill PT with 512 4K page entries
        for pte in 0..ENTRIES_PER_TABLE {
            let phys = base + (pte as u64) * FRAME_SIZE as u64;
            unsafe {
                pt.add(pte)
                    .write_volatile(phys | PAGE_PRESENT | PAGE_WRITABLE);
            }
        }
    }

    // Map higher-half kernel. Link-time physical addresses start at 1 MiB,
    // but UEFI can relocate the flat kernel if that range is reserved.
    // Translate each linker physical page by the actual load offset.
    // Kernel is at virtual 0xFFFFFFFF80000000 → PML4[511], PDPT[510], PD[0..3]
    // (0xFFFFFFFF80000000: PML4 idx = 511, PDPT idx = 510, PD idx = 0)
    {
        // Ensure PDPT for PML4[511]
        let pdpt_phys = ensure_table_entry(pml4, 511, PAGE_PRESENT | PAGE_WRITABLE)
            .expect("OOM: failed to allocate kernel PDPT during init");
        let pdpt = pdpt_phys as *mut u64;

        // Ensure PD for PDPT[510]
        let pd_phys = ensure_table_entry(pdpt, 510, PAGE_PRESENT | PAGE_WRITABLE)
            .expect("OOM: failed to allocate kernel PD during init");
        let pd = pd_phys as *mut u64;

        // Map 64 MiB of kernel (32 PD entries, each covering 2 MiB via a page table).
        // The buddy allocator reserves a per-frame `order_of_alloc` byte plus a
        // 1-bit-per-frame used bitmap, doubled for ZONE_DMA + ZONE_NORMAL. At the
        // 16 GiB physical-memory cap that's:
        //
        //   order_of_alloc:  16M × 1 byte × 2 zones = 32 MiB BSS
        //   used_bitmap:     2 MiB × 2 zones        =  4 MiB BSS
        //
        // Plus existing kernel text/data (~7 MiB) and the bootmem bitmap
        // (~512 KiB at the 16 GiB cap) → ~44 MiB. 64 MiB leaves headroom for
        // future statics without requiring another mapping bump.
        for mb in 0..32u64 {
            let pt_phys_alloc = physical::alloc_frame().expect("Failed to allocate kernel PT");
            let pt = pt_phys_alloc.as_u64() as *mut u64;

            for pte in 0..ENTRIES_PER_TABLE {
                let link_phys = mb * 0x0020_0000 + (pte as u64) * FRAME_SIZE as u64;
                let phys = kernel_phys_offset + link_phys;
                unsafe {
                    pt.add(pte)
                        .write_volatile(phys | PAGE_PRESENT | PAGE_WRITABLE);
                }
            }

            unsafe {
                pd.add(mb as usize)
                    .write_volatile(pt_phys_alloc.as_u64() | PAGE_PRESENT | PAGE_WRITABLE);
            }
        }
    }

    // Identity-map framebuffer region
    let fb_addr32 =
        unsafe { core::ptr::addr_of!((*boot_info).framebuffer_addr).read_unaligned() } as u64;
    let fb_addr64 =
        unsafe { core::ptr::addr_of!((*boot_info).framebuffer_addr64).read_unaligned() };
    let boot_mode = unsafe { core::ptr::addr_of!((*boot_info).boot_mode).read_unaligned() };
    let fb_addr = if boot_mode == 1 && fb_addr64 != 0 {
        fb_addr64
    } else {
        fb_addr32
    };
    let fb_pitch =
        unsafe { core::ptr::addr_of!((*boot_info).framebuffer_pitch).read_unaligned() } as u64;
    let fb_height =
        unsafe { core::ptr::addr_of!((*boot_info).framebuffer_height).read_unaligned() } as u64;

    if fb_addr != 0 && fb_pitch != 0 && fb_height != 0 {
        // Map the full visible framebuffer. 4K-ish framebuffers exceed 16 MiB.
        let fb_size: u64 = fb_pitch.saturating_mul(fb_height);
        let fb_start = fb_addr & !0xFFF;
        let fb_end = (fb_addr + fb_size + 0xFFF) & !0xFFF;

        // Map each 4K page of the framebuffer
        let mut addr = fb_start;
        while addr < fb_end {
            let virt = VirtAddr::new(addr);
            // Ensure all 4 levels exist
            let pdpt_phys =
                ensure_table_entry(pml4, virt.pml4_index(), PAGE_PRESENT | PAGE_WRITABLE)
                    .expect("OOM: failed to allocate FB PDPT during init");
            let pdpt = pdpt_phys as *mut u64;
            let pd_phys = ensure_table_entry(pdpt, virt.pdpt_index(), PAGE_PRESENT | PAGE_WRITABLE)
                .expect("OOM: failed to allocate FB PD during init");
            let pd = pd_phys as *mut u64;
            let pt_phys = ensure_table_entry(pd, virt.pd_index(), PAGE_PRESENT | PAGE_WRITABLE)
                .expect("OOM: failed to allocate FB PT during init");
            let pt = pt_phys as *mut u64;

            unsafe {
                // PAGE_PWT selects PAT1 = Write-Combining (programmed in pat::init).
                // Without WC, every pixel write goes directly to the bus (~100x slower).
                pt.add(virt.pt_index())
                    .write_volatile(addr | PAGE_PRESENT | PAGE_WRITABLE | PAGE_PWT);
            }

            addr += FRAME_SIZE as u64;
        }

        crate::serial_verbose_println!(
            "Framebuffer mapped: {:#010x}-{:#010x} ({} pages, WC)",
            fb_start,
            fb_end,
            (fb_end - fb_start) / FRAME_SIZE as u64
        );
    }

    // Set up recursive mapping: PML4[510] → PML4 itself
    unsafe {
        pml4.add(RECURSIVE_INDEX)
            .write_volatile(pml4_phys.as_u64() | PAGE_PRESENT | PAGE_WRITABLE);
    }

    // Store PML4 physical address
    unsafe {
        PML4_PHYS = pml4_phys.as_u64();
    }

    // Switch CR3 to new PML4
    unsafe {
        asm!(
            "mov cr3, {}",
            in(reg) pml4_phys.as_u64(),
            options(nostack, preserves_flags),
        );
    }

    crate::serial_verbose_println!(
        "4-level paging enabled (identity + higher-half at {:#018x})",
        KERNEL_VIRT_BASE
    );

    // Enable PCID after paging is fully set up (CR3 already has PCID 0 = page-aligned)
    enable_pcid();
}

/// Ensure a page table entry at `index` in `table` exists.
/// If not present, allocates a new frame, zeros it, and installs it.
/// Returns the physical address of the child table, or None on OOM.
fn ensure_table_entry(table: *mut u64, index: usize, flags: u64) -> Option<u64> {
    unsafe {
        let entry = table.add(index).read_volatile();
        if entry & PAGE_PRESENT != 0 {
            return Some(entry & ADDR_MASK);
        }

        let new_frame = physical::alloc_frame()?;
        let new_addr = new_frame.as_u64();

        // Zero the new table
        let new_table = new_addr as *mut u64;
        for i in 0..ENTRIES_PER_TABLE {
            new_table.add(i).write_volatile(0);
        }

        table.add(index).write_volatile(new_addr | flags);
        Some(new_addr)
    }
}

#[inline]
fn lock_page_table_mutation() -> u64 {
    let saved = crate::arch::hal::save_and_disable_interrupts();
    let was_enabled = (saved & 0x200) != 0;
    while PAGE_TABLE_LOCK
        .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
        .is_err()
    {
        core::hint::spin_loop();
        // Re-enable interrupts briefly so the timer IRQ can fire and preempt
        // the lock holder (same pattern as Spinlock::lock to avoid cascading
        // deadlocks and KVM PLE stalls).
        if was_enabled {
            crate::arch::hal::restore_interrupt_state(saved);
            for _ in 0..4u32 {
                core::hint::spin_loop();
            }
            crate::arch::hal::save_and_disable_interrupts();
        }
    }
    detached::forget();
    saved
}

/// One attempt, for code that must not wait. Interrupts are off.
fn try_lock_page_tables() -> bool {
    let free = PAGE_TABLE_LOCK.compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed).is_ok();
    if free {
        detached::forget();
    }
    free
}

#[inline]
fn unlock_page_table_mutation(saved_flags: u64) {
    PAGE_TABLE_LOCK.store(false, Ordering::Release);
    crate::arch::hal::restore_interrupt_state(saved_flags);
}

/// A hardware page walker on a sibling CPU does not take PAGE_TABLE_LOCK.
/// Clear every entry through the direct map *before* setting Present in the
/// parent. Publishing first, then zeroing through the recursive alias exposes
/// recycled RAM as translations (including reserved bits) to concurrent CPUs.
/// The caller owns an empty parent slot protected by PAGE_TABLE_LOCK.
unsafe fn install_empty_table(slot: *mut u64, flags: u64) -> Option<PhysAddr> {
    let frame = physical::alloc_frame_with(physical::FrameAllocPolicy::Any)?;
    if !zero_frame(frame) {
        physical::free_frame(frame);
        return None;
    }
    let entry = frame.as_u64() | PAGE_PRESENT | PAGE_WRITABLE | (flags & PAGE_USER);
    AtomicU64::from_ptr(slot).store(entry, Ordering::Release);
    Some(frame)
}

/// Snapshot the faulting hierarchy without following a potentially invalid
/// recursive alias. Only for a user exception, after CR2 has been saved.
/// A sibling can have changed the entries since the CPU raised the fault.
pub(crate) fn fault_walk(addr: u64) -> (u64, [u64; 4]) {
    let saved = lock_page_table_mutation();
    let cr3 = current_cr3();
    let mut phys = cr3 & ADDR_MASK;
    let mut entries = [0; 4];
    for (entry, shift) in entries.iter_mut().zip([39, 30, 21, 12]) {
        let Some(ptr) = physmap::phys_to_virt(PhysAddr::new(phys)) else { break };
        let index = ((addr >> shift) & 511) as usize;
        *entry = unsafe { ptr.cast::<u64>().add(index).read_volatile() };
        if *entry & (PAGE_PRESENT | PAGE_HUGE) != PAGE_PRESENT {
            break;
        }
        phys = *entry & ADDR_MASK;
    }
    unlock_page_table_mutation(saved);
    (cr3, entries)
}

/// Map a single 4K page: virtual -> physical.
///
/// Uses recursive mapping via PML4[510] to access page table structures.
/// Returns false if a page table frame could not be allocated (OOM).
pub fn map_page(virt: VirtAddr, phys: PhysAddr, flags: u64) -> bool {
    let saved = lock_page_table_mutation();
    let result = map_page_locked(virt, phys, flags);
    unlock_page_table_mutation(saved);
    result
}

/// Install a process-local non-executable device page only into a vacant slot.
/// Device mappings have a separate owner and may not be inherited via fork.
pub(crate) fn map_private_device_page(virt: VirtAddr, phys: PhysAddr) -> bool {
    let saved = lock_page_table_mutation();
    let result = read_pte(virt) == 0 && map_page_locked(virt, phys,
        PAGE_USER | PAGE_WRITABLE | PAGE_NX | PTE_BORROWED | PTE_PRIVATE_DEVICE);
    unlock_page_table_mutation(saved);
    result
}

/// Not inherited by fork, and nobody may note the address of the page.
pub(crate) const PTE_PRIVATE_DEVICE: u64 = 1 << 56;

pub(crate) fn is_private_device(pte: u64) -> bool {
    pte & PTE_PRIVATE_DEVICE != 0
}

/// Map one page of a driver's buffer. True when the page is present, also if
/// a sibling thread was faster. `caching` holds the PWT and PCD bits.
pub(crate) fn map_device_page(virt: VirtAddr, phys: PhysAddr, write: bool, caching: u64) -> bool {
    let flags = PAGE_USER | page_nx_flag() | PTE_BORROWED | PTE_PRIVATE_DEVICE | caching
        | if write { PAGE_WRITABLE } else { 0 };
    let saved = lock_page_table_mutation();
    let old = read_pte(virt);
    let result = if old & PAGE_PRESENT != 0 {
        old & ADDR_MASK == phys.as_u64()
    } else {
        old == 0 && map_page_locked(virt, phys, flags)
    };
    unlock_page_table_mutation(saved);
    result
}

/// Remove a driver's pages from any address space that the caller keeps
/// alive. Returns whether there were any, the caller then has to flush.
pub(crate) fn clear_device_pages(pd: PhysAddr, start: u64, end: u64) -> bool {
    change_device_pages(pd, start, end, None)
}
/// The same, but the program sees `instead` in the place of each page, with the same
/// rights. That page is ordinary memory which stays for ever.
pub(crate) fn replace_device_pages(pd: PhysAddr, start: u64, end: u64, instead: PhysAddr) -> bool {
    change_device_pages(pd, start, end, Some(instead))
}
fn change_device_pages(pd: PhysAddr, start: u64, end: u64, instead: Option<PhysAddr>) -> bool {
    // Bit 7 of an entry for 4 KiB chooses the kind of caching, as the two others.
    const CACHING: u64 = PAGE_PWT | 1 << 4 | 1 << 7;
    let saved = lock_page_table_mutation();
    let mut removed = false;
    let mut addr = start;
    'pages: while addr < end {
        let mut entry = pd.as_u64();
        for shift in [39u32, 30, 21, 12] {
            let index = (addr >> shift) as usize & (ENTRIES_PER_TABLE - 1);
            let Some(table) = physmap::phys_to_virt(PhysAddr::new(entry & ADDR_MASK)) else { break 'pages };
            // SAFETY: tables of a live address space, stable under the lock.
            let slot = unsafe { table.cast::<u64>().add(index) };
            entry = unsafe { slot.read_volatile() };
            if shift == 12 {
                if entry & PAGE_PRESENT != 0 && entry & PTE_PRIVATE_DEVICE != 0 {
                    let next = instead.map_or(0, |p| entry & !(ADDR_MASK | CACHING) | p.as_u64());
                    unsafe { slot.write_volatile(next) };
                    removed = true;
                }
                addr += FRAME_SIZE as u64;
            } else if entry & (PAGE_PRESENT | PAGE_HUGE) != PAGE_PRESENT {
                addr = ((addr >> shift) + 1) << shift;
                continue 'pages;
            }
        }
    }
    unlock_page_table_mutation(saved);
    removed
}

/// Caller holds PAGE_TABLE_LOCK, including for the preceding presence check
/// when resolving a demand fault.
fn map_page_locked(virt: VirtAddr, phys: PhysAddr, flags: u64) -> bool {
    // The tables above a page without access must let mprotect open it later.
    let tables = if flags & PTE_USER_NONE != 0 { PAGE_USER } else { flags & PAGE_USER };
    if !ensure_directory(virt, tables) {
        return false;
    }
    let pdi = virt.pd_index();
    let pti = virt.pt_index();

    unsafe {
        // Ensure PT exists
        let pd_ptr = recursive_pd_base(virt) as *mut u64;
        blocks::split_slot(pd_ptr.add(pdi), virt);
        let pde = pd_ptr.add(pdi).read_volatile();
        if pde & PAGE_PRESENT == 0 {
            if install_empty_table(pd_ptr.add(pdi), tables).is_none() {
                return false;
            }
            asm!("invlpg [{}]", in(reg) recursive_pt_base(virt), options(nostack, preserves_flags));
        } else if tables != 0 && pde & PAGE_USER == 0 {
            // Promote existing entry to user-accessible
            pd_ptr.add(pdi).write_volatile(pde | PAGE_USER);
        }

        // Set the PTE
        let pt_ptr = recursive_pt_base(virt) as *mut u64;
        publish_leaf(pt_ptr.add(pti), virt, phys, flags);
    }
    true
}

/// Page directory of a user address in the active address space.
fn make_directory(virt: VirtAddr) -> bool {
    ensure_directory(virt, PAGE_USER)
}

/// The levels above the page directory entry, under PAGE_TABLE_LOCK.
fn ensure_directory(virt: VirtAddr, tables: u64) -> bool {
    let pml4_ptr = RECURSIVE_PML4_BASE as *mut u64;
    let pml4i = virt.pml4_index();
    let pdpti = virt.pdpt_index();

    unsafe {
        // Ensure PDPT exists
        let pml4e = pml4_ptr.add(pml4i).read_volatile();
        if pml4e & PAGE_PRESENT == 0 {
            if install_empty_table(pml4_ptr.add(pml4i), tables).is_none() {
                return false;
            }
            asm!("invlpg [{}]", in(reg) recursive_pdpt_base(virt), options(nostack, preserves_flags));
        } else if tables != 0 && pml4e & PAGE_USER == 0 {
            // Promote existing entry to user-accessible
            pml4_ptr.add(pml4i).write_volatile(pml4e | PAGE_USER);
        }

        // Ensure PD exists
        let pdpt_ptr = recursive_pdpt_base(virt) as *mut u64;
        let pdpte = pdpt_ptr.add(pdpti).read_volatile();
        if pdpte & PAGE_PRESENT == 0 {
            if install_empty_table(pdpt_ptr.add(pdpti), tables).is_none() {
                return false;
            }
            asm!("invlpg [{}]", in(reg) recursive_pd_base(virt), options(nostack, preserves_flags));
        } else if tables != 0 && pdpte & PAGE_USER == 0 {
            // Promote existing entry to user-accessible
            pdpt_ptr.add(pdpti).write_volatile(pdpte | PAGE_USER);
        }
    }
    true
}

/// The caller must own the mutation lock and supply the live leaf for virt.
#[inline(always)]
unsafe fn publish_leaf(slot: *mut u64, virt: VirtAddr, phys: PhysAddr, flags: u64) {
    slot.write_volatile(phys.as_u64() | flags | PAGE_PRESENT);
    asm!("invlpg [{}]", in(reg) virt.as_u64(), options(nostack, preserves_flags));
}

/// Permanent supervisor-only alias for the text console. IRQs and con_write
/// can run under any process CR3, which lacks the firmware identity mapping.
/// The 128 MiB slot directly follows the two VirtIO primary framebuffer slots.
pub(crate) fn console_framebuffer(addr: u64, size: u64) -> Option<u64> {
    const BASE: u64 = 0xFFFF_FFFF_C800_0000;
    let offset = addr & 4095;
    let span = size.checked_add(offset)?;
    if addr == 0 || size == 0 || addr.checked_add(size).is_none() {
        return None;
    }
    if addr >= 0xFFFF_8000_0000_0000 {
        return Some(addr); // Already a kernel mapping (e.g. VirtIO).
    }
    if span > 128 * 1024 * 1024 {
        return None;
    }
    let flags = PAGE_PRESENT | PAGE_WRITABLE | PAGE_PWT | PTE_VRAM | page_nx_flag();
    for off in (0..span).step_by(FRAME_SIZE) {
        let va = VirtAddr::new(BASE + off);
        let pa = PhysAddr::new(addr - offset + off);
        let saved = lock_page_table_mutation();
        let ok = read_pte(va) == 0 && map_page_locked(va, pa, flags);
        unlock_page_table_mutation(saved);
        if !ok {
            return None;
        }
    }
    Some(BASE + offset)
}

/// Identity-map the linear framebuffer region `[fb_addr, fb_addr+fb_size)` into
/// the CURRENT (kernel) page tables, write-combining (PAT1 via PAGE_PWT), exactly
/// like the boot-time framebuffer map in `init()`.
///
/// MUST be called whenever a GPU `set_mode` enlarges the framebuffer (e.g. the
/// boot-time switch from the UEFI GOP resolution to a taller native mode). The
/// boot map only covers `pitch*height` of the INITIAL GOP mode; without this,
/// drawing the taller mode's lower rows hits unmapped pages → garbage pixels in
/// the bottom of the screen, then a fatal kernel #PF (the "bottom third + hang"
/// boot bug introduced by the UEFI switch). Idempotent: re-mapping already-mapped
/// pages just rewrites the same leaf PTE.
///
/// Must run with the kernel page tables active (it mutates the lower-half FB
/// identity map via the recursive mapping of the current PML4).
pub fn map_framebuffer_region(fb_addr: u64, fb_size: u64) -> bool {
    if fb_addr == 0 || fb_size == 0 {
        return false;
    }
    let fb_start = fb_addr & !0xFFF;
    let fb_end = match fb_addr.checked_add(fb_size) {
        Some(end) => (end + 0xFFF) & !0xFFF,
        None => return false,
    };
    let mut addr = fb_start;
    while addr < fb_end {
        if !map_page(
            VirtAddr::new(addr),
            PhysAddr::new(addr),
            PAGE_PRESENT | PAGE_WRITABLE | PAGE_PWT,
        ) {
            crate::serial_println!(
                "map_framebuffer_region: map_page failed at {:#x} (fb {:#x}+{:#x})",
                addr,
                fb_addr,
                fb_size
            );
            return false;
        }
        addr += FRAME_SIZE as u64;
    }
    true
}

/// Clear an allocator-owned RAM frame before publishing its user mapping.
/// The permanent kernel alias works in every process. A shared temporary PTE
/// required two page-table mutations and a global lock whose holder could be
/// preempted by a fault or a thread waiting for that very same lock.
pub fn zero_frame(phys: PhysAddr) -> bool {
    let Some(ptr) = physmap::phys_to_virt(phys) else {
        return false;
    };
    unsafe { core::ptr::write_bytes(ptr, 0, FRAME_SIZE) };
    true
}

/// Mirror bytes already committed to disk through the direct map. This
/// leaves the user PTE's permissions and dirty bit intact. The caller
/// holds the mapping registry lock for the lifetime of this lookup.
pub(super) fn mirror_shared_page(addr: u64, data: &[u8]) {
    let off = (addr & 4095) as usize;
    if data.len() > FRAME_SIZE - off { return; }
    let saved = lock_page_table_mutation();
    let pte = read_pte(VirtAddr::new(addr));
    let required = PAGE_PRESENT | PAGE_USER | PTE_SHARED;
    if pte & (required | PTE_BORROWED | PTE_COW) == required {
        if let Some(ptr) = physmap::phys_to_virt(PhysAddr::new(pte & ADDR_MASK)) {
            unsafe { core::ptr::copy_nonoverlapping(data.as_ptr(), ptr.add(off), data.len()) };
        }
    }
    unlock_page_table_mutation(saved);
}

/// Remove a tracked private anonymous page. None, and nothing changed, if
/// there is a page that is not private.
pub(super) fn take_private_page(virt: VirtAddr) -> Option<u64> {
    let saved = lock_page_table_mutation();
    let pte = read_pte(virt);
    let private = pte & PAGE_PRESENT == 0
        || (pte & (PAGE_USER | PTE_USER_NONE) != 0 && pte & (PTE_SHARED | PTE_BORROWED) == 0);
    unlock_page_table_mutation(saved);
    // The registry of mappings, which the caller holds, keeps a private page
    // private.
    private.then(|| if pte == 0 { 0 } else { take_page(virt) })
}

/// Unmap a single 4K page.
pub fn unmap_page(virt: VirtAddr) {
    let _ = take_page(virt);
}

/// From now on every use of a null pointer in the kernel is a fault. The lowest
/// page belongs to the identity map, whose tables all processes share.
pub fn guard_null() {
    unmap_page(VirtAddr::new(0));
    crate::arch::x86::smp::tlb_shootdown_full();
}

/// Return the PTE actually removed while holding the same lock as fork and
/// CoW faults. A read_pte() before unmap could refer to a different frame.
pub fn take_page(virt: VirtAddr) -> u64 {
    take_page_and_next(virt).0
}

/// Remove one 4 KiB leaf and return the next address that might have a
/// leaf. A sparse reservation may have entire missing subtrees. Observe
/// the gap under the same lock as leaf removal so a range walk never
/// skips an existing 4 KiB table based on an unlocked probe.
pub(crate) fn take_page_and_next(virt: VirtAddr) -> (u64, u64) {
    let next = |shift: u32| (virt.as_u64() | ((1u64 << shift) - 1)).wrapping_add(1);
    let saved_flags = lock_page_table_mutation();
    let pml4i = virt.pml4_index();
    let pdpti = virt.pdpt_index();
    let pdi = virt.pd_index();
    let pti = virt.pt_index();

    unsafe {
        // Check PML4
        let pml4_ptr = RECURSIVE_PML4_BASE as *mut u64;
        let pml4e = pml4_ptr.add(pml4i).read_volatile();
        if pml4e & PAGE_PRESENT == 0 {
            unlock_page_table_mutation(saved_flags);
            return (0, next(39));
        }

        // Check PDPT
        let pdpt_ptr = recursive_pdpt_base(virt) as *mut u64;
        let pdpte = pdpt_ptr.add(pdpti).read_volatile();
        if pdpte & (PAGE_PRESENT | PAGE_HUGE) != PAGE_PRESENT {
            unlock_page_table_mutation(saved_flags);
            return (0, next(30));
        }

        // Check PD
        let pd_ptr = recursive_pd_base(virt) as *mut u64;
        if virt.as_u64() < 1 << 47 {
            blocks::split_slot(pd_ptr.add(pdi), virt);
        }
        let pde = pd_ptr.add(pdi).read_volatile();
        if pde & (PAGE_PRESENT | PAGE_HUGE) != PAGE_PRESENT {
            unlock_page_table_mutation(saved_flags);
            return (0, next(21));
        }

        // Clear PTE
        let pt_ptr = recursive_pt_base(virt) as *mut u64;
        let pte = pt_ptr.add(pti).read_volatile();
        pt_ptr.add(pti).write_volatile(0);

        asm!("invlpg [{}]", in(reg) virt.as_u64(), options(nostack, preserves_flags));
        unlock_page_table_mutation(saved_flags);
        (pte, next(12))
    }
}

#[inline]
unsafe fn table_is_zero(table: *mut u64) -> bool {
    for i in 0..ENTRIES_PER_TABLE {
        if table.add(i).read_volatile() != 0 {
            return false;
        }
    }
    true
}

/// Reclaim empty user page-table pages after a range has been unmapped.
///
/// `unmap_page()` clears leaf PTEs only. Large mmap/munmap bursts can otherwise
/// keep one empty PT page around per 2 MiB of address space, which is exactly the
/// leak pattern kstress reports as 96 pages after a 192 MiB mmap cycle.
pub(crate) fn reclaim_empty_user_tables(start: VirtAddr, size: u64, shared: bool) {
    if size == 0 {
        return;
    }

    const PT_SPAN: u64 = (FRAME_SIZE * ENTRIES_PER_TABLE) as u64;
    const BATCH: usize = 16;
    let end = start.as_u64().saturating_add(size).min(1 << 47);
    let mut addr = start.as_u64() & !(PT_SPAN - 1);
    let mut pending = [PhysAddr::new(0); BATCH * 3];
    while addr < end {
        let limit = end.min(addr + BATCH as u64 * PT_SPAN);
        let count = detach_empty_tables(addr, limit, &mut pending);
        // Keep detached paging structures alive until remote walkers
        // have stopped using them. Never wait for an IPI under the
        // page-table lock. The last flush also covers removed leaves.
        if (shared || pcid_enabled()) && (count != 0 || limit == end) {
            flush_user_translations();
        }
        let mut batch = physical::FrameRelease::new();
        for &frame in &pending[..count] {
            batch.push(frame);
        }
        addr = limit;
    }
}

/// How many ranges `finish_release` takes at once.
pub(crate) const RELEASE_RANGES: usize = 32;

/// The pages of these ranges were removed. Take out page tables that are empty
/// now, then tell all processors once. A range lies in two page tables at most.
pub(crate) fn finish_release(ranges: &[(u64, u64)]) {
    const PT_SPAN: u64 = (FRAME_SIZE * ENTRIES_PER_TABLE) as u64;
    // The tables of three levels.
    let mut tables = [PhysAddr::new(0); RELEASE_RANGES * 2 * 3];
    let mut count = 0;
    for &(start, end) in ranges {
        count += detach_empty_tables(start & !(PT_SPAN - 1), end, &mut tables[count..]);
    }
    flush_user_translations();
    let mut batch = physical::FrameRelease::new();
    for &frame in &tables[..count] {
        batch.push(frame);
    }
}

fn detach_empty_tables(mut addr: u64, end_addr: u64, pending: &mut [PhysAddr]) -> usize {
    const PT_SPAN: u64 = (FRAME_SIZE * ENTRIES_PER_TABLE) as u64;
    let mut count = 0;
    let saved_flags = lock_page_table_mutation();
    unsafe {
        while addr < end_addr {
            let virt = VirtAddr::new(addr);
            let pml4i = virt.pml4_index();
            let pdpti = virt.pdpt_index();
            let pdi = virt.pd_index();

            let pml4_ptr = RECURSIVE_PML4_BASE as *mut u64;
            let pml4e = pml4_ptr.add(pml4i).read_volatile();
            if pml4e & PAGE_PRESENT == 0 {
                addr += PT_SPAN;
                continue;
            }

            let pdpt_ptr = recursive_pdpt_base(virt) as *mut u64;
            let pdpte = pdpt_ptr.add(pdpti).read_volatile();
            if pdpte & (PAGE_PRESENT | PAGE_HUGE) != PAGE_PRESENT {
                addr += PT_SPAN;
                continue;
            }

            let pd_ptr = recursive_pd_base(virt) as *mut u64;
            let pde = pd_ptr.add(pdi).read_volatile();
            if pde & (PAGE_PRESENT | PAGE_HUGE) == PAGE_PRESENT {
                let pt_ptr = recursive_pt_base(virt) as *mut u64;
                if table_is_zero(pt_ptr) {
                    pd_ptr.add(pdi).write_volatile(0);
                    asm!("invlpg [{}]", in(reg) recursive_pt_base(virt), options(nostack, preserves_flags));
                    pending[count] = PhysAddr::new(pde & ADDR_MASK);
                    count += 1;
                }
            }

            let pdpte_after = pdpt_ptr.add(pdpti).read_volatile();
            if pdpte_after & PAGE_PRESENT != 0 && table_is_zero(pd_ptr) {
                pdpt_ptr.add(pdpti).write_volatile(0);
                asm!("invlpg [{}]", in(reg) recursive_pd_base(virt), options(nostack, preserves_flags));
                pending[count] = PhysAddr::new(pdpte_after & ADDR_MASK);
                count += 1;
            }

            let pml4e_after = pml4_ptr.add(pml4i).read_volatile();
            if pml4e_after & PAGE_PRESENT != 0 && table_is_zero(pdpt_ptr) {
                pml4_ptr.add(pml4i).write_volatile(0);
                asm!("invlpg [{}]", in(reg) recursive_pdpt_base(virt), options(nostack, preserves_flags));
                pending[count] = PhysAddr::new(pml4e_after & ADDR_MASK);
                count += 1;
            }

            addr += PT_SPAN;
        }
    }

    if count != 0 {
        detached::announce();
    }
    unlock_page_table_mutation(saved_flags);
    count
}

/// Check if a virtual address is mapped in the current page directory.
/// Walks the 4-level page table via recursive mapping.
pub fn is_page_mapped(virt: VirtAddr) -> bool {
    if let Some((entry, _, _)) = user_walk(virt) {
        return entry & PAGE_PRESENT != 0;
    }
    let pml4i = virt.pml4_index();
    let pdpti = virt.pdpt_index();
    let pdi = virt.pd_index();
    let pti = virt.pt_index();

    unsafe {
        let pml4_ptr = RECURSIVE_PML4_BASE as *const u64;
        let pml4e = pml4_ptr.add(pml4i).read_volatile();
        if pml4e & PAGE_PRESENT == 0 {
            return false;
        }

        let pdpt_ptr = recursive_pdpt_base(virt) as *const u64;
        let pdpte = pdpt_ptr.add(pdpti).read_volatile();
        if pdpte & PAGE_PRESENT == 0 {
            return false;
        }
        if pdpte & PAGE_HUGE != 0 {
            return true;
        }

        let pd_ptr = recursive_pd_base(virt) as *const u64;
        let pde = pd_ptr.add(pdi).read_volatile();
        if pde & PAGE_PRESENT == 0 {
            return false;
        }
        if pde & PAGE_HUGE != 0 {
            return true;
        }

        let pt_ptr = recursive_pt_base(virt) as *const u64;
        let pte = pt_ptr.add(pti).read_volatile();
        pte & PAGE_PRESENT != 0
    }
}

/// Count resident user leaves over a page-aligned range in the active
/// address space. Skip missing subtrees and release the mutation lock
/// after at most one page table. Never materialize pages for accounting.
pub(crate) fn current_resident_pages(mut start: u64, end: u64) -> u64 {
    let end = end.min(1 << 47);
    let mut pages = 0;
    while start < end {
        let saved = lock_page_table_mutation();
        let mut entry = current_cr3();
        let mut step = 21;
        for shift in [39, 30, 21, 12] {
            step = shift.max(21);
            let Some(table) = physmap::phys_to_virt(PhysAddr::new(entry & ADDR_MASK)) else {
                break;
            };
            let table = table.cast::<u64>();
            let index = ((start >> shift) & 511) as usize;
            if shift == 12 {
                let count = (ENTRIES_PER_TABLE - index).min(((end - start) >> 12) as usize);
                for i in index..index + count {
                    // SAFETY: active page tables are stable under the mutation lock.
                    let pte = unsafe { table.add(i).read_volatile() };
                    if pte & (PAGE_PRESENT | PTE_PRIVATE_DEVICE) == PAGE_PRESENT
                        && pte & (PAGE_USER | PTE_USER_NONE) != 0
                    {
                        pages += 1;
                    }
                }
                break;
            }
            // SAFETY: the upper indices are limited to one page of entries.
            entry = unsafe { table.add(index).read_volatile() };
            if shift == 21 && blocks::is_block(entry) {
                pages += ((start | (blocks::SIZE - 1)) + 1).min(end) - start >> 12;
            }
            if entry & (PAGE_PRESENT | PAGE_USER | PAGE_HUGE) != PAGE_PRESENT | PAGE_USER {
                break;
            }
        }
        unlock_page_table_mutation(saved);
        start = ((start >> step) + 1) << step;
    }
    pages
}

/// Return the first occupied page at or after a user address in the
/// current address space. Skip missing page-table subtrees. Non-present
/// software entries (e.g. swapped pages) also terminate a free interval.
pub(crate) fn first_occupied_user_page(mut page: u64, limit: u64) -> u64 {
    let limit = limit.min(1 << 47);
    while page < limit {
        let saved = lock_page_table_mutation();
        // Bound each critical section even for sparse, fragmented tables.
        for _ in 0..128 {
            let va = VirtAddr::new(page);
            let mut entry = current_cr3();
            let mut step = 0;
            let indices = [va.pml4_index(), va.pdpt_index(), va.pd_index(), va.pt_index()];
            for (level, index) in indices.into_iter().enumerate() {
                let Some(table) = physmap::phys_to_virt(PhysAddr::new(entry & ADDR_MASK)) else {
                    break;
                };
                // SAFETY: the active tree is stable under PAGE_TABLE_LOCK.
                entry = unsafe { (table as *const u64).add(index).read_volatile() };
                if entry == 0 {
                    step = 1u64 << (39 - 9 * level);
                    break;
                }
                if entry & (PAGE_USER | PAGE_PRESENT) != PAGE_USER | PAGE_PRESENT
                    || entry & PAGE_HUGE != 0
                {
                    break;
                }
            }
            if step == 0 {
                unlock_page_table_mutation(saved);
                return page;
            }
            page = ((page | (step - 1)) + 1).min(limit);
            if page == limit {
                break;
            }
        }
        unlock_page_table_mutation(saved);
    }
    page
}

// Caller holds PAGE_TABLE_LOCK. Return the effective permissions across
// all levels along with the direct-map pointer for one resident user word.
fn resident_user_word(addr: u64) -> Option<(*mut u8, bool, bool)> {
    if addr >= 1 << 47 || addr & 3 != 0 {
        return None;
    }
    let va = VirtAddr::new(addr);
    let mut writable = true;
    let mut nx = false;
    let mut entry = current_cr3();
    let indices = [va.pml4_index(), va.pdpt_index(), va.pd_index(), va.pt_index()];
    for (level, index) in indices.into_iter().enumerate() {
        let table = physmap::phys_to_virt(PhysAddr::new(entry & ADDR_MASK))?;
        // SAFETY: the active page tables are stable under PAGE_TABLE_LOCK.
        entry = unsafe { (table as *const u64).add(index).read_volatile() };
        if level == 2 && blocks::is_block(entry) {
            entry = blocks::leaf(entry, va.pt_index());
            writable &= entry & PAGE_WRITABLE != 0;
            nx |= entry & PAGE_NX != 0;
            break;
        }
        writable &= entry & PAGE_WRITABLE != 0;
        nx |= entry & PAGE_NX != 0;
        if entry & (PAGE_USER | PAGE_PRESENT) != PAGE_USER | PAGE_PRESENT
            || (level < 3 && entry & PAGE_HUGE != 0)
        {
            return None;
        }
    }
    if entry & PTE_BORROWED != 0 {
        return None;
    }
    let ptr = physmap::phys_to_virt(PhysAddr::new((entry & ADDR_MASK) | (addr & 4095)))?;
    Some((ptr, writable, nx))
}

/// Resolve a PE32 callback under one stable mapping. The resolver is pure
/// and cannot change the user stack. Only a validated first argument can
/// be written, after checking the original return site and destination.
pub(crate) fn resolve_user_callback32(
    pc: u64, sp: u64, resolve: fn(u32, [u32; 4]) -> Option<(u32, u32)>,
) -> Option<u64> {
    let saved = crate::arch::hal::save_and_disable_interrupts();
    for _ in 0..4096 {
        if try_lock_page_tables() {
            let result = (|| {
                let mut words = [0; 4];
                for (i, word) in words.iter_mut().enumerate() {
                    let (ptr, _, true) = resident_user_word(pc + i as u64 * 4)? else { return None };
                    // SAFETY: resident aligned user words, mappings locked.
                    *word = unsafe { ptr.cast::<u32>().read_volatile() };
                }
                let (target, arg) = resolve(pc as u32, words)?;
                let (ret, _, _) = resident_user_word(sp)?;
                let (slot, true, true) = resident_user_word(sp + 4)? else { return None };
                // SAFETY: aligned resident user stack word under the same lock.
                let caller = unsafe { ret.cast::<u32>().read_volatile() };
                for addr in [target, caller] {
                    let (_, false, false) = resident_user_word((addr & !3) as u64)? else { return None };
                }
                // SAFETY: writable, non-executable user word, no remap since validation.
                unsafe { slot.cast::<u32>().write_volatile(arg) };
                Some(target as u64)
            })();
            unlock_page_table_mutation(saved);
            return result;
        }
        core::hint::spin_loop();
    }
    crate::arch::hal::restore_interrupt_state(saved);
    None
}

/// Install a PE32 access-violation frame on a kernel-checked user stack.
/// Never fault pages in from the exception path. Check every slot before
/// the first store, including when the arguments straddle two pages.
pub(crate) fn install_exception_packet32(
    entry: u64,
    sp: u64,
    teb: u64,
    build: impl FnOnce(u64) -> Option<[u32; 5]>,
) -> Option<()> {
    if sp > u32::MAX as u64 - 19 || entry > u32::MAX as u64 {
        return None;
    }
    let saved = crate::arch::hal::save_and_disable_interrupts();
    if !(0..4096).any(|_| {
        if try_lock_page_tables() {
            return true;
        }
        core::hint::spin_loop();
        false
    }) {
        crate::arch::hal::restore_interrupt_state(saved);
        return None;
    }
    let result = (|| {
        let (_, false, false) = resident_user_word(entry & !3)? else { return None };
        let read = |addr| {
            let (ptr, _, _) = resident_user_word(addr)?;
            // SAFETY: resident aligned user word under the page table lock.
            Some(unsafe { ptr.cast::<u32>().read_volatile() })
        };
        let head = u64::from(read(teb)?);
        let words = build(head)?;
        // An empty chain still leaves vectored handlers.
        if head != u64::from(u32::MAX) && !matches!(read(head + 4)?, 65536..=0xffff_fffe) {
            return None;
        }
        let mut slots = [core::ptr::null_mut::<u32>(); 5];
        for (i, slot) in slots.iter_mut().enumerate() {
            let (ptr, true, true) = resident_user_word(sp + i as u64 * 4)? else { return None };
            *slot = ptr.cast();
        }
        for (slot, word) in slots.into_iter().zip(words) {
            // SAFETY: all slots are aligned, resident, writable NX user
            // words. The mapping remains locked through the final store.
            unsafe { slot.write_volatile(word) };
        }
        Some(())
    })();
    unlock_page_table_mutation(saved);
    result
}

/// Best-effort read of an aligned frame-pointer record during fault
/// reporting. Never wait for a lock held by the faulting CPU or resolve a
/// demand page. Read the two words separately in case they straddle pages.
pub(crate) fn try_read_user_frame(bp: u64, width: u64) -> Option<(u64, u64)> {
    if !matches!(width, 4 | 8) || bp % width != 0 || bp > (1u64 << 47) - 2 * width {
        return None;
    }
    let saved = crate::arch::hal::save_and_disable_interrupts();
    if !try_lock_page_tables() {
        crate::arch::hal::restore_interrupt_state(saved);
        return None;
    }
    let read = |addr: u64| -> Option<u64> {
        let (ptr, _, _) = resident_user_word(addr)?;
        // SAFETY: aligned, inside one resident user page, outside device mappings.
        Some(unsafe {
            if width == 4 { (ptr as *const u32).read_volatile() as u64 }
            else { (ptr as *const u64).read_volatile() }
        })
    };
    let pair = read(bp).zip(read(bp + width));
    unlock_page_table_mutation(saved);
    pair
}

/// Read the raw PTE value for a virtual address.
/// Returns 0 if any level of the page table hierarchy is not present.
pub fn read_pte(virt: VirtAddr) -> u64 {
    lookup_pte(virt, 0).0
}

/// Entry of a user address, with its size as a shift and the slot of a 4 KiB
/// entry. A page of a block appears as such an entry without a slot. The other
/// result is what the levels above allow. Reads through the direct map: a
/// recursive address may still lead a processor to an earlier table or block.
/// None before there is a direct map, and for addresses of the kernel.
#[inline(always)]
fn user_walk(virt: VirtAddr) -> Option<(u64, u32, (u64, Option<*mut u64>))> {
    if virt.as_u64() >= 1 << 47 {
        return None;
    }
    let mut entry = current_cr3();
    let mut allowed = !0;
    for (shift, index) in [(39, virt.pml4_index()), (30, virt.pdpt_index()), (21, virt.pd_index())] {
        let table = physmap::phys_to_virt(PhysAddr::new(entry & ADDR_MASK))?.cast::<u64>();
        // SAFETY: page tables of the active address space.
        entry = unsafe { table.add(index).read_volatile() };
        if entry & PAGE_PRESENT == 0 {
            return Some((0, shift, (0, None)));
        }
        if shift < 39 && entry & PAGE_HUGE != 0 {
            if blocks::is_block(entry) {
                return Some((blocks::leaf(entry, virt.pt_index()), 12, (0, None)));
            }
            return Some((entry, shift, (0, None)));
        }
        allowed &= entry;
    }
    let table = physmap::phys_to_virt(PhysAddr::new(entry & ADDR_MASK))?.cast::<u64>();
    let slot = unsafe { table.add(virt.pt_index()) };
    Some((unsafe { slot.read_volatile() }, 12, (allowed, Some(slot))))
}

/// Return the entry and, for an existing 4 KiB table with sufficient
/// ancestor permissions, its slot. Only reuse the slot while continuously
/// holding the page-table mutation lock in the same address space.
#[inline(always)]
fn lookup_pte(virt: VirtAddr, flags: u64) -> (u64, Option<*mut u64>) {
    if let Some((entry, _, (allowed, slot))) = user_walk(virt) {
        let required = flags & (PAGE_USER | PAGE_WRITABLE);
        return (entry, slot.filter(|_| allowed & required == required));
    }
    let pml4i = virt.pml4_index();
    let pdpti = virt.pdpt_index();
    let pdi = virt.pd_index();
    let pti = virt.pt_index();

    unsafe {
        let pml4_ptr = RECURSIVE_PML4_BASE as *const u64;
        let pml4e = pml4_ptr.add(pml4i).read_volatile();
        if pml4e & PAGE_PRESENT == 0 {
            return (0, None);
        }
        let pdpt_ptr = recursive_pdpt_base(virt) as *const u64;
        let pdpte = pdpt_ptr.add(pdpti).read_volatile();
        if pdpte & PAGE_PRESENT == 0 {
            return (0, None);
        }
        if pdpte & PAGE_HUGE != 0 {
            return (pdpte, None);
        }
        let pd_ptr = recursive_pd_base(virt) as *const u64;
        let pde = pd_ptr.add(pdi).read_volatile();
        if pde & PAGE_PRESENT == 0 {
            return (0, None);
        }
        if pde & PAGE_HUGE != 0 {
            return (pde, None);
        }
        let slot = (recursive_pt_base(virt) as *mut u64).add(pti);
        let allowed = pml4e & pdpte & pde;
        let required = flags & (PAGE_USER | PAGE_WRITABLE);
        (slot.read_volatile(), (allowed & required == required).then_some(slot))
    }
}

/// Clear the hardware dirty bit (bit 6) of the leaf PTE for `virt` and
/// invalidate the local TLB entry. Returns the previous dirty state, or
/// `None` when the address is unmapped or covered by a huge-page mapping.
///
/// Callers that clear dirty bits on pages other CPUs may have cached must
/// follow up with a TLB shootdown: a remote TLB entry that still carries
/// D=1 lets that CPU write without re-setting the bit in the PTE.
pub fn clear_pte_dirty(virt: VirtAddr) -> Option<bool> {
    const PAGE_DIRTY: u64 = 1 << 6;
    let pml4i = virt.pml4_index();
    let pdpti = virt.pdpt_index();
    let pdi = virt.pd_index();
    let pti = virt.pt_index();

    unsafe {
        let pml4_ptr = RECURSIVE_PML4_BASE as *const u64;
        if pml4_ptr.add(pml4i).read_volatile() & PAGE_PRESENT == 0 {
            return None;
        }
        let pdpt_ptr = recursive_pdpt_base(virt) as *const u64;
        let pdpte = pdpt_ptr.add(pdpti).read_volatile();
        if pdpte & PAGE_PRESENT == 0 || pdpte & PAGE_HUGE != 0 {
            return None;
        }
        let pd_ptr = recursive_pd_base(virt) as *const u64;
        let pde = pd_ptr.add(pdi).read_volatile();
        if pde & PAGE_PRESENT == 0 || pde & PAGE_HUGE != 0 {
            return None;
        }
        let pt_ptr = recursive_pt_base(virt) as *mut u64;
        let pte = pt_ptr.add(pti).read_volatile();
        if pte & PAGE_PRESENT == 0 {
            return None;
        }
        let was_dirty = pte & PAGE_DIRTY != 0;
        if was_dirty {
            pt_ptr.add(pti).write_volatile(pte & !PAGE_DIRTY);
            core::arch::asm!("invlpg [{}]", in(reg) virt.as_u64(), options(nostack, preserves_flags));
        }
        Some(was_dirty)
    }
}

/// Read the dirty state of the leaf PTE for `virt` without modifying it.
/// Returns `None` when the address is unmapped or huge-page mapped.
pub fn pte_is_dirty(virt: VirtAddr) -> Option<bool> {
    const PAGE_DIRTY: u64 = 1 << 6;
    let pte = read_pte(virt);
    if pte & PAGE_PRESENT == 0 || pte & PAGE_HUGE != 0 {
        return None;
    }
    Some(pte & PAGE_DIRTY != 0)
}

/// Translate a virtual address to its physical address using the current page tables.
///
/// Uses the recursive mapping (PML4[510]) to read the leaf PTE.
/// Returns `None` if the address is not mapped (any intermediate table absent,
/// or the PTE itself not present).
///
/// The page offset is preserved: `phys = (pte & ADDR_MASK) | (virt & 0xFFF)`.
pub fn virt_to_phys(virt: VirtAddr) -> Option<u64> {
    if let Some((entry, shift, _)) = user_walk(virt) {
        let inside = (1u64 << shift) - 1;
        // A card's window may hold another program's memory later. Nobody
        // who notes addresses, such as a disk or a guest, may keep its own.
        return (entry & (PAGE_PRESENT | PTE_PRIVATE_DEVICE) == PAGE_PRESENT).then_some(entry & ADDR_MASK & !inside | virt.as_u64() & inside);
    }
    let pml4i = virt.pml4_index();
    let pdpti = virt.pdpt_index();
    let pdi = virt.pd_index();
    let pti = virt.pt_index();
    let v = virt.as_u64();

    unsafe {
        let pml4_ptr = RECURSIVE_PML4_BASE as *const u64;
        if pml4_ptr.add(pml4i).read_volatile() & PAGE_PRESENT == 0 {
            return None;
        }

        let pdpt_ptr = recursive_pdpt_base(virt) as *const u64;
        let pdpte = pdpt_ptr.add(pdpti).read_volatile();
        if pdpte & PAGE_PRESENT == 0 {
            return None;
        }
        if pdpte & PAGE_HUGE != 0 {
            return Some((pdpte & ADDR_MASK_1G) | (v & 0x3FFF_FFFF));
        }

        let pd_ptr = recursive_pd_base(virt) as *const u64;
        let pde = pd_ptr.add(pdi).read_volatile();
        if pde & PAGE_PRESENT == 0 {
            return None;
        }
        if pde & PAGE_HUGE != 0 {
            return Some((pde & ADDR_MASK_2M) | (v & 0x1F_FFFF));
        }

        let pt_ptr = recursive_pt_base(virt) as *const u64;
        let pte = pt_ptr.add(pti).read_volatile();
        if pte & PAGE_PRESENT == 0 {
            return None;
        }
        Some((pte & ADDR_MASK) | (v & 0xFFF))
    }
}

/// Mark a kernel heap page as a guard page (not-present, access causes #PF).
///
/// Clears `PAGE_PRESENT` and sets `PTE_GUARD` in the leaf PTE.  The physical
/// address is preserved so [`restore_guard_page`] can re-enable access.
///
/// Used to protect the bottom page of each kernel thread stack: a stack
/// overflow that steps below the canary will fault here instead of silently
/// corrupting adjacent heap data.
///
/// **Must only be called for pages that are already mapped in the current
/// (kernel) page table.**  Call [`restore_guard_page`] before the underlying
/// `Box` allocation is freed.
pub fn set_guard_page(virt: VirtAddr) {
    let pml4i = virt.pml4_index();
    let pdpti = virt.pdpt_index();
    let pdi = virt.pd_index();
    let pti = virt.pt_index();

    unsafe {
        // All intermediate levels must be present
        let pml4_ptr = RECURSIVE_PML4_BASE as *const u64;
        if pml4_ptr.add(pml4i).read_volatile() & PAGE_PRESENT == 0 {
            return;
        }
        let pdpt_ptr = recursive_pdpt_base(virt) as *const u64;
        if pdpt_ptr.add(pdpti).read_volatile() & PAGE_PRESENT == 0 {
            return;
        }
        let pd_ptr = recursive_pd_base(virt) as *const u64;
        if pd_ptr.add(pdi).read_volatile() & PAGE_PRESENT == 0 {
            return;
        }

        let pt_ptr = recursive_pt_base(virt) as *mut u64;
        let pte = pt_ptr.add(pti).read_volatile();
        // Keep physical address + all other flags; clear PRESENT, set GUARD marker
        let new_pte = (pte & !PAGE_PRESENT) | PTE_GUARD;
        pt_ptr.add(pti).write_volatile(new_pte);
        asm!("invlpg [{}]", in(reg) virt.as_u64(), options(nostack, preserves_flags));
    }
    // No remote shootdown here: guard pages are used only for private kernel
    // thread stacks. The creating CPU has already invalidated its own TLB via
    // `invlpg`, and no other CPU can legally have a live translation for a
    // stack page that has never run there yet. A global shootdown from this
    // path is especially dangerous because stack destruction happens from the
    // scheduler reap path with IF=0.
}

/// Restore a guard page to accessible (present + writable).
///
/// Only acts if `PTE_GUARD` is set in the leaf PTE.  Must be called before
/// the underlying `Box` allocation is freed so the heap allocator can safely
/// write its in-band free-list header at the start of the freed region.
pub fn restore_guard_page(virt: VirtAddr) {
    let pml4i = virt.pml4_index();
    let pdpti = virt.pdpt_index();
    let pdi = virt.pd_index();
    let pti = virt.pt_index();

    unsafe {
        let pml4_ptr = RECURSIVE_PML4_BASE as *const u64;
        if pml4_ptr.add(pml4i).read_volatile() & PAGE_PRESENT == 0 {
            return;
        }
        let pdpt_ptr = recursive_pdpt_base(virt) as *const u64;
        if pdpt_ptr.add(pdpti).read_volatile() & PAGE_PRESENT == 0 {
            return;
        }
        let pd_ptr = recursive_pd_base(virt) as *const u64;
        if pd_ptr.add(pdi).read_volatile() & PAGE_PRESENT == 0 {
            return;
        }

        let pt_ptr = recursive_pt_base(virt) as *mut u64;
        let pte = pt_ptr.add(pti).read_volatile();
        if pte & PTE_GUARD == 0 {
            return; // Not a guard page — nothing to restore
        }
        // Re-enable present + writable; clear guard marker
        let new_pte = (pte | PAGE_PRESENT | PAGE_WRITABLE) & !PTE_GUARD;
        pt_ptr.add(pti).write_volatile(new_pte);
        asm!("invlpg [{}]", in(reg) virt.as_u64(), options(nostack, preserves_flags));
    }
    // No remote shootdown here: this path only restores the bottom page of a
    // dead kernel thread's private stack so the heap can free it. Reap happens
    // after ensuring no CPU still runs on that stack, and often with IF=0, so
    // forcing a global IPI-based flush here creates deadlock risk for no gain.
}

/// Get the kernel PML4's physical address.
pub fn kernel_cr3() -> u64 {
    unsafe { PML4_PHYS }
}

/// Alias of `kernel_cr3()` used by physmap initialisation. Named
/// after what it returns rather than the CR3 register so the
/// physmap module reads naturally without thinking about x86
/// register names.
pub fn kernel_pml4_phys() -> u64 {
    unsafe { PML4_PHYS }
}

#[cfg(target_arch = "x86_64")]
pub fn kernel_phys_offset() -> u64 {
    KERNEL_PHYS_OFFSET.load(Ordering::Acquire)
}

#[inline]
fn read_table_entry_phys(table_phys: u64, index: usize) -> u64 {
    let table =
        physmap::phys_to_virt_or_identity(PhysAddr::new(table_phys & ADDR_MASK)) as *const u64;
    unsafe { table.add(index).read_volatile() }
}

/// Return the kernel-owned low identity PDE used by native anyOS tasks.
///
/// Linux/LXE and Windows tasks intentionally have no low identity window; their
/// low user mappings can live in the same PD[0..31] range and must be reclaimed
/// as ordinary user pages on process exit.
fn kernel_low_identity_pde(pdi: usize) -> Option<u64> {
    if pdi >= 32 {
        return None;
    }

    let kernel_pml4 = unsafe { PML4_PHYS };
    if kernel_pml4 == 0 {
        return None;
    }

    let pml4e = read_table_entry_phys(kernel_pml4, 0);
    if pml4e & PAGE_PRESENT == 0 {
        return None;
    }

    let pdpte = read_table_entry_phys(pml4e & ADDR_MASK, 0);
    if pdpte & PAGE_PRESENT == 0 || pdpte & PAGE_HUGE != 0 {
        return None;
    }

    let pde = read_table_entry_phys(pdpte & ADDR_MASK, pdi);
    if pde & PAGE_PRESENT == 0 || pde & PAGE_HUGE != 0 {
        return None;
    }

    Some(pde)
}

fn is_kernel_low_identity_pde(pml4i: usize, pdpti: usize, pdi: usize, pde: u64) -> bool {
    if pml4i != 0 || pdpti != 0 || pde & PAGE_PRESENT == 0 || pde & PAGE_HUGE != 0 {
        return false;
    }

    match kernel_low_identity_pde(pdi) {
        Some(kernel_pde) => (pde & ADDR_MASK) == (kernel_pde & ADDR_MASK),
        None => false,
    }
}

/// Get the current page table root physical address (CR3).
pub fn current_cr3() -> u64 {
    let cr3: u64;
    unsafe {
        asm!("mov {}, cr3", out(reg) cr3);
    }
    cr3
}

/// Lock protecting the fixed temp virtual addresses (0xBFF0_0000–0xBFF0_2000)
/// used by `create_user_page_directory`.  Two CPUs calling fork/exec concurrently
/// would otherwise map the same virtual addresses to different physical frames,
/// then one CPU unmaps while the other is still writing → SIGSEGV (CR2 ≈ 0xBFF0_xxxx).
static CREATE_USER_PD_LOCK: core::sync::atomic::AtomicBool =
    core::sync::atomic::AtomicBool::new(false);

/// Create a new PML4 for a user process.
/// Clones all kernel-space PML4 entries (256-511) from the current PML4.
/// User-space entries (0-255) are left empty for per-process mappings.
/// PML4[510] is set to the NEW PML4's own address for recursive mapping.
/// Returns the physical address of the new PML4.
pub fn create_user_page_directory() -> Option<PhysAddr> {
    create_user_page_directory_inner(true)
}

/// Create a user PML4 without the low identity-map compatibility window.
///
/// This is used by lxe/Linux processes so classic Linux ET_EXEC mappings
/// around 0x400000 can be installed as normal user pages.
pub fn create_user_page_directory_no_low_identity() -> Option<PhysAddr> {
    create_user_page_directory_inner(false)
}

fn create_user_page_directory_inner(map_low_identity: bool) -> Option<PhysAddr> {
    let new_pml4_phys = physical::alloc_frame_with(physical::FrameAllocPolicy::Any)?;
    let new_pdpt_phys = if map_low_identity {
        Some(physical::alloc_frame_with(physical::FrameAllocPolicy::Any)?) // PDPT for PML4[0]
    } else {
        None
    };
    let new_pd_phys = if map_low_identity {
        Some(physical::alloc_frame_with(physical::FrameAllocPolicy::Any)?) // PD for PML4[0]→PDPT[0]
    } else {
        None
    };

    // Temp virtual addresses to write into the new page tables.
    // MUST be outside the heap range to avoid
    // clobbering heap page mappings when unmapping these temp pages.
    let temp_pml4 = VirtAddr::new(0xFFFF_FFFF_BFF0_0000);
    let temp_pdpt = VirtAddr::new(0xFFFF_FFFF_BFF0_1000);
    let temp_pd = VirtAddr::new(0xFFFF_FFFF_BFF0_2000);

    // Serialize access to the three fixed temp virtual addresses above.
    // Two CPUs entering here concurrently (e.g. concurrent fork + exec) would
    // both map the SAME virtual addresses to DIFFERENT physical frames, then
    // one would unmap while the other is still writing → page fault.
    while CREATE_USER_PD_LOCK
        .compare_exchange_weak(
            false,
            true,
            core::sync::atomic::Ordering::Acquire,
            core::sync::atomic::Ordering::Relaxed,
        )
        .is_err()
    {
        core::hint::spin_loop();
    }

    map_page(temp_pml4, new_pml4_phys, PAGE_WRITABLE);
    if let Some(pdpt) = new_pdpt_phys {
        map_page(temp_pdpt, pdpt, PAGE_WRITABLE);
    }
    if let Some(pd) = new_pd_phys {
        map_page(temp_pd, pd, PAGE_WRITABLE);
    }

    let new_pml4 = temp_pml4.as_u64() as *mut u64;
    let new_pdpt_ptr = temp_pdpt.as_u64() as *mut u64;
    let new_pd_ptr = temp_pd.as_u64() as *mut u64;
    let cur_pml4 = RECURSIVE_PML4_BASE as *const u64;

    unsafe {
        if let (Some(pdpt), Some(pd)) = (new_pdpt_phys, new_pd_phys) {
            // Zero the new PDPT and PD
            for i in 0..ENTRIES_PER_TABLE {
                new_pdpt_ptr.add(i).write_volatile(0);
                new_pd_ptr.add(i).write_volatile(0);
            }

            // Copy only the real kernel-owned low identity PDEs. Looking at the
            // current address space is wrong when a Linux/LXE task creates a
            // native child: its low user mappings are not the compatibility map.
            for i in 0..32 {
                if let Some(pde) = kernel_low_identity_pde(i) {
                    new_pd_ptr.add(i).write_volatile(pde);
                }
            }

            // Wire PDPT[0] -> new PD (PAGE_USER so user program pages in PD[64+] work)
            new_pdpt_ptr.write_volatile(pd.as_u64() | PAGE_PRESENT | PAGE_WRITABLE | PAGE_USER);

            // Wire PML4[0] -> new PDPT (PAGE_USER for same reason)
            new_pml4.write_volatile(pdpt.as_u64() | PAGE_PRESENT | PAGE_WRITABLE | PAGE_USER);
        } else {
            new_pml4.write_volatile(0);
        }

        // Clear remaining user-space entries (1-255)
        for i in 1..256 {
            new_pml4.add(i).write_volatile(0);
        }

        // Copy kernel-space entries (256-511) from current PML4.
        // Skip 510 (recursive mapping) — we'll set it to point to the new PML4.
        for i in 256..ENTRIES_PER_TABLE {
            if i == RECURSIVE_INDEX {
                continue;
            }
            new_pml4
                .add(i)
                .write_volatile(cur_pml4.add(i).read_volatile());
        }

        // PML4[510]: recursive mapping points to the NEW PML4 itself
        new_pml4
            .add(RECURSIVE_INDEX)
            .write_volatile(new_pml4_phys.as_u64() | PAGE_PRESENT | PAGE_WRITABLE);
    }

    // Unmap temp pages
    unmap_page(temp_pml4);
    if new_pdpt_phys.is_some() {
        unmap_page(temp_pdpt);
    }
    if new_pd_phys.is_some() {
        unmap_page(temp_pd);
    }

    CREATE_USER_PD_LOCK.store(false, core::sync::atomic::Ordering::Release);

    Some(new_pml4_phys)
}

// =============================================================================
// Copy-on-write fork support
// =============================================================================

/// Present, user-owned frame shared by fork. Bit 10 is also used for guard
/// pages, but only on non-present entries.
pub const PTE_COW: u64 = 1 << 10;
/// A CoW reference whose immutable frame may be listed in the weak
/// private-file index. Never transfer this bit onto a writable copy.
const PTE_FILE_COW: u64 = 1 << 55;
pub(crate) mod device_pages;
pub(crate) mod file_cow;
mod forking;
pub use forking::{ForkGate, LayoutChange};
pub(crate) use forking::is_forking;
pub(crate) mod debug_access;
pub(crate) mod foreign;
pub(crate) mod blocks;
pub(crate) mod shared_dirty;
mod small;
/// A genuinely read-only user mapping (for example ELF text). Share and
/// account it like writable data but never grant it write access on a fault.
const PTE_COW_READONLY: u64 = 1 << 11;

/// A new private copy that other CPUs may not know yet: they can still read
/// the old frame through their TLBs. A write must wait until they have
/// dropped it, or a thread could miss what another one has just written.
/// Used with PTE_COW and one reference. Whoever faults here flushes as well,
/// since the thread that made the copy can be killed before it finishes.
const PTE_COW_SETTLING: u64 = 1 << 58;

/// Software bit 52 in a 4 KiB leaf. A shared Linux mapping remains
/// writable across fork. Combined with BORROWED it identifies SHM whose
/// lifetime is managed by the IPC registry, independently of page refs.
pub const PTE_SHARED: u64 = 1 << 52;
/// A writable private user mapping with a second-stage translation. Keep
/// reference accounting until unmap, but never inherit a writable alias.
pub(crate) const PTE_GUEST_RAM: u64 = 1 << 57;

/// Each populated arena has a pinned byte per frame. Zero means the
/// original owner has never shared this page. Saturation uses eager copy.
const COW_REFCOUNT_MAX: u8 = 250;

fn cow_slot(phys: u64) -> Option<&'static core::sync::atomic::AtomicU8> {
    physical::cow_slot((phys / FRAME_SIZE as u64) as usize)
}

/// Fork: account one more CoW reference for `phys`. A frame entering CoW for
/// the first time gets count 2 (parent + child). Returns false when the frame
/// cannot be CoW-shared (no table, frame outside table, count saturated) —
/// the caller must eager-copy instead.
fn cow_refcount_inc_for_fork(phys: u64) -> bool {
    let Some(slot) = cow_slot(phys) else {
        return false;
    };
    slot.fetch_update(Ordering::AcqRel, Ordering::Acquire, |c| {
        if c >= COW_REFCOUNT_MAX {
            None
        } else if c == 0 {
            Some(2)
        } else {
            Some(c + 1)
        }
    })
    .is_ok()
}

/// Drop one CoW reference for `phys`. Returns true when the caller now owns
/// the frame exclusively and is responsible for freeing (unmap/destroy) or
/// claiming (fault path) it.
fn cow_refcount_release(phys: u64) -> bool {
    let Some(slot) = cow_slot(phys) else {
        return true; // not tracked — treat as exclusively owned
    };
    match slot.fetch_update(Ordering::AcqRel, Ordering::Acquire, |c| {
        if c == 0 {
            None // not CoW — caller owns it
        } else {
            Some(c - 1)
        }
    }) {
        Err(_) => true,       // count was 0: plain private frame
        Ok(old) => old <= 1,  // released the last reference
    }
}

/// Keep the same writable physical frame in both translation layers.
/// Only accept tracked anonymous or shared Linux mappings. Reject device
/// and borrowed pages even when their user PTE happens to be writable: their
/// owner frees them without looking at the references, so a guest would keep
/// pages that belong to someone else by then.
pub(crate) fn pin_guest_page(pd: PhysAddr, addr: u64) -> Option<PhysAddr> {
    if !addr.is_multiple_of(4096) || addr >= 1 << 47 { return None; }
    let virt = VirtAddr::new(addr);
    if read_pte(virt) & PAGE_PRESENT == 0 && !handle_user_mmap_demand_page(addr) {
        return None;
    }
    let mut result = None;
    use crate::task::abi::AbiPersonality::{AnyOs, WindowsI386, WindowsX86_64};
    let own_table = matches!(crate::task::scheduler::current_thread_abi(), AnyOs | WindowsI386 | WindowsX86_64);
    super::vma::with_area(pd, addr, |maps, reserved| {
        let i = maps.regions.partition_point(|m| m.end <= addr);
        let shared = match maps.regions.get(i).filter(|m| m.start <= addr) {
            Some(m) => {
                if m.prot & 2 == 0 || !m.shared && m.is_file() {
                    return;
                }
                Some(m.shared)
            }
            // Native and Windows programs: the entry itself tells what kind of page it is.
            // Those from the graphics service are shared.
            None if reserved && own_table => None,
            None => return,
        };
        let saved = lock_page_table_mutation();
        blocks::split(virt);
        let required = PAGE_PRESENT | PAGE_USER | PAGE_WRITABLE;
        let (mut pte, mut leaf) = lookup_pte(virt, PAGE_USER | PAGE_WRITABLE);
        let shared = shared.unwrap_or(pte & PTE_SHARED != 0);
        // A fork before KVM registration leaves even writable anonymous RAM
        // read-only until its first write. Resolve that write under the same
        // VMA and PTE locks as the pin, before granting guest write access.
        // Old references are retired by the normal deferred CoW shootdown.
        if !shared && leaf.is_some()
            && pte & (PTE_COW | PTE_COW_READONLY | PTE_BORROWED | PTE_FILE_COW | PTE_SHARED)
                == PTE_COW
            && handle_cow_fault_locked(virt, true).is_some()
        {
            (pte, leaf) = lookup_pte(virt, PAGE_USER | PAGE_WRITABLE);
        }
        let frame = PhysAddr::new(pte & ADDR_MASK);
        let forbidden = PTE_BORROWED | PTE_COW | PTE_SHARED_READONLY | PTE_FILE_COW;
        if let Some(slot) = leaf {
            if pte & (required | forbidden) == required && shared == (pte & PTE_SHARED != 0)
                && retain_shared_frame(frame)
            {
                if !shared {
                    // Software-only marker. Do not lose hardware A/D updates.
                    unsafe { (*slot.cast::<core::sync::atomic::AtomicU64>())
                        .fetch_or(PTE_GUEST_RAM, Ordering::Relaxed); }
                }
                result = Some(frame);
            }
        }
        unlock_page_table_mutation(saved);
    });
    result
}

pub(crate) fn is_user_page_present(addr: u64) -> bool {
    read_pte(VirtAddr::new(addr)) & PAGE_PRESENT != 0
}

/// Whether this page of the current program is still the pinned one.
pub(crate) fn is_guest_page(addr: u64, frame: u64) -> bool {
    if addr >= 1 << 47 {
        return false;
    }
    let pte = read_pte(VirtAddr::new(addr));
    pte & (PAGE_PRESENT | PAGE_USER) == PAGE_PRESENT | PAGE_USER && pte & ADDR_MASK == frame
}

/// Let the current address space use another frame for a shared page, with the
/// same rights. Returns the frame that was there. The caller releases it when
/// no translation can refer to it any more.
pub(crate) fn exchange_shared_page(virt: VirtAddr, frame: PhysAddr) -> Option<PhysAddr> {
    let saved = lock_page_table_mutation();
    let pte = read_pte(virt);
    let old = PhysAddr::new(pte & ADDR_MASK);
    let usable = own_shared_page(pte) && old != frame && retain_shared_frame(frame);
    if usable {
        // SAFETY: the page is present, so its table is mapped, and the lock is held.
        unsafe {
            let pt = recursive_pt_base(virt) as *mut u64;
            pt.add(virt.pt_index()).write_volatile(pte & !ADDR_MASK | frame.as_u64());
            asm!("invlpg [{}]", in(reg) virt.as_u64(), options(nostack, preserves_flags));
        }
    }
    unlock_page_table_mutation(saved);
    usable.then_some(old)
}

/// Take a reference to the frame of a shared page.
pub(crate) fn retain_shared_page(virt: VirtAddr) -> Option<PhysAddr> {
    let saved = lock_page_table_mutation();
    let pte = read_pte(virt);
    let frame = PhysAddr::new(pte & ADDR_MASK);
    let retained = own_shared_page(pte) && retain_shared_frame(frame);
    unlock_page_table_mutation(saved);
    retained.then_some(frame)
}

fn own_shared_page(pte: u64) -> bool {
    let required = PAGE_PRESENT | PAGE_USER | PTE_SHARED;
    pte & (required | PTE_BORROWED | PTE_COW) == required
}

/// A shared memory object owns one reference independently of its VMAs.
pub(crate) fn retain_shared_frame(frame: PhysAddr) -> bool {
    cow_refcount_inc_for_fork(frame.as_u64())
}

/// Take a freshly allocated frame into shared ownership with one reference.
pub(crate) fn adopt_image_frame(frame: PhysAddr) -> bool {
    cow_slot(frame.as_u64())
        .is_some_and(|n| n.compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire).is_ok())
}

/// Undo adopt_image_frame() before anyone else has seen the frame.
pub(crate) fn disown_image_frame(frame: PhysAddr) {
    cow_refcount_release(frame.as_u64());
}

/// Map `count` adopted frames copy-on-write and not executable. Returns
/// the number of pages mapped, short of `count` if memory runs out.
pub(crate) fn map_image_frames(pd: PhysAddr, start: u64, frame: impl Fn(usize) -> PhysAddr, count: u64) -> u64 {
    const BATCH: u64 = 256;
    let mut done = 0;
    while done < count {
        let end = (done + BATCH).min(count);
        let saved = crate::arch::hal::save_and_disable_interrupts();
        // SAFETY: both address spaces share the kernel half and this CPU
        // cannot be preempted before the old one is restored.
        unsafe {
            let old = current_cr3();
            asm!("mov cr3, {}", in(reg) pd.as_u64());
            while done < end {
                let shared = frame(done as usize);
                // With too many references the page gets its own frame.
                let (frame, flags) = if cow_refcount_inc_for_fork(shared.as_u64()) {
                    (shared, PTE_COW)
                } else if let Some(copy) = copy_private_frame(shared.as_u64()) {
                    (copy, PAGE_WRITABLE)
                } else {
                    break;
                };
                let flags = flags | PAGE_USER | page_nx_flag();
                if !map_page(VirtAddr::new(start + done * FRAME_SIZE as u64), frame, flags) {
                    release_user_frame(frame.as_u64() | flags | PAGE_PRESENT);
                    break;
                }
                done += 1;
            }
            asm!("mov cr3, {}", in(reg) old);
        }
        crate::arch::hal::restore_interrupt_state(saved);
        if done < end {
            break;
        }
    }
    done
}

/// Undo a partial map_image_frames(). The process never ran with it.
pub(crate) fn unmap_image_frames(pd: PhysAddr, start: u64, count: u64) {
    for i in 0..count {
        let saved = crate::arch::hal::save_and_disable_interrupts();
        // SAFETY: as in map_image_frames().
        let pte = unsafe {
            let old = current_cr3();
            asm!("mov cr3, {}", in(reg) pd.as_u64());
            let virt = VirtAddr::new(start + i * FRAME_SIZE as u64);
            let pte = read_pte(virt);
            write_leaf_pte(virt, 0);
            asm!("mov cr3, {}", in(reg) old);
            pte
        };
        crate::arch::hal::restore_interrupt_state(saved);
        release_user_frame(pte);
    }
}

/// Caller holds the backing object's mutation lock, excluding new maps.
pub(crate) fn shared_frame_mapped(frame: PhysAddr) -> bool {
    cow_slot(frame.as_u64()).is_some_and(|count| count.load(Ordering::Acquire) > 1)
}

pub(crate) fn release_shared_frame(frame: PhysAddr) {
    if cow_refcount_release(frame.as_u64()) {
        physical::free_frame(frame);
    }
}

/// Return the frame only when this PTE owned its last reference.
/// Registry mappings and device pages are released by their own owners.
fn detach_user_frame(pte: u64) -> Option<PhysAddr> {
    if pte & (PAGE_PRESENT | PTE_BORROWED) != PAGE_PRESENT {
        return None;
    }
    let phys = pte & ADDR_MASK;
    if pte & PTE_FILE_COW != 0 {
        return file_cow::release(pte).then_some(PhysAddr::new(phys));
    }
    if pte & (PTE_COW | PTE_SHARED | PTE_GUEST_RAM) != 0 && !cow_refcount_release(phys) {
        return None;
    }
    Some(PhysAddr::new(phys))
}

pub fn release_user_frame(pte: u64) {
    if let Some(frame) = detach_user_frame(pte) {
        physical::free_frame(frame);
    }
}

/// The caller has already invalidated translations for these removed PTEs.
pub(crate) fn release_user_frames(ptes: &[u64]) {
    let mut batch = physical::FrameRelease::new();
    for &pte in ptes {
        if let Some(frame) = detach_user_frame(pte) {
            batch.push(frame);
        }
    }
}

/// Copy an allocator-owned RAM page using the permanent kernel alias. Neither
/// user addresses nor shared temporary kernel PTEs are needed on the fault path.
fn copy_private_frame(source: u64) -> Option<PhysAddr> {
    let src = physmap::phys_to_virt(PhysAddr::new(source))?;
    let frame = physical::alloc_frame_with(physical::FrameAllocPolicy::Any)?;
    if frame.as_u64() == source {
        // Never put a live source page back on the free list.
        return None;
    }
    let Some(dst) = physmap::phys_to_virt(frame) else {
        physical::free_frame(frame);
        return None;
    };
    unsafe { core::ptr::copy_nonoverlapping(src, dst, FRAME_SIZE) };
    Some(frame)
}

/// A kernel copy into user memory may fault while holding a spinlock. Keep
/// replaced frames pinned until the syscall can safely wait for remote TLBs.
/// Use physical pages, never the heap or the scheduler on this IRQ-off path.
#[repr(C)]
struct CowPins {
    next: u64,
    owner_cr3: u64,
    len: usize,
    entries: [u64; FRAME_SIZE / 8 - 3],
}

static COW_PINS: AtomicU64 = AtomicU64::new(0);

/// Reserve space under PAGE_TABLE_LOCK, before changing the faulting PTE.
/// The returned slot stays private until the same lock is dropped.
fn reserve_cow_pin() -> Option<*mut CowPins> {
    let head = COW_PINS.load(Ordering::Relaxed);
    let mut owner = current_cr3();
    if head != 0 {
        let pins = unsafe { &mut *physmap::phys_to_virt(PhysAddr::new(head))?.cast::<CowPins>() };
        if pins.owner_cr3 != owner {
            owner = 0; // multiple address spaces need a full flush
        }
        if pins.len < pins.entries.len() {
            pins.owner_cr3 = owner;
            return Some(pins);
        }
    }
    let frame = physical::alloc_frame_with(physical::FrameAllocPolicy::Any)?;
    if !zero_frame(frame) {
        physical::free_frame(frame);
        return None;
    }
    let pins = unsafe { &mut *physmap::phys_to_virt(frame)?.cast::<CowPins>() };
    pins.next = head;
    pins.owner_cr3 = owner;
    COW_PINS.store(frame.as_u64(), Ordering::Release);
    Some(pins)
}

/// Complete a batch of user page-table changes in ordinary thread context.
/// After pages of this process got other rights or frames: no processor uses
/// the old translations any more when this returns. Processors that run
/// something else are not woken. Without PCID they load CR3 before they come
/// back, idle and kernel threads have one of their own. With PCID a mark makes
/// them flush.
pub(crate) fn flush_user_translations() {
    // The thread may have changed processors since it changed the pages, and
    // the new one is left out as that of the sender. So flush it as well, and
    // stay on it: a switch between threads of one process does not load CR3.
    let saved = crate::arch::hal::save_and_disable_interrupts();
    let cr3 = current_cr3();
    unsafe { asm!("mov cr3, {}", in(reg) cr3, options(nostack, preserves_flags)) };
    crate::arch::x86::smp::tlb_shootdown_pcid(current_pcid());
    crate::arch::hal::restore_interrupt_state(saved);
}

/// Called outside IRQ-disabling locks before returning from a syscall.
/// A single atomic read is the entire cost when there are no deferred pins.
pub(crate) fn finish_cow_writes() {
    if COW_PINS.load(Ordering::Acquire) == 0 || !crate::arch::hal::interrupts_enabled() {
        return;
    }
    let saved = lock_page_table_mutation();
    let mut head = COW_PINS.swap(0, Ordering::AcqRel);
    unlock_page_table_mutation(saved);
    if head == 0 {
        return;
    }
    // A previous CPU can have faulted on behalf of this address space.
    // Inactive PCIDs were already marked pending when the PTE was replaced.
    let first = physmap::phys_to_virt(PhysAddr::new(head)).expect("CoW pin page");
    let owner = unsafe { (*first.cast::<CowPins>()).owner_cr3 };
    if owner == current_cr3() {
        flush_user_translations();
    } else {
        crate::arch::x86::smp::flush_shared_kernel_mappings();
    }
    while head != 0 {
        let frame = PhysAddr::new(head);
        let ptr = physmap::phys_to_virt(frame).expect("CoW pin page");
        let pins = unsafe { &*ptr.cast::<CowPins>() };
        for &pte in &pins.entries[..pins.len] {
            release_user_frame(pte);
        }
        head = pins.next;
        physical::free_frame(frame);
    }
}

/// Handle writes from both userspace and the kernel (CR0.WP). CR2 and the
/// interrupted context's IF state must already be saved by the exception stub.
pub fn handle_cow_fault(cr2: u64, may_enable_irqs: bool) -> bool {
    if cr2 >= 0x0000_8000_0000_0000 {
        return false;
    }
    let virt = VirtAddr::new(cr2 & !(FRAME_SIZE as u64 - 1));
    let defer = !may_enable_irqs && crate::arch::x86::smp::cpu_count() > 1;
    let saved = lock_page_table_mutation();
    let pte = read_pte(virt);
    if device_pages::write_to_moving(virt, pte, saved, may_enable_irqs) {
        return true;
    }
    let settling = PAGE_PRESENT | PAGE_USER | PTE_COW | PTE_COW_SETTLING;
    let result = if !defer && pte & (settling | PAGE_WRITABLE) == settling {
        Some(0)
    } else {
        handle_cow_fault_locked(virt, defer)
    };
    let copy = read_pte(virt);
    unlock_page_table_mutation(saved);

    // Another thread has just given the page back. The instruction runs again
    // and then finds no page, for which it gets a new one.
    if result.is_none() && copy & PAGE_PRESENT == 0 {
        return true;
    }
    let Some(old_pte) = result else { return false };
    if copy & (settling | PAGE_WRITABLE) != settling {
        if old_pte != 0 {
            flush_after_cow(may_enable_irqs);
            release_user_frame(old_pte);
        }
        return true;
    }
    // Invalidate the read-only entries of the old frame before dropping the
    // pin held by this fault, and before anyone can write to the new one.
    flush_after_cow(may_enable_irqs);
    if old_pte != 0 {
        release_user_frame(old_pte);
    }
    let saved = lock_page_table_mutation();
    let pte = read_pte(virt);
    if pte & (settling | PAGE_WRITABLE) == settling && pte & ADDR_MASK == copy & ADDR_MASK {
        let exclusive = pte & PTE_COW_READONLY == 0
            && cow_slot(pte & ADDR_MASK).is_some_and(|count| count.load(Ordering::Acquire) == 1);
        if !exclusive || !claim_exclusive_cow_locked(virt, pte) {
            // Shared again by a fork: the next fault makes another copy.
            write_leaf_pte(virt, pte & !PTE_COW_SETTLING);
        }
    }
    unlock_page_table_mutation(saved);
    true
}

/// Not under PAGE_TABLE_LOCK. Interrupts stay off since the entry changed, so
/// this is still the processor that dropped its own translation. The shootdown
/// serves the requests of others while it waits.
fn flush_after_cow(may_enable_irqs: bool) {
    if may_enable_irqs {
        crate::arch::x86::smp::tlb_shootdown_pcid(current_pcid());
    }
}

/// Return an anonymous CoW page to its original writable state for swap
/// reclaim. The pager calls this only in an address space with no siblings.
/// No allocation, copy, I/O or remote shootdown is needed: the frame stays
/// the same and stale read-only translations simply fault on a later write.
/// Eviction itself still needs the normal unmap and TLB invalidation.
pub fn try_reclaim_exclusive_cow(virt: VirtAddr) -> bool {
    if virt.as_u64() >= 1u64 << 47 {
        return false;
    }
    let saved = lock_page_table_mutation();
    let pte = read_pte(virt);
    let required = PAGE_PRESENT | PAGE_USER | PTE_COW;
    let eligible = pte & (required | PTE_COW_READONLY | PTE_VRAM | PAGE_WRITABLE) == required;
    let exclusive = eligible
        && cow_slot(pte & ADDR_MASK).is_some_and(|count| count.load(Ordering::Acquire) == 1)
        && claim_exclusive_cow_locked(virt, pte);
    unlock_page_table_mutation(saved);
    exclusive
}

/// Under PAGE_TABLE_LOCK, count one means only this PTE owns the frame.
/// Fork cannot re-share it until the write permission and count agree.
fn claim_exclusive_cow_locked(virt: VirtAddr, pte: u64) -> bool {
    if pte & PTE_FILE_COW != 0 {
        file_cow::forget(pte & ADDR_MASK);
    }
    if !write_leaf_pte(virt, (pte | PAGE_WRITABLE) & !(PTE_COW | PTE_FILE_COW | PTE_COW_SETTLING)) {
        return false;
    }
    cow_refcount_release(pte & ADDR_MASK)
}

/// Returns the replaced PTE to release after the TLB flush, zero if the
/// underlying frame did not change, or None for a genuine protection fault.
fn handle_cow_fault_locked(virt: VirtAddr, defer: bool) -> Option<u64> {
    // Recheck under the mutation lock. A sibling may have resolved the same
    // fault or unmapped the page while we were waiting for this lock.
    let pte = read_pte(virt);
    if pte & (PAGE_PRESENT | PAGE_USER) != PAGE_PRESENT | PAGE_USER {
        return None;
    }
    if pte & PAGE_WRITABLE != 0 {
        unsafe { asm!("invlpg [{}]", in(reg) virt.as_u64(), options(nostack, preserves_flags)) };
        return Some(0);
    }
    if pte & (PTE_COW | PTE_COW_READONLY | PTE_VRAM) != PTE_COW {
        return None;
    }

    let old_phys = pte & ADDR_MASK;
    let flags = (pte & !(ADDR_MASK | PTE_COW | PTE_FILE_COW | PTE_COW_SETTLING)) | PAGE_WRITABLE;
    match cow_slot(old_phys)?.load(Ordering::Acquire) {
        0 => None,
        1 => claim_exclusive_cow_locked(virt, pte).then_some(0),
        _ => {
            if let Some(separated) = forking::separate_child(virt, old_phys) {
                return (separated && claim_exclusive_cow_locked(virt, pte)).then_some(0);
            }
            // Keep our original reference until after the copy and PTE
            // replacement. A simultaneous exit can drop every OTHER share.
            // Allocation failure leaves the old PTE and count untouched.
            let new_frame = copy_private_frame(old_phys)?;
            let mut flags = flags;
            if !defer {
                if let Some(count) = cow_slot(new_frame.as_u64()) {
                    count.store(1, Ordering::Release);
                    flags = flags & !PAGE_WRITABLE | PTE_COW | PTE_COW_SETTLING;
                }
            }
            install_private_frame_locked(virt, pte, new_frame, flags, defer)
        }
    }
}

/// Transfer a newly allocated frame to this private mapping. The caller
/// holds PAGE_TABLE_LOCK. A failed transfer leaves the prior PTE intact.
fn install_private_frame_locked(
    virt: VirtAddr,
    pte: u64,
    new_frame: PhysAddr,
    flags: u64,
    defer: bool,
) -> Option<u64> {
    let pending = if defer {
        let Some(slot) = reserve_cow_pin() else {
            physical::free_frame(new_frame);
            return None;
        };
        Some(slot)
    } else {
        None
    };
    if !write_leaf_pte(virt, new_frame.as_u64() | flags) {
        physical::free_frame(new_frame);
        return None;
    }
    if let Some(ptr) = pending {
        let pins = unsafe { &mut *ptr };
        pins.entries[pins.len] = pte;
        pins.len += 1;
        let pcid = current_pcid();
        if pcid != 0 {
            crate::arch::x86::smp::pcid_mark_flush_pending_all_cpus(pcid);
        }
        Some(0)
    } else {
        Some(pte)
    }
}

// Supervisor-only resident pages still own their frames. Distinguish a
// PROT_NONE user page from mappings that belong to the kernel itself.
pub(crate) const PTE_USER_NONE: u64 = 1 << 53;
pub(crate) const PTE_SHARED_READONLY: u64 = 1 << 54;

pub(crate) fn user_page_writable(addr: u64) -> bool {
    let pte = read_pte(VirtAddr::new(addr));
    pte & (PAGE_PRESENT | PAGE_USER) == PAGE_PRESENT | PAGE_USER
        && (pte & (PAGE_WRITABLE | device_pages::PTE_MOVING) != 0 || pte & (PTE_COW | PTE_COW_READONLY) == PTE_COW)
}

/// Whether an access succeeds right now without any page fault.
pub(crate) fn user_page_present(addr: u64, write: bool) -> bool {
    let needed = PAGE_PRESENT | PAGE_USER | if write { PAGE_WRITABLE } else { 0 };
    read_pte(VirtAddr::new(addr)) & needed == needed
}

/// A short cache hit can bypass the bounce buffer only when no page fault
/// is possible. Serialize the permission checks and copy against unmapping.
/// Never wait here: the caller holds the cache lock. Demand paging and CoW
/// are handled by the ordinary copy path after releasing filesystem locks.
#[inline]
pub(crate) fn try_copy_to_resident_user(ptr: u64, data: &[u8]) -> bool {
    if ptr == 0 || data.is_empty() || data.len() > 4096 || ptr > (1u64 << 47) - data.len() as u64 {
        return false;
    }
    let saved = crate::arch::hal::save_and_disable_interrupts();
    if !try_lock_page_tables() {
        crate::arch::hal::restore_interrupt_state(saved);
        return false;
    }
    let required = PAGE_PRESENT | PAGE_USER | PAGE_WRITABLE;
    let writable = ((ptr & !4095)..(ptr + data.len() as u64)).step_by(4096).all(|page| {
        let pte = read_pte(VirtAddr::new(page));
        pte & (required | PTE_COW | PTE_COW_READONLY | PAGE_HUGE) == required
    });
    if writable {
        // The source is kernel-owned cache memory. Do not construct a Rust
        // reference to user memory, which may be shared by sibling threads.
        unsafe { core::ptr::copy_nonoverlapping(data.as_ptr(), ptr as *mut u8, data.len()) };
    }
    unlock_page_table_mutation(saved);
    writable
}

/// Exchange resident private read-only pages without exposing a writable
/// destination to other threads. Both mappings retain their protections.
/// Caller owns the VMA lock and will unmap the old range after the flush.
pub(crate) fn exchange_readonly_pages(src: u64, dst: u64, len: u64) -> bool {
    if !(4096..=65536).contains(&len)
        || (src | dst | len) & 4095 != 0
        || src.abs_diff(dst) < len
        || src > (1 << 47) - len
        || dst > (1 << 47) - len
    {
        return false;
    }
    let saved = lock_page_table_mutation();
    let required = PAGE_PRESENT | PAGE_USER | page_nx_flag();
    // Pages shared since a fork may move: their count belongs to the frame.
    let forbidden = PAGE_WRITABLE | PAGE_HUGE | PTE_SHARED | PTE_BORROWED | PTE_GUEST_RAM;
    let valid = [src, dst].iter().all(|&start| {
        (0..len).step_by(4096).all(|offset| {
            let pte = read_pte(VirtAddr::new(start + offset));
            pte & (required | forbidden) == required
        })
    });
    if valid {
        // Both page walks succeeded above under this same lock. Swapping
        // full leaf entries keeps each allocator reference alive.
        for offset in (0..len).step_by(4096) {
            let a = VirtAddr::new(src + offset);
            let b = VirtAddr::new(dst + offset);
            let old = read_pte(a);
            let new = read_pte(b);
            write_leaf_pte(a, new);
            write_leaf_pte(b, old);
        }
    }
    unlock_page_table_mutation(saved);
    valid
}

/// Protect existing user pages. Skip holes in large lazy reservations by
/// page-table level. Release the mutation lock between leaf tables.
pub(crate) fn protect_user_pages(addr: u64, end: u64, prot: u64) -> bool {
    apply_user_protection(addr, end, prot, false)
}

/// The same for pages that the program has never touched, because it does not
/// know their address yet. The kernel fills new pages through its own window,
/// so a processor can only have guessed a translation from the pages beside
/// them, and then the change counts there a little later. Asking all processors
/// that run the program would take longer than everything else in the start of
/// a thread.
pub(crate) fn protect_untouched_pages(addr: u64, end: u64, prot: u64) -> bool {
    change_user_protection(addr, end, prot, false).1
}

/// Let read-only pages of a shared object be copied on write. Each entry keeps
/// its reference to the frame, which the fault handler drops with the copy.
pub(crate) fn privatize_shared_pages(addr: u64, end: u64) {
    const READONLY: u64 = PAGE_PRESENT | PTE_SHARED | PTE_SHARED_READONLY;
    for page in (addr..end).step_by(4096) {
        let saved = lock_page_table_mutation();
        let old = read_pte(VirtAddr::new(page));
        if old & (READONLY | PAGE_HUGE | PTE_BORROWED) == READONLY {
            let none = if old & PAGE_USER == 0 { PTE_COW_READONLY } else { 0 };
            write_leaf_pte(VirtAddr::new(page), old & !(PTE_SHARED | PTE_SHARED_READONLY) | PTE_COW | none);
        }
        unlock_page_table_mutation(saved);
    }
}

/// Freeze the write permission of a shared mapping opened read-only.
/// The PTE restriction is inherited across fork and checked by mprotect.
pub(crate) fn restrict_shared_user_pages(addr: u64, end: u64, prot: u64) -> bool {
    prot & 2 == 0 && apply_user_protection(addr, end, prot, true)
}

fn apply_user_protection(addr: u64, end: u64, prot: u64, restrict_shared: bool) -> bool {
    let (changed, allowed) = change_user_protection(addr, end, prot, restrict_shared);
    if changed {
        flush_user_translations();
    }
    allowed
}

/// Edit the entries only. Returns whether any changed, for the TLB shootdown
/// by the caller, and whether all of them could be changed.
fn change_user_protection(mut addr: u64, end: u64, prot: u64, restrict_shared: bool) -> (bool, bool) {
    if addr & 4095 != 0 || addr >= end || end > 1 << 47 { return (false, false); }
    let nx = page_nx_flag();
    let mut changed = false;
    let mut allowed = true;
    while addr < end && allowed {
        let saved = lock_page_table_mutation();
        let va = VirtAddr::new(addr);
        blocks::split(va);
        // SAFETY: active recursive page tables cannot be removed while
        // the page-table mutation lock is held.
        unsafe {
            let pml4 = RECURSIVE_PML4_BASE as *const u64;
            let pdpt = recursive_pdpt_base(va) as *const u64;
            let pd = recursive_pd_base(va) as *const u64;
            if pml4.add(va.pml4_index()).read_volatile() & (PAGE_PRESENT | PAGE_USER) != PAGE_PRESENT | PAGE_USER {
                addr = ((addr >> 39) + 1) << 39;
            } else if pdpt.add(va.pdpt_index()).read_volatile() & (PAGE_PRESENT | PAGE_USER | PAGE_HUGE) != PAGE_PRESENT | PAGE_USER {
                addr = ((addr >> 30) + 1) << 30;
            } else if pd.add(va.pd_index()).read_volatile() & (PAGE_PRESENT | PAGE_USER | PAGE_HUGE) != PAGE_PRESENT | PAGE_USER {
                addr = ((addr >> 21) + 1) << 21;
            } else {
                let table = recursive_pt_base(va) as *const AtomicU64;
                let limit = end.min(((addr >> 21) + 1) << 21);
                while addr < limit {
                    let pte = &*table.add(VirtAddr::new(addr).pt_index());
                    let old = pte.load(Ordering::Acquire);
                    if old & PAGE_PRESENT != 0 {
                        if old & (PAGE_USER | PTE_USER_NONE) == 0 || old & PTE_BORROWED != 0 ||
                           (prot & 2 != 0 && old & PTE_SHARED_READONLY != 0) {
                            allowed = false;
                            break;
                        }
                        let mut flags = if prot == 0 { PTE_USER_NONE } else { PAGE_USER };
                        if prot & 4 == 0 { flags |= nx; }
                        if old & PTE_COW != 0 {
                            if prot & 2 == 0 { flags |= PTE_COW_READONLY; }
                        } else if prot & 2 != 0 {
                            flags |= PAGE_WRITABLE;
                        }
                        let mut mask = PAGE_USER | PAGE_WRITABLE | PAGE_NX | PTE_COW_READONLY | PTE_USER_NONE;
                        if old & device_pages::PTE_MOVING != 0 {
                            if prot & 2 != 0 {
                                // It gets the right when it has arrived.
                                flags &= !PAGE_WRITABLE;
                            } else {
                                mask |= device_pages::PTE_MOVING | device_pages::PTE_MOVED;
                            }
                        }
                        if restrict_shared {
                            flags |= PTE_SHARED_READONLY;
                            mask |= PTE_SHARED_READONLY;
                        }
                        if old & mask != flags {
                            // Preserve hardware updates to the dirty and accessed bits.
                            let _ = pte.fetch_update(Ordering::AcqRel, Ordering::Acquire,
                                |bits| Some((bits & !mask) | flags));
                            asm!("invlpg [{}]", in(reg) addr, options(nostack, preserves_flags));
                            changed = true;
                        }
                    }
                    addr += 4096;
                }
            }
        }
        unlock_page_table_mutation(saved);
    }
    (changed, allowed)
}

/// Rewrite the leaf PTE for `virt` in the current address space and
/// invalidate the local TLB entry. Returns false if the walk fails.
fn write_leaf_pte(virt: VirtAddr, new_pte: u64) -> bool {
    blocks::split(virt);
    let pml4i = virt.pml4_index();
    let pdpti = virt.pdpt_index();
    let pdi = virt.pd_index();
    let pti = virt.pt_index();
    unsafe {
        let pml4_ptr = RECURSIVE_PML4_BASE as *const u64;
        if pml4_ptr.add(pml4i).read_volatile() & PAGE_PRESENT == 0 {
            return false;
        }
        let pdpt_ptr = recursive_pdpt_base(virt) as *const u64;
        let pdpte = pdpt_ptr.add(pdpti).read_volatile();
        if pdpte & PAGE_PRESENT == 0 || pdpte & PAGE_HUGE != 0 {
            return false;
        }
        let pd_ptr = recursive_pd_base(virt) as *const u64;
        let pde = pd_ptr.add(pdi).read_volatile();
        if pde & PAGE_PRESENT == 0 || pde & PAGE_HUGE != 0 {
            return false;
        }
        let pt_ptr = recursive_pt_base(virt) as *mut u64;
        pt_ptr.add(pti).write_volatile(new_pte);
        asm!("invlpg [{}]", in(reg) virt.as_u64(), options(nostack, preserves_flags));
    }
    true
}

/// kunit: CoW refcount lifecycle — fork-inc (0→2, n→n+1, saturation refusal)
/// and release (exclusive-ownership signal only at the last reference). These
/// invariants are what keep a fork-shared frame from being freed or claimed
/// while another process still maps it.
#[cfg(feature = "kunit")]
pub fn kunit_cow_refcount_roundtrip() -> bool {
    let Some(frame) = physical::alloc_frame_with(physical::FrameAllocPolicy::Any) else {
        return false;
    };
    let phys = frame.as_u64();
    let mut ok = true;

    // A frame that never entered CoW is exclusively owned.
    ok &= cow_refcount_release(phys);
    // First fork: count 0 → 2 (parent + child).
    ok &= cow_refcount_inc_for_fork(phys);
    ok &= cow_slot(phys).map(|s| s.load(Ordering::Relaxed)) == Some(2);
    // Second fork of the same frame: 2 → 3.
    ok &= cow_refcount_inc_for_fork(phys);
    // Releases: only the LAST one may signal "free/claim me".
    ok &= !cow_refcount_release(phys); // 3 → 2
    ok &= !cow_refcount_release(phys); // 2 → 1
    ok &= cow_refcount_release(phys); // 1 → 0: exclusive
    // Saturation: a frame at the cap must refuse further sharing (the fork
    // falls back to an eager copy instead of overflowing the counter).
    for _ in 0..COW_REFCOUNT_MAX {
        let _ = cow_refcount_inc_for_fork(phys);
    }
    ok &= !cow_refcount_inc_for_fork(phys);
    if let Some(slot) = cow_slot(phys) {
        slot.store(0, Ordering::Relaxed);
    }
    physical::free_frame(frame);
    ok
}

/// Exercise the real page tables, ownership counts and fault resolver. Keep
/// these address spaces off the scheduler so no resident task is modified.
#[cfg(feature = "kunit")]
pub fn kunit_cow_fork_and_fault() -> bool {
    const DATA: u64 = 0x0600_0000; // native DLL .data range
    const TEXT: u64 = 0x1000_0000;
    const ANON: u64 = TEXT + FRAME_SIZE as u64;
    const SHARED: u64 = TEXT + 0x100000;
    const PRIVATE_PAGES: u64 = 64;

    struct TestPd(PhysAddr);
    impl Drop for TestPd {
        fn drop(&mut self) {
            destroy_user_page_directory(self.0);
        }
    }
    impl TestPd {
        fn map(&self, addr: u64, flags: u64) -> Option<PhysAddr> {
            let frame = physical::alloc_frame_with(physical::FrameAllocPolicy::Any)?;
            if !zero_frame(frame) || !map_page_in_pd(self.0, VirtAddr::new(addr), frame, flags) {
                physical::free_frame(frame);
                return None;
            }
            Some(frame)
        }
        fn with_tables<T>(&self, check: impl FnOnce() -> T) -> T {
            let saved = crate::arch::hal::save_and_disable_interrupts();
            let old = current_cr3();
            unsafe { asm!("mov cr3, {}", in(reg) self.0.as_u64()) };
            let result = check();
            unsafe { asm!("mov cr3, {}", in(reg) old) };
            crate::arch::hal::restore_interrupt_state(saved);
            result
        }
    }

    fn check() -> Option<bool> {
        // A missing table and a supervisor-only ancestor both require
        // the general mapper. Promotion must not change the first leaf.
        let empty = TestPd(create_user_page_directory_no_low_identity()?);
        let promoted = empty.with_tables(|| {
            let first = VirtAddr::new(DATA);
            let second = VirtAddr::new(DATA + FRAME_SIZE as u64);
            if demand_zero_page(first, PAGE_WRITABLE) != Some(true) {
                return false;
            }
            let created = demand_zero_page(second, PAGE_USER | PAGE_WRITABLE);
            let (_, entries) = fault_walk(second.as_u64());
            let original = take_page(first);
            release_user_frame(original);
            release_user_frame(take_page(second));
            created == Some(true) && original & (PAGE_PRESENT | PAGE_USER) == PAGE_PRESENT
                && entries.iter().all(|e| e & PAGE_USER != 0)
        });
        drop(empty);
        if !promoted {
            return Some(false);
        }
        let parent = TestPd(create_user_page_directory()?);
        let data = parent.map(DATA, PAGE_USER | PAGE_WRITABLE | page_nx_flag())?;
        // A newly installed PT must have no present entries except the
        // requested mapping. Check the physical walk independently of
        // the recursive TLB aliases used to build the hierarchy.
        let fresh = parent.with_tables(|| {
            let (cr3, [top, pdpt, pd, leaf]) = fault_walk(DATA);
            let required = PAGE_PRESENT | PAGE_USER | PAGE_WRITABLE;
            if cr3 & ADDR_MASK != parent.0.as_u64()
                || [top, pdpt, pd].iter().any(|e| e & (required | PAGE_HUGE) != required)
                || leaf & (ADDR_MASK | required) != data.as_u64() | required
            {
                return false;
            }
            let Some(pt) = physmap::phys_to_virt(PhysAddr::new(pd & ADDR_MASK)) else {
                return false;
            };
            if !(1..ENTRIES_PER_TABLE)
                .all(|i| unsafe { pt.cast::<u64>().add(i).read_volatile() == 0 })
            {
                return false;
            }
            // Time first touches in an existing PT, excluding teardown. Keep
            // this diagnostic relative: TSC frequency and VM load vary.
            let free = physical::free_frame_count();
            let mut timings = [0u64; 11];
            for sample in &mut timings {
                let start = crate::arch::x86::pit::rdtsc();
                for i in 1..=128 {
                    let page = VirtAddr::new(DATA + i * FRAME_SIZE as u64);
                    if demand_zero_page(page, PAGE_USER | PAGE_WRITABLE) != Some(true) {
                        return false;
                    }
                }
                *sample = crate::arch::x86::pit::rdtsc().wrapping_sub(start) / 128;
                for i in 1..=128 {
                    let page = VirtAddr::new(DATA + i * FRAME_SIZE as u64);
                    let entry = take_page(page);
                    let valid = entry & required == required
                        && physmap::phys_to_virt(PhysAddr::new(entry & ADDR_MASK)).is_some_and(|ptr| unsafe {
                            let last = ptr.add(FRAME_SIZE - 1);
                            let clean = ptr.read_volatile() == 0 && last.read_volatile() == 0;
                            ptr.write_volatile(0xa5);
                            last.write_volatile(0x5a);
                            clean
                        });
                    release_user_frame(entry);
                    if !valid {
                        return false;
                    }
                }
                if physical::free_frame_count() != free {
                    return false;
                }
            }
            timings.sort_unstable();
            crate::serial_println!("[kunit] demand-zero 4KiB median TSC ticks/page={}", timings[5]);
            let page = VirtAddr::new(DATA + FRAME_SIZE as u64);
            if demand_zero_page(page, PAGE_USER | PAGE_WRITABLE) != Some(true) {
                return false;
            }
            let installed = read_pte(page);
            let mut ok = demand_zero_page(page, PAGE_USER | PAGE_WRITABLE) == Some(false)
                && read_pte(page) == installed;
            set_guard_page(page);
            ok &= demand_zero_page(page, PAGE_WRITABLE).is_none();
            restore_guard_page(page);
            let removed = take_page(page);
            release_user_frame(removed);
            // An unpublished address space allows a synthetic reserved slot.
            // A demand fault must leave even a non-guard marker untouched.
            let marker = unsafe { pt.cast::<u64>().add(page.pt_index()) };
            unsafe { marker.write_volatile(PTE_USER_NONE) };
            ok &= demand_zero_page(page, PAGE_USER).is_none() && read_pte(page) == PTE_USER_NONE;
            unsafe { marker.write_volatile(0) };
            ok && removed == installed
        });
        if !fresh {
            return Some(false);
        }
        let text = parent.map(TEXT, PAGE_USER)?;
        let anon = parent.map(ANON, PAGE_USER | PAGE_WRITABLE | page_nx_flag())?;
        for i in 1..PRIVATE_PAGES {
            parent.map(ANON + i * FRAME_SIZE as u64, PAGE_USER | PAGE_WRITABLE)?;
        }
        let shared_frame = parent.map(SHARED, PAGE_USER | PAGE_WRITABLE | PTE_SHARED)?;
        let shared_ptr = physmap::phys_to_virt(shared_frame)?;
        let refs = cow_slot(shared_frame.as_u64())?;
        if !parent.with_tables(|| {
            let alias = VirtAddr::new(DATA + FRAME_SIZE as u64);
            for access in [0, PAGE_WRITABLE] {
                let flags = PAGE_USER | access;
                let expected = shared_frame.as_u64() | PAGE_PRESENT | PTE_SHARED | flags
                    | if access == 0 { PTE_SHARED_READONLY } else { 0 };
                if demand_page(alias, flags, Some(shared_frame)) != Some(true)
                    || demand_page(alias, flags, Some(shared_frame)) != Some(false)
                    || refs.load(Ordering::Acquire) != 2 || read_pte(alias) != expected
                {
                    return false;
                }
                release_user_frame(take_page(alias));
                if refs.load(Ordering::Acquire) != 1 {
                    return false;
                }
            }
            true
        }) {
            return Some(false);
        }
        let data_ptr = physmap::phys_to_virt(data)?;
        unsafe { data_ptr.write_volatile(0xa5) };
        let before = physical::free_frame_count();
        let child = TestPd(clone_user_page_directory(parent.0)?);
        let sibling = TestPd(clone_user_page_directory(parent.0)?);
        let shared = physical::free_frame_count();
        let count = cow_slot(data.as_u64())?;
        let ro_count = cow_slot(text.as_u64())?;
        let shared_count = cow_slot(shared_frame.as_u64())?;
        // Each child needs one PML4, one PDPT, one PD and two leaf tables.
        // No physical data or text pages should have been copied.
        let mut ok = before == shared + 10;
        ok &= count.load(Ordering::Acquire) == 3 && ro_count.load(Ordering::Acquire) == 3;
        ok &= shared_count.load(Ordering::Acquire) == 3;
        ok &= child.with_tables(|| {
            let pte = read_pte(VirtAddr::new(SHARED));
            if pte & (ADDR_MASK | PTE_SHARED | PTE_COW | PAGE_WRITABLE)
                != shared_frame.as_u64() | PTE_SHARED | PAGE_WRITABLE
            {
                return false;
            }
            unsafe { (SHARED as *mut u8).write_volatile(0x42) };
            true
        });
        ok &= unsafe { shared_ptr.read_volatile() } == 0x42;
        ok &= parent.with_tables(|| !try_reclaim_exclusive_cow(VirtAddr::new(ANON)));
        ok &= child.with_tables(|| {
            let before = read_pte(VirtAddr::new(DATA));
            if before & ADDR_MASK != data.as_u64()
                || before & (PTE_COW | PAGE_WRITABLE) != PTE_COW
                || handle_cow_fault(TEXT, false)
                || !handle_cow_fault(DATA, false)
            {
                return false;
            }
            let after = read_pte(VirtAddr::new(DATA));
            if after & ADDR_MASK == data.as_u64()
                || after & (PTE_COW | PAGE_WRITABLE) != PAGE_WRITABLE
                || after & PAGE_NX != before & PAGE_NX
                || unsafe { (DATA as *const u8).read_volatile() } != 0xa5
            {
                return false;
            }
            unsafe { (DATA as *mut u8).write_volatile(0x5a) };
            // Simulate a sibling's stale, read-only TLB entry.
            handle_cow_fault(DATA, false)
                && read_pte(VirtAddr::new(DATA)) & ADDR_MASK == after & ADDR_MASK
        });
        ok &= count.load(Ordering::Acquire) == 2 && unsafe { data_ptr.read_volatile() } == 0xa5;
        let written = physical::free_frame_count();
        ok &= shared == written + 1;
        crate::serial_println!(
            "  CoW: 2 forks of {} resident pages used {} frames, first write used {}",
            PRIVATE_PAGES + 2,
            before.saturating_sub(shared),
            shared.saturating_sub(written)
        );
        drop(child);
        drop(sibling);
        ok &= physical::free_frame_count() == before;
        ok &= count.load(Ordering::Acquire) == 1 && ro_count.load(Ordering::Acquire) == 1;
        ok &= parent.with_tables(|| {
            handle_cow_fault(DATA, false)
                && read_pte(VirtAddr::new(DATA)) & ADDR_MASK == data.as_u64()
                && !handle_cow_fault(TEXT, false)
                // Given back since the fault: once more, without a page.
                && handle_cow_fault(ANON + (1 << 30), false)
                && !try_reclaim_exclusive_cow(VirtAddr::new(TEXT))
                && try_reclaim_exclusive_cow(VirtAddr::new(ANON))
                && read_pte(VirtAddr::new(ANON)) & (ADDR_MASK | PTE_COW | PAGE_WRITABLE | PAGE_NX)
                    == anon.as_u64() | PAGE_WRITABLE | page_nx_flag()
        });
        ok &= physical::free_frame_count() == before;
        ok &= cow_slot(anon.as_u64())?.load(Ordering::Acquire) == 0;
        ok &= count.load(Ordering::Acquire) == 0;
        ok &= shared_count.load(Ordering::Acquire) == 1;
        drop(parent);
        Some(ok && ro_count.load(Ordering::Acquire) == 0 && shared_count.load(Ordering::Acquire) == 0)
    }
    check() == Some(true)
}

pub fn clone_user_page_directory(parent_pd: PhysAddr) -> Option<PhysAddr> {
    clone_user_page_directory_inner(parent_pd, true)
}

/// Clone a Linux process's address space for fork().
///
/// Linux tasks are created without the low identity-map compatibility window so
/// classic low ET_EXEC mappings remain normal user mappings. Fork must preserve
/// that address-space shape; adding the compatibility window only in the child
/// creates aliases the parent never had.
pub fn clone_user_page_directory_no_low_identity(parent_pd: PhysAddr) -> Option<PhysAddr> {
    clone_user_page_directory_inner(parent_pd, false)
}

/// Walk one 2 MiB range under the page-table mutation lock. Missing levels
/// skip an entire 512 GiB / 1 GiB / 2 MiB hole in the sparse address space.
/// The child is not runnable yet, so its page tables can be populated through
/// physmap without a CR3 switch or a TLB invalidation for each page.
fn fork_page_table(
    parent_pd: PhysAddr,
    child_pd: PhysAddr,
    base: u64,
    cow_enabled: bool,
    shm: &mut crate::ipc::shared_memory::ForkMappings,
    absent: &[(u64, u64)],
) -> Option<u64> {
    let first = absent.partition_point(|&(_, end)| end <= base);
    let absent = &absent[first..];
    if absent.first().is_some_and(|&(start, end)| start <= base && base + (1 << 21) <= end) {
        return Some(base + (1 << 21));
    }
    let mut parent = physmap::phys_to_virt(parent_pd)?.cast::<u64>();
    let mut child = physmap::phys_to_virt(child_pd)?.cast::<u64>();
    for shift in [39, 30, 21] {
        let index = ((base >> shift) & 511) as usize;
        if shift == 21 {
            // SAFETY: the directory entry of `base`, and the lock is held.
            unsafe { blocks::split_slot(parent.add(index), VirtAddr::new(base)) };
        }
        let entry = unsafe { parent.add(index).read_volatile() };
        if entry & PAGE_PRESENT == 0 {
            // Sparse mappings can leave hundreds of adjacent entries empty.
            // Skip the run in one visit to avoid repeated IRQ transitions
            // and repeated walks of the upper levels.
            let limit = if shift == 39 { 256 } else { ENTRIES_PER_TABLE };
            let mut next = index + 1;
            while next < limit && unsafe { parent.add(next).read_volatile() } & PAGE_PRESENT == 0 {
                next += 1;
            }
            return Some(((base >> shift) + (next - index) as u64) << shift);
        }
        if entry & PAGE_HUGE != 0 {
            // Not one of the blocks of a program.
            return None;
        }
        parent = physmap::phys_to_virt(PhysAddr::new(entry & ADDR_MASK))?.cast();
        let slot = unsafe { child.add(index) };
        let existing = unsafe { slot.read_volatile() };
        if existing & PAGE_PRESENT == 0 {
            // On any later failure the address-space destructor owns this frame.
            let frame = unsafe { install_empty_table(slot, PAGE_USER)? };
            child = physmap::phys_to_virt(frame)?.cast();
        } else {
            child = physmap::phys_to_virt(PhysAddr::new(existing & ADDR_MASK))?.cast();
        }
    }

    // SAFETY: the page table of `base`, and the lock is held.
    if unsafe { device_pages::has_moved(parent) } {
        return Some(base);
    }
    for index in 0..ENTRIES_PER_TABLE {
        let slot = unsafe { parent.add(index) };
        let mut pte = unsafe { slot.read_volatile() };
        if pte & PAGE_PRESENT == 0 {
            continue;
        }
        if pte & device_pages::PTE_MOVING != 0 {
            // It can be written, only its owner takes note of that.
            pte = pte & !device_pages::PTE_MOVING | PAGE_WRITABLE;
        }
        let phys = pte & ADDR_MASK;
        if pte & PTE_PRIVATE_DEVICE != 0 {
            continue;
        }
        let page = base + (index * FRAME_SIZE) as u64;
        if absent.iter().take_while(|a| a.0 <= page).any(|a| page < a.1) {
            continue;
        }
        let child_pte = if pte & PTE_BORROWED != 0 {
            if pte & PTE_SHARED != 0
                && !shm.visit(base + (index * FRAME_SIZE) as u64, PhysAddr::new(phys))
            {
                return None;
            }
            pte
        } else if pte & PTE_SHARED != 0 {
            // A private fallback would silently break interprocess IPC.
            if !cow_enabled || !cow_refcount_inc_for_fork(phys) {
                return None;
            }
            pte
        } else if cow_enabled
            && pte & PTE_GUEST_RAM == 0
            && pte & PAGE_USER != 0
            && cow_refcount_inc_for_fork(phys)
        {
            // Preserve all permissions, including NX and true read-only text.
            let mut added = PTE_COW;
            if pte & (PAGE_WRITABLE | PTE_COW) == 0 {
                added |= PTE_COW_READONLY;
            }
            if pte & (PAGE_WRITABLE | added) != added {
                // Another CPU can set the Dirty bit at the same time.
                let entry = unsafe { AtomicU64::from_ptr(slot) };
                entry.fetch_or(added, Ordering::AcqRel);
                entry.fetch_and(!(PAGE_WRITABLE | device_pages::PTE_MOVING), Ordering::AcqRel);
            }
            // Nobody has seen the pages of the child yet.
            (pte & !(PAGE_WRITABLE | PTE_COW_SETTLING)) | added
        } else {
            // Saturation and unavailable refcounts fall back to a
            // privately owned copy of private pages only. A copy of
            // an existing CoW mapping must not inherit its ownership bits.
            let frame = copy_private_frame(phys)?;
            let mut flags = pte & !(ADDR_MASK | PTE_COW | PTE_COW_READONLY | PTE_FILE_COW | PTE_GUEST_RAM | PTE_COW_SETTLING);
            if pte & (PTE_COW | PTE_COW_READONLY) == PTE_COW {
                flags |= PAGE_WRITABLE;
            }
            frame.as_u64() | flags
        };
        unsafe { child.add(index).write_volatile(child_pte) };
    }
    Some(base + (1 << 21))
}

fn clone_user_page_directory_inner(
    parent_pd: PhysAddr,
    map_low_identity: bool,
) -> Option<PhysAddr> {
    let child_pd = create_user_page_directory_inner(map_low_identity)?;
    let cow_enabled = crate::memory::physmap::is_ready();
    let Some(mut shm) = crate::ipc::shared_memory::ForkMappings::inherit(parent_pd, child_pd) else {
        destroy_user_page_directory(child_pd);
        return None;
    };

    let unannounced = forking::attach(parent_pd, child_pd);
    let absent = super::vma::parent_only(parent_pd);

    // Native processes share the first 64 MiB with the kernel. Linux ET_EXEC
    // may use these same addresses for normal, private text and data.
    let mut base = if map_low_identity { 0x0400_0000 } else { 0 };
    let end = 1u64 << 47;
    while base < end {
        let saved = lock_page_table_mutation();
        let next = fork_page_table(
            parent_pd, child_pd, base, cow_enabled, &mut shm, &absent,
        );
        unlock_page_table_mutation(saved);
        let Some(next) = next else { break };
        base = next;
    }

    // Drop stale writable parent translations locally and remotely before
    // the child becomes visible. This also applies after a partial failure:
    // a later fork can encounter already-protected pages in the parent.
    if current_cr3() & ADDR_MASK == parent_pd.as_u64() {
        flush_user_translations();
    }
    if unannounced {
        forking::end(parent_pd);
    }
    if base != end || !shm.complete() {
        destroy_user_page_directory(child_pd);
        return None;
    }
    crate::task::debug::forked(parent_pd, child_pd);
    Some(child_pd)
}

/// Map a page in a specific page directory (not necessarily the current one).
/// Temporarily switches CR3 to the target PML4.
///
/// Interrupts are disabled for the duration: a context switch while CR3 is
/// temporarily switched would cause the scheduler to restore a different CR3,
/// making `map_page` silently modify the wrong process's page tables.
pub fn map_page_in_pd(pd_phys: PhysAddr, virt: VirtAddr, phys: PhysAddr, flags: u64) -> bool {
    unsafe {
        let rflags: u64;
        asm!("pushfq; pop {}", out(reg) rflags, options(nomem));
        asm!("cli", options(nostack));
        let old_cr3 = current_cr3();
        asm!("mov cr3, {}", in(reg) pd_phys.as_u64());
        let ok = map_page(virt, phys, flags);
        asm!("mov cr3, {}", in(reg) old_cr3);
        asm!("push {}; popfq", in(reg) rflags);
        ok
    }
}

/// Unmap a single 4K page in a foreign page directory (identified by its
/// physical PML4 address). Temporarily switches CR3 with interrupts disabled.
pub fn unmap_page_in_pd(pd_phys: PhysAddr, virt: VirtAddr) {
    unsafe {
        let rflags: u64;
        asm!("pushfq; pop {}", out(reg) rflags, options(nomem));
        asm!("cli", options(nostack));
        let old_cr3 = current_cr3();
        asm!("mov cr3, {}", in(reg) pd_phys.as_u64());
        unmap_page(virt);
        asm!("mov cr3, {}", in(reg) old_cr3);
        asm!("push {}; popfq", in(reg) rflags);
    }
}

/// Map `count` consecutive 4K pages starting at `start_virt` in the target PD.
/// Allocates physical frames internally. Uses chunked CR3 switches (64 pages
/// per chunk) to avoid long interrupt-disabled windows while still being much
/// faster than per-page CR3 switches.
/// Optionally zeroes each frame through a kernel alias before exposing it at the
/// target user address. Writing through the user VA would fault with SMAP
/// enabled and is also fragile while CR3 is temporarily switched.
///
/// Returns the number of pages mapped on success.
pub fn map_pages_range_in_pd(
    pd_phys: PhysAddr,
    start_virt: VirtAddr,
    count: u64,
    flags: u64,
    zero: bool,
) -> Result<u32, &'static str> {
    map_range_in_pd(pd_phys, start_virt, count, flags, zero, false)
}

/// PT_LOAD segments can share boundary pages. Keep an existing page intact
/// and count only newly allocated frames, all zeroed before publication.
pub(crate) fn map_elf_pages_in_pd(
    pd_phys: PhysAddr, start_virt: VirtAddr, count: u64, flags: u64,
) -> Result<u32, &'static str> {
    map_range_in_pd(pd_phys, start_virt, count, flags, true, true)
}

fn map_range_in_pd(
    pd_phys: PhysAddr, start_virt: VirtAddr, count: u64, flags: u64,
    zero: bool, preserve_present: bool,
) -> Result<u32, &'static str> {
    // Process in chunks of 64 pages (~256 KiB). Each chunk holds interrupts
    // disabled for ~1-2ms. Between chunks, interrupts are re-enabled briefly
    // so IRQs, IPC, and timer ticks can fire on this CPU.
    const CHUNK_SIZE: u64 = 64;

    let mut frames = physical::UserFrames::new(count);
    let mut mapped = 0u32;
    let mut i = 0u64;

    while i < count {
        let chunk_end = core::cmp::min(i + CHUNK_SIZE, count);

        unsafe {
            let rflags: u64;
            asm!("pushfq; pop {}", out(reg) rflags, options(nomem));
            asm!("cli", options(nostack));
            let old_cr3 = current_cr3();
            asm!("mov cr3, {}", in(reg) pd_phys.as_u64());

            let mut err = false;
            for j in i..chunk_end {
                let virt = VirtAddr::new(start_virt.as_u64() + j * FRAME_SIZE as u64);
                if preserve_present && read_pte(virt) & PAGE_PRESENT != 0 {
                    continue;
                }
                match frames.take() {
                    Some(phys) => {
                        if zero && !zero_frame(phys) {
                            physical::free_frame(phys);
                            err = true;
                            break;
                        }
                        if !map_page(virt, phys, flags) {
                            physical::free_frame(phys);
                            err = true;
                            break;
                        }
                        mapped += 1;
                    }
                    None => {
                        err = true;
                        break;
                    }
                }
            }

            asm!("mov cr3, {}", in(reg) old_cr3);
            asm!("push {}; popfq", in(reg) rflags);

            if err {
                return Err("Failed to allocate frame for page range");
            }
        }

        i = chunk_end;
    }

    Ok(mapped)
}

/// Check if a virtual address is mapped in a specific page directory.
/// Temporarily switches CR3 to the target PML4.
///
/// Interrupts are disabled for the duration: same race as `map_page_in_pd`.
pub fn is_mapped_in_pd(pd_phys: PhysAddr, virt: VirtAddr) -> bool {
    unsafe {
        let rflags: u64;
        asm!("pushfq; pop {}", out(reg) rflags, options(nomem));
        asm!("cli", options(nostack));
        let old_cr3 = current_cr3();
        asm!("mov cr3, {}", in(reg) pd_phys.as_u64());

        let mapped = is_page_mapped(virt);

        asm!("mov cr3, {}", in(reg) old_cr3);
        asm!("push {}; popfq", in(reg) rflags);
        mapped
    }
}

/// Whether any of `count` pages is mapped in an address space that the caller
/// keeps alive. Walks the physical map: no change of CR3, and a missing table
/// answers for all of its pages at once.
pub(crate) fn any_mapped_in_pd(pd: PhysAddr, start: u64, count: u64) -> bool {
    let end = start.saturating_add(count.saturating_mul(FRAME_SIZE as u64));
    let mut addr = start;
    'pages: while addr < end {
        let mut entry = pd.as_u64();
        for shift in [39u32, 30, 21, 12] {
            let index = (addr >> shift) as usize & (ENTRIES_PER_TABLE - 1);
            // Without a view of the table the range does not count as free.
            let Some(table) = physmap::phys_to_virt(PhysAddr::new(entry & ADDR_MASK)) else { return true };
            // SAFETY: tables of a live address space, only read.
            entry = unsafe { table.cast::<u64>().add(index).read_volatile() };
            if entry & PAGE_PRESENT == 0 {
                addr = ((addr >> shift) + 1) << shift;
                continue 'pages;
            }
            if shift == 12 || shift != 39 && entry & PAGE_HUGE != 0 {
                return true;
            }
        }
    }
    false
}

/// Update the leaf PTE flags for a page in a foreign page directory.
///
/// The physical frame is preserved. This is used by loaders that need to fill a
/// freshly mapped user page with kernel writes and then drop write permission
/// before the process can execute it.
pub fn set_page_flags_in_pd(pd_phys: PhysAddr, virt: VirtAddr, flags: u64) -> bool {
    set_range_flags_in_pd(pd_phys, virt, 1, flags)
}

/// Change permissions in bounded batches on a private loader page table.
/// Only present 4 KiB leaves are eligible. Restore CR3 and interrupt state
/// before reporting a missing page or starting the next batch.
pub(crate) fn set_range_flags_in_pd(
    pd_phys: PhysAddr, start: VirtAddr, count: u64, flags: u64,
) -> bool {
    for first in (0..count).step_by(64) {
        let end = (first + 64).min(count);
        let ok = unsafe {
            let rflags: u64;
            asm!("pushfq; pop {}", out(reg) rflags, options(nomem));
            asm!("cli", options(nostack));
            let old_cr3 = current_cr3();
            asm!("mov cr3, {}", in(reg) pd_phys.as_u64());
            let ok = (first..end).all(|i| {
                let virt = VirtAddr::new(start.as_u64() + i * FRAME_SIZE as u64);
                let pte = read_pte(virt);
                // A shared page stays shared. Its first write makes a copy.
                let flags = if pte & PTE_COW == 0 {
                    flags
                } else if flags & PAGE_WRITABLE != 0 {
                    (flags & !PAGE_WRITABLE) | (pte & PTE_FILE_COW) | PTE_COW
                } else {
                    flags | (pte & PTE_FILE_COW) | PTE_COW | PTE_COW_READONLY
                };
                pte & PAGE_PRESENT != 0
                    && write_leaf_pte(virt, (pte & ADDR_MASK) | flags | PAGE_PRESENT)
            });
            asm!("mov cr3, {}", in(reg) old_cr3);
            asm!("push {}; popfq", in(reg) rflags);
            ok
        };
        if !ok { return false; }
    }
    true
}

/// Reclaim an inactive user PML4 after its last CPU has switched away.
/// Walk through the permanent physical map so a preempted reaper never
/// saves a dying CR3, and timer interrupts and TLB IPIs can run between
/// bounded frame batches. A teardown never enables IRQs for its caller.
pub fn destroy_user_page_directory(pml4_phys: PhysAddr) {
    debug_assert_ne!(current_cr3() & ADDR_MASK, pml4_phys.as_u64());
    crate::task::debug::space_released(pml4_phys);
    crate::drivers::module::host::space_released(pml4_phys.as_u64());
    forking::end(pml4_phys);
    crate::drivers::gpu::release_process(pml4_phys.as_u64());
    crate::arch::x86::virt::release_process(pml4_phys.as_u64());
    let mut batch = physical::FrameRelease::new();
    let table = |phys: PhysAddr| {
        physmap::phys_to_virt(phys).expect("user page table outside RAM").cast::<u64>()
    };
    let pml4 = table(pml4_phys);
    // SAFETY: the caller has retired this address space. The permanent
    // kernel alias remains stable across preemption and page-table pages
    // are returned only after visiting their last entry.
    unsafe {
        for pml4i in 0..256 {
            let pml4e = pml4.add(pml4i).read_volatile();
            if pml4e & PAGE_PRESENT == 0 {
                continue;
            }
            let pdpt_frame = PhysAddr::new(pml4e & ADDR_MASK);
            let pdpt = table(pdpt_frame);
            for pdpti in 0..ENTRIES_PER_TABLE {
                let pdpte = pdpt.add(pdpti).read_volatile();
                // Never interpret a leaf (e.g. a device mapping) as a table
                // of physical addresses.
                if pdpte & (PAGE_PRESENT | PAGE_HUGE) != PAGE_PRESENT {
                    continue;
                }
                let pd_frame = PhysAddr::new(pdpte & ADDR_MASK);
                let pd = table(pd_frame);
                for pdi in 0..ENTRIES_PER_TABLE {
                    let pde = pd.add(pdi).read_volatile();
                    if blocks::is_block(pde) {
                        blocks::retire(&mut batch, pde);
                        continue;
                    }
                    if pde & (PAGE_PRESENT | PAGE_HUGE) != PAGE_PRESENT
                        || is_kernel_low_identity_pde(pml4i, pdpti, pdi, pde)
                    {
                        continue;
                    }
                    let pt_frame = PhysAddr::new(pde & ADDR_MASK);
                    let pt = table(pt_frame);
                    for pti in 0..ENTRIES_PER_TABLE {
                        if let Some(frame) = detach_user_frame(pt.add(pti).read_volatile()) {
                            batch.push(frame);
                        }
                    }
                    batch.push(pt_frame);
                }
                batch.push(pd_frame);
            }
            batch.push(pdpt_frame);
        }
    }
    drop(batch);
    // Registry keys must be gone before the root can be reused.
    crate::ipc::shared_memory::cleanup_address_space(pml4_phys);
    crate::ipc::event_bus::space_ended(pml4_phys.as_u64());
    physical::free_frame(pml4_phys);
}

/// Resolve a demand-zero fault under the same lock as map, unmap and fork.
/// Some user faults enter with IRQs enabled, whereas a nested kernel heap
/// fault cannot wait on a separate lock owned by the interrupted thread.
/// Return Some(true) only to the CPU that installed the page.
fn demand_zero_page(virt: VirtAddr, flags: u64) -> Option<bool> {
    demand_page(virt, flags, None)
}

fn demand_page(virt: VirtAddr, flags: u64, shared: Option<PhysAddr>) -> Option<bool> {
    let saved = lock_page_table_mutation();
    let result = demand_page_locked(virt, flags, shared);
    unlock_page_table_mutation(saved);
    result
}

fn demand_page_locked(virt: VirtAddr, flags: u64, shared: Option<PhysAddr>) -> Option<bool> {
    let (pte, slot) = lookup_pte(virt, flags);
    if pte & PAGE_PRESENT != 0 {
        // A sibling installed this mapping while we entered the fault.
        // A write to a CoW page retries with a protection fault.
        unsafe { asm!("invlpg [{}]", in(reg) virt.as_u64(), options(nostack, preserves_flags)) };
        return Some(false);
    }
    // Only a genuinely empty slot can be faulted in. Non-present
    // entries can still own a frame (e.g. a kernel stack guard).
    if pte != 0 {
        return None;
    }
    let install = |frame: PhysAddr, bits: u64| {
        let Some(slot) = slot else {
            // Missing table or ancestor PAGE_USER promotion.
            return map_page_locked(virt, frame, bits);
        };
        // No other mapping writer can change the walk above while
        // this lock is held. Publish only after zeroing or retaining.
        unsafe { publish_leaf(slot, virt, frame, bits) };
        true
    };
    if let Some(frame) = shared {
        if !retain_shared_frame(frame) { return None; }
        let extra = if flags & PAGE_WRITABLE == 0 { PTE_SHARED_READONLY } else { 0 };
        if !install(frame, flags | PTE_SHARED | extra) {
            release_shared_frame(frame);
            return None;
        }
        return Some(true);
    }
    let phys = physical::alloc_frame_with(physical::FrameAllocPolicy::Any)?;
    if !zero_frame(phys) || !install(phys, flags) {
        physical::free_frame(phys);
        return None;
    }
    Some(true)
}

/// Handle a non-present page fault inside the committed kernel heap.
pub fn handle_heap_demand_page(vaddr: u64) -> bool {
    let heap_start = crate::memory::heap::HEAP_START;
    let committed = crate::memory::heap::HEAP_COMMITTED.load(Ordering::Acquire);
    if vaddr < heap_start || vaddr >= heap_start + committed as u64 {
        return false;
    }
    let page = VirtAddr::new(vaddr & !(FRAME_SIZE as u64 - 1));
    demand_zero_page(page, PAGE_WRITABLE).is_some()
}

/// The kernel uses memory of the program it has checked, and a sibling thread
/// gives the page back with MADV_DONTNEED in between. As for an access of the
/// program itself, there is a new page of zeros then. Interrupts are off.
/// The page is not counted, that needs the lock of the scheduler.
pub(crate) fn handle_returned_page(addr: u64, patient: bool) -> bool {
    if addr >= 1 << 47 {
        return false;
    }
    let pd = PhysAddr::new(current_cr3() & ADDR_MASK);
    super::vma::with_returned_page(pd, addr, patient, demand_install(addr, |page, flags, shared| {
        demand_page(page, flags, shared)
    }))
    .is_some()
}

/// Install the page for a live address with the access its owner allows.
fn demand_mmap_page(
    pd: PhysAddr,
    addr: u64,
    install: impl FnOnce(VirtAddr, u64, Option<PhysAddr>) -> Option<bool>,
) -> Option<bool> {
    super::vma::with_live_mmap(pd, addr, demand_install(addr, install))
}

fn demand_install(
    addr: u64,
    install: impl FnOnce(VirtAddr, u64, Option<PhysAddr>) -> Option<bool>,
) -> impl FnOnce(Option<u8>, Option<PhysAddr>) -> Option<bool> {
    let page = VirtAddr::new(addr & !(FRAME_SIZE as u64 - 1));
    move |protection: Option<u8>, shared: Option<PhysAddr>| {
        // Untracked native mappings retain their previous permissions.
        // Never turn a Linux PROT_NONE reservation into a writable page.
        let prot = protection.unwrap_or(7);
        if prot & 7 == 0 {
            return None;
        }
        install(page, user_flags(prot), shared)
    }
}

/// Entry of a page with the access `prot`: 1 read, 2 write, 4 code.
fn user_flags(prot: u8) -> u64 {
    let mut flags = PAGE_USER;
    if prot & 2 != 0 { flags |= PAGE_WRITABLE; }
    if prot & 4 == 0 { flags |= page_nx_flag(); }
    flags
}

/// The same for another process. `Some(true)` if this added a page to it.
/// A page that is swapped out stays there, only its owner can bring it back.
pub(crate) fn demand_foreign_page(pd: PhysAddr, addr: u64) -> Option<bool> {
    demand_mmap_page(pd, addr, |page, flags, shared| foreign::demand(pd, page, flags, shared))
}

/// Resolve a fault in a live userspace mmap VMA. Complete swap I/O before
/// taking any page-table lock and never overwrite an existing mapping.
pub fn handle_user_mmap_demand_page(vaddr: u64) -> bool {
    let Some(pd) = crate::task::scheduler::current_thread_page_directory() else {
        return false;
    };
    let page = VirtAddr::new(vaddr & !(FRAME_SIZE as u64 - 1));
    if let Some(present) = super::vma::devices::fault(pd, page.as_u64()) {
        return present;
    }
    if let Some(restored) = super::pager::restore(pd, page.as_u64()) {
        return restored;
    }
    if let Some(loaded) = super::vma::lazy_files::fault(pd, page.as_u64()) {
        return loaded;
    }
    if small::fault(pd, page) {
        return true;
    }
    if blocks::fault(pd, vaddr) {
        crate::task::scheduler::adjust_current_user_pages(blocks::PAGES as i32);
        return true;
    }
    let result = demand_mmap_page(pd, vaddr, |page, flags, shared| demand_page(page, flags, shared));
    if result == Some(true) {
        crate::task::scheduler::adjust_current_user_pages(1);
    }
    result.is_some()
}

// ── Dynamic MMIO Allocator ──────────────────────────────────────────────────

use crate::sync::spinlock::Spinlock;

/// Next available virtual address in the kernel MMIO region.
/// Range: 0xFFFF_FFFF_D016_0000 .. 0xFFFF_FFFF_D100_0000 (~240 MiB)
/// Addresses below 0xD016_0000 are reserved for existing hardcoded driver mappings.
static MMIO_NEXT: Spinlock<u64> = Spinlock::new(0xFFFF_FFFF_D016_0000);

/// Allocate a contiguous virtual address range and map physical MMIO pages into it.
///
/// `phys_base` is the physical BAR address, `pages` is the number of 4 KiB pages to map.
/// Returns the virtual base address, or `None` if the MMIO space is exhausted.
///
/// Pages are mapped as Present + Writable + PCD (Page Cache Disable) for MMIO.
pub fn map_mmio(phys_base: PhysAddr, pages: usize) -> Option<VirtAddr> {
    let size = pages as u64 * FRAME_SIZE as u64;
    let mut next = MMIO_NEXT.lock();
    let base = *next;

    // Check we haven't exhausted the MMIO VA region
    if base + size > 0xFFFF_FFFF_D100_0000 {
        return None;
    }
    *next = base + size;
    drop(next);

    // Map each page: Present(0) + Writable(1) + PCD(4) for uncacheable MMIO
    const MMIO_FLAGS: u64 = 0x03 | (1 << 4); // Present | Writable | PCD
    for i in 0..pages {
        let virt = VirtAddr::new(base + i as u64 * FRAME_SIZE as u64);
        let phys = PhysAddr::new(phys_base.as_u64() + i as u64 * FRAME_SIZE as u64);
        map_page(virt, phys, MMIO_FLAGS);
    }

    Some(VirtAddr::new(base))
}

/// Map a single physical page into the kernel virtual address space with
/// normal write-back caching (Present + Writable, no PCD).
///
/// Uses the same MMIO VA pool but with cacheable flags — suitable for
/// VMCS/VMCB/page-table pages that must be accessible to write but whose
/// physical address is used directly by the hardware.
///
/// The virtual mapping is permanent (VA never recycled), which is fine for
/// long-lived kernel structures like VM control pages.
pub fn map_kernel_phys_page(phys: PhysAddr) -> Option<VirtAddr> {
    let mut next = MMIO_NEXT.lock();
    let base = *next;
    if base + FRAME_SIZE as u64 > 0xFFFF_FFFF_D100_0000 {
        return None;
    }
    *next = base + FRAME_SIZE as u64;
    drop(next);

    const KERN_FLAGS: u64 = 0x03; // Present | Writable (write-back, no PCD)
    let virt = VirtAddr::new(base);
    map_page(virt, phys, KERN_FLAGS);
    Some(virt)
}
