//! Repeated positional reads of contiguous extents, e.g. shared libraries.
//!
//! The sector cache protects hot metadata by bypassing large streaming
//! reads. Remember one pass of keys only, then admit repeated 64 KiB runs
//! to a separate clean cache. No user mapping or DMA aliases cache pages.
//! Pin a line under its set lock and copy outside the lock. A write cancels
//! a pending fill and hides overlapping lines even while readers hold pins.

use crate::memory::{address::PhysAddr, physical, physmap, FRAME_SIZE};
use crate::sync::spinlock::Spinlock;
use core::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

const BYTES: usize = 64 * 1024;
const SECTORS: u32 = (BYTES / 512) as u32;
const FRAMES: usize = BYTES / FRAME_SIZE;
const SETS: usize = 1024;
const WAYS: usize = 8;

#[derive(Clone, Copy)]
struct Line {
    disk: u8,
    start: u32,
    base: PhysAddr,
    pins: u16,
    valid: bool,
    filling: bool,
}

impl Line {
    const EMPTY: Self = Self {
        disk: 0,
        start: 0,
        base: PhysAddr::new(0),
        pins: 0,
        valid: false,
        filling: false,
    };

    fn covers(&self, disk: u8, sector: u32) -> bool {
        self.valid && self.disk == disk && sector.wrapping_sub(self.start) < SECTORS
    }
}

struct Set {
    lines: [Line; WAYS],
    history: [u64; WAYS * 2],
    next_key: usize,
    next_line: usize,
}

impl Set {
    const fn new() -> Self {
        Self {
            lines: [Line::EMPTY; WAYS],
            history: [0; WAYS * 2],
            next_key: 0,
            next_line: 0,
        }
    }

    fn admit(&mut self, disk: u8, start: u32, ways: usize) -> Option<usize> {
        let key = ((disk as u64) << 32 | start as u64) + 1;
        if !self.history.contains(&key) {
            self.history[self.next_key] = key;
            self.next_key = (self.next_key + 1) % self.history.len();
            return None;
        }
        let lines = &mut self.lines[..ways];
        if lines
            .iter()
            .any(|l| (l.filling || l.valid) && l.disk == disk && l.start == start)
        {
            return None;
        }
        let i = (0..ways)
            .map(|n| (self.next_line + n) % ways)
            .find(|&i| !lines[i].filling && lines[i].pins == 0)?;
        self.next_line = (i + 1) % ways;
        lines[i] = Line {
            disk,
            start,
            base: lines[i].base,
            filling: true,
            ..Line::EMPTY
        };
        Some(i)
    }

    fn invalidate(&mut self, disk: u8, lo: u64, hi: u64) {
        for line in &mut self.lines {
            let start = line.start as u64;
            if line.disk == disk && start < hi && start + SECTORS as u64 > lo {
                line.valid = false;
            }
        }
    }
}

static CACHE: [Spinlock<Set>; SETS] = [const { Spinlock::new(Set::new()) }; SETS];
static ACTIVE: AtomicBool = AtomicBool::new(false);
static WRITES: AtomicU64 = AtomicU64::new(0);
static RESIDENT: AtomicUsize = AtomicUsize::new(0);
static RECLAIM_CURSOR: AtomicUsize = AtomicUsize::new(0);

/// Include invalidated lines until reclaim actually releases their storage.
pub(super) fn resident_frames() -> usize {
    RESIDENT.load(Ordering::Relaxed) * FRAMES
}

/// No reservations at boot. At most one eighth of RAM, capped at 512 MiB.
/// Low-memory machines keep their frames for applications.
fn ways() -> usize {
    let frames = physical::total_frames();
    if frames < (2 << 30) / FRAME_SIZE {
        return 0;
    }
    (frames / (8 * FRAMES * SETS)).min(WAYS)
}

