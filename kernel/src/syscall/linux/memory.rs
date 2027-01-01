use super::*;

#[cfg(target_arch = "x86_64")]
mod private_file;
#[cfg(target_arch = "x86_64")]
mod advice;
#[cfg(target_arch = "x86_64")]
pub(super) use advice::linux_madvise_fork;

// File mappings already stream sequentially. Go above the small-read
// readahead threshold to avoid speculative reads of the following window.
const FILE_MAP_COPY_CHUNK: usize = 256 * 1024;
const MREMAP_COPY_CHUNK: usize = 64 * 1024;

pub(super) fn linux_brk(new_brk: u64) -> u64 {
    // The absolute request, including the read of the previous break, is
    // serialized with native sbrk for this address space.
    let previous = crate::task::scheduler::current_thread_brk();
    let updated = handlers::sys_linux_brk_u64(new_brk);
    if updated != previous {
        let base = crate::task::scheduler::current_thread_brk_start();
        if let (Some(lo), Some(hi), Some(old), Some(pd)) = (
            align_page_up(base),
            align_page_up(updated),
            align_page_up(previous),
            crate::task::scheduler::current_thread_page_directory(),
        ) {
            crate::memory::vma::edit_maps(pd, |maps| {
                if old > hi {
                    maps.remove(hi.max(lo), old);
                }
                if hi > lo {
                    maps.insert(
                        lo,
                        hi - lo,
                        3,
                        false,
                        0,
                        Some(alloc::sync::Arc::from("[heap]")),
                    );
                }
            });
        }
    }
    crate::serial_verbose_println!("lxe linux brk: requested={:#x} -> {:#x}", new_brk, updated);
    updated
}

pub(super) fn linux_mmap(addr: u64, len: u64, prot: u64, flags: u64, fd: u32, offset: u64) -> u64 {
    if compat32() && (len > 0xffff_f000 || (flags & LINUX_MAP_FIXED != 0 && addr + len > 1 << 32)) {
        return linux_err(ENOMEM);
    }
    let prot = personality::protection(prot);
    let result = map_linux_region(addr, len, prot, flags, fd, offset);
    if !linux_is_err(result) {
        let anonymous = flags & LINUX_MAP_ANONYMOUS != 0;
        let name = if anonymous {
            None
        } else {
            linux_fd_path(fd)
                .ok()
                .map(|p| alloc::sync::Arc::from(linux_strip_rootfs(&p)))
        };
        if let Some(pd) = crate::task::scheduler::current_thread_page_directory() {
            crate::memory::vma::edit_maps(pd, |maps| {
                maps.insert(
                    result,
                    len,
                    prot as u8,
                    flags & 3 == LINUX_MAP_SHARED,
                    if anonymous { 0 } else { offset },
                    name,
                );
            });
        }
    }
    result
}

const MAP_LOCKED: u64 = 0x2000;
const MAP_POPULATE: u64 = 0x8000;

