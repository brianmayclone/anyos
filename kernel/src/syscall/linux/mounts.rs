//! Namespace-local directory binds. Never call the native mount API or
//! interpret a Linux-supplied path as a native path.
use super::*;
use crate::fs::vfs::tmpfs;
use crate::task::{
    linux_identity::{BindEntry, DirectoryBind, MountNamespace},
    scheduler,
};
use alloc::{borrow::Cow, format, sync::Arc};

mod dev_shm;
mod files;
mod propagation;

pub(super) const MS_RDONLY: u64 = 1;
pub(super) const MS_NOSUID: u64 = 2;
pub(super) const MS_NODEV: u64 = 4;
const MS_NOEXEC: u64 = 8;

const MS_REMOUNT: u64 = 32;
const MS_RELATIME: u64 = 1 << 21;
const MS_BIND: u64 = 4096;
const MS_REC: u64 = 1 << 14;
const MS_SILENT: u64 = 1 << 15;
const MS_UNBINDABLE: u64 = 1 << 17;
const MS_PRIVATE: u64 = 1 << 18;
const MS_SLAVE: u64 = 1 << 19;
const MS_SHARED: u64 = 1 << 20;
const PROPAGATION: u64 = MS_UNBINDABLE | MS_PRIVATE | MS_SLAVE | MS_SHARED;
const MNT_DETACH: u64 = 2;
// Container runtimes bind individual configuration files, libraries,
// and sockets. Keep an explicit per-namespace bound for recursive copies.
pub(super) const MAX_BINDS: usize = 512;

// The initial LXE root and its implicit procfs start at mount zero.
// Copies of the namespace preserve ids, but each new bind gets its own.
fn next_mount_id() -> Result<u32, i32> {
    use core::sync::atomic::{AtomicU32, Ordering};
    static NEXT: AtomicU32 = AtomicU32::new(1);
    NEXT.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |id| id.checked_add(1))
        .map_err(|_| ENOMEM)
}

pub(super) fn proc_mount_id(path: &str) -> u32 {
    let Some(ns) = current() else { return 0 };
    let table = ns.bindings.lock();
    covering(&table, path).map_or(0, |b| b.mount_id)
}

/// Reconstruct the visible name of a synthetic descriptor using its own
/// mount. A covered or detached mount cannot redirect to a new alias.
pub(super) fn proc_alias(mount: u32, path: String) -> Option<String> {
    let Some(ns) = current() else {
        return (mount == 0).then_some(path);
    };
    let table = ns.bindings.lock();
    if !pivoted(&table) && mount == 0 {
        return covering(&table, &path).is_none().then_some(path);
    }
    let bind = table
        .iter()
        .find(|b| b.mount_id == mount && !b.target.starts_with(STACK))?;
    if bind.source.as_ref() != "/" && !linux_path_under_rootfs(&bind.source, &path) {
        return None;
    }
    let name = rebase(&path, &bind.source, &bind.target);
    covering(&table, &name)
        .is_some_and(|visible| visible.mount_id == mount)
        .then_some(name)
}

/// The mount of a synthetic descriptor has left the tree, as after
/// pivot_root and a lazy unmount. A mount that is only covered has not.
pub(super) fn proc_detached(mount: u32) -> bool {
    let Some(ns) = current() else { return false };
    let table = ns.bindings.lock();
    pivoted(&table) && !table.iter().any(|b| b.mount_id == mount && !b.target.starts_with(STACK))
}

pub(super) fn current() -> Option<Arc<MountNamespace>> {
    if !MountNamespace::active() {
        return None;
    }
    scheduler::current_linux_identity().mounts.filter(|ns| ns.enabled())
}

fn writable() -> Result<Arc<MountNamespace>, i32> {
    let id = scheduler::current_linux_identity();
    if !id.may_admin_mounts(current_linux_id(true)) {
        return Err(EPERM);
    }
    let ns = id.mounts.ok_or(EPERM)?;
    // Creating a nested user namespace cannot grant permission to modify
    // the parent's mount namespace.
    if id.scope.as_ref().map(|user| user.id) != ns.owner {
        return Err(EPERM);
    }
    ns.enable();
    Ok(ns)
}

pub(super) fn network_target(path: &str) -> Option<u32> {
    let ns = current()?;
    let table = ns.bindings.lock();
    let b = covering(&table, path)?;
    if b.target.as_ref() != path { return None; }
    match &b.entry {
        Some(BindEntry::Network { handle, .. }) => Some(handle.id),
        _ => None,
    }
}

pub(super) fn translate(path: &str) -> Option<String> {
    let ns = current()?;
    let (source, prefix) = {
        let table = ns.bindings.lock();
        let bind = table
            .iter()
            .find(|b| linux_path_under_rootfs(&b.target, path))?;
        if bind.ram.is_some() || pivoted(&table) {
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
    let backing = covering(&table, &path)
        .filter(|b| b.ram.is_none())
        .map(|b| rebase(&path, &b.target, &b.source));
    table.iter().any(|b| {
        (b.ram.is_none()
            && !matches!(b.entry, Some(BindEntry::Socket(_)))
            && linux_path_under_rootfs(backing.as_deref().unwrap_or(&path), &b.source))
            || linux_path_under_rootfs(&path, &b.target)
    })
}

fn mount_path(ptr: u64) -> Result<String, i32> {
    let raw = handlers::helpers::read_user_str_safe(ptr).ok_or(EFAULT)?;
    if raw.is_empty() {
        return Err(ENOENT);
    }
    let mut path = linux_absolute_path(raw);
    // fd-based mounts must resolve a live description in this process.
    // readlink strings alone are unsuitable: deleted files and anonymous
    // file descriptions can have plausible-looking display names.
    if let Some(number) = path.strip_prefix("/proc/self/fd/") {
        if pseudo(&path) != path || !number.as_bytes().iter().all(u8::is_ascii_digit) {
            return Err(ENOENT);
        }
        let fd = number.parse::<u32>().map_err(|_| ENOENT)?;
        path = descriptor_target(fd)?;
    }
    if path.len() > 4096 || path.bytes().any(|b| b.is_ascii_control() || b == b'\\') {
        return Err(EINVAL);
    }
    Ok(path)
}

fn descriptor_target(fd: u32) -> Result<String, i32> {
    let native = match scheduler::current_fd_get(fd).ok_or(EBADF)?.kind {
        crate::fs::fd_table::FdKind::LinuxPath { id } => opath::attached_path(id, false)?,
        crate::fs::fd_table::FdKind::File { .. } => linux_fd_path(fd)?,
        crate::fs::fd_table::FdKind::LinuxProc { file, pid, mount, .. }
            if file & !(PROC_WRITEONLY | PROC_WRITABLE) == devices::DIR && mount != 0 => {
                let source = devices::path(devices::DIR, pid).ok_or(ENOENT)?;
                return proc_alias(mount, source).ok_or(ENOENT);
            }
        crate::fs::fd_table::FdKind::LinuxProc {
            file: LINUX_PROC_SYS_DIR, mount, ..
        } if mount != 0 => {
            let ns = current().ok_or(ENOENT)?;
            let table = ns.bindings.lock();
            let entry = table.iter().find(|b| b.mount_id == mount && !b.target.starts_with(STACK)
                && matches!(b.entry, Some(BindEntry::Proc { .. }))).ok_or(ENOENT)?;
            let name = rebase("/proc/sys", &entry.source, &entry.target);
            // crun remounts via the descriptor which pinned the covered
            // directory. Only its own restricted self-bind may cover it.
            let visible = covering(&table, &name).ok_or(ENOENT)?;
            if visible.mount_id != mount && !(visible.source.as_ref() == "/proc/sys"
                && visible.target.as_ref() == name && matches!(visible.entry, Some(BindEntry::Proc { .. }))) {
                return Err(ENOENT);
            }
            return Ok(name);
        }
        // A procfs O_PATH descriptor belongs to LXE's synthetic
        // proc mount. It has no backing directory in the native VFS.
        crate::fs::fd_table::FdKind::LinuxProc {
            file: LINUX_PROC_ROOT_DIR,
            mount,
            ..
        } => return proc_alias(mount, String::from("/proc")).ok_or(ENOENT),
        _ => return Err(ENOTDIR),
    };
    if !linux_path_under_rootfs(&current_linux_rootfs(), &native) {
        return Err(EPERM);
    }
    Ok(linux_strip_rootfs(&native))
}

fn bind_path(ptr: u64) -> Result<String, i32> {
    let path = mount_path(ptr)?;
    // The shared memory mount is regular RAM storage. Device nodes and
    // the surrounding /dev directory stay protected.
    #[cfg(target_arch = "x86_64")]
    if path == dev_shm::PATH
        && tmpfs::volume(&format!("{}{}", current_linux_rootfs(), path)).is_some()
    {
        return Ok(path);
    }
    let first = path.split('/').nth(1).ok_or(EINVAL)?;
    if path == "/"
        || ["dev", "proc", "sys"]
            .iter()
            .any(|s| first.eq_ignore_ascii_case(s))
    {
        return Err(EPERM);
    }
    Ok(path)
}

fn canonical(path: &str) -> Result<String, i32> {
    let root = current_linux_rootfs();
    let physical = format!("{}{}", root, path);
    let resolved = linux_resolve_translated_path(&physical, true, false)?;
    // A symlink source or destination needs mount-point pinning. Decline
    // aliases instead of accidentally mounting a different path.
    if resolved != physical || !linux_path_under_rootfs(&root, &resolved) {
        return Err(EOPNOTSUPP);
    }
    Ok(resolved)
}

fn require_directory(path: &str) -> Result<(), i32> {
    let st = crate::fs::vfs::lstat(&canonical(path)?).map_err(fs_errno)?;
    if st.file_type != crate::fs::file::FileType::Directory || st.is_symlink {
        return Err(ENOTDIR);
    }
    Ok(())
}

fn overlap(a: &str, b: &str) -> bool {
    linux_path_under_rootfs(a, b) || linux_path_under_rootfs(b, a)
}

/// A stacked, disconnected root has no absolute pathname. Reserve a
/// kernel-only component for paths relative to its pinned descriptions.
/// Linux cannot supply a NUL component through a pathname or symlink.
/// The VFS resolves this component only to the pinned tmpfs, never disk.
pub(super) const STACK: &str = "/\0";
pub(super) const UNREACHABLE: &str = "(unreachable)";

pub(super) fn set_cwd(path: &str) -> u64 {
    let name = match path.strip_prefix(STACK) {
        Some(rest) => Cow::Owned(format!("{}{}", UNREACHABLE, rest)),
        None => Cow::Borrowed(path),
    };
    if name.len() >= 512 {
        return linux_err(36);
    }
    scheduler::set_thread_cwd(scheduler::current_tid(), &name);
    0
}

pub(crate) fn stacked_name(native: &str, pin: &tmpfs::Pin) -> Option<String> {
    let root = current_linux_rootfs();
    if !linux_path_under_rootfs(&root, native) || native.contains('\0') {
        return None;
    }
    let alias = format!("{}{}{}", root, STACK, &native[root.len()..]);
    tmpfs::node(&alias)
        .filter(|n| Arc::ptr_eq(n, pin))
        .map(|_| alias)
}

fn pivoted(table: &[DirectoryBind]) -> bool {
    table.iter().any(|b| b.target.as_ref() == "/")
}

fn covering<'a>(table: &'a [DirectoryBind], path: &str) -> Option<&'a DirectoryBind> {
    table
        .iter()
        .filter(|b| b.target.as_ref() == "/" || linux_path_under_rootfs(&b.target, path))
        .max_by_key(|b| b.target.len())
}

