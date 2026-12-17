//! Unnamed, file-backed PAGE_READONLY sections. Capture the file once,
//! independently of the caller's seek position. Each view retains its own
//! references to those frames, even after both handles have been closed.
use super::*;
use crate::{
    fs::vfs,
    memory::{address::VirtAddr, virtual_mem, vma},
    syscall::handlers,
    task::scheduler,
};
use alloc::sync::Arc;

pub(super) const CREATE: u32 = 0x026d;
pub(super) const MAP: u32 = 0x026e;
pub(super) const UNMAP: u32 = 0x026f;
const GRANULARITY: u64 = 65536;

fn pair(hi: u64, lo: u64) -> u64 {
    (hi << 32) | lo as u32 as u64
}

pub(super) fn create(regs: &SyscallRegs) -> Option<u64> {
    // An explicit SEC_COMMIT is equivalent to the default for an
    // ordinary file. Keep all other protection and section flags strict.
    const SEC_COMMIT: u32 = 0x0800_0000;
    if (regs.r8 as u32 & !SEC_COMMIT) != 2 || stack_arg(regs, 6)? != 0 {
        return None;
    }
    let limit = pair(regs.r9, stack_arg(regs, 5)?);
    let fd = map_fd_handle(regs.r10)?;
    let id = files::regular_file(fd)?;
    if !vfs::try_incref(id) {
        return None;
    }
    let object = (|| {
        if files::regular_file(fd)? != id || !vfs::get_fd_flags(id).ok()?.read {
            return None;
        }
        let (kind, len, _, _) = vfs::fstat(id).ok()?;
        if kind != crate::fs::file::FileType::Regular || len == 0 || limit > len {
            return None;
        }
        vfs::shm::Object::load(id, if limit == 0 { len } else { limit }).ok()
    })();
    vfs::decref(id);
    Some(handles::open(handles::Object::Section(Arc::new(object?))))
}

fn with_views<T>(f: impl FnOnce(&mut Vec<(u64, u64)>) -> T) -> Option<T> {
    let pd = current_process_pd()?;
    let mut processes = WXE_PROCESSES.lock();
    Some(f(&mut processes.iter_mut().find(|p| p.pd == pd)?.views))
}

pub(super) fn overlaps(base: u64, size: u64) -> bool {
    with_views(|views| {
        views
            .iter()
            .any(|&(start, len)| base < start + len && start < base.saturating_add(size))
    })
    .unwrap_or(false)
}

pub(super) fn map(regs: &SyscallRegs) -> Option<u64> {
    let handles::Object::Section(section) = handles::lookup(regs.r10)? else {
        return None;
    };
    let offset = pair(regs.r8, regs.r9);
    let remain = section.size.checked_sub(offset)?;
    let bytes = match stack_arg(regs, 5)? {
        0 => remain,
        n => n,
    };
    // FILE_MAP_READ. Do not silently downgrade write, copy or execute access.
    if regs.rdx as u32 != 4 || offset % GRANULARITY != 0 || bytes == 0 || bytes > remain {
        return None;
    }
    let size = align_up(bytes, PAGE_SIZE);
    let pd = scheduler::current_thread_page_directory()?;
    let total = size + GRANULARITY - PAGE_SIZE;
    let start = vma::alloc_region64(pd, total)?;
    let base = align_up(start, GRANULARITY);
    vma::free_region64(pd, start, base - start);
    vma::free_region64(pd, base + size, start + total - (base + size));

    let flags = 4
        | virtual_mem::PTE_SHARED
        | virtual_mem::PTE_SHARED_READONLY
        | virtual_mem::page_nx_flag();
    for off in (0..size).step_by(PAGE_SIZE as usize) {
        let frame = section.frames()[((offset + off) / PAGE_SIZE) as usize];
        let pinned = virtual_mem::retain_shared_frame(frame);
        if !pinned || !virtual_mem::map_page(VirtAddr::new(base + off), frame, flags) {
            if pinned {
                virtual_mem::release_shared_frame(frame);
            }
            handlers::discard_process_pages(base, base + off);
            vma::free_region64(pd, base, size);
            return None;
        }
    }
    scheduler::adjust_current_user_pages((size / PAGE_SIZE) as i32);
    if with_views(|views| {
        views.try_reserve(1).ok()?;
        views.push((base, size));
        Some(())
    })
    .flatten()
    .is_none()
    {
        handlers::sys_munmap_u64(base, size);
        return None;
    }
    Some(base)
}

pub(super) fn unmap(base: u64) -> Option<u64> {
    let size = with_views(|views| {
        let i = views.iter().position(|&(start, _)| start == base)?;
        Some(views.swap_remove(i).1)
    })??;
    Some((handlers::sys_munmap_u64(base, size) == 0) as u64)
}