fn map_linux_region(addr: u64, len: u64, prot: u64, flags: u64, fd: u32, offset: u64) -> u64 {
    if len == 0 {
        crate::serial_verbose_println!(
            "lxe linux mmap: reject zero len addr={:#x} prot={:#x} flags={:#x} fd={:#x} off={:#x}",
            addr,
            prot,
            flags,
            fd,
            offset
        );
        return linux_err(EINVAL);
    }
    let anonymous = (flags & LINUX_MAP_ANONYMOUS) != 0;
    let map_type = flags & 0x3;
    let private = map_type == LINUX_MAP_PRIVATE;
    let shared = map_type == LINUX_MAP_SHARED;
    let fixed = (flags & LINUX_MAP_FIXED) != 0;
    if !private && !shared {
        crate::serial_verbose_println!(
            "lxe linux mmap: reject map-type addr={:#x} len={:#x} prot={:#x} flags={:#x} fd={:#x} off={:#x}",
            addr,
            len,
            prot,
            flags,
            fd,
            offset
        );
        return linux_err(ENOSYS);
    }
    if !anonymous {
        if let Some(entry) = crate::task::scheduler::current_fd_get(fd) {
            #[cfg(target_arch = "x86_64")]
            if let Some(result) = module_dev::mmap(fd, addr, len, fixed, prot, offset, shared) {
                return result;
            }
            #[cfg(target_arch = "x86_64")]
            if let crate::fs::fd_table::FdKind::LinuxProc {file:kvm::FD, pid:id, ..} = entry.kind {
                return kvm::mmap(id, addr, len, fixed, prot, offset, shared);
            }
            if let crate::fs::fd_table::FdKind::File { global_id } = entry.kind {
                if let Some(file) = crate::fs::vfs::tmpfs::get(global_id) {
                    // Fail closed on explicit noexec mounts. mprotect can
                    // preserve a read-only ceiling but does not yet retain
                    // per-file execute restrictions after an initial RW map.
                    // The initial /dev/shm is rw,nosuid,nodev.
                    if file.node.quota.noexec { return linux_err(EACCES); }
                    if shared {
                        // A named memory object owns the same frames across
                        // distinct opens and after unlink. Never fall through
                        // to disk write-back beneath a private mount.
                        #[cfg(target_arch = "x86_64")]
                        if let Some(result) = file.shared_pages(offset, len, prot & LINUX_PROT_WRITE != 0) {
                            let (pages, writable) = match result {
                                Ok(value) => value,
                                Err(e) => return linux_err(fs_errno(e)),
                            };
                            return map_shm_object(&pages, addr, len, flags, prot, 0, writable, Some(file));
                        }
                        return linux_err(EOPNOTSUPP);
                    }
                }
            }
            if let crate::fs::fd_table::FdKind::LinuxFramebuffer { .. } = entry.kind {
                return linux_fb_mmap(addr, len, prot, flags, offset);
            }
        }
    }
    #[cfg(target_arch = "x86_64")]
    if shared && !anonymous {
        if let Some(crate::fs::fd_table::FdKind::File { global_id }) =
            crate::task::scheduler::current_fd_get(fd).map(|entry| entry.kind)
        {
            if let Some((file, mode)) = crate::fs::vfs::shm::get(global_id) {
                if !mode.read || (prot & LINUX_PROT_WRITE != 0 && !mode.write) {
                    return linux_err(EACCES);
                }
                let mut data = file.data.lock();
                if prot & LINUX_PROT_WRITE != 0 && !data.may_write() {
                    return linux_err(EPERM);
                }
                // A mapping has all its frames, but only up to the file's end.
                let end = offset.saturating_add(len);
                if end <= data.object.size.next_multiple_of(4096) && data.object.occupy(end).is_err() {
                    return linux_err(ENOMEM);
                }
                return map_shm_object(&data.object, addr, len, flags, prot, offset, mode.write && data.may_write(), None);
            }
        }
    }
    // Shared file mappings are backed by anonymous pages plus dirty-page
    // write-back (see shared_mmap.rs); the file path is required for that.
    let shared_file_path = if shared && !anonymous {
        crate::task::scheduler::current_fd_get(fd).and_then(|entry| match entry.kind {
            crate::fs::fd_table::FdKind::File { global_id } => {
                crate::fs::vfs::file_mapping_source(global_id)
            }
            _ => None,
        })
    } else {
        None
    };
    #[cfg(target_arch = "x86_64")]
    let pages = match crate::task::scheduler::current_fd_get(fd).map(|entry| entry.kind) {
        Some(crate::fs::fd_table::FdKind::File { global_id })
            if shared_file_path.is_some() && offset % 4096 == 0 => crate::fs::vfs::file_pages::of(global_id),
        _ => None,
    };
    if prot & LINUX_PROT_WRITE != 0 && matches!(shared_file_path, Some((_, _, false))) {
        return linux_err(EACCES);
    }
    if shared && !anonymous && (prot & LINUX_PROT_WRITE) != 0 && shared_file_path.is_none() {
        crate::serial_verbose_println!(
            "lxe linux mmap: reject shared-write without file path addr={:#x} len={:#x} prot={:#x} flags={:#x} fd={:#x} off={:#x}",
            addr,
            len,
            prot,
            flags,
            fd,
            offset
        );
        return linux_err(ENOSYS);
    }
    // Linux ignores the file descriptor for MAP_ANONYMOUS.
    if !anonymous && fd == u32::MAX {
        crate::serial_verbose_println!(
            "lxe linux mmap: reject file fd addr={:#x} len={:#x} prot={:#x} flags={:#x} fd={:#x} off={:#x}",
            addr,
            len,
            prot,
            flags,
            fd,
            offset
        );
        return linux_err(EBADF);
    }

    // JavaScript engines reserve memory privately from an empty memfd, for its
    // name in /proc, and expect MADV_DONTNEED to work. Private pages of a
    // blank file are plain anonymous memory.
    #[cfg(target_arch = "x86_64")]
    let anonymous = anonymous || (private && offset % 4096 == 0
        && matches!(crate::task::scheduler::current_fd_get(fd).map(|entry| entry.kind),
            Some(crate::fs::fd_table::FdKind::File { global_id })
                if crate::fs::vfs::shm::get(global_id)
                    .is_some_and(|(file, mode)| mode.read && file.data.lock().object.blank(offset, len))));
    // A shared mapping that only reads a file on a read-only mount shows the
    // file itself, with every later write() to it. Read-only is how the caller
    // sees the mount: stores through a writable shared mapping by way of another
    // mount only appear once they are written back. All other files keep their
    // common frames, which show stores at once.
    #[cfg(target_arch = "x86_64")]
    let view = shared && !anonymous && prot & LINUX_PROT_WRITE == 0
        && matches!(shared_file_path, Some((_, _, false))) && private_file::on_readonly_mount(fd);
    // Load the pages on first access where the file allows it.
    #[cfg(target_arch = "x86_64")]
    let lazy = if (private || view) && !anonymous && prot & 7 != 0 && offset & 4095 == 0
        && flags & (MAP_LOCKED | MAP_POPULATE) == 0
        && offset.checked_add(len).is_some_and(|end| end <= i64::MAX as u64)
    {
        private_file::on_demand(fd)
    } else {
        None
    };
    #[cfg(target_arch = "x86_64")]
    let source = if lazy.is_none() && private && !anonymous && len >= FILE_MAP_COPY_CHUNK as u64
        && prot & 7 != 0 && offset & 4095 == 0
    {
        if offset.checked_add(len).is_none_or(|end| end > i64::MAX as u64) {
            return linux_err(EINVAL);
        }
        match private_file::Source::open(fd) {
            Ok(source) => source,
            Err(errno) => return linux_err(errno),
        }
    } else {
        None
    };
    #[cfg(target_arch = "x86_64")]
    let stream = source.is_some() || lazy.is_some();
    #[cfg(not(target_arch = "x86_64"))]
    let stream = false;
    let no_access = (prot & (LINUX_PROT_READ | LINUX_PROT_WRITE | LINUX_PROT_EXEC)) == 0;
    // JVM heaps replace pieces of an existing reservation with MAP_FIXED.
    // Thread stacks and allocator arenas also reserve MiBs at a time. Let
    // the same demand pager back both paths, except for explicit prefaults.
    let demand_zero = private && anonymous && !compat32()
        && (no_access || (len >= 1024 * 1024 && flags & (MAP_LOCKED | MAP_POPULATE) == 0));
    let placed = match place(addr, len, flags) {
        Ok(placed) => placed,
        Err(errno) => return linux_err(errno),
    };
    let mapped = if let Some(base) = placed {
        if !stream && !demand_zero && populate(base, len, shared).is_none() {
            return linux_err(ENOMEM);
        }
        base
    } else if fixed {
        if addr == 0 {
            crate::serial_verbose_println!(
                "lxe linux mmap: reject fixed-null len={:#x} prot={:#x} flags={:#x} fd={:#x} off={:#x}",
                len,
                prot,
                flags,
                fd,
                offset
            );
            return linux_err(EINVAL);
        }
        // Replacing a committed arena with PROT_NONE discards its pages.
        // Electron uses this to reset multi-GiB virtual address reservations.
        let base = if stream || demand_zero {
            linux_reserve_fixed(addr, len)
        } else {
            linux_map_fixed(addr, len, shared)
        };
        match base {
            Some(addr) => addr,
            None => {
                crate::serial_verbose_println!(
                    "lxe linux mmap: fixed failed addr={:#x} len={:#x} prot={:#x} flags={:#x} fd={:#x} off={:#x}",
                    addr,
                    len,
                    prot,
                    flags,
                    fd,
                    offset
                );
                return linux_err(ENOMEM);
            }
        }
    } else {
        // Demand faults currently allocate private pages. Resident shared
        // pages let fork inherit even those the parent hasn't touched yet.
        if stream && compat32() {
            crate::task::scheduler::current_thread_page_directory()
                .and_then(|pd| crate::memory::vma::alloc_region(pd, align_page_up(len)? as u32))
                .map_or(u64::MAX, u64::from)
        } else if stream {
            handlers::sys_mmap_reserve_u64(len)
        } else if compat32() {
            handlers::mmap_compat(len, shared)
        } else if shared {
            handlers::mmap_shared(len)
        } else if demand_zero {
            handlers::sys_mmap_reserve_u64(len)
        } else {
            handlers::sys_mmap_u64(len)
        }
    };
    if mapped == u64::MAX {
        crate::serial_verbose_println!(
            "lxe linux mmap: alloc failed addr={:#x} len={:#x} prot={:#x} flags={:#x} fd={:#x} off={:#x}",
            addr,
            len,
            prot,
            flags,
            fd,
            offset
        );
        return linux_err(ENOMEM);
    }

    #[cfg(target_arch = "x86_64")]
    // A private anonymous reservation remains eligible for MADV_DONTNEED
    // even if first reserved as PROT_NONE and committed via mprotect later.
    // The pager independently checks actual page flags before eviction.
    if anonymous && private {
        crate::memory::pager::track(mapped, len);
    }

    if !anonymous {
        // A mapping that ends inside a page still shows the file up to the
        // end of that page. Shared mappings pass whole pages on and write
        // them back, so a rest left at zero would damage the file.
        let whole = len.next_multiple_of(4096);
        #[cfg(target_arch = "x86_64")]
        let loaded = if let Some(file) = lazy {
            match crate::task::scheduler::current_thread_page_directory() {
                Some(pd) if crate::memory::vma::lazy_files::insert(
                    pd, mapped, mapped + whole, offset, prot as u8, view, file) => Ok(()),
                _ => Err(ENOMEM),
            }
        } else { match (source, &pages) {
            (Some(file), _) => file.load(mapped, len, offset, prot),
            (None, Some(pages)) => fill_shared(pages, fd, mapped, whole, offset),
            (None, None) => linux_fill_mapping_from_fd(fd, mapped, whole, offset),
        } };
        #[cfg(not(target_arch = "x86_64"))]
        let loaded = linux_fill_mapping_from_fd(fd, mapped, whole, offset);
        if let Err(errno) = loaded {
            let _ = linux_munmap(mapped, len);
            crate::serial_verbose_println!(
                "lxe linux mmap: fill failed mapped={:#x} len={:#x} prot={:#x} flags={:#x} fd={:#x} off={:#x} errno={}",
                mapped,
                len,
                prot,
                flags,
                fd,
                offset,
                errno
            );
            return linux_err(errno);
        }
        if let Some((path, cookie, writable)) = shared_file_path {
            let restricted = (!writable).then_some(prot);
            #[cfg(target_arch = "x86_64")]
            if let Some(pages) = pages.as_ref().filter(|_| writable) {
                pages.note_stores();
            }
            // Pages that load later are never writable, see `linux_mprotect`.
            if !stream && !restrict_readonly_mapping(mapped, len, restricted) {
                let _ = linux_munmap(mapped, len);
                return linux_err(EACCES);
            }
            if !super::shared_mmap::register_shared_file_mapping(mapped, len, (path, cookie), offset, restricted,
                #[cfg(target_arch = "x86_64")] pages.clone()) {
                let _ = linux_munmap(mapped, len);
                return linux_err(ENOMEM);
            }
            if !stream {
                super::shared_mmap::note_initial_fill_complete(mapped, len);
            }
        }
    }
    // Small mappings are populated right away through writable pages. Take
    // the write permission back, as the demand pager does for large ones.
    #[cfg(target_arch = "x86_64")]
    if private && !stream && !demand_zero && prot & LINUX_PROT_WRITE == 0 {
        let end = align_page_up(len).and_then(|n| mapped.checked_add(n));
        if !end.is_some_and(|end| crate::memory::virtual_mem::protect_user_pages(mapped, end, prot)) {
            let _ = linux_munmap(mapped, len);
            return linux_err(ENOMEM);
        }
    }
    // Rust and other allocators can issue tens of thousands of mappings
    // per invocation. Resolve diagnostic paths and format COM1 lines only
    // when the explicit lxe_trace boot switch is set.
    if super::trace::enabled() {
        let path = if anonymous {
            None
        } else {
            crate::task::scheduler::current_fd_get(fd).and_then(|entry| match entry.kind {
                crate::fs::fd_table::FdKind::File { global_id } => {
                    crate::fs::vfs::get_fd_path(global_id).ok()
                }
                _ => None,
            })
        };
        crate::serial_println!(
            "[lxe-trace] mmap addr={:#x} len={:#x} prot={:#x} flags={:#x} fd={:#x} off={:#x} -> {:#x} path={:?}",
            addr, len, prot, flags, fd, offset, mapped, path
        );
    }
    mapped
}

