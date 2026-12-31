//! Tests for VFS-level exFAT read-ahead policy.
//!
//! These assert the *policy* — minimum window, sequential doubling, random
//! reset, and per-tier memory caps — in terms of the named `EXFAT_READAHEAD_*`
//! constants, so retuning those constants keeps the suite green automatically
//! instead of requiring the magic numbers here to be hand-edited each time.

use crate::fs::file::ReadAheadState;
use crate::fs::vfs::{
    exfat_readahead_cap_for_memory_frames, exfat_readahead_decision, ExFatPrefetch,
    EXFAT_READAHEAD_HIGH_MAX_BYTES, EXFAT_READAHEAD_LARGE_MAX_BYTES, EXFAT_READAHEAD_LOW_MAX_BYTES,
    EXFAT_READAHEAD_MED_MAX_BYTES, EXFAT_READAHEAD_MIN_BYTES,
};
use crate::kunit::{TestCase, TestContext, TestSuite};

pub static SUITE: TestSuite = TestSuite {
    name: "vfs_readahead",
    cases: &[
        TestCase {
            name: "explicit_ranges_cover_boundary_pages",
            run: test_explicit_ranges,
        },
        #[cfg(target_arch = "x86_64")]
        TestCase {
            name: "block_readahead_ignores_backward_jumps",
            run: test_block_readahead,
        },
        TestCase {
            name: "memory_cap_scales_with_free_ram",
            run: test_memory_cap_scales_with_free_ram,
        },
        TestCase {
            name: "sequential_reads_grow_window",
            run: test_sequential_reads_grow_window,
        },
        TestCase {
            name: "random_read_resets_window",
            run: test_random_read_resets_window,
        },
    ],
};

fn frames(mib: usize) -> usize {
    mib * 1024 * 1024 / crate::memory::FRAME_SIZE
}

fn test_memory_cap_scales_with_free_ram(ctx: &mut TestContext) {
    // Below the minimum free/total RAM thresholds, prefetch is disabled.
    ctx.expect_eq(
        exfat_readahead_cap_for_memory_frames(frames(8), frames(512)),
        0u32,
        "very low free memory disables prefetch",
    );
    // Free RAM selects progressively larger per-stream caps (asserted against
    // the named tier constants so this stays correct across retuning).
    ctx.expect_eq(
        exfat_readahead_cap_for_memory_frames(frames(32), frames(512)),
        EXFAT_READAHEAD_LOW_MAX_BYTES,
        "low memory selects LOW cap",
    );
    ctx.expect_eq(
        exfat_readahead_cap_for_memory_frames(frames(128), frames(512)),
        EXFAT_READAHEAD_MED_MAX_BYTES,
        "medium memory selects MED cap",
    );
    ctx.expect_eq(
        exfat_readahead_cap_for_memory_frames(frames(512), frames(1024)),
        EXFAT_READAHEAD_HIGH_MAX_BYTES,
        "high memory selects HIGH cap",
    );
    ctx.expect_eq(
        exfat_readahead_cap_for_memory_frames(frames(2048), frames(4096)),
        EXFAT_READAHEAD_LARGE_MAX_BYTES,
        "large memory selects LARGE cap",
    );
}

