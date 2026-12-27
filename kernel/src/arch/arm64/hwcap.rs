//! What this processor can do, as Linux tells its programs in AT_HWCAP.

/// Bit of the capability, first bit of the field in the ID register and the
/// smallest value of the field that includes it.
type Capability = (u32, u32, u64);

const ISAR0: [Capability; 13] = [
    (3, 4, 1),   // AES
    (4, 4, 2),   // PMULL
    (5, 8, 1),   // SHA1
    (6, 12, 1),  // SHA2
    (7, 16, 1),  // CRC32
    (8, 20, 2),  // ATOMICS
    (12, 28, 1), // ASIMDRDM
    (17, 32, 1), // SHA3
    (18, 36, 1), // SM3
    (19, 40, 1), // SM4
    (20, 44, 1), // ASIMDDP
    (21, 12, 2), // SHA512
    (23, 48, 1), // ASIMDFHM
];

const fn field(register: u64, first: u32) -> u64 {
    register >> first & 15
}

const fn capabilities(isar0: u64, pfr0: u64) -> u64 {
    let mut caps = 0;
    let mut i = 0;
    while i < ISAR0.len() {
        let (bit, first, least) = ISAR0[i];
        if field(isar0, first) >= least {
            caps |= 1 << bit;
        }
        i += 1;
    }
    // 15 means that there is no such unit, 1 adds half precision.
    let mut i = 0;
    while i < 2 {
        let value = field(pfr0, 16 + 4 * i);
        if value != 15 {
            caps |= 1 << i;
            if value >= 1 {
                caps |= 1 << (9 + i);
            }
        }
        i += 1;
    }
    caps
}

/// SVE and the like are left out, the kernel does not save their registers.
/// CPUID as well, programs cannot read the ID registers here.
pub fn linux() -> u64 {
    let (isar0, pfr0): (u64, u64);
    // SAFETY: both registers only describe the processor.
    unsafe {
        core::arch::asm!("mrs {}, id_aa64isar0_el1", out(reg) isar0, options(nomem, nostack, preserves_flags));
        core::arch::asm!("mrs {}, id_aa64pfr0_el1", out(reg) pfr0, options(nomem, nostack, preserves_flags));
    }
    capabilities(isar0, pfr0)
}

const _: () = {
    // Cortex-A72 with and without the instructions for encryption
    assert!(capabilities(0x0001_1120, 0x2222) == 0xff & !4);
    assert!(capabilities(0x0001_0000, 0x2222) == 0x83);
    // no floating point
    assert!(capabilities(0, 0xff_0000) == 0);
    assert!(capabilities(0x20_0000, 0x11_0000) == 0x703);
};
