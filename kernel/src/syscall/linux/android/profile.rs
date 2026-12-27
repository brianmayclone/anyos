//! A disposable data directory for Android applications. Each AXE process
//! owns its mount namespace. Threads share it and the last reference drops
//! the RAM volume. No file is ever created on the underlying disk.
use super::*;
use crate::{
    fs::{
        fd_table::FdKind,
        vfs::{self, tmpfs},
    },
    task::{linux_identity::DirectoryBind, scheduler},
};
use alloc::sync::Arc;

const PREFIX: &str = "/data/user/0/";

fn package_root(raw: &str) -> Result<&str> {
    let id = raw.strip_prefix(PREFIX).ok_or(EACCES)?.split('/').next().ok_or(EACCES)?;
    if !crate::task::abi::valid_android_package(id) {
        return Err(EACCES);
    }
    Ok(&raw[..PREFIX.len() + id.len()])
}
const NATIVE: &str = "/System/axe/data";
type Result<T> = core::result::Result<T, i32>;

fn volume() -> Result<Arc<tmpfs::Volume>> {
    if current_linux_rootfs() != "/System/axe" {
        return Err(EACCES);
    }
    let ns = scheduler::current_linux_identity().mounts.ok_or(EACCES)?;
    let mounted = || {
        let table = ns.bindings.lock();
        match &table[..] {
            [b] if b.target.as_ref() == "/data" && b.source.as_ref() == "/" => {
                b.ram.clone().ok_or(EACCES).map(Some)
            }
            [] => Ok(None),
            _ => Err(EACCES),
        }
    };
    if let Some(v) = mounted()? {
        return Ok(v);
    }
    let ram = tmpfs::Volume::private_data(tmpfs::encode_mode(0o700, true), 8 << 20, 256)
        .map_err(fs_errno)?;
    ns.enable();
    {
        let mut table = ns.bindings.lock();
        if table.is_empty() {
            table.try_reserve(1).map_err(|_| ENOMEM)?;
            // AXE does not expose mount, pivot_root or unshare. There is
            // exactly one private mount in this namespace (root is ID 0).
            table.push(DirectoryBind {
                buried: false,
                pin: Arc::new(()),
                mount_id: 1,
                shared: 0,
                master: 0,
                source: Arc::from("/"),
                target: Arc::from("/data"),
                flags: 14,
                ram: Some(ram),
                entry: None,
            });
        }
    }
    mounted()?.ok_or(EACCES)
}

fn private_path(raw: &str) -> Result<String> {
    let root = package_root(raw)?;
    let tail = &raw[root.len()..];
    if !tail.is_empty()
        && (!tail.starts_with('/')
            || tail.len() > 384
            || tail[1..].split('/').any(|s| {
                s.is_empty()
                    || s.len() > 128
                    || s == "."
                    || s == ".."
                    || !s
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"._-+=".contains(&b))
            }))
    {
        return Err(EACCES);
    }
    let ram = volume()?;
    // Check routing before any mutation. The mount cannot be detached or
    // replaced and no symlink or special-file creation is available to AXE.
    let check = |p: &str| tmpfs::volume(p).is_some_and(|(v, _)| Arc::ptr_eq(&ram, &v));
    if !check(NATIVE) {
        return Err(EACCES);
    }
    let dir = alloc::format!("/System/axe{}", root);
    for parent in [
        "/System/axe/data/user",
        "/System/axe/data/user/0",
        dir.as_str(),
    ] {
        if !check(parent) {
            return Err(EACCES);
        }
        if tmpfs::node(parent).is_none() {
            match vfs::mkdir_with_mode(parent, Some(tmpfs::encode_mode(0o700, true))) {
                Ok(()) | Err(vfs::FsError::AlreadyExists) => {}
                Err(e) => return Err(fs_errno(e)),
            }
        }
    }
    let native = alloc::format!("/System/axe{}", raw);
    if !check(&native) {
        return Err(EACCES);
    }
    Ok(native)
}

pub(super) fn file(fd: u64) -> bool {
    if !(3..=u32::MAX as u64).contains(&fd) {
        return false;
    }
    let Some(FdKind::File { global_id }) = scheduler::current_fd_get(fd as u32).map(|e| e.kind)
    else {
        return false;
    };
    let Some(handle) = tmpfs::get(global_id) else {
        return false;
    };
    tmpfs::volume(NATIVE).is_some_and(|(v, _)| Arc::ptr_eq(&handle.node.quota, &v.quota))
}

fn path(ptr: u64) -> Result<String> {
    handlers::helpers::read_user_str_safe(ptr)
        .map(String::from)
        .ok_or(EFAULT)
}