/// The source and target are canonical absolute paths, either of which
/// can be the root. Preserve the separator exactly once when rebasing.
fn rebase(path: &str, from: &str, to: &str) -> String {
    let tail = &path[from.trim_end_matches('/').len()..];
    if tail.is_empty() || tail == "/" {
        String::from(to)
    } else {
        format!("{}{}", to.trim_end_matches('/'), tail)
    }
}

// Block device access without hiding ordinary files or /dev/shm.
fn blocked_device(flags: u64, source: &str) -> bool {
    flags & MS_NODEV != 0
        && (loopdev::number(source).is_some() || matches!(
            source,
            "/dev/null"
                | "/dev/zero"
                | "/dev/console"
                | "/dev/tty"
                | "/dev/full"
                | "/dev/random"
                | "/dev/urandom"
                | "/dev/kvm"
                | "/dev/fb0"
                | "/dev/fb/0"
        ))
}

/// Consult only the calling LXE namespace. Neither the system mount table
/// nor a second LXE namespace can see these attachments.
pub(crate) fn private_mount(path: &str) -> Option<tmpfs::Route> {
    if !scheduler::current_thread_abi().is_linux() {
        return None;
    }
    let root = current_linux_rootfs();
    if !linux_path_under_rootfs(&root, path) {
        return None;
    }
    let local = if root == path {
        "/"
    } else {
        &path[root.len()..]
    };
    if local.split('/').any(|s| s == ".." || s == ".") {
        return Some(tmpfs::Route::Hidden);
    }
    let Some(ns) = current() else {
        return devices::route(local).or_else(|| dev_shm::route(&root, local));
    };
    let table = ns.bindings.lock();
    let Some(bind) = covering(&table, local) else {
        drop(table);
        return devices::route(local).or_else(|| dev_shm::route(&root, local));
    };
    if bind.ram.as_ref().is_some_and(|ram| ram.quota.devtmpfs)
        && bind.target.as_ref() == "/dev" && linux_path_under_rootfs(dev_shm::PATH, local)
    {
        drop(table);
        return dev_shm::route(&root, local);
    }
    if local.contains('\0') && (bind.ram.is_none() || !linux_path_under_rootfs(STACK, &bind.target))
    {
        return Some(tmpfs::Route::Hidden);
    }
    if matches!(bind.entry, Some(BindEntry::Network { .. } | BindEntry::Proc { .. } | BindEntry::Cgroup { .. } | BindEntry::Mqueue { .. })) {
        return Some(tmpfs::Route::Hidden);
    }
    if let Some(BindEntry::Socket(node)) = &bind.entry {
        return Some(if local == bind.target.as_ref() {
            tmpfs::Route::Socket(node.clone())
        } else {
            tmpfs::Route::Hidden
        });
    }
    if let Some(ram) = &bind.ram {
        let source = if ram.file_only() { "/" } else { &bind.source };
        return Some(tmpfs::Route::Ram(
            ram.clone(),
            rebase(local, &bind.target, source),
        ));
    }
    if !pivoted(&table) && !matches!(bind.entry, Some(BindEntry::PinnedFile { .. } | BindEntry::PinnedDirectory { .. })) {
        return None;
    }
    let source = rebase(local, &bind.target, &bind.source);
    // A missing procfs entry must never fall back to a covering disk path.
    if linux_path_under_rootfs("/proc", &source) || blocked_device(bind.flags, &source) {
        return Some(tmpfs::Route::Hidden);
    }
    // The disk has only an empty directory where the tree shows /sys.
    if linux_path_under_rootfs("/sys", &source) && !linux_path_under_rootfs(devices::MOUNT, &source) {
        drop(table);
        return devices::route(&source);
    }
    let readonly = bind.flags & MS_RDONLY != 0;
    let backing = rebase(&source, "/", &root);
    let file = match &bind.entry {
        Some(BindEntry::File(pin) | BindEntry::PinnedFile { source: pin, .. }) => {
            if local != bind.target.as_ref() || pin.path() != backing {
                return Some(tmpfs::Route::Hidden);
            }
            Some(pin.clone())
        }
        _ => None,
    };
    Some(tmpfs::Route::Disk {
        pin: bind.pin.clone(),
        backing,
        readonly,
        _file: file,
    })
}

/// Native open files store their backing names. A saved directory handle
/// must not accidentally refer to the new root or a replacement mount.
pub(crate) fn private_disk_name(path: String, pin: Option<Arc<()>>) -> Option<String> {
    if !scheduler::current_thread_abi().is_linux() {
        return pin.is_none().then_some(path);
    }
    let Some(ns) = current() else {
        return pin.is_none().then_some(path);
    };
    let root = current_linux_rootfs();
    if !linux_path_under_rootfs(&root, &path) {
        return Some(path);
    }
    let local = if path == root {
        "/"
    } else {
        &path[root.len()..]
    };
    let table = ns.bindings.lock();
    if !pivoted(&table) {
        if let Some(pin) = pin.as_ref() {
            let alias = table.iter().find(|b| Arc::ptr_eq(&b.pin, pin)
                && match b.entry {
                    Some(BindEntry::PinnedFile { .. }) => b.source.as_ref() == local,
                    Some(BindEntry::PinnedDirectory { .. }) => linux_path_under_rootfs(&b.source, local),
                    _ => false,
                })?;
            return Some(rebase(&rebase(local, &alias.source, &alias.target), "/", &root));
        }
        return if covering(&table, local).is_some_and(|b| b.ram.is_some() || matches!(b.entry, Some(BindEntry::Proc { .. } | BindEntry::Cgroup { .. } | BindEntry::Mqueue { .. } | BindEntry::PinnedFile { .. } | BindEntry::PinnedDirectory { .. }))) {
            None
        } else {
            Some(path)
        };
    }
    if local == "/" && pin.is_none() && table.iter().any(|b| b.target.as_ref() == STACK && b.mount_id == 0) {
        return Some(format!("{root}{STACK}"));
    }
    for bind in table.iter().filter(|b| {
        b.ram.is_none()
            && !matches!(b.entry, Some(BindEntry::Socket(_)))
            && !b.target.starts_with(STACK)
    }) {
        // An openat or fchmod on a read-only alias must never retarget
        // the original, writable attachment of the same directory.
        if pin.as_ref().is_some_and(|p| !Arc::ptr_eq(p, &bind.pin)) {
            continue;
        }
        if bind.source.as_ref() == "/" || linux_path_under_rootfs(&bind.source, local) {
            let alias = rebase(local, &bind.source, &bind.target);
            if covering(&table, &alias).is_some_and(|b| core::ptr::eq(b, bind)) {
                return Some(rebase(&alias, "/", &root));
            }
        }
    }
    None
}

/// Synthetic /proc and /dev nodes follow the visible mount, too. Do not
/// make them reappear just because a tmpfs directory has the same name.
pub(super) fn pseudo(path: &str) -> Cow<'_, str> {
    if !MountNamespace::active() { return Cow::Borrowed(path); }
    let identity = scheduler::current_linux_identity();
    let Some(ns) = identity.mounts.filter(|ns| ns.enabled()) else {
        return Cow::Borrowed(path);
    };
    let pids = identity.pids;
    let table = ns.bindings.lock();
    if let Some(bind) = covering(&table, path) {
        if let Some(BindEntry::Mqueue { owner }) = &bind.entry {
            if path.contains('\0') || !identity.ipc.as_ref().is_some_and(|ns| Arc::ptr_eq(ns,owner)) {
                return Cow::Borrowed("");
            }
            return Cow::Owned(rebase(path, &bind.target, mqueue::PREFIX));
        }
        if let Some(BindEntry::Cgroup { group, controller, .. }) = &bind.entry {
            let Some(membership) = identity.devices else { return Cow::Borrowed(""); };
            let member = membership.member(*controller);
            if !member.by_id(group.id).is_some_and(|g| Arc::ptr_eq(&g, group)) {
                return Cow::Borrowed("");
            }
            return Cow::Owned(rebase(path, &bind.target, &bind.source));
        }
        if let Some(BindEntry::Proc { owner, .. }) = &bind.entry {
            // Do not display another PID namespace through a shared mount tree.
            if path.contains('\0') || !pids.as_ref().is_some_and(|p| Arc::ptr_eq(p, owner)) {
                return Cow::Borrowed("");
            }
            return Cow::Owned(rebase(path, &bind.target, &bind.source));
        }
    }
    if !pivoted(&table) {
        return Cow::Borrowed(path);
    }
    if !path.starts_with('/') {
        return Cow::Borrowed("");
    }
    let Some(bind) = covering(&table, path) else {
        return Cow::Borrowed("");
    };
    if bind.entry.is_some() || bind.ram.is_some() || path.contains('\0') {
        return Cow::Borrowed("");
    }
    let source = rebase(path, &bind.target, &bind.source);
    if blocked_device(bind.flags, &source) {
        return Cow::Borrowed("");
    }
    Cow::Owned(source)
}