fn copy_line(disk: u8, sector: u32, out: &mut [u8]) -> usize {
    // Starts need not be aligned to a cache line. A containing extent
    // starts in the current set or the one immediately preceding it.
    let index = sector as usize / SECTORS as usize;
    for bucket in [index, index.wrapping_sub(1)] {
        let set = &CACHE[bucket % SETS];
        let (i, start, base) = {
            let mut guard = set.lock();
            let Some((i, line)) = guard
                .lines
                .iter_mut()
                .enumerate()
                .find(|(_, l)| l.covers(disk, sector) && l.pins < u16::MAX)
            else {
                continue;
            };
            line.pins += 1;
            (i, line.start, line.base)
        };
        let offset = (sector - start) as usize * 512;
        let size = out.len().min(BYTES - offset);
        // SAFETY: this line is immutable while pinned, including when a
        // concurrent writer invalidates the key. Its frame run stays live.
        let src = physmap::phys_to_virt(base).expect("cache frame outside RAM");
        unsafe { core::ptr::copy_nonoverlapping(src.add(offset), out.as_mut_ptr(), size) };
        set.lock().lines[i].pins -= 1;
        return size;
    }
    0
}

fn populate(disk: u8, sector: u32, data: &[u8], ways: usize, generation: u64) {
    let set = &CACHE[sector as usize / SECTORS as usize % SETS];
    let (i, mut base) = {
        let mut guard = set.lock();
        let Some(i) = guard.admit(disk, sector, ways) else {
            return;
        };
        (i, guard.lines[i].base)
    };
    if base.as_u64() == 0 {
        // Never take DMA frames or trigger pageout for speculative storage.
        let Some(run) = physical::try_cache_run(FRAMES) else {
            set.lock().lines[i] = Line::EMPTY;
            return;
        };
        base = run;
        RESIDENT.fetch_add(1, Ordering::Relaxed);
    }
    // SAFETY: the filling flag excludes replacement, pinning and reclaim.
    let dst = physmap::phys_to_virt(base).expect("cache frame outside RAM");
    unsafe { core::ptr::copy_nonoverlapping(data.as_ptr(), dst, BYTES) };
    let mut guard = set.lock();
    let line = &mut guard.lines[i];
    line.base = base;
    line.filling = false;
    line.valid = WRITES.load(Ordering::Acquire) == generation;
}

/// The positional reader supplies a kernel-owned buffer. Short reads,
/// errors and reads racing any write cannot populate the cache.
pub(crate) fn read<E>(
    disk: u8,
    start: u32,
    out: &mut [u8],
    load: impl FnOnce(&mut [u8]) -> Result<usize, E>,
) -> Result<usize, E> {
    let ways = ways();
    if ways == 0
        || out.len() < BYTES
        || out.len() % BYTES != 0
        || start as u64 + (out.len() / 512) as u64 > 1u64 << 32
    {
        return load(out);
    }
    if !ACTIVE.load(Ordering::Relaxed) {
        ACTIVE.store(true, Ordering::Release);
    }
    let generation = WRITES.load(Ordering::Acquire);
    let mut copied = 0;
    while copied < out.len() {
        let bytes = copy_line(disk, start + (copied / 512) as u32, &mut out[copied..]);
        if bytes == 0 {
            break;
        }
        copied += bytes;
    }
    if copied == out.len() && WRITES.load(Ordering::Acquire) == generation {
        return Ok(copied);
    }
    let n = load(out)?;
    if n == out.len() && WRITES.load(Ordering::Acquire) == generation {
        for (i, chunk) in out.chunks_exact(BYTES).enumerate() {
            populate(disk, start + i as u32 * SECTORS, chunk, ways, generation);
        }
    }
    Ok(n)
}

/// Call after publishing the write to the ordinary sector cache or disk.
pub(crate) fn invalidate(disk: u8, start: u32, count: u64) {
    if !ACTIVE.load(Ordering::Acquire) || count == 0 {
        return;
    }
    WRITES.fetch_add(1, Ordering::AcqRel);
    let lo = start as u64;
    let hi = lo + count;
    let first = (lo / SECTORS as u64).saturating_sub(1);
    let last = ((hi - 1) / SECTORS as u64).min(first + SETS as u64 - 1);
    for bucket in first..=last {
        CACHE[bucket as usize % SETS]
            .lock()
            .invalidate(disk, lo, hi);
    }
}

