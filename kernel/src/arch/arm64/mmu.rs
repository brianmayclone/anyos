//! ARM64 MMU configuration (VMSAv8-A).
//!
//! Configures TCR_EL1, MAIR_EL1, and provides helpers for TTBR0/TTBR1 management.
//! The actual page table manipulation (map/unmap/walk) lives in `memory::paging::arm64`.

/// MAIR_EL1 attribute indices. The first two must match `boot.S`, whose page
/// tables stay in use.
pub const MAIR_DEVICE_NGNRNE: u8 = 0; // Device-nGnRnE (strongly-ordered MMIO)
pub const MAIR_NORMAL_WB: u8 = 1; // Normal Write-Back Cacheable
pub const MAIR_NORMAL_NC: u8 = 2; // Normal Non-Cacheable

/// MAIR_EL1 value — encodes memory attribute types at indices 0-2.
///
/// - Attr0 (0x00): Device-nGnRnE
/// - Attr1 (0xFF): Normal Write-Back, Read-Allocate, Write-Allocate
/// - Attr2 (0x44): Normal Non-Cacheable
const MAIR_VALUE: u64 = (0x00u64) |          // Attr0: Device-nGnRnE
    (0xFFu64 << 8) |     // Attr1: Normal WB (Inner WB-RW-Alloc, Outer WB-RW-Alloc)
    (0x44u64 << 16); // Attr2: Normal NC (Inner NC, Outer NC)

/// TCR_EL1 configuration for 48-bit VA, 4 KiB granule.
///
/// - T0SZ = 16 (48-bit user VA)
/// - T1SZ = 16 (48-bit kernel VA)
/// - TG0 = 0b00 (4 KiB granule for TTBR0)
/// - TG1 = 0b10 (4 KiB granule for TTBR1)
/// - IPS = 0b101 (48-bit PA)
/// - SH0/SH1 = 0b11 (Inner Shareable)
/// - ORGN0/IRGN0/ORGN1/IRGN1 = 0b01 (WB-RW-Alloc)
/// - TBI0 = 1 (programs may mark the top byte of an address, as on Linux)
const TCR_VALUE: u64 = {
    let t0sz: u64 = 16;
    let t1sz: u64 = 16;
    let tg0: u64 = 0b00; // 4 KiB
    let tg1: u64 = 0b10; // 4 KiB
    let sh0: u64 = 0b11; // Inner Shareable
    let sh1: u64 = 0b11;
    let orgn0: u64 = 0b01; // WB-RW-Alloc
    let irgn0: u64 = 0b01;
    let orgn1: u64 = 0b01;
    let irgn1: u64 = 0b01;
    let ips: u64 = 0b101; // 48-bit PA (256 TiB)
    let tbi0: u64 = 1;

    t0sz | (t1sz << 16)
        | (tg0 << 14)
        | (tg1 << 30)
        | (sh0 << 12)
        | (sh1 << 28)
        | (orgn0 << 10)
        | (irgn0 << 8)
        | (orgn1 << 26)
        | (irgn1 << 24)
        | (ips << 32)
        | (tbi0 << 37)
};

/// Initialize the MMU configuration registers (TCR_EL1, MAIR_EL1).
///
/// This must be called early in boot, before enabling the MMU.
/// The actual TTBR0/TTBR1 setup and SCTLR_EL1.M enable happens in boot.S.
pub fn init() {
    unsafe {
        // Set MAIR_EL1
        core::arch::asm!("msr mair_el1, {}", in(reg) MAIR_VALUE, options(nostack));

        // Set TCR_EL1
        core::arch::asm!("msr tcr_el1, {}", in(reg) TCR_VALUE, options(nostack));

        // Barrier to ensure configuration is visible
        core::arch::asm!("isb", options(nostack));
    }
    crate::serial_verbose_println!(
        "[OK] MMU configured: TCR={:#018x} MAIR={:#018x}",
        TCR_VALUE,
        MAIR_VALUE
    );
}

/// Read TTBR0_EL1 (user page table base).
#[inline]
pub fn read_ttbr0() -> u64 {
    let val: u64;
    unsafe {
        core::arch::asm!("mrs {}, ttbr0_el1", out(reg) val, options(nomem, nostack));
    }
    val
}

/// Switch to the address space of another program. All of them share one
/// ASID, so this processor has to forget the pages of the previous one.
#[inline]
pub fn write_ttbr0(val: u64) {
    unsafe {
        core::arch::asm!(
            "msr ttbr0_el1, {}",
            "isb",
            "tlbi vmalle1",
            "dsb nsh",
            "isb",
            in(reg) val,
            options(nostack),
        );
    }
}

/// Read TTBR1_EL1 (kernel page table base).
#[inline]
pub fn read_ttbr1() -> u64 {
    let val: u64;
    unsafe {
        core::arch::asm!("mrs {}, ttbr1_el1", out(reg) val, options(nomem, nostack));
    }
    val
}

/// Write TTBR1_EL1 (kernel page table base) with barrier.
#[inline]
pub fn write_ttbr1(val: u64) {
    unsafe {
        core::arch::asm!(
            "msr ttbr1_el1, {}",
            "isb",
            in(reg) val,
            options(nostack),
        );
    }
}

/// Invalidate the entire TLB of all processors, after all earlier changes of
/// page tables can be seen.
#[inline]
pub fn flush_tlb_all() {
    unsafe {
        core::arch::asm!("dsb ishst", "tlbi vmalle1is", "dsb ish", "isb", options(nostack),);
    }
}

/// Invalidate the entry of one page on all processors. Above the 44 bits of
/// the page number are a hint for the table level and the ASID, both 0.
#[inline]
pub fn flush_tlb_va(vaddr: u64) {
    unsafe {
        core::arch::asm!(
            "dsb ishst",
            "tlbi vale1is, {}",
            "dsb ish",
            "isb",
            in(reg) (vaddr >> 12) & 0xFFF_FFFF_FFFF,
            options(nostack),
        );
    }
}

/// New entries can be used from now on, by the table walks of all processors.
/// Enough where the old entry was not valid, since a TLB never keeps those.
#[inline]
pub fn publish_tables() {
    unsafe {
        core::arch::asm!("dsb ishst", "isb", options(nostack));
    }
}

/// Bytes that were written as data can be executed after this.
pub fn sync_code(start: *mut u8, len: usize) {
    let sizes: u64;
    unsafe {
        core::arch::asm!("mrs {}, ctr_el0", out(reg) sizes, options(nomem, nostack));
    }
    let line = 4usize << (sizes >> 16 & 15);
    let first = start as usize & !(line - 1);
    for at in (first..start as usize + len).step_by(line) {
        unsafe {
            core::arch::asm!("dc cvau, {}", in(reg) at, options(nostack));
        }
    }
    unsafe {
        core::arch::asm!("dsb ish", "ic ialluis", "dsb ish", "isb", options(nostack));
    }
}
