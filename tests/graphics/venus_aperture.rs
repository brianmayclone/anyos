//! rustc --edition 2021 --test tests/graphics/venus_aperture.rs
extern crate alloc;
#[path = "../../kernel/src/drivers/gpu/virtio_gpu/venus/aperture.rs"]
mod aperture;
use aperture::Aperture;

const MIB: u64 = 1 << 20;
const WINDOW: u64 = 512 * MIB;

#[test]
fn separate_clients_and_reuse_only_after_release() {
    let (mut a, mut b, mut busy) = (Aperture::default(), Aperture::default(), 0);
    assert_eq!(a.reserve(&mut busy, WINDOW, 4096), Some(16 * MIB));
    assert_eq!(b.reserve(&mut busy, WINDOW, 32 * MIB), Some(32 * MIB));
    assert_eq!(a.reserve(&mut busy, WINDOW, 32 * MIB), Some(64 * MIB));
    assert_eq!(
        a.reserve(&mut busy, WINDOW, 16 * MIB - 4096),
        Some(16 * MIB + 4096)
    );
    b.release(&mut busy);
    assert_eq!(a.reserve(&mut busy, WINDOW, 32 * MIB), Some(32 * MIB));
    a.release(&mut busy);
    assert_eq!(busy, 0);
}

#[test]
fn quota_and_window_bounds() {
    let (mut a, mut busy) = (Aperture::default(), 0);
    for size in [0, 1, 64 * MIB + 4096, u64::MAX] {
        assert_eq!(a.reserve(&mut busy, WINDOW, size), None);
    }
    assert_eq!(a.reserve(&mut busy, 32 * MIB - 1, 4096), None);
    assert_eq!(busy, 0);
    for i in 0..4 {
        assert_eq!(
            a.reserve(&mut busy, WINDOW, 64 * MIB),
            Some((16 + 64 * i) * MIB)
        );
    }
    assert_eq!(a.reserve(&mut busy, WINDOW, 4096), None);
}

#[test]
fn fragmentation_does_not_cross_owner_boundaries() {
    let (mut a, mut busy) = (Aperture::default(), 0x5555_5554);
    assert_eq!(a.reserve(&mut busy, WINDOW, 32 * MIB), None);
    assert_eq!(busy, 0x5555_5554);
    busy = 0x7fff_fffe;
    assert_eq!(a.reserve(&mut busy, WINDOW, 16 * MIB), Some(496 * MIB));
    a.release(&mut busy);
    assert_eq!(busy, 0x7fff_fffe);
}

#[test]
fn larger_window_scales_allowance_and_reclaims_high_slots() {
    let (mut a, mut b, mut busy) = (Aperture::default(), Aperture::default(), 0);
    let window = 2048 * MIB;
    for i in 0..16 {
        assert_eq!(
            a.reserve(&mut busy, window, 64 * MIB),
            Some((16 + 64 * i) * MIB)
        );
    }
    assert_eq!(a.reserve(&mut busy, window, 4096), None);
    for i in 0..15 {
        assert_eq!(
            b.reserve(&mut busy, window, 64 * MIB),
            Some((1040 + 64 * i) * MIB)
        );
    }
    assert_eq!(b.reserve(&mut busy, window, 48 * MIB), Some(2000 * MIB));
    assert_eq!(busy, u128::MAX - 1);
    assert_eq!(b.reserve(&mut busy, u64::MAX, 4096), None);
    a.release(&mut busy);
    assert_eq!(busy, u128::MAX << 65);
    assert_eq!(b.reserve(&mut busy, window, 4096), Some(16 * MIB));
    b.release(&mut busy);
    assert_eq!(busy, 0);
}

#[test]
fn partial_high_slot_is_unavailable() {
    let (mut a, mut busy) = (Aperture::default(), u128::MAX >> 1);
    assert_eq!(a.reserve(&mut busy, 2048 * MIB - 1, 4096), None);
    assert_eq!(a.reserve(&mut busy, 2048 * MIB, 4096), Some(2032 * MIB));
}

#[test]
fn large_device_runs_require_a_large_window_and_are_charged_in_full() {
    let (mut a, mut busy) = (Aperture::default(), 0);
    let window = 1024 * MIB;
    assert_eq!(a.reserve(&mut busy, window - 1, 128 * MIB), None);
    assert_eq!(a.reserve(&mut busy, window, 128 * MIB + 4096), None);
    assert_eq!(busy, 0);
    for i in 0..4 {
        assert_eq!(
            a.reserve(&mut busy, window, 128 * MIB),
            Some((16 + 128 * i) * MIB)
        );
    }
    assert_eq!(a.reserve(&mut busy, window, 4096), None);
    a.release(&mut busy);
    assert_eq!(busy, 0);
}

#[test]
fn full_size_run_respects_the_aperture_and_absolute_caps() {
    let (mut a, mut busy) = (Aperture::default(), 0);
    let window = 2048 * MIB;
    assert_eq!(a.reserve(&mut busy, window - 1, 256 * MIB), None);
    assert_eq!(a.reserve(&mut busy, u64::MAX, 256 * MIB + 4096), None);
    assert_eq!(a.reserve(&mut busy, window, 256 * MIB), Some(16 * MIB));
    assert_eq!(busy.count_ones(), 16);
}

#[test]
fn multi_gib_windows_keep_tails_and_ownership_disjoint() {
    for slot in [32 * MIB, 64 * MIB] {
        let window = 128 * slot;
        let (mut a, mut b, mut busy) = (Aperture::default(), Aperture::default(), 0);
        assert_eq!(a.reserve(&mut busy, window, 4096), Some(slot));
        assert_eq!(b.reserve(&mut busy, window, slot), Some(2 * slot));
        assert_eq!(a.reserve(&mut busy, window, slot - 4096), Some(slot + 4096));
        for n in 0..63 {
            assert_eq!(a.reserve(&mut busy, window, slot), Some((n + 3) * slot));
        }
        assert_eq!(a.reserve(&mut busy, window, 4096), None);
        for n in 0..62 {
            assert_eq!(b.reserve(&mut busy, window, slot), Some((n + 66) * slot));
        }
        assert_eq!(busy, u128::MAX - 1);
        a.release(&mut busy);
        assert_eq!(b.reserve(&mut busy, window, slot), Some(slot));
        b.release(&mut busy);
        assert_eq!(busy, 0);
    }
}
