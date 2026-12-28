//! What Windows programs learn about an ARM64 processor, see shared_data.rs.

/// IMAGE_FILE_MACHINE_ARM64
pub(super) const MACHINE: u16 = 0xaa64;
/// PROCESSOR_ARCHITECTURE_ARM64
pub(super) const ARCHITECTURE: u16 = 12;

/// Always there: PF_NX_ENABLED, PF_FASTFAIL_AVAILABLE, PF_ARM_DIVIDE_INSTRUCTION,
/// PF_ARM_64BIT_LOADSTORE_ATOMIC and PF_ARM_V8_INSTRUCTIONS.
const ALWAYS: [usize; 5] = [12, 23, 24, 25, 29];

/// Number of the feature and the bits of the Linux list that it needs.
const OPTIONAL: [(usize, u64); 9] = [
    (18, 1 << 0 | 1 << 1),                   // PF_ARM_VFP_32_REGISTERS: FP, ASIMD
    (19, 1 << 1),                            // PF_ARM_NEON_INSTRUCTIONS
    (27, 1 << 0),                            // PF_ARM_FMAC_INSTRUCTIONS
    (30, 1 << 3 | 1 << 4 | 1 << 5 | 1 << 6), // PF_ARM_V8_CRYPTO: AES, PMULL, SHA1, SHA2
    (31, 1 << 7),                            // PF_ARM_V8_CRC32
    (34, 1 << 8),                            // PF_ARM_V81_ATOMIC
    (43, 1 << 20),                           // PF_ARM_V82_DP
    (44, 1 << 13),                           // PF_ARM_V83_JSCVT
    (45, 1 << 15),                           // PF_ARM_V83_LRCPC
];

/// What every processor of the computer can do.
pub(super) fn features() -> impl Iterator<Item = usize> {
    let has = crate::arch::arm64::hwcap::linux().0;
    let optional = OPTIONAL.into_iter().filter(move |&(_, needs)| has & needs == needs);
    ALWAYS.into_iter().chain(optional.map(|(feature, _)| feature))
}