// Bionic realpath uses O_PATH, fstat and readlink(/proc/self/fd/N).
// Accept only a live handle pinned to this process's private RAM volume.
pub(super) fn canonical(fd: u32) -> Option<String> {
    let FdKind::LinuxPath { id } = scheduler::current_fd_get(fd)?.kind else {
        return None;
    };
    let path = opath::attached_path(id, false).ok()?;
    let raw = path.strip_prefix("/System/axe")?;
    package_root(raw).ok()?;
    let (ram, _) = tmpfs::volume(&path)?;
    Arc::ptr_eq(&ram, &volume().ok()?).then(|| String::from(raw))
}

pub(super) fn dispatch(r: &SyscallRegs) -> Option<u64> {
    // FileInputStream.available on regular, app-private files.
    if r.rax == LINUX_SYS_IOCTL && r.rsi == 0x541b && file(r.rdi) {
        let available = || -> Result<u64> {
            let FdKind::File { global_id } = scheduler::current_fd_get(r.rdi as u32).ok_or(EBADF)?.kind
                else { return Err(EBADF) };
            let (_, size, pos, _, _) = vfs::fstat_with_metadata(global_id).map_err(fs_errno)?;
            let n = size.saturating_sub(pos).min(i32::MAX as u64) as u32;
            if !handlers::helpers::copy_to_user_bytes(r.rdx, &n.to_ne_bytes(), 4) {
                return Err(EFAULT);
            }
            Ok(0)
        };
        return Some(available().unwrap_or_else(linux_err));
    }
    // SQLite WAL and AndroidX DataStore share pages between worker threads.
    // Grant no fixed mappings or execution, including later mprotect calls.
    #[cfg(target_arch = "x86_64")]
    if r.rax == LINUX_SYS_MMAP && r.r10 & !0x8000 == LINUX_MAP_SHARED && file(r.r8) {
        let map = || -> Result<u64> {
            if r.rsi == 0 || r.rsi > 8 << 20 || r.rdx & !(LINUX_PROT_READ | LINUX_PROT_WRITE) != 0 {
                return Err(EACCES);
            }
            let FdKind::File { global_id } = scheduler::current_fd_get(r.r8 as u32).ok_or(EBADF)?.kind
                else { return Err(EBADF) };
            let handle = tmpfs::get(global_id).ok_or(EBADF)?;
            if !Arc::ptr_eq(&handle.node.quota, &volume()?.quota) { return Err(EACCES); }
            let (pages, writable) = handle.shared_pages(r.r9, r.rsi, r.rdx & LINUX_PROT_WRITE != 0)
                .ok_or(EOPNOTSUPP)?.map_err(fs_errno)?;
            Ok(memory::map_shm_object(&pages, r.rdi, r.rsi, 0, r.rdx, 0, writable, Some(handle)))
        };
        return Some(map().unwrap_or_else(linux_err));
    }
    // Use real bounded VFS byte-range locks for private app data. AXE
    // has no fork or descriptor passing. Lock lifetime is that of the
    // open description and competing opens contend even within one app.
    if r.rax == LINUX_SYS_FCNTL && matches!(r.rsi, 5..=7 | 36..=38) && file(r.rdi) {
        let cmd = if r.rsi <= 7 { r.rsi + 31 } else { r.rsi };
        return Some(io::linux_ofd_lock(r.rdi as u32, cmd as u32, r.rdx, r.rsi >= 36));
    }
    // Android SQLiteGlobal gets its default page size from statvfs("/data").
    // Only the process-private quota may be disclosed. Do not resolve other
    // names in the ambient filesystem or read the user pathname twice.
    if r.rax == LINUX_SYS_STATFS {
        let raw = match path(r.rdi) {
            Ok(raw) => raw,
            Err(e) => return Some(linux_err(e)),
        };
        if raw != "/data" {
            let path = match private_path(&raw) {
                Ok(path) => path,
                Err(e) => return Some(linux_err(e)),
            };
            if tmpfs::node(&path).is_none() {
                return Some(linux_err(ENOENT));
            }
        }
        return Some(match volume() {
            Ok(v) => fs::ram_statfs(r.rsi, &v.quota, v.readonly),
            Err(e) => linux_err(e),
        });
    }
    let ptr = match r.rax {
        LINUX_SYS_OPENAT | LINUX_SYS_MKDIRAT | LINUX_SYS_NEWFSTATAT | LINUX_SYS_FACCESSAT
        | LINUX_SYS_RENAMEAT | LINUX_SYS_UNLINKAT | LINUX_SYS_FCHMODAT => r.rsi,
        LINUX_SYS_UNLINK | LINUX_SYS_RENAME | LINUX_SYS_MKDIR | LINUX_SYS_CHMOD => r.rdi,
        _ => return None,
    };
    let raw = match path(ptr) {
        Ok(p) => p,
        Err(e) => return Some(linux_err(e)),
    };
    if !raw.starts_with(PREFIX) {
        return None;
    }
    Some(handle(r, &raw).unwrap_or_else(linux_err))
}

