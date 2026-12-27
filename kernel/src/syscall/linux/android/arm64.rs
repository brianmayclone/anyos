//! The ARM64 entry point already translates X8, X0..X5 and open flags
//! into the common Linux dispatcher format before AXE applies its policy.
use super::super::layout::{flags, stat};

pub(super) const STAT_SIZE: u64 = stat::SIZE as u64;

/// Bionic may request large files explicitly. LP64 always supports them.
/// Preserve all other bits for the read-only path and descriptor checks.
pub(super) fn open_flags(normalized: u64) -> u64 {
    normalized & !flags::to_x86_64(flags::O_LARGEFILE)
}

#[cfg(test)]
#[test]
fn only_largefile_is_ignored() {
    for bits in [0, 1, 2, flags::O_DIRECT, flags::O_NOFOLLOW, flags::O_DIRECTORY, 1 << 60] {
        assert_eq!(
            open_flags(flags::to_x86_64(bits | flags::O_LARGEFILE)),
            flags::to_x86_64(bits)
        );
    }
    assert_eq!(STAT_SIZE, 128);
}
