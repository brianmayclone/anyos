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

#[test]
fn returned_runs_are_merged_and_whole_slots_go_to_others() {
    let (mut a, mut b, mut busy) = (Aperture::default(), Aperture::default(), 0);
    let runs: Vec<u64> = (0..4).map(|_| a.reserve(&mut busy, WINDOW, 4 * MIB).unwrap()).collect();
    assert_eq!(runs, [16 * MIB, 20 * MIB, 24 * MIB, 28 * MIB]);
    for i in [0, 2, 3] {
        a.give_back(&mut busy, WINDOW, runs[i], 4 * MIB);
        assert_eq!(busy, 2, "one part is in use");
    }
    assert_eq!(a.reserve(&mut busy, WINDOW, 8 * MIB), Some(24 * MIB));
    a.give_back(&mut busy, WINDOW, 24 * MIB, 8 * MIB);
    a.give_back(&mut busy, WINDOW, runs[1], 4 * MIB);
    assert_eq!(busy, 0);
    assert_eq!(b.reserve(&mut busy, WINDOW, 16 * MIB), Some(16 * MIB));
    assert_eq!(a.reserve(&mut busy, WINDOW, 4096), Some(32 * MIB));
}

/// Two programs at random against a list of everything that is in use.
#[test]
fn random_use_never_overlaps_and_ends_empty() {
    for (window, seed) in [(WINDOW, 1u64), (2048 * MIB, 2), (4096 * MIB, 3), (8192 * MIB, 4)] {
        let mut state = seed;
        let mut random = |n: u64| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state % n
        };
        let (mut clients, mut busy) = ([Aperture::default(), Aperture::default()], 0u128);
        let mut used: Vec<(usize, u64, u64)> = Vec::new();
        for _ in 0..20_000 {
            if random(9) < 5 {
                let who = random(2) as usize;
                let most = [1, 16, 1024, 9000][random(4) as usize];
                let size = (1 + random(most)) * 4096;
                let Some(at) = clients[who].reserve(&mut busy, window, size) else { continue };
                assert!(at >= 16 * MIB && at % 4096 == 0 && at + size <= window);
                assert!(used.iter().all(|&(_, from, n)| at + size <= from || from + n <= at));
                used.push((who, at, size));
            } else if !used.is_empty() {
                let (who, at, size) = used.swap_remove(random(used.len() as u64) as usize);
                clients[who].give_back(&mut busy, window, at, size);
            }
        }
        for (who, at, size) in used.drain(..) {
            clients[who].give_back(&mut busy, window, at, size);
        }
        assert_eq!(busy, 0);
    }
}
