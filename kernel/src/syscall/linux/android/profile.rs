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
    let ram = tmpfs::Volume::new(tmpfs::encode_mode(0o700, true), 2 << 20, 128, true)
        .map_err(fs_errno)?;
    ns.enable();
    {
        let mut table = ns.bindings.lock();
        if table.is_empty() {
            table.try_reserve(1).map_err(|_| ENOMEM)?;
            // AXE does not expose mount, pivot_root or unshare. There is
            // exactly one private mount in this namespace (root is ID 0).
            table.push(DirectoryBind {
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
                        .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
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

pub(super) fn dispatch(r: &SyscallRegs) -> Option<u64> {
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
                return Err(EOPNOTSUPP);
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
            if !handlers::helpers::is_user_range_writable(r.rdx, 144) {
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
