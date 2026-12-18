//! Namespace-local directory binds. Never call the native mount API or
//! interpret a Linux-supplied path as a native path.
use super::*;
use crate::fs::vfs::tmpfs;
use crate::task::{
    linux_identity::{DirectoryBind, MountNamespace, CAP_SYS_ADMIN},
    scheduler,
};
use alloc::{format, sync::Arc};

const MS_NOSUID: u64 = 2;
const MS_NODEV: u64 = 4;
const MS_NOEXEC: u64 = 8;

const MS_BIND: u64 = 4096;
const MS_REC: u64 = 1 << 14;
const MS_SILENT: u64 = 1 << 15;
const MS_UNBINDABLE: u64 = 1 << 17;
const MS_PRIVATE: u64 = 1 << 18;
const MS_SLAVE: u64 = 1 << 19;
const MS_SHARED: u64 = 1 << 20;
const PROPAGATION: u64 = MS_UNBINDABLE | MS_PRIVATE | MS_SLAVE | MS_SHARED;
const MNT_DETACH: u64 = 2;
const MAX_BINDS: usize = 64;

pub(super) fn current() -> Option<Arc<MountNamespace>> {
    if !MountNamespace::active() {
        return None;
    }
    scheduler::current_linux_identity().mounts
}

fn writable() -> Result<Arc<MountNamespace>, i32> {
    let id = scheduler::current_linux_identity();
    if id.sealed() || id.effective & CAP_SYS_ADMIN == 0 {
        return Err(EPERM);
    }
    let ns = id.mounts.ok_or(EPERM)?;
    // Creating a nested user namespace cannot grant permission to modify
    // the parent's mount namespace.
    if id.scope.as_ref().map(|user| user.id) != Some(ns.owner) {
        return Err(EPERM);
    }
    Ok(ns)
}

pub(super) fn translate(path: &str) -> Option<String> {
    let ns = current()?;
    let (source, prefix) = {
        let table = ns.bindings.lock();
        let bind = table
            .iter()
            .find(|b| linux_path_under_rootfs(&b.target, path))?;
        if bind.ram.is_some() {
            return None;
        }
        (bind.source.clone(), bind.target.len())
    };
    Some(format!("{}{}", source, &path[prefix..]))
}

// Until the VFS provides stable directory handles, do not rename a bound
// root or its ancestors in the namespace that owns the binding.
pub(super) fn busy(native: &str) -> bool {
    let Some(ns) = current() else { return false };
    let path = linux_strip_rootfs(native);
    let table = ns.bindings.lock();
    table.iter().any(|b| {
        (b.ram.is_none() && linux_path_under_rootfs(&path, &b.source))
            || linux_path_under_rootfs(&path, &b.target)
    })
}

fn bind_path(ptr: u64) -> Result<String, i32> {
    let raw = handlers::helpers::read_user_str_safe(ptr).ok_or(EFAULT)?;
    if raw.is_empty() {
        return Err(ENOENT);
    }
    let path = linux_absolute_path(raw);
    let first = path.split('/').nth(1).ok_or(EINVAL)?;
    if path == "/"
        || ["dev", "proc", "sys"]
            .iter()
            .any(|s| first.eq_ignore_ascii_case(s))
    {
        return Err(EPERM);
    }
    if path.len() > 4096 || path.bytes().any(|b| b.is_ascii_control() || b == b'\\') {
        return Err(EINVAL);
    }
    Ok(path)
}

fn require_directory(path: &str) -> Result<(), i32> {
    let root = current_linux_rootfs();
    let physical = format!("{}{}", root, path);
    let resolved = linux_resolve_translated_path(&physical, true, false)?;
    // A symlink source or destination needs mount-point pinning. Decline
    // aliases instead of accidentally mounting a different path.
    if resolved != physical || !linux_path_under_rootfs(&root, &resolved) {
        return Err(EOPNOTSUPP);
    }
    let st = crate::fs::vfs::lstat(&resolved).map_err(fs_errno)?;
    if st.file_type != crate::fs::file::FileType::Directory || st.is_symlink {
        return Err(ENOTDIR);
    }
    Ok(())
}

