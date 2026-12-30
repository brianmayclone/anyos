//! Translate the three Linux file timestamp layouts to native metadata updates.
use super::*;
use crate::fs::{fd_table::FdKind, timestamps::TimeUpdate, vfs};

const NOW: i64 = 0x3fff_ffff;
const OMIT: i64 = NOW - 1;
const EOVERFLOW: i32 = 75;

#[derive(Clone, Copy)]
enum Layout {
    Seconds,
    Microseconds,
    Nanoseconds,
}

pub(super) fn linux_utime(path: u64, times: u64) -> u64 {
    update(LINUX_AT_FDCWD, path, times, 0, Layout::Seconds, compat32())
}

pub(super) fn linux_futimesat(dirfd: i32, path: u64, times: u64) -> u64 {
    update(dirfd, path, times, 0, Layout::Microseconds, compat32())
}

pub(super) fn linux_utimensat(dirfd: i32, path: u64, times: u64, flags: u64, time32: bool) -> u64 {
    update(dirfd, path, times, flags, Layout::Nanoseconds, time32)
}

fn decode(ptr: u64, layout: Layout, time32: bool) -> Result<[(i64, i64); 2], i32> {
    if ptr == 0 {
        return Ok([(0, NOW); 2]);
    }
    let width = if time32 { 4 } else { 8 };
    let stride = if matches!(layout, Layout::Seconds) {
        width
    } else {
        width * 2
    };
    let len = stride * 2;
    if compat32() && ptr + len as u64 > 1u64 << 32 {
        return Err(EFAULT);
    }
    let bytes = handlers::helpers::copy_user_bytes(ptr, len, 32).ok_or(EFAULT)?;
    let value = |data: &[u8]| {
        if time32 {
            i32::from_le_bytes(data[..4].try_into().unwrap()) as i64
        } else {
            i64::from_le_bytes(data[..8].try_into().unwrap())
        }
    };
    let mut result = [(0, 0); 2];
    for (slot, entry) in result.iter_mut().zip(bytes.chunks_exact(stride)) {
        let nsec = match layout {
            Layout::Seconds => 0,
            Layout::Microseconds => {
                let usec = value(&entry[width..]);
                if !(0..1_000_000).contains(&usec) {
                    return Err(EINVAL);
                }
                usec * 1000
            }
            Layout::Nanoseconds => {
                let ns = value(&entry[width..]);
                // i386 __kernel_timespec has four padding bytes after tv_nsec.
                let ns = if compat32() { ns as i32 as i64 } else { ns };
                if !matches!(ns, NOW | OMIT | 0..=999_999_999) {
                    return Err(EINVAL);
                }
                ns
            }
        };
        *slot = (value(entry), nsec);
    }
    Ok(result)
}

fn target(dirfd: i32, path_ptr: u64, flags: u64) -> Result<String, i32> {
    let path = if path_ptr == 0 {
        if dirfd == LINUX_AT_FDCWD {
            return Err(EFAULT);
        }
        if flags != 0 {
            return Err(EINVAL);
        }
        ""
    } else {
        let path = handlers::helpers::read_user_str_safe(path_ptr).ok_or(EFAULT)?;
        if path.is_empty() && flags & LINUX_AT_EMPTY_PATH == 0 {
            return Err(ENOENT);
        }
        path
    };
    let mut follow = flags & LINUX_AT_SYMLINK_NOFOLLOW == 0;
    let translated = if dirfd == LINUX_AT_FDCWD || path.starts_with('/') {
        linux_translate_path(if path.is_empty() { "." } else { path })
    } else {
        let fd = crate::task::scheduler::current_fd_get(dirfd as u32).ok_or(EBADF)?;
        let base = match fd.kind {
            FdKind::File { global_id } => {
                vfs::path_for_times(global_id, !path.is_empty()).map_err(fs_errno)?
            }
            FdKind::LinuxPath { id } if path_ptr != 0 => {
                opath::attached_path(id, !path.is_empty())?
            }
            _ => return Err(EBADF),
        };
        if path.is_empty() {
            follow = false;
            base
        } else {
            // Normalize inside the guest root, including dirfd-relative "..".
            linux_translate_path(&alloc::format!("{}/{}", linux_strip_rootfs(&base), path))
        }
    };
    if !linux_path_under_rootfs(&current_linux_rootfs(), &translated) {
        return Err(EOPNOTSUPP);
    }
    linux_resolve_translated_path(&translated, follow, false)
}