pub(super) fn disk_flags(native: &str) -> u32 {
    let Some(ns) = current() else {
        return 0;
    };
    let path = linux_strip_rootfs(native);
    let table = ns.bindings.lock();
    covering(&table, &path).map_or(0, |b| b.flags as u32)
}

/// The second pivot can stack the previous root on the new one. Keep
/// the temporary mount tree alive for open directory descriptions without
/// introducing a user-visible name below the newly installed root.
/// Stack the implicit disk root beneath a pinned self-bind. The old
/// attachment is a detach handle only, never a path back to the disk.
fn stack_disk(ns: &MountNamespace, new: &str) -> Result<(), i32> {
    let mut table = ns.bindings.lock();
    if new.len() >= 512 || pivoted(&table) || table.len() >= MAX_BINDS { return Err(EINVAL); }
    let entry = covering(&table, new).ok_or(EINVAL)?;
    if entry.target.as_ref() != new || entry.source.as_ref() != new || entry.flags != 0
        || !propagation::pinned_directory(entry) { return Err(EINVAL); }
    for b in table.iter() {
        if b.shared != 0 || (b.master != 0 && !disk_ancestor(b, new)) { return Err(EOPNOTSUPP); }
        if b.ram.is_none() && !core::ptr::eq(b, entry) && !disk_ancestor(b, new)
            && !(linux_path_under_rootfs(new, &b.target) && matches!(b.entry,
                Some(BindEntry::Proc { .. } | BindEntry::Cgroup { .. }
                    | BindEntry::Mqueue { .. } | BindEntry::PinnedFile { .. } | BindEntry::PinnedDirectory { .. })))
        {
            return Err(EBUSY);
        }
    }
    let mut next = table.clone();
    for b in next.iter_mut() {
        b.target = Arc::from(if linux_path_under_rootfs(new, &b.target) {
            rebase(&b.target, new, "/")
        } else {
            rebase(&b.target, "/", STACK)
        });
    }
    next.push(DirectoryBind {
        buried: false,
        pin: Arc::new(()), mount_id: 0, shared: 0, master: 0,
        source: Arc::from("/"), target: Arc::from(STACK), flags: 0, ram: None, entry: None,
    });
    let switched = scheduler::linux_stack_cwds(ns.id, new, || core::mem::swap(&mut *table, &mut next));
    drop(table);
    switched.then_some(()).ok_or(EBUSY)
}

fn stack_root(ns: &MountNamespace, new: &str) -> Result<(), i32> {
    require_directory(new)?;
    if !pivoted(&ns.bindings.lock()) { return stack_disk(ns, new); }
    if !scheduler::linux_mount_exclusive(ns.id) {
        return Err(EBUSY);
    }
    let cwd = linux_absolute_path(".");
    if cwd != "/" && !linux_path_under_rootfs(new, &cwd) {
        return Err(EBUSY);
    }
    let mut table = ns.bindings.lock();
    if !covering(&table, "/").is_some_and(|root| root.ram.is_some())
        || table.iter().any(|b| b.target.starts_with(STACK))
    {
        return Err(EINVAL);
    }
    let pos = table
        .iter()
        .rposition(|b| b.target.as_ref() == new)
        .ok_or(EINVAL)?;
    if table[pos].ram.is_none() && table[pos].source.as_ref() != "/" {
        return Err(EOPNOTSUPP);
    }
    for (i, b) in table.iter_mut().enumerate() {
        b.target = Arc::from(
            if i == pos || (b.target.as_ref() != new && linux_path_under_rootfs(new, &b.target)) {
                rebase(&b.target, new, "/")
            } else {
                rebase(&b.target, "/", STACK)
            },
        );
    }
    drop(table);
    let next = if cwd == "/" {
        String::from("/")
    } else {
        rebase(&cwd, new, "/")
    };
    scheduler::set_thread_cwd(scheduler::current_tid(), &next);
    Ok(())
}

/// A strict ancestor pinned at its original disk name may move into
/// put_old. A shared, read-only or aliased ancestor must not be bypassed.
fn disk_ancestor(bind: &DirectoryBind, child: &str) -> bool {
    bind.shared == 0 && bind.flags == 0 && bind.ram.is_none()
        && bind.source == bind.target && bind.target.as_ref() != child
        && matches!(bind.entry, Some(BindEntry::CoveredDirectory { .. }))
        && linux_path_under_rootfs(&bind.target, child)
}

fn pivot(new_root: u64, put_old: u64) -> Result<(), i32> {
    let ns = writable()?;
    let new = bind_path(new_root)?;
    let old = bind_path(put_old)?;
    if new == old {
        return stack_root(&ns, &new);
    }
    if !linux_path_under_rootfs(&new, &old) {
        return Err(EINVAL);
    }
    require_directory(&new)?;
    require_directory(&old)?;
    let cwd = linux_absolute_path(".");
    let dest = rebase(&old, &new, "/");
    let next_cwd = if cwd == "/" || linux_path_under_rootfs(&new, &cwd) {
        if cwd == "/" {
            String::from("/")
        } else {
            rebase(&cwd, &new, "/")
        }
    } else {
        rebase(&cwd, "/", &dest)
    };
    if next_cwd.len() >= 512 {
        return Err(36);
    }
    // VFS cwd is per task. Until all sharers can be rebased atomically,
    // permit the switch only for the namespace's sole live user.
    if !scheduler::linux_mount_exclusive(ns.id) {
        return Err(EBUSY);
    }
    let shm = dev_shm::initial(&current_linux_rootfs())?;
    let mut table = ns.bindings.lock();
    if pivoted(&table) || table.iter().any(|b| b.shared != 0 || (b.master != 0 && !disk_ancestor(b, &new))) {
        return Err(EOPNOTSUPP);
    }
    let entry = covering(&table, &new).ok_or(EINVAL)?;
    // A disk pivot requires an individually pinned self-bind. Do not
    // rebase legacy unpinned aliases or overlapping disk trees.
    let disk_root = entry.ram.is_none()
        && *entry.source == new
        && matches!(entry.entry, Some(BindEntry::CoveredDirectory { .. }));
    if *entry.target != new
        || (entry.ram.is_none() && !disk_root)
        || !covering(&table, &old).is_some_and(|b| core::ptr::eq(b, entry))
    {
        return Err(EINVAL);
    }
    let inherited = shm.filter(|_| covering(&table, dev_shm::PATH).is_none());
    if table.len() + 1 + usize::from(inherited.is_some()) > MAX_BINDS {
        return Err(ENOMEM);
    }
    if table
        .iter()
        .any(|b| linux_path_under_rootfs(&old, &b.target)
            || (b.ram.is_none() && !core::ptr::eq(b, entry)
                && !(disk_root && disk_ancestor(b, &new))
                && !(matches!(b.entry, Some(BindEntry::Proc { .. } | BindEntry::Cgroup { .. } | BindEntry::Mqueue { .. } | BindEntry::PinnedFile { .. } | BindEntry::PinnedDirectory { .. })) && linux_path_under_rootfs(&new, &b.target))))
    {
        return Err(EBUSY);
    }
    if let Some(volume) = inherited {
        table.push(DirectoryBind {
            buried: false,
            pin: Arc::new(()),
            mount_id: next_mount_id()?,
            shared: 0,
            master: 0,
            target: Arc::from(dev_shm::PATH),
            source: Arc::from("/"),
            flags: MS_NOSUID | MS_NODEV,
            ram: Some(volume.bind_view()),
            entry: None,
        });
    }
    for mount in table.iter_mut() {
        mount.target = Arc::from(if linux_path_under_rootfs(&new, &mount.target) {
            rebase(&mount.target, &new, "/")
        } else {
            rebase(&mount.target, "/", &dest)
        });
    }
    table.push(DirectoryBind {
        buried: false,
        pin: Arc::new(()),
        mount_id: 0,
        shared: 0,
        master: 0,
        source: Arc::from("/"),
        target: Arc::from(dest),
        flags: 0,
        ram: None,
        entry: None,
    });
    drop(table);
    scheduler::set_thread_cwd(scheduler::current_tid(), &next_cwd);
    Ok(())
}

pub(super) fn pivot_root(new_root: u64, put_old: u64) -> u64 {
    pivot(new_root, put_old).map_or_else(linux_err, |_| 0)
}

/// Keep the queue namespace alive while any copy of its mount exists.
fn mount_mqueue(ns: &MountNamespace, target: u64, flags: u64, data: u64) -> Result<(), i32> {
    let required = MS_NOSUID | MS_NODEV | MS_NOEXEC;
    if flags & required != required
        || flags & !(required | MS_RELATIME | MS_SILENT) != 0
        || (data != 0
            && !handlers::helpers::read_user_str_safe(data)
                .ok_or(EFAULT)?
                .is_empty())
    {
        return Err(EOPNOTSUPP);
    }
    let identity = scheduler::current_linux_identity();
    if identity.scope.is_some() {
        return Err(EPERM);
    }
    let owner = identity.ipc.ok_or(EPERM)?;
    let target = mount_path(target)?;
    if target != "/dev/mqueue"
        && ["/dev", "/proc", "/sys"]
            .iter()
            .any(|r| linux_path_under_rootfs(r, &target))
    {
        return Err(EPERM);
    }
    require_directory(&target)?;
    let mut table = ns.bindings.lock();
    if table.len() == MAX_BINDS {
        return Err(ENOMEM);
    }
    if table
        .iter()
        .any(|b| linux_path_under_rootfs(&target, &b.target))
        || !covering(&table, &target).is_some_and(|parent| {
            parent.shared == 0
                && parent.master == 0
                && parent.ram.as_ref().is_some_and(|v| !v.readonly)
        })
    {
        return Err(EBUSY);
    }
    table.push(DirectoryBind {
        buried: false,
        pin: Arc::new(()),
        mount_id: next_mount_id()?,
        shared: 0,
        master: 0,
        source: Arc::from(mqueue::PREFIX),
        target: Arc::from(target),
        flags: required,
        ram: None,
        entry: Some(BindEntry::Mqueue { owner }),
    });
    Ok(())
}

