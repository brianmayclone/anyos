/*
 * processor_start.h: first steps of every ARM64 processor, for boot.S and
 * ap_startup.S. All processors need the same translation registers, since
 * they use the same page tables.
 */

/* From EL2 or EL1 to EL1 with the MMU and the caches off. Changes x0, x1. */
.macro enter_el1
    /* Check current exception level */
    mrs     x1, CurrentEL
    and     x1, x1, #0xC       /* Extract EL bits [3:2] */
    cmp     x1, #0x8           /* EL2? */
    b.ne    .Lat_el1\@

    /* --- EL2 → EL1 transition --- */
    mov     x0, #(1 << 31)     /* HCR_EL2.RW = 1 (AArch64 at EL1) */
    msr     hcr_el2, x0

    /* GICv3: Enable system register interface at EL2 and allow EL1 access.
     * Without this, ICC_* system register writes at EL1 may be ignored. */
    mrs     x0, icc_sre_el2
    orr     x0, x0, #0x1       /* SRE (bit 0) */
    orr     x0, x0, #0x8       /* Enable (bit 3) */
    msr     icc_sre_el2, x0
    isb

    /* Timer: Allow EL1 access to physical counter and timer.
     * EL1PCTEN (bit 0) + EL1PCEN (bit 1) */
    mov     x0, #0x3
    msr     cnthctl_el2, x0
    msr     cntvoff_el2, xzr   /* No offset between the two counters */

    mov     x0, #0x3C5         /* SPSR: EL1h, DAIF masked */
    msr     spsr_el2, x0

    adr     x0, .Lat_el1\@
    msr     elr_el2, x0

    eret

.Lat_el1\@:
    /* --- Now running at EL1, MMU off --- */

    /* Disable MMU and caches while setting up page tables */
    mrs     x0, sctlr_el1
    bic     x0, x0, #(1 << 0)  /* M: MMU disable */
    bic     x0, x0, #(1 << 2)  /* C: Data cache disable */
    bic     x0, x0, #(1 << 12) /* I: Instruction cache disable */
    msr     sctlr_el1, x0
    isb
.endm

/* MAIR_EL1 and TCR_EL1. Changes x0. */
.macro translation_registers
    /* ---- MAIR_EL1 ----
     * Attr[0] = 0x00 : Device-nGnRnE (MMIO: UART, GIC)
     * Attr[1] = 0xFF : Normal, Inner/Outer Write-Back, Read-Allocate, Write-Allocate
     * Attr[2] = 0x44 : Normal, not cached (picture memory)
     * The same numbers as in arch/arm64/mmu.rs and pte.rs.
     */
    ldr     x0, =0x44FF00
    msr     mair_el1, x0

    /* ---- TCR_EL1 ----
     * T0SZ  = 16  (48-bit VA for TTBR0)   bits[5:0]   = 0x10
     * T1SZ  = 16  (48-bit VA for TTBR1)   bits[21:16] = 0x10
     * TG0   = 0b00  (4 KiB for TTBR0)     bits[15:14] = 0b00
     * TG1   = 0b10  (4 KiB for TTBR1)     bits[31:30] = 0b10
     * SH0   = 0b11  (Inner Shareable)      bits[13:12] = 0b11
     * SH1   = 0b11  (Inner Shareable)      bits[29:28] = 0b11
     * ORGN0 = 0b01  (WB RA WA)            bits[11:10] = 0b01
     * IRGN0 = 0b01  (WB RA WA)            bits[9:8]   = 0b01
     * ORGN1 = 0b01                         bits[27:26] = 0b01
     * IRGN1 = 0b01                         bits[25:24] = 0b01
     * IPS   = 0b101  (48-bit PA)           bits[34:32] = 0b101
     * TBI0  = 1  (programs mark addresses) bit[37]     = 1
     */
    ldr     x0, =0x00000025B5103510
    msr     tcr_el1, x0
    isb
.endm

/* TTBR0_EL1 and TTBR1_EL1 are set. The code must run at an address that is
 * the same in both worlds. Changes x0. */
.macro mmu_on
    /* Ensure page table writes are visible */
    dsb     ish
    isb

    /* Invalidate all TLB entries */
    tlbi    vmalle1
    dsb     ish
    isb

    /* ---- Enable MMU ---- */
    mrs     x0, sctlr_el1
    orr     x0, x0, #(1 << 0)      /* M: MMU enable */
    orr     x0, x0, #(1 << 2)      /* C: Data cache enable */
    orr     x0, x0, #(1 << 12)     /* I: Instruction cache enable */
    /* Programs may clear memory with DC ZVA, make code at run time and wait */
    orr     x0, x0, #(3 << 14)     /* DZE, UCT */
    orr     x0, x0, #(1 << 16)     /* nTWI */
    orr     x0, x0, #(1 << 18)     /* nTWE */
    orr     x0, x0, #(1 << 26)     /* UCI */
    /* The kernel reads and writes the memory of programs directly, as on
     * x86-64. SPAN: entering the kernel does not forbid that. */
    orr     x0, x0, #(1 << 23)
    msr     sctlr_el1, x0
    isb
    /* nAA: ordered loads and stores may cross 16 bytes, as on Windows. x86
     * programs do that often, and each fault costs more than the access. */
    mrs     x0, id_aa64mmfr2_el1
    ubfx    x0, x0, #32, #4        /* AT: known since ARMv8.4 */
    cbz     x0, .Lno_naa\@
    mrs     x0, sctlr_el1
    orr     x0, x0, #(1 << 6)
    msr     sctlr_el1, x0
    isb
.Lno_naa\@:
    mrs     x0, id_aa64mmfr1_el1
    ubfx    x0, x0, #20, #4        /* PAN: known since ARMv8.1 */
    cbz     x0, .Lno_pan\@
    .inst   0xd500409f             /* msr pan, #0 */
.Lno_pan\@:
.endm
