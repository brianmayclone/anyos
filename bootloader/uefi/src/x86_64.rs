// x86-64 identity and higher-half mappings and final CR3 transition.
#[inline(always)]
fn map_kernel(fb_addr: u64, fb_pitch: u32, fb_height: u32, kernel_high_phys_base: u64) {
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

// -- Jump to kernel -----------------------------------------------------------

unsafe fn jump_to_kernel(kernel_entry_phys: u64) -> ! {
    asm!("cli", options(nomem, nostack, preserves_flags));

    // Build a small trampoline at TRAMPOLINE_ADDR (0x8000), which is within
    // the identity-mapped first 128 MiB. We MUST switch CR3 from code that is
    // mapped in BOTH the old (UEFI) and new (our) page tables. The UEFI
    // bootloader's code is at a UEFI-allocated address (likely above 128 MiB)
    // which is NOT in our identity map — switching CR3 here would triple-fault.
    //
    // Trampoline expects:
    //   RDI = PML4 physical address (for CR3)
    //   RSI = new stack pointer
    //   RDX = boot_info address (passed to kernel in RDI)
    //   RCX = kernel entry address
    //
    // Trampoline code:
    //   cli               ; FA           — firmware must not leak IF=1 to kernel
    //   mov cr3, rdi      ; 0F 22 DF     — switch to our page tables
    //   mov rsp, rsi      ; 48 89 F4     — set up kernel stack
    //   mov rdi, rdx      ; 48 89 D7     — RDI = boot_info for kernel
    //   jmp rcx           ; FF E1        — jump to kernel entry
    let trampoline: [u8; 12] = [
        0xFA, // cli
        0x0F, 0x22, 0xDF, // mov cr3, rdi
        0x48, 0x89, 0xF4, // mov rsp, rsi
        0x48, 0x89, 0xD7, // mov rdi, rdx
        0xFF, 0xE1, // jmp rcx
    ];

    core::ptr::copy_nonoverlapping(
        trampoline.as_ptr(),
        TRAMPOLINE_ADDR as *mut u8,
        trampoline.len(),
    );

    // CR0: clear EM (bit 2) and TS (bit 3), set MP (bit 1) and NE (bit 5)
    asm!(
        "mov rax, cr0",
        "and eax, ~0x0C",
        "or eax, 0x22",
        "mov cr0, rax",
        out("rax") _,
        options(nomem, nostack),
    );

    // CR4: set OSFXSR (bit 9) and OSXMMEXCPT (bit 10)
    asm!(
        "mov rax, cr4",
        "or eax, 0x600",
        "mov cr4, rax",
        out("rax") _,
        options(nomem, nostack),
    );

    // Initialize FPU
    asm!("fninit", options(nomem, nostack));

    // Jump to trampoline — it will switch CR3 and jump to the kernel.
    // Use explicit register constraints so the compiler knows exactly which
    // registers are in use and won't allocate conflicting operands.
    asm!(
        "jmp {trampoline}",
        in("rdi") PML4_ADDR,
        in("rsi") 0x200000u64,
        in("rdx") BOOT_INFO_ADDR,
        in("rcx") kernel_entry_phys,
        trampoline = in(reg) TRAMPOLINE_ADDR,
        options(noreturn),
    );
}