/// A private Unix98 multiplexer within a private in-memory device tree.
/// The underlying tmpfs remains pinned by its parent mount.
fn mount_devpts(ns: &MountNamespace, target: u64, flags: u64, data: u64) -> Result<(), i32> {
    use crate::ipc::pty::Instance;
    let required = MS_NOSUID | MS_NOEXEC;
    if flags & required != required || flags & !(required | MS_SILENT | MS_RELATIME) != 0 || data == 0 {
        return Err(EOPNOTSUPP);
    }
    // A user namespace may add terminals to the root that it has built.
    if if scheduler::current_linux_identity().scope.is_some() { !pivoted(&ns.bindings.lock()) }
        else { scheduler::current_thread_uid() != 0 }
    {
        return Err(EPERM);
    }
    let mut opts = Instance { ptmxmode: 0, ..Instance::DEFAULT };
    let mut private = false;
    for option in handlers::helpers::read_user_str_safe(data).ok_or(EFAULT)?.split(',') {
        if option == "newinstance" {
            private = true;
        } else if let Some(gid) = option.strip_prefix("gid=") {
            opts.gid = Some(gid.parse().map_err(|_| EINVAL)?);
        } else {
            let (key, value) = option.split_once('=').ok_or(EINVAL)?;
            let mode = u16::from_str_radix(value, 8).map_err(|_| EINVAL)?;
            if mode & !0o777 != 0 { return Err(EINVAL); }
            match key {
                "mode" => opts.mode = mode,
                "ptmxmode" => opts.ptmxmode = mode,
                _ => return Err(EOPNOTSUPP),
            }
        }
    }
    if !private { return Err(EOPNOTSUPP); }
    let target = mount_path(target)?;
    if target != "/dev/pts" && ["/dev", "/sys", "/proc"].iter().any(|r| linux_path_under_rootfs(r, &target)) {
        return Err(EPERM);
    }
    require_directory(&target)?;
    let ram = tmpfs::Volume::devpts(opts).map_err(fs_errno)?;
    let mut table = ns.bindings.lock();
    if table.len() == MAX_BINDS { return Err(ENOMEM); }
    if table.iter().any(|b| linux_path_under_rootfs(&target, &b.target))
        || !covering(&table, &target).is_some_and(|parent| {
            parent.shared == 0 && parent.master == 0 && parent.ram.as_ref().is_some_and(|v| !v.readonly)
        }) {
        return Err(EBUSY);
    }
    table.push(DirectoryBind {
        buried: false,
        pin: Arc::new(()),
        mount_id: next_mount_id()?,
        shared: 0,
        master: 0,
        source: Arc::from("/"),
        target: Arc::from(target),
        flags: required,
        ram: Some(ram),
        entry: None,
    });
    Ok(())
}

/// Attach the caller's PID view or the immutable system hardware tree
/// under a pinned disk root. Never propagate the view into a peer.
fn mount_virtual(ns: &MountNamespace, target: u64, flags: u64, data: u64, sysfs: bool) -> Result<(), i32> {
    let required = MS_NOSUID | MS_NODEV | MS_NOEXEC;
    let allowed = required | MS_SILENT | MS_RELATIME | if sysfs { MS_RDONLY } else { 0 };
    if flags & required != required || flags & !allowed != 0
        || (data != 0 && !handlers::helpers::read_user_str_safe(data).ok_or(EFAULT)?.is_empty()) {
        return Err(EOPNOTSUPP);
    }
    let identity = scheduler::current_linux_identity();
    let owner = identity.pids.ok_or(EPERM)?;
    if let Some(user) = &identity.scope {
        // Processes of its own only, in memory that it has mounted. The proc
        // of an older PID namespace can have masks that this would remove.
        if sysfs || owner.owner != user.id { return Err(EPERM); }
        return attach_proc(ns, &bind_path(target)?);
    }
    let target = bind_path(target)?;
    let path = canonical(&target)?;
    let pin = crate::fs::vfs::file_bind::pin(path).map_err(fs_errno)?;
    require_directory(&target)?;
    let (source, ram, entry) = if sysfs {
        let volume = tmpfs::sysfs::volume().map_err(fs_errno)?;
        ("/", Some(volume.bind_view()), BindEntry::CoveredDirectory { _pin: pin })
    } else {
        ("/proc", None, BindEntry::Proc { owner, _pin: pin })
    };
    let mut table = ns.bindings.lock();
    if table.len() == MAX_BINDS { return Err(ENOMEM); }
    if pivoted(&table) || table.iter().any(|b| linux_path_under_rootfs(&target, &b.target))
        || !covering(&table, &target).is_some_and(|b| disk_ancestor(b, &target) && b.master == 0)
    {
        return Err(EBUSY);
    }
    table.push(DirectoryBind {
        buried: false,
        pin: Arc::new(()),
        mount_id: next_mount_id()?,
        shared: 0,
        master: 0,
        source: Arc::from(source),
        target: Arc::from(target),
        flags: required | if sysfs { MS_RDONLY } else { 0 },
        ram,
        entry: Some(entry),
    });
    Ok(())
}

/// A proc bind references LXE's existing synthetic procfs. It does not
/// publish native devices or create a global proc mount.
/// A separate mount for /proc/sys. Never expose a writable interval
/// while the runtime prepares a subsequent read-only bind remount.
fn protect_sysctls(ns: &MountNamespace, target: &str, remount: bool) -> Result<(), i32> {
    let mut table = ns.bindings.lock();
    let parent = covering(&table, target).ok_or(EPERM)?;
    let Some(BindEntry::Proc { .. }) = &parent.entry else { return Err(EPERM); };
    if parent.shared != 0 || parent.master != 0 { return Err(EPERM); }
    let restrictions = MS_RDONLY | MS_NODEV | MS_NOEXEC | MS_NOSUID;
    if remount {
        return (parent.target.as_ref() == target && parent.source.as_ref() == "/proc/sys"
            && parent.flags == restrictions).then_some(()).ok_or(EINVAL);
    }
    if parent.source.as_ref() != "/proc" || target.strip_prefix(parent.target.as_ref()) != Some("/sys")
        || table.iter().any(|b| linux_path_under_rootfs(target, &b.target)) {
        return Err(EBUSY);
    }
    if table.len() == MAX_BINDS { return Err(ENOMEM); }
    let entry = parent.entry.clone();
    table.push(DirectoryBind {
        buried: false,
        pin: Arc::new(()), mount_id: next_mount_id()?, shared: 0, master: 0,
        source: Arc::from("/proc/sys"), target: Arc::from(target),
        flags: restrictions, ram: None, entry,
    });
    Ok(())
}

pub(super) fn readonly_sysctls(path: &str) -> bool {
    let Some(ns) = current() else { return false; };
    let table = ns.bindings.lock();
    covering(&table, path).is_some_and(|b| b.source.as_ref() == "/proc/sys"
        && b.flags & MS_RDONLY != 0 && matches!(b.entry, Some(BindEntry::Proc { .. })))
}

/// After a pivot, a bind can show all of /proc or a single entry of it. A
/// sandbox shows a program nothing but itself that way.
fn bind_proc(ns: &MountNamespace, source: &str, target: &str) -> Result<(), i32> {
    if source == "/" || target == "/" {
        return Err(EPERM);
    }
    let visible = pseudo(source).into_owned();
    match visible.strip_prefix("/proc") {
        Some("") => attach_proc(ns, target),
        Some("/self") => {
            // The link is followed now: the mount stays with this process.
            let own = scheduler::linux_pid_visible(scheduler::linux_process_id());
            attach_proc_entry(ns, format!("/proc/{}", own), target, true)
        }
        Some("/sys") => attach_proc_entry(ns, visible, target, true),
        Some("/cpuinfo" | "/meminfo" | "/stat" | "/version" | "/uptime" | "/loadavg" | "/filesystems") => {
            attach_proc_entry(ns, visible, target, false)
        }
        Some(name) if name.len() > 1 && name[1..].bytes().all(|c| c.is_ascii_digit()) => {
            attach_proc_entry(ns, visible, target, true)
        }
        Some(_) if visible_proc_node(&visible).is_none() => Err(ENOENT),
        _ => Err(EPERM),
    }
}

fn attach_proc_entry(ns: &MountNamespace, source: String, target: &str, directory: bool) -> Result<(), i32> {
    use crate::fs::file::FileType;
    if visible_proc_node(&source).is_none() { return Err(ENOENT); }
    let covered = crate::fs::vfs::lstat(&canonical(target)?).map_err(fs_errno)?;
    if covered.is_symlink { return Err(EOPNOTSUPP); }
    if (covered.file_type == FileType::Directory) != directory { return Err(ENOTDIR); }
    let mut table = ns.bindings.lock();
    if table.len() == MAX_BINDS { return Err(ENOMEM); }
    if !pivoted(&table)
        || !covering(&table, target).is_some_and(|b| b.ram.is_some())
        || table.iter().any(|b| linux_path_under_rootfs(target, &b.target))
    {
        return Err(EBUSY);
    }
    table.push(DirectoryBind {
        buried: false,
        pin: Arc::new(()),
        mount_id: next_mount_id()?,
        shared: 0,
        master: 0,
        source: Arc::from(source),
        target: Arc::from(target),
        flags: 0,
        ram: None,
        entry: None,
    });
    Ok(())
}