fn overlap(a: &str, b: &str) -> bool {
    linux_path_under_rootfs(a, b) || linux_path_under_rootfs(b, a)
}

fn propagation(ns: &MountNamespace, target: u64, flags: u64) -> Result<(), i32> {
    let mode = flags & PROPAGATION;
    if mode.count_ones() != 1 || flags & !(PROPAGATION | MS_REC | MS_SILENT) != 0 {
        return Err(EINVAL);
    }
    if !matches!(mode, MS_PRIVATE | MS_SLAVE) {
        return Err(EOPNOTSUPP);
    }
    let raw = handlers::helpers::read_user_str_safe(target).ok_or(EFAULT)?;
    if raw.is_empty() {
        return Err(ENOENT);
    }
    let path = linux_absolute_path(raw);
    let mounted = path == "/"
        || path == "/proc"
        || ns.bindings.lock().iter().any(|entry| *entry.target == path);
    if !mounted {
        require_directory(&path)?;
        return Err(EINVAL);
    }
    // mount(2): MS_SLAVE only demotes shared mounts. LXE's isolated tree
    // has no peers or master for the root, procfs or any child bind.
    // Every descendant is already private, including for MS_REC. Keep
    // this invariant explicit until shared groups are implemented.
    Ok(())
}

/// Only resolve a private mount in its own LXE context. Native tasks
/// looking up the very same rootfs path continue to see the disk.
pub(crate) fn private_ram_mount(path: &str) -> Option<(Arc<tmpfs::Volume>, &str)> {
    if !scheduler::current_thread_abi().is_linux() {
        return None;
    }
    let ns = current()?;
    let root = current_linux_rootfs();
    let local = path.strip_prefix(&root)?;
    let table = ns.bindings.lock();
    let entry = table
        .iter()
        .find(|b| linux_path_under_rootfs(&b.target, local))?;
    let ram = entry.ram.clone()?;
    let offset = entry.target.len() - entry.source.trim_end_matches('/').len();
    Some((ram, &local[offset..]))
}

fn options(data: u64, flags: u64) -> Result<Arc<tmpfs::Volume>, i32> {
    if flags & !(MS_NOSUID | MS_NODEV | MS_NOEXEC | MS_SILENT) != 0 {
        return Err(EOPNOTSUPP);
    }
    let text = if data != 0 {
        handlers::helpers::read_user_str_safe(data).ok_or(EFAULT)?
    } else {
        ""
    };
    let mut mode = 0o1777;
    let mut size = tmpfs::MAX_BYTES;
    let mut nodes = tmpfs::MAX_NODES;
    for option in text.split(',').filter(|s| !s.is_empty()) {
        let (key, value) = option.split_once('=').ok_or(EINVAL)?;
        match key {
            "mode" => {
                mode = u16::from_str_radix(value, 8).map_err(|_| EINVAL)?;
                if mode > 0o1777 {
                    return Err(EINVAL);
                }
            }
            "size" => {
                let (amount, scale) = match value.as_bytes().last() {
                    Some(b'k' | b'K') => (&value[..value.len() - 1], 1024),
                    Some(b'm' | b'M') => (&value[..value.len() - 1], 1024 * 1024),
                    _ => (value, 1),
                };
                size = amount
                    .parse::<usize>()
                    .ok()
                    .and_then(|n| n.checked_mul(scale))
                    .ok_or(EINVAL)?;
            }
            "nr_inodes" => nodes = value.parse().map_err(|_| EINVAL)?,
            "uid" | "gid" => {
                let id = value.parse::<u16>().map_err(|_| EINVAL)?;
                if id != scheduler::current_thread_linux_ids(key == "uid").1 {
                    return Err(EPERM);
                }
            }
            _ => return Err(EINVAL),
        }
    }
    tmpfs::Volume::new(
        tmpfs::encode_mode(mode, true),
        size,
        nodes,
        flags & MS_NOEXEC != 0,
    )
    .map_err(fs_errno)
}

