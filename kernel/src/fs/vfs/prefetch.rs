//! Best-effort positional reads into the block cache, without touching f_pos.
use super::*;

/// Capture the description before the caller rechecks its local descriptor.
/// Holding a duplicate instead would flush buffered appends on close.
pub(crate) fn capture(slot: FileDescriptor) -> Option<u64> {
    let mut guard = vfs_lock();
    let file = guard
        .as_mut()?
        .open_files
        .get_mut(slot as usize)?
        .as_mut()?;
    (file.refcount != 0).then(|| identify(file))
}

/// A read request needs a readable regular file. A cache hint from a writer
/// may be ignored. Never flush pending writes just to speculate about reads.
pub(crate) fn request(
    slot: FileDescriptor,
    cookie: u64,
    offset: u64,
    count: i64,
    require_read: bool,
) -> Result<(), FsError> {
    let cap = exfat_readahead_memory_cap() as u64;
    let guard = vfs_lock();
    let state = guard.as_ref().ok_or(FsError::BadFd)?;
    let file = state
        .open_files
        .get(slot as usize)
        .and_then(Option::as_ref)
        .filter(|f| f.refcount != 0 && cookie != 0 && f.lock_cookie == cookie)
        .ok_or(FsError::BadFd)?;
    if require_read && !file.flags.read {
        return Err(FsError::BadFd);
    }
    if count < 0 || file.file_type != FileType::Regular {
        return Err(FsError::NotSupported);
    }
    if !file.flags.read || extent::lost(file) || state.pending_for(&file.path).next().is_some() {
        return Ok(());
    }

    let Some(range) = hint_range(offset, count as u64, file.size, cap) else {
        return Ok(());
    };
    if let Ok(DetachedReadPrep::Ready(read)) =
        prepare_detached_read_at(guard, slot, range.offset, range.len)
    {
        if let Some(plan) = read.exfat_plan {
            plan.prefetch_range(range.offset, read.reserved);
        }
    }
    Ok(())
}

/// Include both boundary pages. Zero length means through EOF, still
/// limited by the same memory budget as sequential reads.
pub(crate) fn hint_range(offset: u64, count: u64, size: u64, cap: u64) -> Option<ExFatPrefetch> {
    if offset >= size || cap == 0 {
        return None;
    }
    let mask = crate::memory::FRAME_SIZE as u64 - 1;
    let start = offset & !mask;
    let end = if count == 0 {
        size
    } else {
        offset.saturating_add(count).min(size)
    };
    let rounded = (end - start).saturating_add(mask) & !mask;
    let len = rounded.min(cap).min(size - start);
    Some(ExFatPrefetch {
        offset: start,
        len: len as usize,
    })
}

#[cfg(feature = "kunit")]
pub(crate) fn test_reuse(ctx: &mut crate::kunit::TestContext) {
    use super::extent_test::{on_test_volume, MOUNT};

    let result = on_test_volume(|| -> Result<(), FsError> {
        let path = alloc::format!("{MOUNT}/hint");
        let first = open(
            &path,
            FileFlags {
                create: true,
                write: true,
                ..FileFlags::READ_ONLY
            },
        )?;
        let old = capture(first);
        close(first)?;
        let old = old.ok_or(FsError::BadFd)?;

        // Reopening even the very same path creates a new description.
        let second = open(&path, FileFlags::READ_ONLY)?;
        ctx.expect_eq(first, second, "slot was reused");
        let current = capture(second);
        ctx.expect_true(
            current.is_some_and(|id| id != old),
            "new description has a distinct cookie",
        );
        let stale = request(second, old, 0, 1, true);
        ctx.expect_true(matches!(stale, Err(FsError::BadFd)), "old hint refused");
        ctx.expect_true(
            current.is_some_and(|id| request(second, id, 0, 1, true).is_ok()),
            "new hint accepted",
        );
        close(second)
    });
    ctx.expect_true(matches!(result, Some(Ok(()))), "test volume and file");
}