/// Show the processes that the caller sees in a memory tree after a pivot.
fn attach_proc(ns: &MountNamespace, target: &str) -> Result<(), i32> {
    require_directory(target)?;
    let mut table = ns.bindings.lock();
    if table.len() == MAX_BINDS {
        return Err(ENOMEM);
    }
    if !pivoted(&table)
        || !covering(&table, target).is_some_and(|b| b.ram.is_some())
        || table
            .iter()
            .any(|b| linux_path_under_rootfs(target, &b.target))
    {
        return Err(EBUSY);
    }
    table.push(DirectoryBind {
        buried: false,
        pin: Arc::new(()),
        mount_id: next_mount_id()?,
        shared: 0,
        master: 0,
        source: Arc::from("/proc"),
        target: Arc::from(target),
        flags: 0,
        ram: None,
        entry: None,
    });
    Ok(())
}

/// The harmless endpoints that a container builds its own /dev from.
fn bindable_device(name: &str) -> bool {
    matches!(name, "/dev/null" | "/dev/zero" | "/dev/full" | "/dev/random" | "/dev/urandom" | "/dev/tty")
}

/// Attach one visible endpoint to a regular file in memory. The entry only
/// names the endpoint, so opening it passes the same checks as the original.
fn bind_device(ns: &MountNamespace, source: &str, target: &str) -> Result<(), i32> {
    use crate::fs::file::FileType;
    let device = pseudo(source).into_owned();
    if !bindable_device(&device) { return Err(EPERM); }
    let covered = crate::fs::vfs::lstat(&canonical(target)?).map_err(fs_errno)?;
    if covered.is_symlink { return Err(EOPNOTSUPP); }
    if covered.file_type != FileType::Regular { return Err(ENOTDIR); }
    let mut table = ns.bindings.lock();
    if table.len() == MAX_BINDS { return Err(ENOMEM); }
    let flags = covering(&table, source).ok_or(EINVAL)?.flags;
    if !pivoted(&table) || !covering(&table, target).is_some_and(|b| b.ram.is_some())
        || table.iter().any(|b| linux_path_under_rootfs(target, &b.target))
    {
        return Err(EBUSY);
    }
    table.push(DirectoryBind {
        buried: false,
        pin: Arc::new(()),
        mount_id: next_mount_id()?,
        shared: 0,
        master: 0,
        source: Arc::from(device),
        target: Arc::from(target),
        flags,
        ram: None,
        entry: None,
    });
    Ok(())
}

fn quantity(value: &str) -> Result<usize, i32> {
    let (amount, scale) = match value.as_bytes().last() {
        Some(b'k' | b'K') => (&value[..value.len() - 1], 1024),
        Some(b'm' | b'M') => (&value[..value.len() - 1], 1024 * 1024),
        _ => (value, 1),
    };
    if !amount.bytes().all(|c| c.is_ascii_digit()) { return Err(EINVAL); }
    amount.parse::<usize>().ok().and_then(|n| n.checked_mul(scale))
        .filter(|&n| n > 0).ok_or(EINVAL)
}

fn options(data: u64, flags: u64, devtmpfs: bool, char_devices: bool) -> Result<Arc<tmpfs::Volume>, i32> {
    const MS_STRICTATIME: u64 = 1 << 24;
    if flags & !(MS_NOSUID | MS_NODEV | MS_NOEXEC | MS_SILENT | MS_RELATIME | MS_STRICTATIME) != 0 {
        return Err(EOPNOTSUPP);
    }
    let text = if data != 0 {
        handlers::helpers::read_user_str_safe(data).ok_or(EFAULT)?
    } else {
        ""
    };
    let mut mode = 0o1777;
    let mut size = 32 << 20;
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
            // Linux tools express quotas relative to machine RAM. Retain the
            // private pool ceiling and expose the effective limits in statfs.
            "size" if value.ends_with('%') => {
                let percent = quantity(&value[..value.len() - 1])?;
                if percent > 100 { return Err(EINVAL); }
                let pages = crate::memory::physical::total_frames()
                    .checked_mul(percent).ok_or(EINVAL)? / 100;
                size = pages.min(tmpfs::MAX_BYTES / tmpfs::PAGE) * tmpfs::PAGE;
            }
            "size" => size = quantity(value)?,
            "nr_inodes" => nodes = quantity(value)?.min(tmpfs::MAX_NODES),
            "uid" | "gid" => {
                let id = value.parse::<u32>().map_err(|_| EINVAL)?;
                let id = scheduler::current_linux_identity().native(key == "uid", id).ok_or(EINVAL)?;
                if id != scheduler::current_thread_linux_ids(key == "uid").1 {
                    return Err(EPERM);
                }
            }
            _ => return Err(EINVAL),
        }
    }
    tmpfs::Volume::private(
        tmpfs::encode_mode(mode, true),
        size,
        nodes,
        char_devices || flags & MS_NOEXEC != 0,
        flags & MS_STRICTATIME != 0,
        devtmpfs,
        char_devices,
    )
    .map_err(fs_errno)
}

fn mount_ram(
    ns: &MountNamespace,
    target: String,
    volume: Arc<tmpfs::Volume>,
    source: &str,
) -> Result<(), i32> {
    let path = canonical(&target)?;
    if let Some(result) = propagation::mount_tmpfs(ns, &target, &path, &volume, source) {
        return result;
    }
    if volume.quota.char_devices { return Err(EPERM); }
    // A private disk alias is resolved at VFS dispatch after pivot_root.
    // Pin the covered directory before validation, including for mutations
    // through the original tree or an unrelated namespace.
    let parent_ram = tmpfs::volume(&path).map(|(volume, _)| volume);
    let covered = if matches!(private_mount(&path), Some(tmpfs::Route::Disk { .. })) {
        Some(files::pin_path(
            &target,
            &path,
            crate::fs::file::FileType::Directory,
        )?)
    } else {
        require_directory(&target)?;
        None
    };
    let mut table = ns.bindings.lock();
    if table.len() == MAX_BINDS {
        return Err(ENOMEM);
    }
    // A private memory mount already covers this part of the pinned disk
    // tree. Only allow a separate noexec tmpfs inside the same parent that
    // passed directory validation. Sysfs exposes only its controller root.
    let nested_tmpfs = source == "/" && !volume.readonly && volume.quota.noexec
        && !volume.quota.devtmpfs && !volume.file_only()
        && covering(&table, &target).is_some_and(|b| {
            b.shared == 0 && b.master == 0 && b.source.as_ref() == "/"
                && b.ram.as_ref().is_some_and(|v| {
                    parent_ram.as_ref().is_some_and(|parent| Arc::ptr_eq(parent, v))
                        && ((!v.readonly && !v.file_only())
                            || (v.quota.sysfs && target.strip_prefix(b.target.as_ref()) == Some("/fs/cgroup")))
                })
        });
    let pivoted = pivoted(&table);
    if table.iter().any(|b| {
        linux_path_under_rootfs(&target, &b.target)
            || (!pivoted
                && !nested_tmpfs
                && b.ram.is_none()
                && (overlap(&target, &b.source) || overlap(&target, &b.target)))
    }) {
        return Err(EBUSY);
    }
    let entry = match (covering(&table, &target), covered) {
        (Some(parent), Some((pin, mount))) if Arc::ptr_eq(&parent.pin, &mount) => {
            Some(BindEntry::CoveredDirectory { _pin: pin })
        }
        (Some(parent), None) if parent.ram.is_some() => None,
        (None, None) if !pivoted => None,
        _ => return Err(EBUSY),
    };
    table.insert(
        0,
        DirectoryBind {
            buried: false,
            pin: Arc::new(()),
            mount_id: next_mount_id()?,
            shared: 0,
            master: 0,
            source: Arc::from(source),
            target: Arc::from(target),
            flags: MS_NOSUID
                | (if volume.quota.devtmpfs { 0 } else { MS_NODEV })
                | (if volume.readonly { MS_RDONLY } else { 0 })
                | (if nested_tmpfs { MS_NOEXEC } else { 0 }),
            ram: Some(volume),
            entry,
        },
    );
    Ok(())
}