fn mount_ram(
    ns: &MountNamespace,
    target: String,
    volume: Arc<tmpfs::Volume>,
    source: &str,
) -> Result<(), i32> {
    require_directory(&target)?;
    let mut table = ns.bindings.lock();
    if table.len() == MAX_BINDS {
        return Err(ENOMEM);
    }
    if table.iter().any(|b| {
        linux_path_under_rootfs(&target, &b.target)
            || (b.ram.is_none() && (overlap(&target, &b.source) || overlap(&target, &b.target)))
    }) {
        return Err(EBUSY);
    }
    table.insert(
        0,
        DirectoryBind {
            source: Arc::from(source),
            target: Arc::from(target),
            ram: Some(volume),
        },
    );
    Ok(())
}

fn apply(source: u64, target: u64, fs: u64, flags: u64, data: u64) -> Result<(), i32> {
    let flags = if flags & 0xffff0000 == 0xc0ed0000 {
        flags & 0xffff
    } else {
        flags
    };
    let ns = writable()?;
    if flags & PROPAGATION != 0 {
        return propagation(&ns, target, flags);
    }
    if flags & MS_BIND == 0 && fs != 0 {
        let name = handlers::helpers::read_user_str_safe(fs).ok_or(EFAULT)?;
        if name == "tmpfs" {
            return mount_ram(&ns, bind_path(target)?, options(data, flags)?, "/");
        }
    }
    if flags & MS_BIND != 0 && flags & !(MS_BIND | MS_REC | MS_SILENT) == 0 {
        let source = bind_path(source)?;
        let target = bind_path(target)?;
        if source == target {
            let path = format!("{}{}", current_linux_rootfs(), source);
            if let Some((ram, rel)) = private_ram_mount(&path) {
                return mount_ram(&ns, target, ram, rel);
            }
        }
    }
    // No implicit widening: recursive mounts, remounts and
    // read-only requests require their own semantics.
    if flags != MS_BIND {
        return Err(EOPNOTSUPP);
    }
    let source = bind_path(source)?;
    let target = bind_path(target)?;
    if overlap(&source, &target) {
        return Err(EINVAL);
    }
    require_directory(&source)?;
    require_directory(&target)?;
    let mut table = ns.bindings.lock();
    if table.len() == MAX_BINDS {
        return Err(ENOMEM);
    }
    if table.iter().any(|b| {
        overlap(&target, &b.target) || overlap(&target, &b.source) || overlap(&source, &b.target)
    }) {
        return Err(EBUSY);
    }
    table.push(DirectoryBind {
        source: Arc::from(source),
        target: Arc::from(target),
        ram: None,
    });
    Ok(())
}

pub(super) fn mount(source: u64, target: u64, fs: u64, flags: u64, data: u64) -> u64 {
    apply(source, target, fs, flags, data).map_or_else(linux_err, |_| 0)
}

pub(super) fn umount(target: u64, flags: u64) -> u64 {
    let ns = match writable() {
        Ok(ns) => ns,
        Err(errno) => return linux_err(errno),
    };
    if flags & !MNT_DETACH != 0 {
        return linux_err(EINVAL);
    }
    let path = match bind_path(target) {
        Ok(path) => path,
        Err(errno) => return linux_err(errno),
    };
    let cwd = linux_absolute_path(".");
    let mut table = ns.bindings.lock();
    let Some(pos) = table.iter().position(|b| *b.target == path) else {
        return linux_err(EINVAL);
    };
    if flags == 0 {
        if linux_path_under_rootfs(&path, &cwd)
            || table[pos].ram.as_ref().is_some_and(|ram| ram.quota.busy())
            || table
                .iter()
                .any(|b| *b.target != path && linux_path_under_rootfs(&path, &b.target))
        {
            return linux_err(EBUSY);
        }
        let removed = table.remove(pos);
        drop(table);
        drop(removed);
    } else {
        // Dropping a volume may free thousands of pages. Do that outside
        // the namespace spinlock.
        let mut removed = Vec::new();
        for i in (0..table.len()).rev() {
            if linux_path_under_rootfs(&path, &table[i].target) {
                removed.push(table.remove(i));
            }
        }
        drop(table);
        drop(removed);
    }
    0
}