/// Return cold clean frames without allocating, taking a filesystem lock
/// or issuing I/O. Never take a zone lock while holding a cache lock.
pub(crate) fn reclaim() -> bool {
    if RESIDENT.load(Ordering::Relaxed) == 0 {
        return false;
    }
    let first = RECLAIM_CURSOR.fetch_add(1, Ordering::Relaxed);
    for n in 0..16 {
        let base = {
            let Some(mut set) = CACHE[first.wrapping_add(n) % SETS].try_lock() else {
                continue;
            };
            let Some(line) = set
                .lines
                .iter_mut()
                .find(|l| !l.filling && l.pins == 0 && l.base.as_u64() != 0)
            else {
                continue;
            };
            core::mem::replace(line, Line::EMPTY).base
        };
        RESIDENT.fetch_sub(1, Ordering::Relaxed);
        let mut release = physical::FrameRelease::new();
        for i in 0..FRAMES {
            release.push(PhysAddr::new(base.as_u64() + (i * FRAME_SIZE) as u64));
        }
        return true;
    }
    false
}

#[cfg(feature = "kunit")]
pub(crate) fn test(ctx: &mut crate::kunit::TestContext) {
    // A fake disk id never reaches the storage driver.
    const DISK: u8 = 253;
    const BASE: u32 = 29;
    let mut set = Set::new();
    ctx.expect_true(
        set.admit(DISK, BASE, 1).is_none(),
        "one-shot read bypasses the cache",
    );
    ctx.expect_eq(set.admit(DISK, BASE, 1), Some(0), "repeated read admitted");
    let other = BASE + SECTORS * SETS as u32;
    set.admit(DISK, other, 1);
    ctx.expect_true(
        set.admit(DISK, other, 1).is_none(),
        "busy fill cannot be evicted",
    );
    set.lines[0].filling = false;
    set.lines[0].valid = true;
    set.lines[0].pins = 1;
    set.invalidate(DISK, BASE as u64, BASE as u64 + 1);
    ctx.expect_true(
        !set.lines[0].valid && set.admit(DISK, other, 1).is_none(),
        "invalidation hides pinned bytes without reusing them",
    );
    set.lines[0].pins = 0;
    ctx.expect_eq(
        set.admit(DISK, other, 1),
        Some(0),
        "unpinned space reusable",
    );

    // Exercise real physical backing and generation races with the regular
    // memory policy. Unit tests run before userspace or disk traffic.
    if ways() == 0 || physical::free_frame_count() < 65 * 1024 {
        return;
    }
    let mut out = alloc::vec![0u8; 2 * BYTES];
    let free = physical::free_frame_count();
    let buffers = resident_frames();
    for _ in 0..2 {
        let n = read(DISK, BASE, &mut out, |buf| {
            buf[..BYTES].fill(42);
            buf[BYTES..].fill(17);
            Ok::<_, ()>(buf.len())
        });
        ctx.expect_eq(n, Ok(2 * BYTES), "successful backing read");
    }
    ctx.expect_eq(resident_frames(), buffers + 2 * FRAMES, "two resident cache runs");
    out.fill(0);
    let shifted = BASE + SECTORS - 1;
    ctx.expect_true(
        read(DISK, shifted, &mut out[..BYTES], |_| Err(())).is_ok()
            && out[..512].iter().all(|&b| b == 42)
            && out[512..BYTES].iter().all(|&b| b == 17),
        "shifted read straddles two physical lines",
    );
    invalidate(DISK - 1, BASE, 1);
    ctx.expect_true(
        read(DISK, BASE, &mut out, |_| Err(())).is_ok(),
        "other disk untouched",
    );
    invalidate(DISK, shifted, 1);
    ctx.expect_true(
        read(DISK, BASE, &mut out, |_| Err(())).is_err(),
        "tail sector invalidates first line",
    );
    let stale = read(DISK, BASE, &mut out, |buf| {
        buf.fill(0);
        invalidate(DISK, shifted, 2);
        Ok::<_, ()>(buf.len())
    });
    ctx.expect_true(
        stale.is_ok() && read(DISK, BASE, &mut out, |_| Err(())).is_err(),
        "racing fill cannot republish stale bytes",
    );
    ctx.expect_true(reclaim() && reclaim(), "cold cache runs reclaimable");
    ctx.expect_eq(resident_frames(), buffers, "reclaimed buffers removed from accounting");
    ctx.expect_eq(
        physical::free_frame_count(),
        free,
        "cache returned all physical frames",
    );
}
