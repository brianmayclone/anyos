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
pub(super) fn attach_proc(ns: &MountNamespace, target: &str) -> Result<(), i32> {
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