/// Copy inside the caller's own address space without faults. Crash handlers
/// use it to look at addresses that may be invalid. Other processes stay out
/// of reach, as they would without the right to trace them.
pub(super) fn process_vm(pid: u32, local: [u64; 2], remote: [u64; 2], flags: u64, write: bool) -> u64 {
    use crate::task::scheduler;
    use handlers::helpers::{copy_to_user_bytes, copy_user_bytes};
    const MAX_IOV: u64 = 1024;
    const CHUNK: usize = 4096;
    if flags != 0 || local[1] > MAX_IOV || remote[1] > MAX_IOV { return linux_err(EINVAL); }
    let Some(tid) = scheduler::linux_pid_native(pid) else { return linux_err(ESRCH) };
    let Some(space) = scheduler::thread_page_directory(tid) else { return linux_err(ESRCH) };
    if Some(space) != scheduler::current_thread_page_directory() {
        return linux_err(EPERM);
    }
    let vectors = |[ptr, count]: [u64; 2]| -> Option<alloc::vec::Vec<(u64, u64)>> {
        if count == 0 { return Some(alloc::vec::Vec::new()); }
        let bytes = copy_user_bytes(ptr, count as usize * 16, MAX_IOV as usize * 16)?;
        let word = |b: &[u8]| u64::from_ne_bytes(b.try_into().unwrap());
        Some(bytes.chunks_exact(16).map(|v| (word(&v[..8]), word(&v[8..]))).collect())
    };
    let (Some(local), Some(remote)) = (vectors(local), vectors(remote)) else { return linux_err(EFAULT) };
    let (mut l, mut r, mut done) = (local.into_iter(), remote.into_iter(), 0u64);
    let (mut a, mut b) = ((0, 0), (0, 0));
    loop {
        while a.1 == 0 { match l.next() { Some(v) => a = v, None => return done } }
        while b.1 == 0 { match r.next() { Some(v) => b = v, None => return done } }
        // One page of the far side at a time, so that a partial copy ends
        // exactly at the first page that is not there.
        let n = a.1.min(b.1).min(CHUNK as u64 - b.0 % CHUNK as u64) as usize;
        let (src, dst) = if write { (a.0, b.0) } else { (b.0, a.0) };
        if !copy_user_bytes(src, n, CHUNK).is_some_and(|data| copy_to_user_bytes(dst, &data, CHUNK)) {
            return if done > 0 { done } else { linux_err(EFAULT) };
        }
        let n = n as u64;
        done += n;
        a = (a.0 + n, a.1 - n);
        b = (b.0 + n, b.1 - n);
    }
}

/// Every running thread passes through a full barrier: the interrupt that
/// flushes the TLB serializes each CPU and waits for its answer.
pub(super) fn membarrier(command: i32, flags: u32) -> u64 {
    const QUERY: i32 = 0;
    const GLOBAL: i32 = 1;
    const GLOBAL_EXPEDITED: i32 = 2;
    const REGISTER_GLOBAL_EXPEDITED: i32 = 4;
    const PRIVATE_EXPEDITED: i32 = 8;
    const REGISTER_PRIVATE_EXPEDITED: i32 = 16;
    const PRIVATE_EXPEDITED_SYNC_CORE: i32 = 32;
    const REGISTER_PRIVATE_EXPEDITED_SYNC_CORE: i32 = 64;
    if flags != 0 { return linux_err(EINVAL); }
    match command {
        QUERY => 127,
        REGISTER_GLOBAL_EXPEDITED | REGISTER_PRIVATE_EXPEDITED | REGISTER_PRIVATE_EXPEDITED_SYNC_CORE => 0,
        GLOBAL | GLOBAL_EXPEDITED | PRIVATE_EXPEDITED | PRIVATE_EXPEDITED_SYNC_CORE => {
            #[cfg(target_arch = "x86_64")]
            crate::arch::x86::smp::tlb_shootdown_full();
            #[cfg(target_arch = "aarch64")]
            return linux_err(ENOSYS);
            #[cfg(target_arch = "x86_64")]
            0
        }
        _ => linux_err(EINVAL),
    }
}

