// SPDX-License-Identifier: MIT
//! Host model for the legacy processor queries imported by display drivers.
mod kernel {
    use std::sync::atomic::{AtomicU32, Ordering};
    pub static COUNT: AtomicU32 = AtomicU32::new(1);

    pub fn processors(group: u16) -> u32 {
        assert_eq!(group, 0);
        COUNT.load(Ordering::Relaxed)
    }
}
#[path = "../../../drivers/nt/executive/processors.rs"]
mod processors;

#[test]
fn count_and_affinity_describe_group_zero() {
    let count: extern "win64" fn() -> u32 = processors::maximum;
    let active: extern "win64" fn() -> u64 = processors::active;
    for (n, mask) in [(1, 1), (2, 3), (33, 0x1_ffff_ffff), (64, u64::MAX)] {
        kernel::COUNT.store(n, std::sync::atomic::Ordering::Relaxed);
        assert_eq!(count(), n);
        assert_eq!(active(), mask);
    }
}