fn fields(values: [(i64, i64); 2]) -> Result<TimeUpdate, i32> {
    let now = crate::time::wall_clock_unix_ns();
    let mut fields = [None; 2];
    for (field, (sec, ns)) in fields.iter_mut().zip(values) {
        let (sec, ns) = match ns {
            OMIT => continue,
            NOW => ((now / 1_000_000_000) as i64, (now % 1_000_000_000) as i64),
            _ => (sec, ns),
        };
        *field = Some((u32::try_from(sec).map_err(|_| EOVERFLOW)?, ns as u32));
    }
    Ok(TimeUpdate { atime: fields[0].map(|(s, _)| s), mtime: fields[1] })
}

/// An open file that this program cannot reach by a name: a native program has
/// handed it over, and says with that what may be done with this one file.
/// Files in the folders of a user have a Linux name, too, but a program with
/// mounts of its own may find nothing there, or another file.
fn handed_over(dirfd: i32) -> Option<u32> {
    let FdKind::File { global_id } = crate::task::scheduler::current_fd_get(u32::try_from(dirfd).ok()?)?.kind else { return None };
    let real = vfs::real_name(global_id)?;
    if linux_path_under_rootfs(&current_linux_rootfs(), &real) {
        return None;
    }
    let reached = vfs::path_for_times(global_id, false).ok()
        .and_then(|name| linux_resolve_translated_path(&name, false, false).ok())
        .and_then(|name| mounts::private_mount(&name))
        .is_some_and(|route| matches!(route, vfs::tmpfs::Route::Disk { backing, .. } if backing == real));
    (!reached).then_some(global_id)
}

fn update(dirfd: i32, path: u64, ptr: u64, flags: u64, layout: Layout, time32: bool) -> u64 {
    if flags & !(LINUX_AT_SYMLINK_NOFOLLOW | LINUX_AT_EMPTY_PATH) != 0 {
        return linux_err(EINVAL);
    }
    let values = match decode(ptr, layout, time32) {
        Ok(v) => v,
        Err(e) => return linux_err(e),
    };
    if values.iter().all(|v| v.1 == OMIT) {
        return 0;
    }
    if let Some(file) = (path == 0 && flags == 0).then(|| handed_over(dirfd)).flatten() {
        return match fields(values) {
            Ok(change) => vfs::set_open_times(file, change).map_or_else(linux_fs_err, |_| 0),
            Err(e) => linux_err(e),
        };
    }
    // futimens uses a NULL path. A tmpfs handle can outlive its name,
    // so the inode must be the authority even after unlink or replacement.
    let ram = if path == 0 && flags == 0 && dirfd >= 0 {
        match crate::task::scheduler::current_fd_get(dirfd as u32).map(|e| e.kind) {
            Some(FdKind::File { global_id }) => vfs::tmpfs::get(global_id).map(|h| (global_id, h)),
            _ => None,
        }
    } else { None };
    let (path, st) = if let Some((id, handle)) = &ram {
        let visible = vfs::get_fd_path(*id).ok().filter(|name| {
            vfs::tmpfs::node(name).is_some_and(|node| alloc::sync::Arc::ptr_eq(&node, &handle.node))
        });
        if handle.node.readonly() || visible.as_deref().is_some_and(mounts::readonly) {
            return linux_err(30);
        }
        (visible, handle.node.stat())
    } else {
        let name = match target(dirfd, path, flags) {
            Ok(p) => p,
            Err(e) => return linux_err(e),
        };
        match vfs::lstat(&name) {
            Ok(st) => (Some(name), st),
            Err(e) => return linux_fs_err(e),
        }
    };
    let uid = crate::task::scheduler::current_thread_uid();
    if uid != 0 && uid != st.uid {
        if !values.iter().all(|v| v.1 == NOW) {
            return linux_err(EPERM);
        }
        let denied = fs::linux_check_access(&st, 2);
        if denied != 0 {
            return denied;
        }
    }

    let change = match fields(values) {
        Ok(change) => change,
        Err(e) => return linux_err(e),
    };
    let checked = (st.uid, st.gid, st.mode);
    let result = match (&ram, path.as_deref()) {
        (Some((_, handle)), _) => handle.node.set_times(change, checked),
        (None, Some(name)) => vfs::set_times(name, change, checked),
        (None, None) => return linux_err(EBADF),
    };
    match result {
        Ok(times) => {
            let Some(path) = path else { return 0; };
            opath::update_times(&path, times);
            let event = match (change.atime, change.mtime) {
                (Some(_), Some(_)) => inotify::ATTRIB,
                (None, Some(_)) => inotify::MODIFY,
                _ => inotify::ACCESS,
            };
            inotify::changed(&path, event);
            0
        }
        Err(e) => linux_fs_err(e),
    }
}