pub(super) fn linux_munmap(addr: u64, len: u64) -> u64 {
    if linux_fb_munmap(addr, len) {
        return 0;
    }
    // Shared file mappings must reach the file before the pages disappear.
    super::shared_mmap::writeback_before_munmap(addr, len);
    let ret = if addr <= u32::MAX as u64 {
        handlers::sys_munmap(addr as u32, len as u32) as u64
    } else {
        handlers::sys_munmap_u64(addr, len)
    };
    if ret as u32 == u32::MAX {
        linux_err(EINVAL)
    } else {
        0
    }
}

pub(super) fn linux_mremap(
    old_addr: u64,
    old_size: u64,
    new_size: u64,
    flags: u64,
    new_addr: u64,
) -> u64 {
    const PAGE_SIZE: u64 = 4096;
    const MREMAP_MAYMOVE: u64 = 1;
    const MREMAP_FIXED: u64 = 2;
    const MREMAP_DONTUNMAP: u64 = 4;
    const VALID_FLAGS: u64 = MREMAP_MAYMOVE | MREMAP_FIXED | MREMAP_DONTUNMAP;

    let may_move = (flags & MREMAP_MAYMOVE) != 0;
    let fixed = (flags & MREMAP_FIXED) != 0;

    if old_addr == 0
        || old_size == 0
        || new_size == 0
        || (old_addr & (PAGE_SIZE - 1)) != 0
        || (flags & !VALID_FLAGS) != 0
        || (flags & MREMAP_DONTUNMAP) != 0
        || (fixed && (!may_move || new_addr == 0 || (new_addr & (PAGE_SIZE - 1)) != 0))
    {
        crate::serial_verbose_println!(
            "lxe linux mremap: reject old={:#x} old_size={:#x} new_size={:#x} flags={:#x} new={:#x}",
            old_addr,
            old_size,
            new_size,
            flags,
            new_addr
        );
        return linux_err(EINVAL);
    }

    let old_aligned = match align_page_up(old_size) {
        Some(size) => size,
        None => return linux_err(EINVAL),
    };
    let new_aligned = match align_page_up(new_size) {
        Some(size) => size,
        None => return linux_err(EINVAL),
    };

    if !handlers::helpers::is_user_range_accessible(old_addr, old_aligned) {
        crate::serial_verbose_println!(
            "lxe linux mremap: old range inaccessible old={:#x} old_size={:#x} aligned={:#x}",
            old_addr,
            old_size,
            old_aligned
        );
        return linux_err(EFAULT);
    }

    if fixed && new_addr == old_addr {
        if new_aligned <= old_aligned {
            return linux_mremap_shrink_in_place(
                old_addr,
                old_size,
                old_aligned,
                new_size,
                new_aligned,
            );
        }
        return linux_err(ENOMEM);
    }

    if !fixed && new_aligned <= old_aligned {
        return linux_mremap_shrink_in_place(
            old_addr,
            old_size,
            old_aligned,
            new_size,
            new_aligned,
        );
    }

    if !may_move {
        crate::serial_verbose_println!(
            "lxe linux mremap: grow needs move old={:#x} old_size={:#x} new_size={:#x}",
            old_addr,
            old_size,
            new_size
        );
        return linux_err(ENOMEM);
    }

    // Moving a shared tmpfs mapping by copying its bytes to anonymous
    // pages would silently break coherence. In-place shrink is safe above.
    #[cfg(target_arch = "x86_64")]
    if crate::task::scheduler::current_thread_page_directory().is_some_and(|pd| {
        crate::memory::vma::overlaps_tmpfs(pd, old_addr, old_addr + old_aligned)
    }) {
        return linux_err(EOPNOTSUPP);
    }

    if fixed {
        let old_end = match old_addr.checked_add(old_aligned) {
            Some(end) => end,
            None => return linux_err(EINVAL),
        };
        let new_end = match new_addr.checked_add(new_aligned) {
            Some(end) => end,
            None => return linux_err(EINVAL),
        };
        if ranges_overlap(old_addr, old_end, new_addr, new_end) {
            crate::serial_verbose_println!(
                "lxe linux mremap: reject overlapping fixed move old={:#x}-{:#x} new={:#x}-{:#x}",
                old_addr,
                old_end,
                new_addr,
                new_end
            );
            return linux_err(EINVAL);
        }
    }

    // What does not move along is unmapped first, which writes it back.
    let old_aligned = if new_aligned < old_aligned {
        let ret = linux_munmap(old_addr + new_aligned, old_aligned - new_aligned);
        if linux_is_err(ret) {
            return ret;
        }
        new_aligned
    } else {
        old_aligned
    };

    // Other threads may read the target while it is replaced. They must see
    // the old or the new page, never an empty one in between.
    #[cfg(target_arch = "x86_64")]
    if fixed && new_aligned == old_aligned && old_aligned <= 65536
        && handlers::helpers::is_user_range_accessible(new_addr, new_aligned)
        && crate::task::scheduler::current_thread_page_directory()
            .is_some_and(|pd| swap_readonly_pages(pd, old_addr, new_addr, old_aligned))
    {
        let ret = linux_munmap(old_addr, old_aligned);
        return if linux_is_err(ret) { ret } else { new_addr };
    }

    // An expanded shared file mapping must get *file* contents in its
    // tail. Anonymous zero pages here corrupt growing mmap users (SQLite).
    let shared_file = if crate::memory::vma::shared_files::any() {
        let Some(pd) = crate::task::scheduler::current_thread_page_directory() else {
            return linux_err(EFAULT);
        };
        let mut files = crate::memory::vma::shared_files::snapshot(
            pd, old_addr, old_addr.saturating_add(old_aligned),
        );
        match files.pop() {
            Some(m) if m.addr == old_addr && m.len == old_aligned && files.is_empty() => Some(m),
            Some(_) => return linux_err(EFAULT),
            None => None,
        }
    } else {
        None
    };

    let target = if fixed {
        match linux_map_fixed(new_addr, new_aligned, shared_file.is_some()) {
            Some(addr) => addr,
            None => return linux_err(ENOMEM),
        }
    } else {
        let addr = if shared_file.is_some() {
            handlers::mmap_shared(new_aligned)
        } else {
            handlers::sys_mmap_u64(new_aligned)
        };
        if addr == u64::MAX {
            return linux_err(ENOMEM);
        }
        addr
    };

    let copy_len = old_aligned.min(new_aligned);
    if !handlers::helpers::is_user_range_accessible(target, copy_len) {
        let _ = linux_munmap(target, new_aligned);
        return linux_err(EFAULT);
    }

    let mut copied = 0u64;
    while copied < copy_len {
        let chunk_len = ((copy_len - copied) as usize).min(MREMAP_COPY_CHUNK);
        let src = old_addr.wrapping_add(copied);
        let dst = target.wrapping_add(copied);
        let Some(chunk) = handlers::helpers::copy_user_bytes(src, chunk_len, MREMAP_COPY_CHUNK)
        else {
            let _ = linux_munmap(target, new_aligned);
            return linux_err(EFAULT);
        };
        if !handlers::helpers::copy_to_user_bytes(dst, &chunk, MREMAP_COPY_CHUNK) {
            let _ = linux_munmap(target, new_aligned);
            return linux_err(EFAULT);
        }
        copied += chunk_len as u64;
    }

    let mut writing = None;
    if let Some(mapping) = &shared_file {
        if new_aligned > old_aligned {
            let Some(global) = crate::fs::vfs::pin_file_mapping(mapping.cookie()) else {
                let _ = linux_munmap(target, new_aligned);
                return linux_err(ENOMEM);
            };
            let tail = (new_aligned - old_aligned) as usize;
            #[cfg(target_arch = "x86_64")]
            let changes = mapping.pages().map(|p| p.changes());
            let mut chunk = alloc::vec![0u8; tail.min(FILE_MAP_COPY_CHUNK)];
            let result = read_global_at_buffered(global, target + old_aligned, tail,
                mapping.file_offset.saturating_add(old_aligned), &mut chunk);
            crate::fs::vfs::decref(global);
            if let Err(errno) = result {
                let _ = linux_munmap(target, new_aligned);
                return linux_err(errno);
            }
            // A write in between leaves this process with its own tail.
            #[cfg(target_arch = "x86_64")]
            if let Some((pages, changes)) = mapping.pages().zip(changes) {
                pages.join(target + old_aligned, tail as u64, mapping.file_offset + old_aligned, changes);
            }
            super::shared_mmap::note_initial_fill_complete(target + old_aligned, tail as u64);
        }
        #[cfg(target_arch = "x86_64")]
        if let Some(pages) = mapping.pages() {
            pages.join(target, copy_len, mapping.file_offset, pages.changes());
        }
        if !restrict_readonly_mapping(target, new_aligned, mapping.readonly_prot()) {
            let _ = linux_munmap(target, new_aligned);
            return linux_err(EACCES);
        }
        // Copying dirties the target. Preserve only actual source dirtiness
        // to avoid writing back read-only pages or extending past EOF.
        use crate::memory::{address::VirtAddr, virtual_mem};
        // A write-back under way has noted pages as unchanged that it has yet
        // to copy, and finds them at the old address only.
        writing = Some(mapping.writing());
        for off in (0..copy_len).step_by(4096) {
            if virtual_mem::pte_is_dirty(VirtAddr::new(old_addr + off)) == Some(false) {
                let _ = virtual_mem::clear_pte_dirty(VirtAddr::new(target + off));
            }
        }
    }

    // Move a shared file mapping's registry entry to the new address BEFORE
    // the old range is unmapped — linux_munmap would otherwise write back
    // and drop the entry, losing write-back for the moved mapping.
    super::shared_mmap::mremap_update(old_addr, target, new_aligned);
    // The unmap below writes back itself.
    drop(writing);

    if let Some(pd) = crate::task::scheduler::current_thread_page_directory() {
        crate::memory::vma::edit_maps(pd, |maps| {
            maps.remap(old_addr, old_aligned, target, new_aligned)
        });
    }
    let ret = linux_munmap(old_addr, old_aligned);
    if linux_is_err(ret) {
        let _ = linux_munmap(target, new_aligned);
        crate::serial_verbose_println!(
            "lxe linux mremap: old munmap failed old={:#x} old_size={:#x} target={:#x} ret={:#x}",
            old_addr,
            old_aligned,
            target,
            ret
        );
        return ret;
    }

    crate::serial_verbose_println!(
        "lxe linux mremap: move old={:#x} old_size={:#x} new_size={:#x} flags={:#x} -> {:#x}",
        old_addr,
        old_size,
        new_size,
        flags,
        target
    );
    target
}