fn handle(r: &SyscallRegs, raw: &str) -> Result<u64> {
    let native = private_path(raw)?;
    match r.rax {
        LINUX_SYS_OPENAT => {
            if r.rdx & opath::O_PATH != 0 {
                if r.rdx & !(opath::O_PATH | 0o2000000 | 0o200000 | 0o400000) != 0 {
                    return Err(EINVAL);
                }
                return opath::open(&native, r.rdx).map(u64::from);
            }
            // Accept only ordinary file creation and read/write operations.
            if r.rdx
                & !(3
                    | 0o100
                    | 0o200
                    | 0o1000
                    | 0o2000
                    | 0o100000
                    | 0o200000
                    | 0o400000
                    | 0o2000000)
                != 0
                || r.rdx & 3 == 3
            {
                return Err(EINVAL);
            }
            if r.rdx & 0o200 != 0 {
                if r.rdx & 0o100 == 0 || r.rdx & 0o200000 != 0 {
                    return Err(EINVAL);
                }
                if scheduler::current_fd_table_full() { return Err(EMFILE); }
                let (ram, rel) = tmpfs::volume(&native).ok_or(EACCES)?;
                let flags = crate::fs::file::FileFlags {
                    read: r.rdx & 3 != 1,
                    write: r.rdx & 3 != 0,
                    append: r.rdx & 0o2000 != 0,
                    create: true,
                    truncate: r.rdx & 0o1000 != 0,
                    sync: false,
                };
                let mode = Some(tmpfs::encode_mode(r.r10 as u16 & 0o600, false));
                let global_id = ram.open_checked(&rel, &native, flags, mode, true).map_err(fs_errno)?;
                let attrs = crate::fs::fd_table::FdFlags {
                    cloexec: r.rdx & 0o2000000 != 0, nonblock: false,
                };
                return scheduler::current_fd_alloc_flags(FdKind::File { global_id }, attrs)
                    .map(u64::from).ok_or_else(|| {
                        vfs::decref(global_id);
                        EMFILE
                    });
            }
            return Ok(fs::linux_open_translated(
                &native,
                r.rdx,
                raw,
                r.r10 & 0o600,
            ));
        }
        LINUX_SYS_NEWFSTATAT => {
            if r.r10 & !LINUX_AT_SYMLINK_NOFOLLOW != 0 {
                return Err(EINVAL);
            }
            if !handlers::helpers::is_user_range_writable(r.rdx, super::STAT_SIZE) {
                return Err(EFAULT);
            }
            return Ok(fs::linux_stat_translated(&native, r.rdx, true));
        }
        LINUX_SYS_FACCESSAT => {
            if r.rdx & !7 != 0 {
                return Err(EINVAL);
            }
            tmpfs::node(&native)
                .ok_or(ENOENT)?
                .check(r.rdx as u16)
                .map_err(fs_errno)?;
        }
        LINUX_SYS_MKDIR | LINUX_SYS_MKDIRAT => {
            let mode = if r.rax == LINUX_SYS_MKDIR {
                r.rsi
            } else {
                r.rdx
            };
            vfs::mkdir_with_mode(&native, Some(tmpfs::encode_mode(mode as u16 & 0o700, true)))
                .map_err(fs_errno)?;
        }
        LINUX_SYS_CHMOD | LINUX_SYS_FCHMODAT => {
            let mode = if r.rax == LINUX_SYS_CHMOD {
                r.rsi
            } else {
                r.rdx
            };
            let node = tmpfs::node(&native).ok_or(ENOENT)?;
            let dir = node.stat().file_type == crate::fs::file::FileType::Directory;
            node.chmod(tmpfs::encode_mode(
                mode as u16 & if dir { 0o700 } else { 0o600 },
                dir,
            ))
            .map_err(fs_errno)?;
        }
        LINUX_SYS_UNLINK | LINUX_SYS_UNLINKAT => {
            if raw == package_root(raw)? || r.rax == LINUX_SYS_UNLINKAT && r.rdx != 0 {
                return Err(EACCES);
            }
            if vfs::stat(&native).map_err(fs_errno)?.file_type
                == crate::fs::file::FileType::Directory
            {
                return Err(EISDIR);
            }
            vfs::delete(&native).map_err(fs_errno)?;
        }
        LINUX_SYS_RENAME | LINUX_SYS_RENAMEAT => {
            let new = path(if r.rax == LINUX_SYS_RENAME {
                r.rsi
            } else {
                r.r10
            })?;
            let root = package_root(raw)?;
            if raw == root || new == root || package_root(&new)? != root {
                return Err(EACCES);
            }
            let other = private_path(&new)?;
            vfs::rename(&native, &other).map_err(fs_errno)?;
        }
        _ => return Err(ENOSYS),
    }
    Ok(0)
}
