//! MAP_SHARED file-mapping write-back support for the LXE layer.
//!
//! anyOS has no unified page cache: a file mapping is backed by anonymous
//! pages filled from the file at mmap time. For MAP_SHARED|PROT_WRITE
//! mappings (apt builds its pkgcache this way, dpkg uses them for its
//! database) the modifications must reach the file again. This module
//! tracks shared file mappings per address space (page directory) and
//! writes modified pages back on msync(), munmap() and process exit.
//!
//! Modified pages are found via the hardware PTE dirty bit. The bits are
//! cleared after the initial file fill and at the start of each write-back, so
//! every cycle only writes pages dirtied since the last one. After clearing
//! bits on user-visible pages a full TLB shootdown is issued — a remote TLB
//! entry that still carries D=1 would otherwise allow writes that never
//! re-set the PTE dirty bit. Only then are the pages copied, so a store during
//! the write-back is either in the copy or marks the page again.
//!
//! Other threads can unmap the pages meanwhile and map something else there.
//! Every access to a page therefore asks the registry first whether it still
//! belongs to the mapping, and never goes through the address itself.
//!
//! Fork shares resident frames and inherits the VMA backing metadata.
//! Independently created file mappings still lack a unified page cache.
//! A process that ends by a signal skips the write-back here. The file system
//! then writes the pages, see fs/vfs/file_pages.rs.

use super::*;
use crate::memory::address::{PhysAddr, VirtAddr};
use crate::memory::virtual_mem;
use crate::memory::vma::shared_files::{self, Mapping as SharedFileMapping};

const PAGE_SIZE: u64 = 4096;

fn current_pd() -> Option<PhysAddr> {
    crate::task::scheduler::current_thread_page_directory()
}

fn page_align_down(v: u64) -> u64 {
    v & !(PAGE_SIZE - 1)
}

fn page_align_up(v: u64) -> u64 {
    (v + PAGE_SIZE - 1) & !(PAGE_SIZE - 1)
}