/// Exchange two ranges of private read-only pages at once. The Android linker
/// publishes its table for control flow checks this way, while other threads
/// use it. False if the ranges are of another kind; nothing has changed then.
#[cfg(target_arch = "x86_64")]
pub(super) fn swap_readonly_pages(pd: crate::memory::address::PhysAddr, src: u64, dst: u64, len: u64) -> bool {
    use crate::memory::virtual_mem;
    let mut swapped = false;
    crate::memory::vma::edit_maps(pd, |maps| {
        swapped = [src, dst].iter().all(|&start| {
            maps.regions.iter().any(|m| {
                m.start <= start && m.end >= start + len && !m.shared
                    && m.name.is_none() && m.prot == LINUX_PROT_READ as u8
            })
        }) && virtual_mem::exchange_readonly_pages(src, dst, len)
    });
    // No CPU may use the old translations when the frames are released.
    if swapped {
        virtual_mem::flush_user_translations();
    }
    swapped
}

fn linux_mremap_shrink_in_place(
    old_addr: u64,
    old_size: u64,
    old_aligned: u64,
    new_size: u64,
    new_aligned: u64,
) -> u64 {
    if new_aligned <= old_aligned {
        if new_aligned < old_aligned {
            let tail = old_addr + new_aligned;
            let tail_len = old_aligned - new_aligned;
            let ret = linux_munmap(tail, tail_len);
            if linux_is_err(ret) {
                crate::serial_verbose_println!(
                    "lxe linux mremap: shrink tail munmap failed old={:#x} tail={:#x} tail_len={:#x} ret={:#x}",
                    old_addr,
                    tail,
                    tail_len,
                    ret
                );
                return ret;
            }
        }
        super::shared_mmap::mremap_update(old_addr, old_addr, new_aligned);
        crate::serial_verbose_println!(
            "lxe linux mremap: shrink/in-place old={:#x} old_size={:#x} new_size={:#x} -> {:#x}",
            old_addr,
            old_size,
            new_size,
            old_addr
        );
        return old_addr;
    }
    linux_err(EINVAL)
}

/// Read a file into a new shared mapping and unite it with the other shared
/// mappings of the file.
#[cfg(target_arch = "x86_64")]
fn fill_shared(pages: &crate::fs::vfs::file_pages::FilePages, fd: u32, addr: u64, len: u64, offset: u64)
    -> Result<(), i32>
{
    // Only a constant stream of writes can disturb every attempt.
    for _ in 0..64 {
        let changes = pages.changes();
        linux_fill_mapping_from_fd(fd, addr, len, offset)?;
        if pages.join(addr, len, offset, changes) {
            return Ok(());
        }
    }
    Err(EAGAIN)
}

fn restrict_readonly_mapping(addr: u64, len: u64, prot: Option<u64>) -> bool {
    let Some(prot) = prot else { return true; };
    let Some(end) = align_page_up(len).and_then(|n| addr.checked_add(n)) else { return false; };
    #[cfg(target_arch = "x86_64")]
    return crate::memory::virtual_mem::restrict_shared_user_pages(addr, end, prot);
    #[cfg(not(target_arch = "x86_64"))]
    false
}

pub(super) fn linux_mprotect(addr: u64, len: u64, prot: u64) -> u64 {
    if addr & 4095 != 0 || prot & !7 != 0 { return linux_err(EINVAL); }
    if len == 0 { return 0; }
    let prot = personality::protection(prot);
    let Some(end) = align_page_up(len).and_then(|n| addr.checked_add(n)) else { return linux_err(ENOMEM) };
    if end > 1u64 << 47 { return linux_err(ENOMEM); }
    // Pages that are not there yet carry no mark of their own.
    if prot & LINUX_PROT_WRITE != 0 && super::shared_mmap::opened_readonly(addr, end) {
        return linux_err(EACCES);
    }
    #[cfg(target_arch = "x86_64")]
    if !crate::memory::virtual_mem::protect_user_pages(addr, end, prot) {
        return linux_err(EACCES);
    }
    if let Some(pd) = crate::task::scheduler::current_thread_page_directory() {
        crate::memory::vma::edit_maps(pd, |maps| maps.protect(addr, end, prot as u8));
    }
    0
}

