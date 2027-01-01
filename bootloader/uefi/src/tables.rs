//! The page tables with which the kernel starts.
use super::*;

pub fn build_page_tables(fb_addr: u64, fb_pitch: u32, fb_height: u32, kernel_phys_start: u64) {
    let kernel_high_phys_base = kernel_phys_start - KERNEL_LINK_PHYS_BASE;
    if (kernel_high_phys_base & 0x1F_FFFF) != 0 {
        panic!("Kernel physical load address is not compatible with 2 MiB higher-half mapping");
    }

    // Clear page table pages. Keep this explicit because the low boot layout is
    // intentionally sparse around the trampoline and BootInfo pages.
    zero_page(PD_FB_ADDR);
    zero_page(PML4_ADDR);
    zero_page(PDPT_LOW_ADDR);
    zero_page(PD_LOW_ADDR);
    zero_page(PDPT_HIGH_ADDR);
    zero_page(PD_HIGH_ADDR);

    let write64 = |addr: u64, val: u64| unsafe {
        core::ptr::write_volatile(addr as *mut u64, val);
    };

    // PML4[0] -> PDPT_LOW (identity map)
    write64(PML4_ADDR + 0 * 8, PDPT_LOW_ADDR | PT_BASE_FLAGS);
    // PML4[511] -> PDPT_HIGH (higher-half kernel)
    write64(PML4_ADDR + 511 * 8, PDPT_HIGH_ADDR | PT_BASE_FLAGS);

    // PDPT_LOW[0] -> PD_LOW (first 1 GiB)
    write64(PDPT_LOW_ADDR + 0 * 8, PD_LOW_ADDR | PT_BASE_FLAGS);

    // PD_LOW: identity map first 128 MiB with 2 MiB pages. This matches the
    // BIOS Stage 2 window and leaves room for the current kernel plus BSS/stack.
    for i in 0u64..(LOW_IDENTITY_MAP_SIZE / 0x20_0000) {
        write64(PD_LOW_ADDR + i * 8, (i * 0x20_0000) | PT_PAGE_FLAGS);
    }

    // PDPT_HIGH[510] -> dedicated kernel high-half PD.
    write64(PDPT_HIGH_ADDR + 510 * 8, PD_HIGH_ADDR | PT_BASE_FLAGS);

    // Higher-half kernel mapping. The kernel is linked as if its physical LMA
    // starts at 1 MiB, but UEFI may reserve that exact address. Map the linked
    // virtual window onto the actual selected physical load region.
    for i in 0u64..(KERNEL_HIGH_MAP_SIZE / 0x20_0000) {
        write64(
            PD_HIGH_ADDR + i * 8,
            (kernel_high_phys_base + i * 0x20_0000) | PT_PAGE_FLAGS,
        );
    }

    // Framebuffer mapping: dynamically determine the correct PDPT entry and
    // map enough 2 MiB pages for the active GOP mode. The old fixed 16 MiB
    // window was too small for larger modes and also truncated UEFI framebuffers
    // that firmware placed above 4 GiB.
    if fb_addr != 0 {
        let pdpt_index = fb_addr >> 30; // which 1 GiB block
        if pdpt_index >= 512 {
            return;
        }

        // Link PD_FB to the correct PDPT entry (skip if PDPT[0] — PD_LOW is there)
        if pdpt_index > 0 {
            write64(PDPT_LOW_ADDR + pdpt_index * 8, PD_FB_ADDR | PT_BASE_FLAGS);
        }

        let fb_aligned = fb_addr & !0x1F_FFFF; // 2 MiB align down
        let pd_index = (fb_addr & 0x3FFF_FFFF) >> 21;
        let fb_bytes = (fb_pitch as u64).saturating_mul(fb_height as u64);
        let fb_offset = fb_addr.saturating_sub(fb_aligned);
        let pages_2m =
            ((fb_offset.saturating_add(fb_bytes).saturating_add(0x1F_FFFF)) / 0x20_0000).max(1);

        // Use PD_FB for non-zero PDPT entries, PD_LOW for PDPT[0]
        let target_pd = if pdpt_index == 0 {
            PD_LOW_ADDR
        } else {
            PD_FB_ADDR
        };

        for i in 0u64..pages_2m {
            let idx = pd_index + i;
            if idx < 512 {
                write64(
                    target_pd + idx * 8,
                    (fb_aligned + i * 0x20_0000) | PT_PAGE_FLAGS,
                );
            }
        }
    }
}

fn zero_page(addr: u64) {
    unsafe {
        core::ptr::write_bytes(addr as *mut u8, 0, 4096);
    }
}
