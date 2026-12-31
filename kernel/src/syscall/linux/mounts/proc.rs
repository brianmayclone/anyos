//! Mounts that show the synthetic procfs of LXE, or a part of it. They do not
//! publish native devices or create a global proc mount.
use super::*;

/// A separate mount for /proc/sys. Never expose a writable interval
/// while the runtime prepares a subsequent read-only bind remount.
pub(super) fn protect_sysctls(ns: &MountNamespace, target: &str, remount: bool) -> Result<(), i32> {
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
    if used(&table) >= MAX_BINDS { return Err(ENOMEM); }
    let entry = parent.entry.clone();
    table.push(DirectoryBind {
        hides: Hidden::Nothing,
        pin: Arc::new(()), mount_id: next_mount_id()?, shared: 0, master: 0,
        source: Arc::from("/proc/sys"), target: Arc::from(target),
        flags: restrictions, ram: None, entry,
    });
    Ok(())
}

pub(in crate::syscall::linux) fn readonly_sysctls(path: &str) -> bool {
    let Some(ns) = current() else { return false; };
    let table = ns.bindings.lock();
    covering(&table, path).is_some_and(|b| b.source.as_ref() == "/proc/sys"
        && b.flags & MS_RDONLY != 0 && matches!(b.entry, Some(BindEntry::Proc { .. })))
}

/// After a pivot, a bind can show all of /proc or a single entry of it. A
/// sandbox shows a program nothing but itself that way.
pub(super) fn bind_proc(ns: &MountNamespace, source: &str, target: &str) -> Result<(), i32> {
    if source == "/" || target == "/" {
        return Err(EPERM);
    }
    let visible = pseudo(source).into_owned();
    let readonly = readonly_proc(proc_mount_id(source));
    match visible.strip_prefix("/proc") {
        Some("") => attach_proc(ns, target, readonly),
        Some("/self") => {
            // The link is followed now: the mount stays with this process.
            let own = scheduler::linux_pid_visible(scheduler::linux_process_id());
            attach_proc_entry(ns, format!("/proc/{}", own), target, true, readonly)
        }
        Some("/sys") => attach_proc_entry(ns, visible, target, true, readonly),
        Some("/cpuinfo" | "/meminfo" | "/stat" | "/version" | "/uptime" | "/loadavg" | "/filesystems") => {
            attach_proc_entry(ns, visible, target, false, readonly)
        }
        Some(name) if name.len() > 1 && name[1..].bytes().all(|c| c.is_ascii_digit()) => {
            attach_proc_entry(ns, visible, target, true, readonly)
        }
        Some(_) if visible_proc_node(&visible).is_none() => Err(ENOENT),
        _ => Err(EPERM),
    }
}

fn attach_proc_entry(ns: &MountNamespace, source: String, target: &str, directory: bool, readonly: bool) -> Result<(), i32> {
    use crate::fs::file::FileType;
    if visible_proc_node(&source).is_none() { return Err(ENOENT); }
    let covered = crate::fs::vfs::lstat(&canonical(target)?).map_err(fs_errno)?;
    if covered.is_symlink { return Err(EOPNOTSUPP); }
    if (covered.file_type == FileType::Directory) != directory { return Err(ENOTDIR); }
    let mut table = ns.bindings.lock();
    if used(&table) >= MAX_BINDS { return Err(ENOMEM); }
    if !pivoted(&table)
        || !covering(&table, target).is_some_and(|b| b.ram.is_some())
        || table.iter().any(|b| linux_path_under_rootfs(target, &b.target))
    {
        return Err(EBUSY);
    }
    table.push(DirectoryBind {
        hides: Hidden::Nothing,
        pin: Arc::new(()),
        mount_id: proc_id(ns, readonly)?,
        shared: 0,
        master: 0,
        source: Arc::from(source),
        target: Arc::from(target),
        flags: if readonly { MS_RDONLY } else { 0 },
        ram: None,
        entry: None,
    });
    Ok(())
}