/// mlock and mlock2: load the pages and keep them in memory.
#[cfg(target_arch = "x86_64")]
pub(super) fn linux_mlock(addr: u64, len: u64, flags: u64) -> u64 {
    const MLOCK_ONFAULT: u64 = 1;
    if flags & !MLOCK_ONFAULT != 0 {
        return linux_err(EINVAL);
    }
    let (start, end) = match locked_range(addr, len) {
        Ok(range) => range,
        Err(errno) => return linux_err(errno),
    };
    if start == end {
        return 0;
    }
    // Lock first, so that no page is evicted while the later ones load.
    let most = if crate::task::scheduler::current_thread_uid() == 0 { u64::MAX } else { super::process::resource_limits(8).0 };
    if !crate::memory::pager::set_locked(start, end, true, most) {
        return linux_err(ENOMEM);
    }
    if flags & MLOCK_ONFAULT == 0 && !handlers::helpers::is_user_range_accessible(start, end - start) {
        crate::memory::pager::set_locked(start, end, false, 0);
        return linux_err(ENOMEM);
    }
    0
}

#[cfg(target_arch = "x86_64")]
pub(super) fn linux_munlock(addr: u64, len: u64) -> u64 {
    match locked_range(addr, len) {
        Ok((start, end)) if start < end && !crate::memory::pager::set_locked(start, end, false, 0) => linux_err(ENOMEM),
        Ok(_) => 0,
        Err(errno) => linux_err(errno),
    }
}

/// The whole pages of a range that is mapped without a gap.
#[cfg(target_arch = "x86_64")]
fn locked_range(addr: u64, len: u64) -> Result<(u64, u64), i32> {
    const PAGE_SIZE: u64 = 4096;
    let start = addr & !(PAGE_SIZE - 1);
    let end = addr.checked_add(len).and_then(align_page_up).ok_or(EINVAL)?;
    if len == 0 {
        return Ok((start, start));
    }
    if !handlers::helpers::is_valid_user_ptr(start, end - start) {
        return Err(ENOMEM);
    }
    let pd = crate::task::scheduler::current_thread_page_directory().ok_or(ENOMEM)?;
    let mapped = |page| crate::memory::virtual_mem::is_page_mapped(crate::memory::address::VirtAddr::new(page))
        || crate::memory::vma::contains_addr(pd, page);
    if !(start..end).step_by(PAGE_SIZE as usize).all(mapped) {
        return Err(ENOMEM);
    }
    Ok((start, end))
}

pub(super) fn linux_mincore(addr: u64, len: u64, vec_ptr: u64) -> u64 {
    use crate::memory::address::VirtAddr;

    const PAGE_SIZE: u64 = 4096;
    const MAX_MINCORE_PAGES: u64 = 1 << 20;

    if (addr & (PAGE_SIZE - 1)) != 0 {
        return linux_err(EINVAL);
    }
    if len == 0 {
        return 0;
    }
    if !handlers::helpers::is_valid_user_ptr(addr, len) {
        return linux_err(ENOMEM);
    }

    let pages = match len.checked_add(PAGE_SIZE - 1) {
        Some(size) => size / PAGE_SIZE,
        None => return linux_err(ENOMEM),
    };
    if pages == 0 {
        return 0;
    }
    if pages > MAX_MINCORE_PAGES {
        return linux_err(ENOMEM);
    }
    if !handlers::helpers::is_user_range_accessible(vec_ptr, pages) {
        return linux_err(EFAULT);
    }

    let mut out = alloc::vec![0u8; pages as usize];
    for (idx, byte) in out.iter_mut().enumerate() {
        let page = addr + (idx as u64 * PAGE_SIZE);
        if crate::memory::virtual_mem::is_page_mapped(VirtAddr::new(page)) {
            *byte = 1;
        } else if !crate::task::scheduler::current_thread_page_directory()
            .is_some_and(|pd| crate::memory::vma::contains_addr(pd, page))
        {
            return linux_err(ENOMEM);
        }
    }

    if !handlers::helpers::copy_to_user_bytes(vec_ptr, &out, out.len()) {
        return linux_err(EFAULT);
    }
    0
}

pub(super) fn linux_msync(addr: u64, len: u64, flags: u64) -> u64 {
    const PAGE_SIZE: u64 = 4096;
    const MS_ASYNC: u64 = 0x1;
    const MS_INVALIDATE: u64 = 0x2;
    const MS_SYNC: u64 = 0x4;
    const VALID_FLAGS: u64 = MS_ASYNC | MS_INVALIDATE | MS_SYNC;

    if addr & (PAGE_SIZE - 1) != 0 || (flags & !VALID_FLAGS) != 0 {
        return linux_err(EINVAL);
    }
    if (flags & MS_ASYNC) != 0 && (flags & MS_SYNC) != 0 {
        return linux_err(EINVAL);
    }
    if len == 0 {
        return 0;
    }
    if !handlers::helpers::is_user_range_accessible(addr, len) {
        return linux_err(ENOMEM);
    }

    // Write modified pages of shared file mappings back to their files.
    // MS_SYNC requires the data to be durable before returning; MS_ASYNC
    // schedules the same write-back synchronously (we have no async queue)
    // but skips the device cache flush. Private/anonymous ranges have no
    // backing file and correctly fall through as a no-op.
    let durable = (flags & MS_SYNC) != 0;
    match super::shared_mmap::msync_range(addr, len, durable) {
        Ok(()) => 0,
        Err(errno) => linux_err(errno),
    }
}

pub(super) fn linux_swapon(path_ptr: u64, flags: u64) -> u64 {
    if current_linux_id(true) != 0 {
        return linux_err(EPERM);
    }
    let raw_path = match handlers::helpers::read_user_str_safe(path_ptr) {
        Some(path) if !path.is_empty() => path,
        Some(_) => return linux_err(ENOENT),
        None => return linux_err(EFAULT),
    };
    let abs = linux_absolute_path(raw_path);
    let translated = linux_translate_absolute_path(&abs);
    let resolved = match linux_resolve_translated_path(&translated, true, false) {
        Ok(path) => path,
        Err(errno) => return linux_err(errno),
    };
    match crate::memory::swap::swapon_path(&resolved, flags as u32) {
        Ok(()) => 0,
        Err(err) => linux_err(swap_errno(err)),
    }
}

pub(super) fn linux_swapoff(path_ptr: u64) -> u64 {
    if current_linux_id(true) != 0 {
        return linux_err(EPERM);
    }
    let raw_path = match handlers::helpers::read_user_str_safe(path_ptr) {
        Some(path) if !path.is_empty() => path,
        Some(_) => return linux_err(ENOENT),
        None => return linux_err(EFAULT),
    };
    let abs = linux_absolute_path(raw_path);
    let translated = linux_translate_absolute_path(&abs);
    let resolved = match linux_resolve_translated_path(&translated, true, false) {
        Ok(path) => path,
        Err(errno) => return linux_err(errno),
    };
    match crate::memory::swap::swapoff_path(&resolved) {
        Ok(()) => 0,
        Err(err) => linux_err(swap_errno(err)),
    }
}

