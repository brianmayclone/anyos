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

pub(super) struct Spec {
    pub(super) path: &'static str,
    name: &'static str,
    size: usize,
    pins: &'static str,
    // PT_LOAD executable offsets and file lengths. No code in a
    // deflated Android package may be mapped directly from its ZIP.
    code: &'static [(u64, u64)],
}

static APK: Spec = Spec {
    path: "/system/app/AXEStore2/AXEStore2.apk",
    name: "AXEStore2.apk",
    size: 61_500_372,
    pins: include_str!("slot2.sha256"),
    code: &[(31375360, 0x1ec0), (37306368, 0x1280), (37388288, 0x216b20)],
};
static GAME: Spec = Spec {
    path: "/system/app/AXEStore3/AXEStore3.apk",
    name: "b7953d1f3142947e17df7e608439225e9682124775d1cd1173824de1e7bb32ad.apk",
    size: 27_662_625,
    pins: include_str!("slot3.sha256"),
    code: &[],
};
static LIBRARY: Spec = Spec {
    path: "/system/lib64/libgdx.so",
    name: "AXEStore3.so",
    size: 193_008,
    pins: "6b8527a3c338cbf9515462ca5fd3ba1a14ef1f92ad94161e1442eb94270653ca",
    code: &[(0, 0x2e6d0)],
};

pub(super) fn resolve(path: &str) -> Option<&'static Spec> {
    [&APK, &GAME, &LIBRARY]
        .into_iter()
        .find(|spec| path == spec.path)
}
const CHUNK: usize = 1 << 20;
type Result<T> = core::result::Result<T, i32>;

pub(super) fn snapshot(fd: u64) -> Option<(&'static Spec, Executable)> {
    if !(3..=u32::MAX as u64).contains(&fd) {
        return None;
    }
    let FdKind::File { global_id } = scheduler::current_fd_get(fd as u32)?.kind else {
        return None;
    };
    let (file, _) = vfs::shm::get(global_id)?;
    let ns = scheduler::current_linux_identity().mounts?;
    let (path, package) = ns.axe_apk.lock().clone()?;
    if Arc::ptr_eq(&file, &package.file) {
        return Some((resolve(path)?, package));
    }
    let library = ns.axe_library.lock().clone()?;
    Arc::ptr_eq(&file, &library.file).then_some((&LIBRARY, library))
}

struct Slot(u32);
impl Drop for Slot {
    fn drop(&mut self) {
        vfs::decref(self.0);
    }
}

fn capture(spec: &Spec) -> Result<Executable> {
    let path = package_file(spec.name).ok_or(EACCES)?;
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
    if kind != crate::fs::file::FileType::Regular || size != spec.size as u64 {
        return Err(EACCES);
    }
    let mut object = vfs::shm::Object::zeroed(size).map_err(fs_errno)?;
    let mut buf = alloc::vec::Vec::new();
    buf.try_reserve_exact(CHUNK).map_err(|_| ENOMEM)?;
    buf.resize(CHUNK, 0u8);
    let mut pins = spec.pins.lines();
    for start in (0..spec.size).step_by(CHUNK) {
        let chunk = &mut buf[..CHUNK.min(spec.size - start)];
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

pub(super) fn open(spec: &Spec, flags: u64) -> Result<u64> {
    if flags & !(0o2000000 | 0o400000) != 0 {
        return Err(EACCES);
    }
    let ns = scheduler::current_linux_identity().mounts.ok_or(EACCES)?;
    let cached = ns.axe_apk.lock().clone();
    let package = if spec.path == LIBRARY.path {
        if !matches!(cached, Some((path, _)) if path == GAME.path) {
            return Err(EACCES);
        }
        let library = ns.axe_library.lock().clone();
        match library {
            Some(lib) => lib,
            None => {
                let candidate = capture(spec)?;
                ns.axe_library.lock().get_or_insert(candidate).clone()
            }
        }
    } else {
        let (path, apk) = match cached {
            Some(data) => data,
            None => {
                let candidate = capture(spec)?;
                ns.axe_apk
                    .lock()
                    .get_or_insert((spec.path, candidate))
                    .clone()
            }
        };
        if path != spec.path {
            return Err(EACCES);
        }
        apk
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

pub(super) fn map(r: &SyscallRegs, spec: &Spec, package: &Executable) -> u64 {
    // Only the pinned x86_64 executable PT_LOAD page ranges. No mapping
    // of arbitrary APK data, no writable alias and no second fd resolution.
    let fixed = r.rdx & LINUX_PROT_EXEC != 0;
    if r.rsi == 0 || r.rsi > spec.size as u64 {
        return linux_err(EINVAL);
    }
    if fixed {
        if r.rdi < 0x10000
            || r.rdi & 4095 != 0
            || r.rdi.saturating_add(r.rsi) > crate::memory::vma::MMAP64_LIMIT
            || r.r10 != (LINUX_MAP_FIXED | LINUX_MAP_PRIVATE)
            || r.rdx != (LINUX_PROT_READ | LINUX_PROT_EXEC)
            || !spec.code.iter().any(|&(offset, len)| {
                r.r9 == offset && (r.rsi == len || r.rsi == len.next_multiple_of(4096))
            })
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
        let path = Arc::from(spec.path);
        crate::memory::vma::edit_maps(pd, |maps| {
            maps.insert(addr, r.rsi, r.rdx as u8, !fixed, r.r9, Some(path));
        });
    }
    addr
}