fn test_sequential_reads_grow_window(ctx: &mut TestContext) {
    const READ_LEN: usize = 4096;
    const FILE_SIZE: u64 = 16 * 1024 * 1024;
    // Cap well above MIN*2 so the window grows by pure doubling (cap never binds
    // for the two reads asserted here).
    let cap = EXFAT_READAHEAD_MIN_BYTES * 8;

    let first = exfat_readahead_decision(ReadAheadState::new(0), 0, FILE_SIZE, READ_LEN, cap);
    ctx.expect_eq(
        first.state.next_offset,
        READ_LEN as u64,
        "first read advances next offset",
    );
    ctx.expect_eq(
        first.state.window_bytes,
        EXFAT_READAHEAD_MIN_BYTES,
        "first window starts at minimum",
    );
    ctx.expect_eq(
        first.prefetch,
        Some(ExFatPrefetch {
            offset: READ_LEN as u64,
            len: EXFAT_READAHEAD_MIN_BYTES as usize,
        }),
        "first read schedules an initial prefetch of one minimum window",
    );

    let second = exfat_readahead_decision(first.state, READ_LEN as u64, FILE_SIZE, READ_LEN, cap);
    ctx.expect_eq(
        second.state.window_bytes,
        EXFAT_READAHEAD_MIN_BYTES * 2,
        "sequential read doubles the window",
    );
    // The second prefetch tops up from where the first one ended
    // (first.prefetched_until == READ_LEN + MIN) out to read_end + new window.
    ctx.expect_eq(
        second.prefetch,
        Some(ExFatPrefetch {
            offset: READ_LEN as u64 + EXFAT_READAHEAD_MIN_BYTES as u64,
            len: READ_LEN + EXFAT_READAHEAD_MIN_BYTES as usize,
        }),
        "second read tops up beyond already-prefetched bytes",
    );

    let third = exfat_readahead_decision(second.state, READ_LEN as u64 * 2, FILE_SIZE, READ_LEN, cap / 4);
    ctx.expect_eq(third.prefetch, None, "no disk command while half of the window is left");
    ctx.expect_eq(third.state.prefetched_until, second.state.prefetched_until, "keep the known end");
}

fn test_random_read_resets_window(ctx: &mut TestContext) {
    const READ_LEN: usize = 4096;
    const READ_POS: u64 = 128 * 1024;
    let cap = EXFAT_READAHEAD_MIN_BYTES * 8;

    // A stream that had grown its window, followed by a non-sequential jump.
    let mut state = ReadAheadState::new(0);
    state.next_offset = 4096; // != READ_POS → treated as random
    state.window_bytes = EXFAT_READAHEAD_MIN_BYTES * 4;
    state.prefetched_until = EXFAT_READAHEAD_MIN_BYTES as u64 * 8;

    let decision = exfat_readahead_decision(state, READ_POS, 16 * 1024 * 1024, READ_LEN, cap);
    ctx.expect_eq(decision.state.window_bytes, 0, "jump resets the window");
    ctx.expect_eq(decision.prefetch, None, "no speculative read after a jump");
    ctx.expect_eq(decision.plan_len, READ_LEN, "only plan the requested bytes");

    let next = exfat_readahead_decision(
        decision.state, READ_POS + READ_LEN as u64, 16 * 1024 * 1024, READ_LEN, cap,
    );
    ctx.expect_eq(next.state.window_bytes, EXFAT_READAHEAD_MIN_BYTES, "resume on adjacent read");
}

#[cfg(target_arch = "x86_64")]
fn test_block_readahead(ctx: &mut TestContext) {
    use crate::drivers::storage::read_ahead_window;
    let previous = (64u64 << 32) | 1000;
    let minimum = read_ahead_window(0, 0);
    ctx.expect_eq(read_ahead_window(previous, 42), minimum, "backward jump");
    ctx.expect_eq(read_ahead_window(previous, 1000), 128, "sequential access");
    ctx.expect_eq(read_ahead_window(previous, 1008), 128, "small forward gap");
    ctx.expect_eq(read_ahead_window(previous, 1009), minimum, "large gap");
    ctx.expect_eq(read_ahead_window(u64::MAX, 1), minimum, "LBA wrap");
}

fn test_explicit_ranges(ctx: &mut TestContext) {
    use crate::fs::vfs::prefetch::hint_range;
    let page = crate::memory::FRAME_SIZE as u64;
    let cap = 2 * page;
    let size = 5 * page + 1;
    let range = |offset: u64, len: u64| Some(ExFatPrefetch { offset, len: len as usize });
    ctx.expect_eq(hint_range(page - 1, 2, size, cap), range(0, cap), "both pages");
    ctx.expect_eq(hint_range(page, 0, size, cap), range(page, cap), "zero length honours cap");
    ctx.expect_eq(hint_range(size - 1, page, size, cap), range(size - 1, 1), "last byte");
    ctx.expect_eq(hint_range(size, 1, size, cap), None, "EOF");
    ctx.expect_eq(hint_range(0, page, size, 0), None, "low memory");
    ctx.expect_eq(hint_range(u64::MAX, 1, size, cap), None, "no offset wrap");
}