fn swap_errno(err: crate::memory::swap::SwapError) -> i32 {
    match err {
        crate::memory::swap::SwapError::Invalid => EINVAL,
        crate::memory::swap::SwapError::NotFound => ENOENT,
        crate::memory::swap::SwapError::AlreadyEnabled => EBUSY,
        crate::memory::swap::SwapError::TooManyAreas => ENOMEM,
        crate::memory::swap::SwapError::NotRegular => EINVAL,
        crate::memory::swap::SwapError::TooSmall => EINVAL,
        crate::memory::swap::SwapError::TooLarge => EFBIG,
        crate::memory::swap::SwapError::OpenFailed => EACCES,
        crate::memory::swap::SwapError::Io => EIO,
        crate::memory::swap::SwapError::Busy => EBUSY,
        crate::memory::swap::SwapError::NoSpace => ENOMEM,
        crate::memory::swap::SwapError::BadSlot => EINVAL,
    }
}

pub(super) fn linux_arch_prctl(code: u64, addr: u64) -> u64 {
    match code {
        LINUX_ARCH_SET_FS => {
            crate::task::scheduler::set_current_thread_linux_fs_base(addr);
            #[cfg(target_arch = "x86_64")]
            unsafe {
                crate::arch::x86::power::wrmsr(0xC000_0100, addr);
            }
            crate::serial_verbose_println!(
                "lxe linux arch_prctl: tid={} SET_FS {:#x}",
                crate::task::scheduler::current_tid(),
                addr
            );
            0
        }
        LINUX_ARCH_GET_FS => {
            if addr == 0 {
                return linux_err(EFAULT);
            }
            let fs_base = crate::task::scheduler::current_thread_linux_fs_base();
            unsafe {
                write_u64(addr, 0, fs_base);
            }
            0
        }
        // ART keeps its Thread object in GS, beside the C library's FS.
        #[cfg(target_arch = "x86_64")]
        LINUX_ARCH_SET_GS if addr < 1 << 47 => {
            use crate::{arch::hal, task::scheduler};
            let irq = hal::save_and_disable_interrupts();
            scheduler::set_thread_user_gs_base(scheduler::current_tid(), addr);
            // The ring-3 SWAPGS restores this value. Never change active GS.
            unsafe { crate::arch::x86::power::wrmsr(0xC000_0102, addr) };
            hal::restore_interrupt_state(irq);
            0
        }
        #[cfg(target_arch = "x86_64")]
        LINUX_ARCH_GET_GS => {
            let base = crate::task::scheduler::current_thread_user_gs_base();
            if handlers::helpers::copy_to_user_bytes(addr, &base.to_ne_bytes(), 8) { 0 } else { linux_err(EFAULT) }
        }
        LINUX_ARCH_SET_GS => linux_err(EPERM),
        _ => linux_err(EINVAL),
    }
}

/// Free addresses that a program can hold in its pointers. Windows programs
/// come here as well, through the graphics service.
pub(crate) fn region_for(
    abi: crate::task::abi::AbiPersonality, pd: crate::memory::address::PhysAddr, size: u64,
) -> Option<u64> {
    use crate::memory::vma;
    if abi.is_i386() {
        u32::try_from(size).ok().and_then(|size| vma::alloc_region(pd, size)).map(u64::from)
    } else {
        vma::alloc_region64(pd, size)
    }
}

#[cfg(target_arch = "x86_64")]
pub(super) fn map_shm_object(
    object: &crate::fs::vfs::shm::Object,
    addr: u64,
    len: u64,
    flags: u64,
    prot: u64,
    offset: u64,
    may_write: bool,
    tmpfs: Option<alloc::sync::Arc<crate::fs::vfs::tmpfs::Handle>>,
) -> u64 {
    use crate::memory::{address::VirtAddr, virtual_mem, vma};
    let Some(size) = align_page_up(len) else { return linux_err(EINVAL) };
    if offset % 4096 != 0 || offset.saturating_add(size) > object.frames().len() as u64 * 4096 {
        return linux_err(EINVAL);
    }
    let Some(pd) = crate::task::scheduler::current_thread_page_directory() else { return linux_err(EFAULT) };
    let placed = match place(addr, len, flags) {
        Ok(placed) => placed,
        Err(errno) => return linux_err(errno),
    };
    let base = if let Some(base) = placed {
        base
    } else if flags & LINUX_MAP_FIXED != 0 {
        if addr == 0 || addr % 4096 != 0 || addr.checked_add(size).is_none() {
            return linux_err(EINVAL);
        }
        let ret = linux_munmap(addr, size);
        if linux_is_err(ret) { return ret; }
        if !vma::alloc_fixed_region64(pd, addr, size) { return linux_err(ENOMEM); }
        addr
    } else {
        let abi = crate::task::scheduler::current_thread_abi();
        let Some(base) = region_for(abi, pd, size) else { return linux_err(ENOMEM) };
        base
    };
    // Without any access the pages stay the object's until mprotect opens
    // them. .NET reserves the memory for its code this way.
    let access = if prot & 7 == 0 { virtual_mem::PTE_USER_NONE } else { 0x04 };
    let mut flags = access | virtual_mem::PTE_SHARED;
    if !may_write { flags |= virtual_mem::PTE_SHARED_READONLY; }
    if prot & LINUX_PROT_WRITE != 0 { flags |= 0x02; }
    if prot & LINUX_PROT_EXEC == 0 { flags |= virtual_mem::page_nx_flag(); }
    for off in (0..size).step_by(4096) {
        let frame = object.frames()[((offset + off) / 4096) as usize];
        let pinned = virtual_mem::retain_shared_frame(frame);
        if !pinned || !virtual_mem::map_page(VirtAddr::new(base + off), frame, flags) {
            if pinned { virtual_mem::release_shared_frame(frame); }
            let _ = linux_munmap(base, size);
            return linux_err(ENOMEM);
        }
    }
    if let Some(file) = tmpfs {
        if !vma::pin_tmpfs(pd, base, base + size, file) {
            let _ = linux_munmap(base, size);
            return linux_err(ENOMEM);
        }
    }
    base
}

/// Reserve the range that the caller proposes, if it is free. Nothing is ever
/// replaced here. None leaves the choice to the allocator, or the range to
/// MAP_FIXED. ART puts its boot image and heap below 4 GiB this way.
fn place(addr: u64, len: u64, flags: u64) -> Result<Option<u64>, i32> {
    use crate::memory::vma;
    const MAP_32BIT: u64 = 0x40;
    const MAP_FIXED_NOREPLACE: u64 = 0x10_0000;
    if compat32() { return Ok(None); }
    let size = align_page_up(len).ok_or(ENOMEM)?;
    let pd = crate::task::scheduler::current_thread_page_directory().ok_or(EFAULT)?;
    let reserve = |at| vma::alloc_fixed_region64(pd, at, size);
    if flags & MAP_FIXED_NOREPLACE != 0 {
        if addr % 4096 != 0 { return Err(EINVAL); }
        return if reserve(addr) { Ok(Some(addr)) } else { Err(EEXIST) };
    }
    if flags & LINUX_MAP_FIXED != 0 { return Ok(None); }
    let hint = addr & !4095;
    let low = flags & MAP_32BIT != 0;
    if hint != 0 && (!low || hint.checked_add(size).is_some_and(|end| end <= vma::LOW_2G)) && reserve(hint) {
        return Ok(Some(hint));
    }
    if low { vma::alloc_low_2g(pd, size).map(Some).ok_or(ENOMEM) } else { Ok(None) }
}