/// Register a MAP_SHARED file mapping for the current address space.
pub(super) fn register_shared_file_mapping(addr: u64, len: u64, path: (String, u64), file_offset: u64,
                                          readonly_prot: Option<u64>,
                                          #[cfg(target_arch = "x86_64")]
                                          pages: Option<alloc::sync::Arc<crate::fs::vfs::file_pages::FilePages>>) -> bool {
    current_pd().is_some_and(|pd| shared_files::register(pd, addr, page_align_up(len), path, file_offset, readonly_prot,
        #[cfg(target_arch = "x86_64")] pages))
}

/// Whether a shared mapping in this range must never become writable.
pub(super) fn opened_readonly(start: u64, end: u64) -> bool {
    shared_files::any() && current_pd().is_some_and(|pd| shared_files::opened_readonly(pd, start, end))
}

/// Whether shared mappings of files fill this range without a gap.
pub(super) fn covers(addr: u64, len: u64) -> bool {
    let Some(end) = addr.checked_add(len) else { return false };
    let Some(pd) = current_pd().filter(|_| shared_files::any()) else { return false };
    let mut parts = shared_files::snapshot(pd, addr, end);
    parts.sort_unstable_by_key(|m| m.addr);
    let reached = parts.iter().fold(addr, |at, m| if m.addr <= at { at.max(m.addr + m.len) } else { at });
    reached >= end
}

/// Clear the dirty bits the initial file fill produced. The mapping address
/// has not been returned to user space yet, so no other CPU can hold a TLB
/// entry for these pages and no shootdown is needed.
pub(super) fn note_initial_fill_complete(addr: u64, len: u64) {
    let mut page = page_align_down(addr);
    let end = page_align_up(addr + len);
    while page < end {
        let _ = virtual_mem::clear_pte_dirty(VirtAddr::new(page));
        page += PAGE_SIZE;
    }
}

/// msync(): write modified pages of shared file mappings intersecting
/// [addr, addr+len) back to their files. `durable` (MS_SYNC) additionally
/// flushes the file durably to disk before returning.
pub(super) fn msync_range(addr: u64, len: u64, durable: bool) -> Result<(), i32> {
    writeback_range(addr, len, durable)
}

/// Write back before VMA removal trims or splits the backing metadata.
pub(super) fn writeback_before_munmap(addr: u64, len: u64) {
    let _ = writeback_range(addr, len, false);
}

/// mremap(): keep the registry in sync when a shared mapping moves or is
/// resized in place. mremap preserves dirty-page state when moving a file.
pub(super) fn mremap_update(old_addr: u64, new_addr: u64, new_len: u64) {
    if shared_files::any() {
        if let Some(pd) = current_pd() {
            shared_files::relocate(pd, old_addr, new_addr, page_align_up(new_len));
        }
    }
}

/// While the exiting thread can still access these pages, persist its writes.
/// The VMA lifetime handles metadata removal after the last thread retires.
pub fn writeback_on_exit(pd: PhysAddr) {
    if shared_files::any() {
        for entry in shared_files::snapshot(pd, 0, u64::MAX) {
            let _ = writeback_entry(pd, &entry, 0, u64::MAX, false);
        }
    }
}

/// MS_SYNC for everything that is mapped in `pd`, the active address space
#[cfg(feature = "kunit")]
pub(crate) fn sync_shared_mapping(pd: PhysAddr) -> Result<(), i32> {
    shared_files::snapshot(pd, 0, u64::MAX).iter().try_for_each(|entry| writeback_entry(pd, entry, 0, u64::MAX, true))
}

fn writeback_range(addr: u64, len: u64, durable: bool) -> Result<(), i32> {
    if !shared_files::any() {
        return Ok(());
    }
    let Some(pd) = current_pd() else {
        return Ok(());
    };
    let start = page_align_down(addr);
    let end = addr.saturating_add(len).saturating_add(PAGE_SIZE - 1) & !(PAGE_SIZE - 1);
    let entries = shared_files::snapshot(pd, start, end);
    let mut first_err: Option<i32> = None;
    for entry in &entries {
        if let Err(errno) = writeback_entry(pd, entry, start, end, durable) {
            first_err.get_or_insert(errno);
        }
    }
    match first_err {
        Some(errno) => Err(errno),
        None => Ok(()),
    }
}

/// Write the dirty pages of `entry` that fall into [range_start, range_end)
/// back to the file. Opens the file lazily: without dirty pages only MS_SYNC
/// does, if an earlier write-back has left something to settle. ENOMEM if
/// a part of the range has left the mapping.
fn writeback_entry(
    pd: PhysAddr,
    entry: &SharedFileMapping,
    range_start: u64,
    range_end: u64,
    durable: bool,
) -> Result<(), i32> {
    if entry.readonly_prot().is_some() { return Ok(()); }
    let map_end = entry.addr.saturating_add(entry.len);
    let start = entry.addr.max(range_start);
    let end = map_end.min(range_end);
    if start >= end {
        return Ok(());
    }

    // Another thread may be writing pages that count as unchanged meanwhile.
    // If it fails, it marks them again, so look only after it is done.
    let _writing = entry.writing();
    let gone = !entry.remains(pd, page_align_down(start), end);

    // Collect dirty, present pages first (cheap PTE reads, no file open).
    let mut dirty_pages: Vec<u64> = Vec::new();
    let mut page = page_align_down(start);
    while page < end {
        if virtual_mem::pte_is_dirty(VirtAddr::new(page)) == Some(true) {
            dirty_pages.push(page);
        }
        page += PAGE_SIZE;
    }
    let left = if gone { Err(ENOMEM) } else { Ok(()) };
    if dirty_pages.is_empty() && !(durable && entry.unsettled()) {
        return left;
    }

    let flags = crate::fs::file::FileFlags {
        read: true,
        write: true,
        append: false,
        create: false,
        truncate: false,
        sync: false,
    };
    // Nobody can open a file that is gone. Its pages go with the mappings.
    let Some(path) = entry.path() else { return left };
    #[cfg(target_arch = "x86_64")]
    let on_disk = entry.pages().is_some();
    #[cfg(not(target_arch = "x86_64"))]
    let on_disk = false;
    use crate::fs::vfs::FsError;
    let global_id = match crate::fs::vfs::open_mapped(&path, on_disk, flags) {
        Ok(global_id) => global_id,
        // Removed, renamed or closed to this program since it was mapped. That
        // is no error as long as nothing has to be written.
        // Known limit: what MS_ASYNC wrote to a renamed file just before may
        // not be on the disk yet, and this does not say so.
        Err(FsError::NotFound | FsError::PermissionDenied) if dirty_pages.is_empty() => return left,
        Err(_) => return Err(EIO),
    };
    if !dirty_pages.is_empty() {
        entry.set_unsettled(true);
    }
    let result = write_dirty_pages(pd, entry, dirty_pages, global_id);
    let synced = if durable && result != Err(EIO) {
        crate::fs::vfs::fdatasync(global_id).map(|_| entry.set_unsettled(false)).map_err(|_| EIO)
    } else {
        Ok(())
    };
    let _ = crate::fs::vfs::close(global_id);
    synced.and(result).and(left)
}

fn write_dirty_pages(
    pd: PhysAddr,
    entry: &SharedFileMapping,
    mut pages: Vec<u64>,
    global_id: u32,
) -> Result<(), i32> {
    // POSIX: stores beyond the current end of file are not carried into the
    // file by msync. Clamp every page write to the file size.
    let (_ftype, file_size, _pos, _mtime) =
        crate::fs::vfs::fstat(global_id).map_err(|_| EIO)?;
    let file_size = file_size as u64;

    let mut gone = false;
    pages.retain(|&page| {
        let changed = entry.clean_page(pd, page);
        gone |= changed.is_none();
        changed == Some(true)
    });
    if !pages.is_empty() {
        virtual_mem::flush_user_translations();
    }

    let mut buf = [0u8; PAGE_SIZE as usize];
    for (i, &page) in pages.iter().enumerate() {
        let file_off = entry.file_offset + (page - entry.addr);
        if file_off >= file_size {
            continue;
        }
        let n = (file_size - file_off).min(PAGE_SIZE) as usize;
        if !entry.copy_page(pd, page, &mut buf[..n]) {
            gone = true;
            continue;
        }
        let mut written = 0usize;
        while written < n {
            match crate::fs::vfs::write_back_at(global_id, file_off + written as u64, &buf[written..n]) {
                Ok(w) if w != 0 => written += w,
                _ => {
                    // The next write-back tries these again.
                    pages[i..].iter().for_each(|&page| entry.mark_page(pd, page));
                    return Err(EIO);
                }
            }
        }
    }
    if gone { Err(ENOMEM) } else { Ok(()) }
}
