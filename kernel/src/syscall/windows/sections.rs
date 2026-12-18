//! Unnamed, file-backed read-only and read/write sections. Capture the file once,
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

pub(super) struct Section {
    data: vfs::shm::Object,
    writer: Option<Writer>,
}

struct Writer(u32);

impl Drop for Writer {
    fn drop(&mut self) {
        vfs::decref(self.0);
    }
}

#[derive(Clone)]
pub(super) struct View {
    base: u64,
    size: u64,
    bytes: u64,
    offset: u64,
    writable: Option<Arc<Section>>,
    busy: bool,
}

pub(super) fn create(regs: &SyscallRegs) -> Result<u64, u32> {
    const SEC_COMMIT: u32 = 0x0800_0000;
    let protection = regs.r8 as u32 & !SEC_COMMIT;
    if !matches!(protection, 2 | 4) || stack_arg(regs, 6) != Some(0) {
        return Err(87);
    }
    let limit = pair(regs.r9, stack_arg(regs, 5).ok_or(87u32)?);
    let fd = map_fd_handle(regs.r10).ok_or(6u32)?;
    let id = files::regular_file(fd).ok_or(6u32)?;
    if !vfs::try_incref(id) {
        return Err(6);
    }
    let pin = Writer(id);
    if files::regular_file(fd) != Some(id) {
        return Err(6);
    }
    let flags = vfs::get_fd_flags(id).map_err(|_| 6u32)?;
    if !flags.read || (protection == 4 && !flags.write) {
        return Err(5);
    }
    let (kind, len, _, _) = vfs::fstat(id).map_err(|_| 6u32)?;
    if kind != crate::fs::file::FileType::Regular || limit > len {
        return Err(87);
    }
    if len == 0 {
        return Err(1006);
    }
    let data =
        vfs::shm::Object::load(id, if limit == 0 { len } else { limit }).map_err(|_| 8u32)?;
    let section = Arc::new(Section {
        data,
        writer: (protection == 4).then_some(pin),
    });
    let handle = handles::open(handles::Object::Section(section.clone()));
    if handle == 0 {
        return Err(4);
    }
    Ok(handle)
}

fn with_views<T>(f: impl FnOnce(&mut Vec<View>) -> T) -> Option<T> {
    let pd = current_process_pd()?;
    let mut processes = WXE_PROCESSES.lock();
    Some(f(&mut processes.iter_mut().find(|p| p.pd == pd)?.views))
}

pub(super) fn overlaps(base: u64, size: u64) -> bool {
    with_views(|views| {
        views
            .iter()
            .any(|v| base < v.base + v.size && v.base < base.saturating_add(size))
    })
    .unwrap_or(false)
}

pub(super) fn map(regs: &SyscallRegs) -> Option<u64> {
    let handles::Object::Section(section) = handles::lookup(regs.r10)? else {
        return None;
    };
    let offset = pair(regs.r8, regs.r9);
    let remain = section.data.size.checked_sub(offset)?;
    let bytes = match stack_arg(regs, 5)? {
        0 => remain,
        n => n,
    };
    let writable = match regs.rdx as u32 {
        4 => false,
        2 | 6 | 0xf001f if section.writer.is_some() => true,
        _ => {
            write_user_u32(last_error_address(), 5);
            return None;
        }
    };
    if offset % GRANULARITY != 0 || bytes == 0 || bytes > remain {
        write_user_u32(last_error_address(), 87);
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
        | if writable {
            2
        } else {
            virtual_mem::PTE_SHARED_READONLY
        }
        | virtual_mem::page_nx_flag();
    for off in (0..size).step_by(PAGE_SIZE as usize) {
        let frame = section.data.frames()[((offset + off) / PAGE_SIZE) as usize];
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
        views.push(View {
            base,
            size,
            offset,
            bytes,
            busy: false,
            writable: writable.then(|| section.clone()),
        });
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

impl View {
    // The pinned object survives CloseHandle. Only persist dirty pages and
    // never copy the zero-filled tail past the requested file range.
    fn flush(&self, start: u64, end: u64) -> Option<()> {
        let Some(section) = &self.writable else {
            return Some(());
        };
        let id = section.writer.as_ref()?.0;
        let mut buf = alloc::vec![0u8; PAGE_SIZE as usize];
        for off in (start & !(PAGE_SIZE - 1)..end).step_by(PAGE_SIZE as usize) {
            if !virtual_mem::pte_is_dirty(VirtAddr::new(self.base + off))? {
                continue;
            }
            let n = (self.bytes - off).min(PAGE_SIZE) as usize;
            let pos = self.offset + off;
            let frame = section.data.frames()[(pos / PAGE_SIZE) as usize];
            let src = crate::memory::physmap::phys_to_virt(frame)?;
            // SAFETY: the Arc pins this frame throughout the copy. Disk I/O
            // gets a kernel-owned snapshot, never a borrowed user slice.
            unsafe {
                core::ptr::copy_nonoverlapping(src, buf.as_mut_ptr(), n);
            }
            if vfs::write_mapped(id, pos, &buf[..n]).ok()? != n {
                return None;
            }
        }
        Some(())
    }
}

// Keep the reservation visible to VirtualFree throughout I/O. A concurrent
// unmap must not recycle a virtual address while we inspect its dirty bits.
fn writeback(addr: u64, count: u64, remove: bool) -> Result<u64, u32> {
    let v = with_views(|views| {
        let v = views
            .iter_mut()
            .find(|v| addr >= v.base && addr - v.base < v.bytes)
            .ok_or(487u32)?;
        if v.busy {
            return Err(170u32);
        }
        if (remove && addr != v.base) || count > v.bytes - (addr - v.base) {
            return Err(87);
        }
        v.busy = true;
        Ok(v.clone())
    })
    .ok_or(487u32)??;
    let start = addr - v.base;
    let end = if count == 0 { v.bytes } else { start + count };
    let result = if v.flush(start, end).is_none() {
        Err(29)
    } else if remove && handlers::sys_munmap_u64(v.base, v.size) != 0 {
        Err(487)
    } else {
        Ok(1)
    };
    with_views(|views| {
        if let Some(i) = views
            .iter()
            .position(|entry| entry.busy && entry.base == v.base)
        {
            if remove && result.is_ok() {
                views.swap_remove(i);
            } else {
                views[i].busy = false;
            }
        }
    });
    result
}

pub(super) fn flush(addr: u64, count: u64, remove: bool) -> u64 {
    writeback(addr, count, remove).unwrap_or_else(|error| {
        write_user_u32(last_error_address(), error);
        0
    })
}