/// Copy a visible socket or a directory with its MS_REC descendants.
/// The mount source stays relative to the original LXE rootfs. Resolving
/// both sides first rules out mounting a replacement through a symlink.
fn bind_subtree(
    ns: &MountNamespace,
    source: &str,
    target: &str,
    recursive: bool,
) -> Result<(), i32> {
    if overlap(source, target) {
        return Err(EINVAL);
    }
    use crate::fs::file::FileType;
    let src = canonical(source)?;
    let node = socket::unix::node(&src);
    let dst = crate::fs::vfs::lstat(&canonical(target)?).map_err(fs_errno)?;
    if dst.is_symlink {
        return Err(EOPNOTSUPP);
    }
    let mut source_pin = None;
    let mut ram_file = None;
    let entry = if let Some(node) = node {
        if dst.file_type != FileType::Regular {
            return Err(ENOTDIR);
        }
        Some(BindEntry::Socket(node))
    } else {
        let st = crate::fs::vfs::lstat(&src).map_err(fs_errno)?;
        if st.file_type != dst.file_type {
            return Err(ENOTDIR);
        }
        match (st.file_type, tmpfs::volume(&src)) {
            (FileType::Regular, Some((volume, rel))) => {
                let inode = volume.node(&rel).map_err(fs_errno)?;
                let st = inode.stat();
                if st.file_type != FileType::Regular || st.is_symlink {
                    return Err(EBUSY);
                }
                ram_file = Some((volume, tmpfs::Volume::from_root(inode)));
                None
            }
            (FileType::Regular, None) => {
                let (file, mount) = files::pin_path(source, &src, FileType::Regular)?;
                source_pin = Some(mount);
                Some(BindEntry::File(file))
            }
            (FileType::Directory, _) => None,
            _ => return Err(EOPNOTSUPP),
        }
    };
    let mut table = ns.bindings.lock();
    let root = covering(&table, source).ok_or(EINVAL)?;
    if source_pin.is_some_and(|pin| !Arc::ptr_eq(&pin, &root.pin)) {
        return Err(EBUSY);
    }
    let ram = match (&root.ram, ram_file) {
        (Some(volume), _) if volume.quota.char_devices => return Err(EPERM),
        (Some(root), Some((source, leaf))) if Arc::ptr_eq(root, &source) => Some(leaf),
        (Some(volume), None) if source == root.target.as_ref() && !volume.file_only() => {
            Some(volume.bind_view())
        }
        (Some(_), None) => return Err(EOPNOTSUPP),
        (None, None) => None,
        _ => return Err(EBUSY),
    };
    let backing = rebase(source, &root.target, &root.source);
    // procfs needs a distinct synthetic attachment. A non-recursive
    // bind of / would have to omit it, which LXE cannot represent yet.
    if ram.is_none() && ((!recursive && backing == "/") || linux_path_under_rootfs("/proc", &backing)) {
        return Err(EOPNOTSUPP);
    }
    let dest = covering(&table, target).ok_or(EINVAL)?;
    let below = |b: &DirectoryBind| b.target.as_ref() != target && linux_path_under_rootfs(target, &b.target);
    let buries = table.iter().any(below);
    // A sandbox may cover a directory in which it has mounted before.
    if buries && (ns.owner.is_none() || !pivoted(&table) || linux_path_under_rootfs(target, source)) {
        return Err(EBUSY);
    }
    let inherited = if dest.ram.is_none() {
        dest.flags
    } else {
        dest.flags & MS_RDONLY
    };
    if table.len() == MAX_BINDS {
        return Err(ENOMEM);
    }
    let leaf = entry.is_some() || ram.as_ref().is_some_and(|v| v.file_only());
    let mut copy = DirectoryBind {
        buried: false,
        pin: Arc::new(()),
        mount_id: next_mount_id()?,
        shared: 0,
        master: 0,
        target: Arc::from(target),
        source: Arc::from(backing),
        flags: root.flags | inherited,
        ram,
        entry,
    };
    set_flags(&mut copy, root.flags | inherited);
    let mut copies = alloc::vec![copy];
    if recursive && !leaf {
        for b in table
            .iter()
            .filter(|b| b.target.as_ref() != source && linux_path_under_rootfs(source, &b.target))
        {
            if b.ram.as_ref().is_some_and(|v| v.quota.char_devices) {
                return Err(EPERM);
            }
            if table.len() + copies.len() >= MAX_BINDS {
                return Err(ENOMEM);
            }
            let name = rebase(&b.target, source, target);
            if name.len() > 4096 {
                return Err(36);
            }
            copies.push(DirectoryBind {
                pin: Arc::new(()),
                mount_id: next_mount_id()?,
                shared: 0,
                master: 0,
                target: Arc::from(name),
                ..b.clone()
            });
        }
    }
    let mut hidden = Vec::new();
    if buries {
        copies[0].buried = true;
        for i in (0..table.len()).rev() {
            if below(&table[i]) {
                hidden.push(table.remove(i));
            }
        }
    }
    table.extend(copies);
    drop(table);
    drop(hidden);
    Ok(())
}

/// Only the unpivoted initial root has an implicit shared-memory mount.
/// After pivot it is represented in the regular mount table.
pub(super) fn initial_shm() -> Option<Arc<tmpfs::Volume>> {
    if let Some(ns) = current() {
        if covering(&ns.bindings.lock(), dev_shm::PATH).is_some_and(|b|
            b.target.as_ref() != "/dev" || !b.ram.as_ref().is_some_and(|v| v.quota.devtmpfs)) {
            return None;
        }
    }
    dev_shm::initial(&current_linux_rootfs()).ok().flatten()
}

pub(super) fn readonly(path: &str) -> bool {
    disk_flags(path) & MS_RDONLY as u32 != 0
}

pub(super) fn crosses_mount(a: &str, b: &str) -> bool {
    let Some(ns) = current() else { return false };
    let a = linux_strip_rootfs(a);
    let b = linux_strip_rootfs(b);
    let table = ns.bindings.lock();
    match (covering(&table, &a), covering(&table, &b)) {
        (Some(a), Some(b)) => !core::ptr::eq(a, b),
        (None, None) => false,
        _ => true,
    }
}

fn set_flags(entry: &mut DirectoryBind, flags: u64) {
    if let Some(volume) = entry.ram.as_mut() {
        // A copied namespace shares the inode and quota, not later
        // changes to the access flags of another namespace's mount.
        if flags & MS_RDONLY != 0 {
            Arc::make_mut(volume).readonly = true;
        }
    }
    entry.flags = flags;
}

/// Only allow tightening a mount. Read-only applies to the selected
/// mount, leaving separate writable bindings of the same volume intact.
fn remount(ns: &MountNamespace, target: u64, flags: u64) -> Result<(), i32> {
    if flags & !(MS_REC | MS_SILENT) == (MS_BIND | MS_REMOUNT | MS_NOSUID | MS_NODEV | MS_NOEXEC) {
        let path = mount_path(target)?;
        let table = ns.bindings.lock();
        return table.iter().any(|b| {
            b.target.as_ref() == path && b.flags == (MS_NOSUID | MS_NODEV | MS_NOEXEC)
                && b.ram.as_ref().is_some_and(|v| !v.readonly && v.quota.noexec)
        }).then_some(()).ok_or(EOPNOTSUPP);
    }
    if flags & !(MS_REC | MS_SILENT | MS_RELATIME) == (MS_BIND | MS_REMOUNT | MS_RDONLY | MS_NOSUID | MS_NODEV | MS_NOEXEC) {
        // OCI runtimes repeat the restrictions via the original covered
        // directory FD. Only accept that exact node or its visible mount.
        let raw = handlers::helpers::read_user_str_safe(target).ok_or(EFAULT)?;
        let held = raw.strip_prefix("/proc/self/fd/").and_then(|fd| fd.parse().ok())
            .and_then(scheduler::current_fd_get).and_then(|entry| match entry.kind {
                crate::fs::fd_table::FdKind::LinuxPath { id } => opath::ram(id).map(|p| p.0),
                _ => None,
            });
        let path = mount_path(target).ok();
        let table = ns.bindings.lock();
        return table.iter().any(|b| {
            let Some(BindEntry::Cgroup { covered, .. }) = &b.entry else { return false; };
            b.flags == (MS_RDONLY | MS_NOSUID | MS_NODEV | MS_NOEXEC)
                && (held.as_ref().is_some_and(|pin| Arc::ptr_eq(pin, covered))
                    || path.as_deref() == Some(b.target.as_ref()))
        }).then_some(()).ok_or(EOPNOTSUPP);
    }
    if flags & !(MS_BIND | MS_REMOUNT | MS_SILENT | MS_RDONLY | MS_NOSUID | MS_NODEV | MS_RELATIME)
        != 0
    {
        return Err(EOPNOTSUPP);
    }
    let target = bind_path(target)?;
    let mut table = ns.bindings.lock();
    if !pivoted(&table) && !covering(&table, &target)
        .is_some_and(|b| matches!(b.entry, Some(BindEntry::PinnedFile { .. } | BindEntry::PinnedDirectory { .. }))) {
        return Err(EOPNOTSUPP);
    }
    let entry = table
        .iter_mut()
        .rfind(|b| *b.target == target)
        .ok_or(EINVAL)?;
    if entry.ram.is_none() && linux_path_under_rootfs("/proc", &entry.source) {
        return Err(EOPNOTSUPP);
    }
    let next = flags & (MS_RDONLY | MS_NOSUID | MS_NODEV);
    if entry.flags & !next != 0 {
        return Err(EPERM);
    }
    if next & MS_RDONLY != 0 && entry.ram.as_ref().is_some_and(|ram| ram.has_writers()) {
        return Err(EBUSY);
    }
    set_flags(entry, next);
    Ok(())
}

/// A private memory tree may already contain data created by the runtime.
/// Pin the same volume before the pivot, preserving its quota and flags.
fn bind_ram(ns: &MountNamespace, source: &str, target: &str) -> Result<(), i32> {
    if scheduler::current_linux_identity().scope.is_some() || overlap(source, target) {
        return Err(EPERM);
    }
    let native = canonical(source)?;
    let (volume, rel) = tmpfs::volume(&native).ok_or(EINVAL)?;
    if volume.quota.char_devices || rel != "/" || volume.file_only() || volume.readonly || !volume.quota.noexec || volume.quota.devtmpfs {
        return Err(EOPNOTSUPP);
    }
    require_directory(target)?;
    let mut table = ns.bindings.lock();
    if table.len() == MAX_BINDS { return Err(ENOMEM); }
    let Some(src) = covering(&table, source) else { return Err(EINVAL); };
    if pivoted(&table) || src.target.as_ref() != source || src.shared != 0 || src.master != 0
        || !src.ram.as_ref().is_some_and(|ram| Arc::ptr_eq(ram, &volume))
        || !covering(&table, target).is_some_and(|dest| {
            dest.shared == 0 && dest.master == 0
                && dest.ram.as_ref().is_some_and(|ram| !ram.readonly && !ram.file_only())
        })
        || table.iter().any(|b| linux_path_under_rootfs(target, &b.target)
            || (source != b.target.as_ref() && linux_path_under_rootfs(source, &b.target)))
    {
        return Err(EBUSY);
    }
    let flags = src.flags | MS_NOEXEC | MS_NODEV | MS_NOSUID;
    table.push(DirectoryBind {
        buried: false,
        pin: Arc::new(()),
        mount_id: next_mount_id()?,
        shared: 0,
        master: 0,
        source: Arc::from("/"),
        target: Arc::from(target),
        flags,
        ram: Some(volume.bind_view()),
        entry: None,
    });
    Ok(())
}

