//! Load large private files directly into owned or shared CoW frames.
//! Keep the description pinned for the whole read, even across a racing
//! close/reopen. The on-disk read is authoritative, never the path hash.

use super::*;
use crate::fs::{fd_table::FdKind, vfs};
use crate::memory::{physical, virtual_mem::file_cow, FRAME_SIZE};
use crate::task::scheduler;

pub(super) struct Source {
    id: u32,
    tag: u32,
}

impl Drop for Source {
    fn drop(&mut self) {
        let _ = vfs::close(self.id);
    }
}

/// Whether the caller sees this file on a mount that nobody can write through.
pub(super) fn on_readonly_mount(fd: u32) -> bool {
    let Some(FdKind::File { global_id }) = scheduler::current_fd_get(fd).map(|e| e.kind) else {
        return false;
    };
    vfs::get_fd_path(global_id).is_ok_and(|path| super::super::mounts::readonly(&path))
}

/// The file behind a descriptor, if its pages can be loaded on access.
pub(super) fn on_demand(fd: u32) -> Option<alloc::sync::Arc<vfs::mapped::MappedFile>> {
    let Some(FdKind::File { global_id }) = scheduler::current_fd_get(fd).map(|e| e.kind) else {
        return None;
    };
    if !file_cow::prepare() || !vfs::try_incref(global_id) {
        return None;
    }
    // Pinned now. The slot may have changed its owner before that.
    let file = matches!(scheduler::current_fd_get(fd).map(|e| e.kind),
        Some(FdKind::File { global_id: id }) if id == global_id)
        .then(|| vfs::mapped::of(global_id)).flatten();
    vfs::decref(global_id);
    file
}

impl Source {
    pub(super) fn open(fd: u32) -> Result<Option<Self>, i32> {
        let Some(FdKind::File { global_id }) = scheduler::current_fd_get(fd).map(|e| e.kind) else {
            return Ok(None);
        };
        let (path, cookie, _) = vfs::file_mapping_source(global_id).ok_or(EBADF)?;
        let id = vfs::pin_file_mapping(cookie).ok_or(EBADF)?;
        let mut source = Self { id, tag: 0 };
        // Check the identity again after pinning. Never mix a reused slot
        // with bytes, mount permissions or pathname of a closed descriptor.
        if !matches!(scheduler::current_fd_get(fd).map(|e| e.kind),
                     Some(FdKind::File { global_id }) if global_id == id)
        {
            return Err(EBADF);
        }
        if let Some(file) = vfs::tmpfs::get(id) {
            if file.node.quota.noexec {
                return Err(EACCES);
            }
            return Ok(None);
        }
        if path.is_empty() || vfs::shm::get(id).is_some() || !file_cow::prepare() {
            return Ok(None);
        }
        source.tag = path.bytes().fold(0x811c_9dc5u32, |hash, b| {
            (hash ^ b as u32).wrapping_mul(0x0100_0193)
        });
        Ok(Some(source))
    }

    pub(super) fn load(&self, addr: u64, len: u64, offset: u64, prot: u64) -> Result<(), i32> {
        let pd = scheduler::current_thread_page_directory().ok_or(ENOMEM)?;
        let mut frames = physical::UserFrames::new(len.div_ceil(FRAME_SIZE as u64));
        let mut chunk = alloc::vec![0u8; FILE_MAP_COPY_CHUNK];
        let mut eof = false;
        let mut copied = 0u64;
        let mut hits = 0usize;
        while copied < len {
            let want = (len - copied).min(FILE_MAP_COPY_CHUNK as u64) as usize;
            let mut n = 0;
            while !eof && n < want {
                let pos = offset + copied + n as u64;
                let got = linux_read_global_chunk_at(self.id, pos, &mut chunk[n..want])?;
                // Short reads at filesystem run boundaries are not EOF.
                eof = got == 0;
                n += got;
            }
            let mut installed = 0;
            for start in (0..want).step_by(FRAME_SIZE) {
                let page = copied + start as u64;
                let number = (offset + page) >> 12;
                let tag = self.tag.wrapping_add(number as u32) ^ (number >> 32) as u32;
                let bytes = &chunk[start.min(n)..(start + FRAME_SIZE).min(n)];
                let Some(hit) = file_cow::map(pd, addr + page, prot, tag, bytes, &mut frames)
                else {
                    scheduler::adjust_current_user_pages(installed);
                    return Err(ENOMEM);
                };
                hits += hit as usize;
                installed += 1;
            }
            scheduler::adjust_current_user_pages(installed);
            copied += want as u64;
        }
        if super::super::trace::enabled() {
            crate::serial_println!(
                "[lxe-trace] private file len={:#x} reused={} pages",
                len,
                hits
            );
        }
        Ok(())
    }
}
