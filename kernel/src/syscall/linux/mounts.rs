//! Namespace-local directory binds. Never call the native mount API or
//! interpret a Linux-supplied path as a native path.
use super::*;
use crate::task::{
    linux_identity::{DirectoryBind, MountNamespace, CAP_SYS_ADMIN},
    scheduler,
};
use alloc::{format, sync::Arc};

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
        linux_path_under_rootfs(&path, &b.source) || linux_path_under_rootfs(&path, &b.target)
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

fn apply(source: u64, target: u64, flags: u64) -> Result<(), i32> {
    let ns = writable()?;
    if flags & PROPAGATION != 0 {
        return propagation(&ns, target, flags);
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
    });
    Ok(())
}

pub(super) fn mount(source: u64, target: u64, flags: u64) -> u64 {
    apply(source, target, flags).map_or_else(linux_err, |_| 0)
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
    let mut table = ns.bindings.lock();
    let Some(pos) = table.iter().position(|b| *b.target == path) else {
        return linux_err(EINVAL);
    };
    table.remove(pos);
    0
}
