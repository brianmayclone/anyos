//! Best-effort positional reads into the block cache, without touching f_pos.
use super::*;

/// A read request needs a readable regular file. A cache hint from a writer
/// may be ignored. Never flush pending writes just to speculate about reads.
pub(crate) fn request(
    slot: FileDescriptor,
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
        .filter(|f| f.refcount != 0)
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
