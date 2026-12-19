//! One read-only, sealed APK per AXE launch. The CLI verifies APK v2 and the
//! runtime rechecks the full release digest. Authenticate each 1 MiB chunk
//! independently here so a concurrent file replacement cannot swap in code.
//! The pin table is generated from the same signed APK by tests/axe/slot.py.
use super::*;
use crate::{
    fs::{
        fd_table::{FdFlags, FdKind},
        file::FileFlags,
        vfs::{self, shm::Executable},
    },
    task::scheduler,
};
use alloc::sync::Arc;

pub(super) const SLOT: &str = "/system/app/AXEStore2/AXEStore2.apk";
const SIZE: usize = 61_500_372;
const CHUNK: usize = 1 << 20;
type Result<T> = core::result::Result<T, i32>;

pub(super) fn snapshot(fd: u64) -> Option<Executable> {
    if !(3..=u32::MAX as u64).contains(&fd) {
        return None;
    }
    let FdKind::File { global_id } = scheduler::current_fd_get(fd as u32)?.kind else {
        return None;
    };
    let (file, _) = vfs::shm::get(global_id)?;
    let ns = scheduler::current_linux_identity().mounts?;
    let package = ns.axe_apk.lock().clone()?;
    Arc::ptr_eq(&file, &package.file).then_some(package)
}

struct Slot(u32);
impl Drop for Slot {
    fn drop(&mut self) {
        vfs::decref(self.0);
    }
}

fn capture() -> Result<Executable> {
    let path = package_file("AXEStore2.apk").ok_or(EACCES)?;
    for end in path
        .match_indices('/')
        .skip(1)
        .map(|p| p.0)
        .chain(core::iter::once(path.len()))
    {
        let prefix = &path[..end];
        if !vfs::tmpfs::native_path(prefix) || !vfs::lstat(prefix).is_ok_and(|s| !s.is_symlink) {
            return Err(ENOENT);
        }
    }
    let src = Slot(vfs::open_posix(&path, FileFlags::READ_ONLY, None).map_err(fs_errno)?);
    let (kind, size, _, _) = vfs::fstat(src.0).map_err(fs_errno)?;
    if kind != crate::fs::file::FileType::Regular || size != SIZE as u64 {
        return Err(EACCES);
    }
    let mut object = vfs::shm::Object::zeroed(size).map_err(fs_errno)?;
    let mut buf = alloc::vec::Vec::new();
    buf.try_reserve_exact(CHUNK).map_err(|_| ENOMEM)?;
    buf.resize(CHUNK, 0u8);
    let mut pins = include_str!("slot2.sha256").lines();
    for start in (0..SIZE).step_by(CHUNK) {
        let chunk = &mut buf[..CHUNK.min(SIZE - start)];
        let mut used = 0;
        while used < chunk.len() {
            let count =
                vfs::read_at(src.0, (start + used) as u64, &mut chunk[used..]).map_err(fs_errno)?;
            if count == 0 {
                return Err(EACCES);
            }
            used += count;
        }
        if crate::crypto::sha256::sha256_hex(chunk).as_slice()
            != pins.next().ok_or(EACCES)?.as_bytes()
        {
            return Err(EACCES);
        }
        object
            .initialize_at(start as u64, chunk)
            .map_err(fs_errno)?;
    }
    if pins.next().is_some() {
        return Err(EACCES);
    }
    Executable::sealed_snapshot(object).map_err(fs_errno)
}

pub(super) fn open(flags: u64) -> Result<u64> {
    if flags & !(0o2000000 | 0o400000) != 0 {
        return Err(EACCES);
    }
    let ns = scheduler::current_linux_identity().mounts.ok_or(EACCES)?;
    let cached = ns.axe_apk.lock().clone();
    let package = match cached {
        Some(pkg) => pkg,
        None => {
            let candidate = capture()?;
            ns.axe_apk.lock().get_or_insert(candidate).clone()
        }
    };
    let global_id = package.reopen().map_err(fs_errno)?;
    let attrs = FdFlags {
        cloexec: flags & 0o2000000 != 0,
        nonblock: false,
    };
    scheduler::current_fd_alloc_flags(FdKind::File { global_id }, attrs)
        .map(u64::from)
        .ok_or_else(|| {
            vfs::decref(global_id);
            EMFILE
        })
}

pub(super) fn map(r: &SyscallRegs, package: &Executable) -> u64 {
    // Only the pinned x86_64 executable PT_LOAD page ranges. No mapping
    // of arbitrary APK data, no writable alias and no second fd resolution.
    let fixed = r.rdx & LINUX_PROT_EXEC != 0;
    if r.rsi == 0 || r.rsi > SIZE as u64 {
        return linux_err(EINVAL);
    }
    if fixed {
        if r.rdi < 0x10000
            || r.rdi & 4095 != 0
            || r.rdi.saturating_add(r.rsi) > crate::memory::vma::MMAP64_LIMIT
            || r.r10 != (LINUX_MAP_FIXED | LINUX_MAP_PRIVATE)
            || r.rdx != (LINUX_PROT_READ | LINUX_PROT_EXEC)
            || !matches!(
                (r.r9, r.rsi),
                (31375360, 0x1ec0 | 0x2000)
                    | (37306368, 0x1280 | 0x2000)
                    | (37388288, 0x216b20 | 0x217000)
            )
        {
            return linux_err(EACCES);
        }
    } else if r.rdx != LINUX_PROT_READ || r.r10 & !0x4000 != LINUX_MAP_SHARED {
        return linux_err(EACCES);
    }
    let Some(pd) = scheduler::current_thread_page_directory() else {
        return linux_err(EFAULT);
    };
    let addr = memory::map_shm_object(
        &package.file.data.lock().object,
        r.rdi,
        r.rsi,
        fixed,
        r.rdx,
        r.r9,
        false,
        None,
    );
    if !linux_is_err(addr) {
        let path = Arc::from(SLOT);
        crate::memory::vma::edit_maps(pd, |maps| {
            maps.insert(addr, r.rsi, r.rdx as u8, !fixed, r.r9, Some(path));
        });
    }
    addr
}