/// Bind an existing controller subtree as a read-only synthetic mount,
/// retaining its object identity across a subsequent pivot_root.
fn bind_controller(ns: &MountNamespace, source: String, target: String) -> Result<(), i32> {
    if scheduler::current_linux_identity().scope.is_some() || pseudo(&source) != source {
        return Err(EPERM);
    }
    let (group, controller) = devices::pin(&source).ok_or(EPERM)?;
    require_directory(&target)?;
    let covered = tmpfs::node(&canonical(&target)?).ok_or(ENOENT)?;
    let mut table = ns.bindings.lock();
    if table.len() == MAX_BINDS { return Err(ENOMEM); }
    let Some(parent) = covering(&table, &target) else { return Err(EPERM); };
    if parent.shared != 0 || parent.master != 0 || !parent.target.ends_with("/fs/cgroup")
        || target.strip_prefix(parent.target.as_ref()) != Some(devices::controller_suffix(controller))
        || !parent.ram.as_ref().is_some_and(|ram| !ram.readonly && ram.quota.noexec)
        || table.iter().any(|b| linux_path_under_rootfs(&target, &b.target))
    {
        return Err(EPERM);
    }
    table.push(DirectoryBind {
        buried: false,
        pin: Arc::new(()),
        mount_id: next_mount_id()?,
        shared: 0,
        master: 0,
        source: Arc::from(source),
        target: Arc::from(target),
        flags: MS_NOSUID | MS_NODEV | MS_NOEXEC | MS_RDONLY,
        ram: None,
        entry: Some(BindEntry::Cgroup { group, controller, covered }),
    });
    Ok(())
}

fn apply(source: u64, target: u64, fs: u64, flags: u64, data: u64) -> Result<(), i32> {
    let flags = if flags & 0xffff0000 == 0xc0ed0000 {
        flags & 0xffff
    } else {
        flags
    };
    let ns = writable()?;
    let sys_flags = MS_BIND | MS_REC | MS_SILENT | MS_REMOUNT | MS_RDONLY
        | MS_NOSUID | MS_NODEV | MS_NOEXEC | MS_RELATIME;
    if flags & MS_BIND != 0 && flags & !sys_flags == 0 {
        if let Ok(name) = mount_path(target) {
            // Resolve the target against the exposed immutable sysfs tree
            // before applying bind policy. OCI runtimes skip missing masks
            // and distinguish directories from files via ENOTDIR.
            if flags & MS_REMOUNT == 0 {
                let path = format!("{}{}", current_linux_rootfs(), name);
                if let Some((volume, rel)) = tmpfs::volume(&path) {
                    if volume.quota.sysfs {
                        let target = volume.node(&rel).map_err(fs_errno)?;
                        if mount_path(source)? == "/dev/null" {
                            return Err(if target.stat().file_type == crate::fs::file::FileType::Directory {
                                ENOTDIR
                            } else {
                                EPERM
                            });
                        }
                    }
                }
            }
            let visible = pseudo(&name);
            if visible == "/proc/sys" {
                let remount = flags & MS_REMOUNT != 0;
                if remount && flags & MS_RDONLY == 0 { return Err(EPERM); }
                if !remount && mount_path(source)? != name { return Err(EPERM); }
                return protect_sysctls(&ns, &name, remount);
            }
            if visible.starts_with("/proc/") && visible_proc_node(&visible).is_none() {
                return Err(ENOENT);
            }
        }
    }
    if flags & !(MS_REC | MS_SILENT | MS_RELATIME | MS_RDONLY) == (MS_BIND | MS_NOSUID | MS_NODEV | MS_NOEXEC) {
        let path = mount_path(source)?;
        if linux_path_under_rootfs(devices::MOUNT, &path) {
            // crun sets RDONLY on the subsequent remount. Never expose a
            // writable controller, even between those two operations.
            return bind_controller(&ns, path, bind_path(target)?);
        }
    }
    if flags & !MS_SILENT == (MS_BIND | MS_REC | MS_NOSUID | MS_NODEV | MS_NOEXEC) {
        return bind_ram(&ns, &bind_path(source)?, &bind_path(target)?);
    }
    // A bind takes precedence over propagation changes. For an nsfs
    // file, sharing is inherited from the target's parent mount.
    if flags & (MS_BIND | MS_SHARED) == MS_BIND | MS_SHARED
        && flags & !(MS_BIND | MS_SHARED | MS_REC | MS_SILENT) == 0
    {
        if let Some((LINUX_PROC_NS_NET, id)) = linux_proc_node(&mount_path(source)?) {
            return propagation::mount_network(&ns, &bind_path(target)?, id);
        }
        return Err(EINVAL);
    }
    if flags & PROPAGATION != 0 {
        return propagation::change(&ns, target, flags);
    }
    if flags & (MS_BIND | MS_REMOUNT) == MS_BIND | MS_REMOUNT {
        return remount(&ns, target, flags);
    }
    if flags & MS_BIND == 0 && fs != 0 {
        let name = handlers::helpers::read_user_str_safe(fs).ok_or(EFAULT)?;
        if name == "mqueue" {
            return mount_mqueue(&ns, target, flags, data);
        }
        if name == "devpts" {
            return mount_devpts(&ns, target, flags, data);
        }
        if matches!(name, "proc" | "sysfs") {
            return mount_virtual(&ns, target, flags, data, name == "sysfs");
        }
        if name == "devtmpfs" {
            // Device endpoints remain controlled by the original LXE
            // launch. Never grant a new user namespace device authority.
            if scheduler::current_linux_identity().scope.is_some()
                || scheduler::current_thread_uid() != 0 || mount_path(target)? != "/dev"
                || pivoted(&ns.bindings.lock())
            {
                return Err(EPERM);
            }
            if flags & MS_NODEV != 0 { return Err(EOPNOTSUPP); }
            let mut volume = options(data, flags | MS_NOEXEC, true, false)?;
            tmpfs::Volume::populate_dev(&mut volume).map_err(fs_errno)?;
            return mount_ram(&ns, String::from("/dev"), volume, "/");
        }
        if name == "squashfs" {
            let allowed = MS_RDONLY | MS_NODEV | MS_NOSUID | MS_NOEXEC | MS_RELATIME | MS_SILENT;
            if flags & !allowed != 0
                || (data != 0 && !handlers::helpers::read_user_str_safe(data).ok_or(EFAULT)?.is_empty())
            {
                return Err(EOPNOTSUPP);
            }
            let target = bind_path(target)?;
            let raw = mount_path(source)?;
            if let Some(file) = loopdev::number(&raw) {
                if pseudo(&raw) != raw {
                    return Err(EPERM);
                }
                // A loop attachment is intrinsically read-only, including
                // when util-linux calls mount without an explicit -r.
                let volume = loopdev::mount(file, ns.id)?;
                return mount_ram(&ns, target, volume, "/");
            }
            if flags & MS_RDONLY == 0 {
                return Err(EOPNOTSUPP);
            }
            let source = canonical(&bind_path(source)?)?;
            if crate::fs::vfs::lstat(&source).map_err(fs_errno)?.file_type != crate::fs::file::FileType::Regular {
                return Err(EOPNOTSUPP);
            }
            let volume = tmpfs::squashfs::load(&source).map_err(fs_errno)?;
            return mount_ram(&ns, target, volume, "/");
        }
        if name == "tmpfs" {
            // MS_REC only affects bind/propagation operations. A new tmpfs has no child mounts.
            let flags = flags & !MS_REC;
            let target = bind_path(target)?;
            // Only a private, pre-pivot /dev on a pinned root may opt into
            // the built-in character endpoints. Never enable raw hardware.
            let char_devices = flags & (MS_NOSUID | MS_NODEV) == MS_NOSUID
                && target.ends_with("/dev") && scheduler::current_thread_uid() == 0
                && scheduler::current_linux_identity().scope.is_none() && {
                    let table = ns.bindings.lock();
                    !pivoted(&table) && covering(&table, &target).is_some_and(|parent| {
                        parent.shared == 0 && parent.master == 0 && propagation::pinned_directory(parent)
                    })
                };
            return mount_ram(&ns, target, options(data, flags, false, char_devices)?, "/");
        }
    }
    // A new bind takes over the flags of its source. As on Linux, others only
    // count once a remount asks for them, except for the cases above.
    let flags = if flags & MS_BIND != 0 && flags & (MS_REMOUNT | PROPAGATION) == 0 {
        flags & !(MS_RDONLY | MS_NOSUID | MS_NODEV | MS_NOEXEC | MS_RELATIME)
    } else {
        flags
    };
    if flags & MS_BIND != 0 && flags & !(MS_BIND | MS_REC | MS_SILENT) == 0 {
        let raw_source = mount_path(source)?;
        if let Some((LINUX_PROC_NS_NET, id)) = linux_proc_node(&raw_source) {
            return propagation::mount_network(&ns, &bind_path(target)?, id);
        }
        if linux_path_under_rootfs("/proc", &pseudo(&raw_source)) && pivoted(&ns.bindings.lock()) {
            return bind_proc(&ns, &raw_source, &mount_path(target)?);
        }
        if bindable_device(&pseudo(&raw_source)) && pivoted(&ns.bindings.lock()) {
            return bind_device(&ns, &raw_source, &bind_path(target)?);
        }
        let source = bind_path(source)?;
        let target = bind_path(target)?;
        if source != target && pivoted(&ns.bindings.lock()) {
            return bind_subtree(&ns, &source, &target, flags & MS_REC != 0);
        }
        if source != target && source != dev_shm::PATH && flags & MS_REC != 0 {
            if tmpfs::volume(&format!("{}{}", current_linux_rootfs(), source)).is_some() {
                return bind_ram(&ns, &source, &target);
            }
            return files::bind_before_pivot(&ns, &source, &target);
        }
        if source == target || source == dev_shm::PATH {
            if source != target && overlap(&source, &target) { return Err(EINVAL); }
            let path = format!("{}{}", current_linux_rootfs(), source);
            if let Some((ram, rel)) = tmpfs::volume(&path) {
                if ram.quota.char_devices { return Err(EPERM); }
                return mount_ram(&ns, target, ram.bind_view(), &rel);
            }
            if source == target && !pivoted(&ns.bindings.lock()) {
                // A disk-backed self-bind makes a directory a mount point
                // for pivot_root. Reserve it before validation, including
                // against changes from peers outside this mount namespace.
                let pin = crate::fs::vfs::file_bind::pin(path).map_err(fs_errno)?;
                require_directory(&target)?;
                let mut table = ns.bindings.lock();
                if table.len() == MAX_BINDS {
                    return Err(ENOMEM);
                }
                if pivoted(&table) || table.iter().any(|b| {
                    !disk_ancestor(b, &target)
                        && (overlap(&target, &b.target) || overlap(&target, &b.source))
                }) {
                    return Err(EBUSY);
                }
                table.push(DirectoryBind {
                    buried: false,
                    pin: Arc::new(()),
                    mount_id: next_mount_id()?,
                    shared: 0,
                    master: 0,
                    source: Arc::from(source),
                    target: Arc::from(target),
                    flags: 0,
                    ram: None,
                    entry: Some(BindEntry::CoveredDirectory { _pin: pin }),
                });
                return Ok(());
            }
        }
    }
    // No implicit widening: recursive mounts, remounts and
    // read-only requests require their own semantics.
    if flags != MS_BIND || pivoted(&ns.bindings.lock()) {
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
        buried: false,
        pin: Arc::new(()),
        mount_id: next_mount_id()?,
        shared: 0,
        master: 0,
        source: Arc::from(source),
        target: Arc::from(target),
        flags: 0,
        ram: None,
        entry: None,
    });
    Ok(())
}