fn linux_reserve_fixed(addr: u64, len: u64) -> Option<u64> {
    const PAGE_SIZE: u64 = 4096;
    if addr & (PAGE_SIZE - 1) != 0 {
        return None;
    }
    let aligned_size = len.checked_add(PAGE_SIZE - 1)? & !(PAGE_SIZE - 1);
    addr.checked_add(aligned_size)?;
    let _ = linux_munmap(addr, aligned_size);
    let pd = crate::task::scheduler::current_thread_page_directory()?;
    crate::memory::vma::alloc_fixed_region64(pd, addr, aligned_size).then_some(addr)
}

fn linux_map_fixed(addr: u64, len: u64, shared: bool) -> Option<u64> {
    populate(linux_reserve_fixed(addr, len)?, len, shared)
}

/// Back a reserved range with zeroed frames, or give the range up.
fn populate(addr: u64, len: u64, shared: bool) -> Option<u64> {
    use crate::memory::address::VirtAddr;
    use crate::memory::{physical, virtual_mem};

    const PAGE_SIZE: u64 = 4096;
    let aligned_size = align_page_up(len)?;
    #[cfg(target_arch = "x86_64")]
    let extra_flags = if shared { virtual_mem::PTE_SHARED } else { 0 };
    #[cfg(not(target_arch = "x86_64"))]
    let extra_flags = 0;

    let mut mapped_until = addr;
    while mapped_until < addr + aligned_size {
        let phys = match physical::alloc_frame_with(physical::FrameAllocPolicy::Any) {
            Some(phys) => phys,
            None => {
                let _ = linux_munmap(addr, aligned_size);
                return None;
            }
        };
        if !virtual_mem::zero_frame(phys)
            || !virtual_mem::map_page(VirtAddr::new(mapped_until), phys, 0x02 | 0x04 | extra_flags)
        {
            physical::free_frame(phys);
            let _ = linux_munmap(addr, aligned_size);
            return None;
        }
        mapped_until += PAGE_SIZE;
    }
    Some(addr)
}

fn align_page_up(size: u64) -> Option<u64> {
    const PAGE_SIZE: u64 = 4096;
    size.checked_add(PAGE_SIZE - 1)
        .map(|v| v & !(PAGE_SIZE - 1))
}

fn ranges_overlap(a_start: u64, a_end: u64, b_start: u64, b_end: u64) -> bool {
    a_start < b_end && b_start < a_end
}

pub(super) fn linux_is_err(ret: u64) -> bool {
    (ret as i64) < 0
}

pub(super) fn linux_fill_mapping_from_fd(
    fd: u32,
    addr: u64,
    len: u64,
    offset: u64,
) -> Result<(), i32> {
    let mut copied = 0usize;
    let len = len as usize;
    // Keep one bounded kernel buffer for the whole mapping. Only bytes
    // actually returned by the filesystem are copied into user memory.
    let mut chunk = alloc::vec![0u8; len.min(FILE_MAP_COPY_CHUNK)];
    while copied < len {
        let dst = addr + copied as u64;
        let want = (len - copied).min(FILE_MAP_COPY_CHUNK);
        let pos = offset.checked_add(copied as u64).ok_or(EINVAL)?;
        let n = read_fd_at_buffered(fd, dst, want, pos, &mut chunk)?;
        if n == 0 {
            break;
        }
        copied += n;
    }
    Ok(())
}

/// pread resolves the file once in the syscall dispatcher. The copy below
/// checks each output page for write access immediately before use. Avoid
/// faulting in a second time or probing unused pages beyond EOF.
pub(super) fn linux_pread_file(
    global_id: u32,
    buf_ptr: u64,
    len: usize,
    offset: u64,
) -> Result<usize, i32> {
    if offset > i64::MAX as u64 {
        return Err(EINVAL);
    }
    if len == 0 {
        return Ok(0);
    }
    if !handlers::helpers::is_valid_user_ptr(buf_ptr, len as u64) {
        return Err(EFAULT);
    }
    if let Some(n) = crate::fs::vfs::try_read_user(global_id, Some(offset), buf_ptr, len) {
        return Ok(n);
    }
    handlers::with_read_buffer(len.min(FILE_MAP_COPY_CHUNK), |chunk| {
        read_global_at_buffered(global_id, buf_ptr, len, offset, chunk)
    })
}

fn read_fd_at_buffered(
    fd: u32,
    buf_ptr: u64,
    len: usize,
    offset: u64,
    chunk: &mut [u8],
) -> Result<usize, i32> {
    // off_t is signed; positions beyond i64::MAX are invalid.
    if offset > i64::MAX as u64 {
        return Err(EINVAL);
    }
    if len == 0 {
        return Ok(0);
    }
    if !handlers::helpers::is_user_range_accessible(buf_ptr, len as u64) {
        return Err(EFAULT);
    }

    let entry = crate::task::scheduler::current_fd_get(fd).ok_or(EBADF)?;
    let global_id = match entry.kind {
        crate::fs::fd_table::FdKind::File { global_id } => global_id,
        _ => return Err(EBADF),
    };

    read_global_at_buffered(global_id, buf_ptr, len, offset, chunk)
}

fn read_global_at_buffered(
    global_id: u32,
    buf_ptr: u64,
    len: usize,
    offset: u64,
    chunk: &mut [u8],
) -> Result<usize, i32> {
    let mut total = 0usize;
    while total < len {
        let chunk_len = (len - total).min(chunk.len());
        let chunk_offset = offset.checked_add(total as u64).ok_or(EINVAL)?;
        let n = linux_read_global_chunk_at(global_id, chunk_offset, &mut chunk[..chunk_len])?;
        if n == 0 {
            break;
        }
        if !handlers::helpers::copy_to_user_bytes(
            buf_ptr.wrapping_add(total as u64),
            &chunk[..n],
            FILE_MAP_COPY_CHUNK,
        ) {
            return if total > 0 { Ok(total) } else { Err(EFAULT) };
        }
        total += n;
        // Do NOT break on a short read: pread/mmap must fill up to `len` or
        // EOF. A short chunk from read_at (e.g. at a FAT-run boundary) is not
        // EOF; breaking here would leave a zero hole in the mapped/pread'd
        // region and corrupt data deep in the file (e.g. an ar member header).
        // The `n == 0` check above is the only legitimate stop (true EOF).
    }
    Ok(total)
}

fn linux_read_global_chunk_at(global_id: u32, offset: u64, out: &mut [u8]) -> Result<usize, i32> {
    match crate::fs::vfs::read_at(global_id, offset, out) {
        Ok(n) => return Ok(n),
        Err(crate::fs::vfs::FsError::NotSupported) => {}
        Err(e) => return Err(fs_errno(e)),
    }
    let old_pos = crate::fs::vfs::lseek(global_id, 0, 1).map_err(fs_errno)?;
    crate::fs::vfs::lseek(global_id, offset as i64, 0).map_err(fs_errno)?;
    let read_result = crate::fs::vfs::read(global_id, out).map_err(fs_errno);
    let _ = crate::fs::vfs::lseek(global_id, old_pos as i64, 0);
    read_result
}
