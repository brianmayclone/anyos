//! Linux programs may migrate after exec. Only advertise instructions that
//! every online CPU supports and whose state the kernel preserves (FP/SIMD,
//! no SVE, SME, pointer authentication, MTE or extra PSTATE fields).
use core::sync::atomic::{AtomicU64, Ordering};

// Linux arm64 asm/hwcap.h bit, first bit of the register field, minimum value.
type Capability = (u32, u32, u64);

const ISAR0: &[Capability] = &[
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
    (27, 52, 1), // FLAGM
];

const ISAR1: &[Capability] = &[
    (13, 12, 1), // JSCVT
    (14, 16, 1), // FCMA
    (15, 20, 1), // LRCPC
    (16, 0, 1),  // DCPOP (SCTLR_EL1.UCI is enabled at boot)
    (26, 20, 2), // ILRCPC
    (29, 36, 1), // SB
];

const ISAR0_2: &[Capability] = &[
    (7, 52, 2),  // FLAGM2
    (16, 60, 1), // RNG
];

const ISAR1_2: &[Capability] = &[
    (0, 0, 2),   // DCPODP
    (8, 32, 1),  // FRINT
    (13, 52, 1), // I8MM
    (14, 44, 1), // BF16
    (15, 48, 1), // DGH
    (32, 44, 2), // EBF16
];

/// More settings in FPCR. The kernel keeps all of that register, and is built
/// without floating point itself.
const MMFR1_2: &[Capability] = &[(20, 44, 1)]; // AFP

fn bits(register: u64, fields: &[Capability]) -> u64 {
    let mut caps = 0;
    for &(bit, first, least) in fields {
        if (register >> first) & 15 >= least {
            caps |= 1 << bit;
        }
    }
    caps
}

fn capabilities(isar0: u64, isar1: u64, pfr0: u64, mmfr2: u64) -> (u64, u64) {
    let mut caps = bits(isar0, ISAR0) | bits(isar1, ISAR1) | bits(mmfr2, &[(25, 32, 1)]); // USCAT
    // FP and AdvSIMD use signed fields. -1 means absent, 1 adds half precision.
    for i in 0..2 {
        let value = (pfr0 >> (16 + 4 * i)) & 15;
        if value < 8 {
            caps |= 1 << i;
            if value >= 1 {
                caps |= 1 << (9 + i);
            }
        }
    }
    (caps, bits(isar0, ISAR0_2) | bits(isar1, ISAR1_2))
}

/// Programs may read the identification registers, see id_registers.rs.
#[cfg(target_arch = "aarch64")]
const CPUID: u64 = 1 << 11;

struct Common(AtomicU64, AtomicU64);

impl Common {
    fn include(&self, (first, second): (u64, u64)) {
        self.0.fetch_and(first, Ordering::AcqRel);
        self.1.fetch_and(second, Ordering::AcqRel);
    }

    fn get(&self) -> (u64, u64) {
        (self.0.load(Ordering::Acquire), self.1.load(Ordering::Acquire))
    }
}

#[cfg(target_arch = "aarch64")]
// Boot samples the BSP first, then each AP before announcing it online.
// Userspace starts after the last AP has reported.
static COMMON: Common = Common(AtomicU64::new(u64::MAX), AtomicU64::new(u64::MAX));

#[cfg(target_arch = "aarch64")]
pub(crate) fn include_cpu() {
    let (isar0, isar1, pfr0, mmfr2, mmfr1): (u64, u64, u64, u64, u64);
    // SAFETY: read-only processor identification registers at EL1.
    unsafe {
        core::arch::asm!(
            "mrs {}, id_aa64isar0_el1",
            "mrs {}, id_aa64isar1_el1",
            "mrs {}, id_aa64pfr0_el1",
            "mrs {}, id_aa64mmfr2_el1",
            "mrs {}, id_aa64mmfr1_el1",
            out(reg) isar0, out(reg) isar1, out(reg) pfr0, out(reg) mmfr2, out(reg) mmfr1,
            options(nomem, nostack, preserves_flags),
        );
    }
    let (first, second) = capabilities(isar0, isar1, pfr0, mmfr2);
    COMMON.include((first, second | bits(mmfr1, MMFR1_2)));
}

/// A CPU released by firmware may still arrive after the boot timeout.
#[cfg(target_arch = "aarch64")]
pub(crate) fn missing_cpu() {
    COMMON.include((0, 0));
}

#[cfg(target_arch = "aarch64")]
pub fn linux() -> (u64, u64) {
    let (first, second) = COMMON.get();
    (first | CPUID, second)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cortex_a72_and_optional_units() {
        assert_eq!(capabilities(0x0001_1120, 0, 0x2222, 0), (0xfb, 0));
        assert_eq!(capabilities(0x0001_0000, 0, 0x2222, 0), (0x83, 0));
        assert_eq!(capabilities(0, 0, 0xff_0000, 0), (0, 0));
        assert_eq!(capabilities(0x20_0000, 0, 0x11_0000, 0), (0x703, 0));
    }

    #[test]
    fn optional_instructions_and_excluded_state() {
        let isar0 = (1 << 60) | (2 << 52);
        let isar1 = (1 << 52) | (1 << 48) | (2 << 44) | (1 << 36) | (1 << 32)
            | (2 << 20) | (1 << 16) | (1 << 12) | 2;
        let (first, second) = capabilities(isar0, isar1, 0, 1 << 32);
        assert_eq!(first, 0x2e01_e003);
        assert_eq!(second, 0x1_0001_e181);
        // PAC fields and PFR0.SVE / DIT must not imply usable state.
        assert_eq!(capabilities(0, 0x1100_0110, (1 << 32) | (1 << 48), 0), (3, 0));
    }

    #[test]
    fn heterogeneous_cpus_intersect_features_not_raw_registers() {
        let common = Common(AtomicU64::new(u64::MAX), AtomicU64::new(u64::MAX));
        common.include(capabilities(0x20, 2 << 44, 0x11_0000, 0));
        common.include(capabilities(0x10, 1 << 44, 0, 0));
        assert_eq!(common.get(), (0xb, 1 << 14));
        common.include((0, 0));
        common.include((u64::MAX, u64::MAX));
        assert_eq!(common.get(), (0, 0));
    }
}