/// Show the processes that the caller sees in a memory tree after a pivot.
pub(super) fn attach_proc(ns: &MountNamespace, target: &str, readonly: bool) -> Result<(), i32> {
    // The directory itself exists only below a memory tree. A bound / has
    // none on the disk, the kernel answers for it.
    if pseudo(target) != "/proc" { require_directory(target)?; }
    let mut table = ns.bindings.lock();
    if used(&table) >= MAX_BINDS {
        return Err(ENOMEM);
    }
    // It can also take the place of the one below a bound /, which shows the
    // same. Masks of a container are mounts below it, and they stay.
    let below = |b: &DirectoryBind| linux_path_under_rootfs(target, &b.target)
        && !(b.target.as_ref() == target && whole(b));
    if !pivoted(&table)
        || !(implicit(&table, target) || covering(&table, target).is_some_and(|b| b.ram.is_some() || whole(b) && b.target.as_ref() == target))
        || table.iter().any(below)
    {
        return Err(EBUSY);
    }
    let new = entry(ns, target, readonly)?;
    table.retain(|b| b.target.as_ref() != target);
    table.push(new);
    Ok(())
}

fn proc_id(ns: &MountNamespace, readonly: bool) -> Result<u32, i32> {
    let id = next_mount_id()?;
    if readonly { restrict(ns, &[id])?; }
    Ok(id)
}

/// From now on nobody can open a file for writing through this mount, or a
/// descriptor of it. That stays so after the mount has gone. All or none.
pub(super) fn restrict(ns: &MountNamespace, new: &[u32]) -> Result<(), i32> {
    let mut ids = ns.readonly_proc.lock();
    if ids.len() + new.iter().filter(|id| !ids.contains(id)).count() > MAX_BINDS { return Err(ENOMEM); }
    for id in new {
        if !ids.contains(id) { ids.push(*id); }
    }
    Ok(())
}

fn entry(ns: &MountNamespace, target: &str, readonly: bool) -> Result<DirectoryBind, i32> {
    Ok(DirectoryBind {
        hides: Hidden::Nothing,
        pin: Arc::new(()),
        mount_id: proc_id(ns, readonly)?,
        shared: 0,
        master: 0,
        source: Arc::from("/proc"),
        target: Arc::from(target),
        flags: if readonly { MS_RDONLY } else { 0 },
        ram: None,
        entry: None,
    })
}

/// All of /proc in a sandbox, not the one of a container with its owner.
fn whole(bind: &DirectoryBind) -> bool {
    bind.source.as_ref() == "/proc" && bind.ram.is_none() && bind.entry.is_none()
}

/// The /proc that comes with every bound /, without an entry in the table.
fn implicit(table: &[DirectoryBind], target: &str) -> bool {
    covering(table, target).is_some_and(|b| {
        b.source.as_ref() == "/" && b.ram.is_none() && b.entry.is_none()
            && rebase(target, &b.target, "/") == "/proc"
    })
}

/// Tighten all of /proc. The other flags always hold for it. None if the
/// target is something else.
pub(super) fn remount_proc(ns: &MountNamespace, target: &str, flags: u64) -> Option<Result<(), i32>> {
    let mut table = ns.bindings.lock();
    if !pivoted(&table) { return None; }
    let readonly = flags & MS_RDONLY != 0;
    if let Some(bind) = table.iter_mut().rfind(|b| b.target.as_ref() == target) {
        if !whole(bind) { return None; }
        if !readonly { return Some(if bind.flags & MS_RDONLY != 0 { Err(EPERM) } else { Ok(()) }); }
        return Some(restrict(ns, &[bind.mount_id]).map(|()| bind.flags = MS_RDONLY));
    }
    if !implicit(&table, target) { return None; }
    if !readonly { return Some(Ok(())); }
    if used(&table) >= MAX_BINDS { return Some(Err(ENOMEM)); }
    Some(entry(ns, target, readonly).map(|bind| table.push(bind)))
}

/// Whether nobody can write to files of /proc in this mount. A descriptor
/// of an earlier /proc keeps the rights of that one, although its name now
/// leads to another.
pub(in crate::syscall::linux) fn readonly_proc(mount: u32) -> bool {
    let Some(ns) = current() else { return false; };
    let table = ns.bindings.lock();
    ns.readonly_proc.lock().contains(&mount) || table.iter().find(|b| b.mount_id == mount).is_some_and(|b| b.flags & MS_RDONLY != 0 && b.ram.is_none()
        && linux_path_under_rootfs("/proc", &b.source))
}