pub(super) fn mount(source: u64, target: u64, fs: u64, flags: u64, data: u64) -> u64 {
    apply(source, target, fs, flags, data).map_or_else(|errno| {
        if errno == EOPNOTSUPP {
            let name = |p| handlers::helpers::read_user_str_safe(p).unwrap_or("-");
            crate::serial_println!("lxe linux mount: unsupported source={} target={} type={} flags={:#x}",
                name(source), name(target), name(fs), flags);
        }
        linux_err(errno)
    }, |_| 0)
}

pub(super) fn umount(target: u64, flags: u64) -> u64 {
    let ns = match writable() {
        Ok(ns) => ns,
        Err(errno) => return linux_err(errno),
    };
    if flags & !MNT_DETACH != 0 {
        return linux_err(EINVAL);
    }
    let cwd = linux_absolute_path(".");
    let path = if handlers::helpers::read_user_str_safe(target) == Some("/proc/sys")
        && readonly_sysctls("/proc/sys") {
        String::from("/proc/sys")
    } else if handlers::helpers::read_user_str_safe(target) == Some("/proc")
        && ns.bindings.lock().iter().any(|b| b.target.as_ref() == "/proc"
            && matches!(b.entry, Some(BindEntry::Proc { .. })))
    {
        String::from("/proc")
    } else if handlers::helpers::read_user_str_safe(target) == Some("/sys")
        && ns.bindings.lock().iter().any(|b| b.target.as_ref() == "/sys"
            && b.ram.as_ref().is_some_and(|ram| ram.quota.sysfs))
    {
        String::from("/sys")
    } else if handlers::helpers::read_user_str_safe(target) == Some("/dev/mqueue")
        && ns.bindings.lock().iter().any(|b| b.target.as_ref() == "/dev/mqueue"
            && matches!(b.entry, Some(BindEntry::Mqueue { .. })))
    {
        String::from("/dev/mqueue")
    } else if handlers::helpers::read_user_str_safe(target) == Some("/dev/pts")
        && scheduler::current_linux_identity().scope.is_none()
        && ns.bindings.lock().iter().any(|b| b.target.as_ref() == "/dev/pts"
            && b.ram.as_ref().is_some_and(|ram| ram.quota.devpts.is_some()))
    {
        String::from("/dev/pts")
    } else if handlers::helpers::read_user_str_safe(target) == Some("/dev")
        && scheduler::current_linux_identity().scope.is_none()
        && ns.bindings.lock().iter().any(|b| b.target.as_ref() == "/dev"
            && b.ram.as_ref().is_some_and(|ram| ram.quota.devtmpfs))
    {
        String::from("/dev")
    } else if (cwd == STACK || cwd == "/")
        && handlers::helpers::read_user_str_safe(target) == Some(".")
        && ns
            .bindings
            .lock()
            .iter()
            .any(|b| b.target.as_ref() == STACK)
    {
        String::from(STACK)
    } else if flags == MNT_DETACH && (cwd == STACK || cwd == "/")
        && handlers::helpers::read_user_str_safe(target) == Some(".")
        && pivoted(&ns.bindings.lock()) {
        // A runtime may drain several stacked mounts. The detached
        // directory is no longer a mount point, and / must stay installed.
        return linux_err(EINVAL);
    } else {
        match bind_path(target) {
            Ok(path) => path,
            Err(errno) => return linux_err(errno),
        }
    };
    if let Some(result) = propagation::unmount(&ns, &path, &cwd, flags) {
        return result.map_or_else(linux_err, |_| 0);
    }
    let mut table = ns.bindings.lock();
    // A shared parent alone is not a mount at this path. Draining
    // stacked mounts terminates with EINVAL after the last detach.
    let Some(pos) = table.iter().rposition(|b| *b.target == path) else {
        return linux_err(EINVAL);
    };
    if table[pos].buried {
        return linux_err(EBUSY);
    }
    // A concurrent MS_SHARED must not turn a local umount into an
    // unpropagated operation. Let the caller retry against the new tree.
    if propagation::shared_parent(&table, &path).is_some() {
        return linux_err(EBUSY);
    }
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
            if i == pos
                || (*table[i].target != path && linux_path_under_rootfs(&path, &table[i].target))
            {
                removed.push(table.remove(i));
            }
        }
        drop(table);
        drop(removed);
    }
    0
}

const AT_RECURSIVE: u64 = 0x8000;
const AT_NO_AUTOMOUNT: u64 = 0x800;

fn attribute_target(dir: i32, path: u64, flags: u64) -> Result<String, i32> {
    let raw = handlers::helpers::read_user_str_safe(path).ok_or(EFAULT)?;
    if raw.is_empty() {
        if flags & LINUX_AT_EMPTY_PATH == 0 {
            return Err(ENOENT);
        }
        return if dir == LINUX_AT_FDCWD {
            Ok(linux_absolute_path("."))
        } else {
            descriptor_target(dir as u32)
        };
    }
    let native = linux_translate_at_path(dir, path)?;
    let resolved =
        linux_resolve_translated_path(&native, flags & LINUX_AT_SYMLINK_NOFOLLOW == 0, false)?;
    if !linux_path_under_rootfs(&current_linux_rootfs(), &resolved) {
        return Err(EPERM);
    }
    Ok(linux_strip_rootfs(&resolved))
}

fn update_attributes(dir: i32, path: u64, flags: u64, attr: u64, size: u64) -> Result<(), i32> {
    const ATTR_SIZE: u64 = 32;
    const ATTRIBUTES: u64 = MS_RDONLY | MS_NODEV | MS_NOSUID | MS_NOEXEC;
    if size < ATTR_SIZE
        || flags
            & !(AT_RECURSIVE | AT_NO_AUTOMOUNT | LINUX_AT_EMPTY_PATH | LINUX_AT_SYMLINK_NOFOLLOW)
            != 0
    {
        return Err(EINVAL);
    }
    if size > 4096 {
        return Err(E2BIG);
    }
    let data = handlers::helpers::copy_user_bytes(attr, size as usize, 4096).ok_or(EFAULT)?;
    if data[ATTR_SIZE as usize..].iter().any(|&v| v != 0) {
        return Err(E2BIG);
    }
    // Both Linux ABIs pass four fixed-width u64s. Future fields must be
    // zero. The user namespace fd only applies to unsupported ID maps.
    let mut fields = [0u64; 4];
    for (out, bytes) in fields.iter_mut().zip(data.chunks_exact(8)) {
        *out = u64::from_ne_bytes(bytes.try_into().unwrap());
    }
    let [set, clear, propagation, _userns] = fields;
    if (set | clear) & !ATTRIBUTES != 0 || !matches!(propagation, 0 | MS_PRIVATE | MS_SLAVE) {
        return Err(EOPNOTSUPP);
    }
    let ns = writable()?;
    let target = attribute_target(dir, path, flags)?;
    if target.contains('\0') {
        return Err(EINVAL);
    }
    let mut table = ns.bindings.lock();
    if !pivoted(&table) {
        return Err(EOPNOTSUPP);
    }
    let root = table
        .iter()
        .rposition(|b| *b.target == target)
        .ok_or(EINVAL)?;
    let recursive = flags & AT_RECURSIVE != 0;
    let mut updates = Vec::new();
    updates.try_reserve(table.len()).map_err(|_| ENOMEM)?;
    // Validate the entire visible subtree before committing any changes.
    // Covered mounts, including the stacked previous root, remain untouched.
    for (i, entry) in table.iter().enumerate() {
        if i != root
            && (!recursive
                || entry.target.starts_with(STACK)
                || (target != "/" && !linux_path_under_rootfs(&target, &entry.target))
                || table[i + 1..]
                    .iter()
                    .any(|other| other.target == entry.target))
        {
            continue;
        }
        let procfs = entry.ram.is_none() && entry.source.as_ref() == "/proc";
        let old = if procfs {
            MS_NOSUID | MS_NODEV | MS_NOEXEC
        } else if entry.ram.as_ref().is_some_and(|v| v.quota.noexec) {
            entry.flags | MS_NOEXEC
        } else {
            entry.flags
        };
        let next = (old & !clear) | set;
        if old & !next != 0 {
            return Err(EPERM);
        }
        if old == next {
            continue;
        }
        // Procfs has fixed restrictions. A recursive change on the original
        // disk root would also include its implicit procfs child.
        if procfs
            || (entry.ram.as_ref().is_some_and(|ram| ram.quota.char_devices) && next & MS_NODEV != 0)
            || (next ^ old) & MS_NOEXEC != 0
            || (recursive && entry.ram.is_none() && entry.source.as_ref() == "/" && next & MS_RDONLY != 0)
        {
            return Err(EOPNOTSUPP);
        }
        if next & MS_RDONLY != 0 && entry.ram.as_ref().is_some_and(|ram| ram.has_writers()) {
            return Err(EBUSY);
        }
        updates.push((i, next));
    }
    for (i, next) in updates {
        set_flags(&mut table[i], next);
    }
    Ok(())
}

pub(super) fn setattr(dir: i32, path: u64, flags: u64, attr: u64, size: u64) -> u64 {
    update_attributes(dir, path, flags, attr, size).map_or_else(linux_err, |_| 0)
}
