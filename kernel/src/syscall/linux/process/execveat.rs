//! Descriptor-based Linux execution. A path is only a display name for
//! AT_EMPTY_PATH. Never reopen it, even when the file has been unlinked.
use super::*;
use crate::{
    fs::{fd_table::FdKind, file::FileType, vfs},
    task::{loader::LinuxImage, scheduler},
};

fn descriptor(fd: u32) -> Result<(String, LinuxImage), i32> {
    let entry = scheduler::current_fd_get(fd).ok_or(EBADF)?;
    let global_id = match entry.kind {
        FdKind::File { global_id } if vfs::try_incref(global_id) => global_id,
        FdKind::File { .. } => return Err(EBADF),
        FdKind::LinuxPath { id } => opath::open_image(id)?,
        _ => return Err(EACCES),
    };
    // A close/dup2 racing the initial lookup must not authorize a recycled
    // slot. Release our pin on every failure before the loader takes it.
    let result = (|| {
        if scheduler::current_fd_get(fd).map(|e| e.kind) != Some(entry.kind) {
            return Err(EBADF);
        }
        let (file_type, size, _, times, mode) =
            vfs::fstat_with_metadata(global_id).map_err(fs_errno)?;
        if file_type != FileType::Regular {
            return Err(EACCES);
        }
        if let Some(handle) = vfs::tmpfs::get(global_id) {
            if handle.node.quota.noexec || linux_check_access(&handle.node.stat(), 1) != 0 {
                return Err(EACCES);
            }
        } else {
            // Disk descriptor metadata has the same implicit LXE ownership
            // as fstat. In particular root still needs an execute bit.
            let st = vfs::StatResult {
                dos_attrs: 0,
                file_type, size, times, mode, is_symlink: false,
                uid: scheduler::current_thread_uid(),
                gid: scheduler::current_thread_gid(),
            };
            if linux_check_access(&st, 1) != 0 {
                return Err(EACCES);
            }
        }
        #[cfg(target_arch = "x86_64")]
        if let Some((file, _)) = vfs::shm::get(global_id) {
            return Ok(match &file.name {
                vfs::shm::Label::Memfd(name) => alloc::format!("/memfd:{name} (deleted)"),
                vfs::shm::Label::Unlinked(name) => alloc::format!("{} (deleted)", linux_strip_rootfs(name)),
            });
        }
        Ok(vfs::get_fd_path(global_id).unwrap_or_else(|_| alloc::format!("/dev/fd/{fd} (deleted)")))
    })();
    let label = match result {
        Ok(label) => label,
        Err(errno) => {
            vfs::decref(global_id);
            return Err(errno);
        }
    };
    let image = LinuxImage::from_owned_fd(global_id).map_err(exec_loader_errno)?;
    if entry.flags.cloexec && parse_shebang(image.prefix()).is_some() {
        return Err(ENOENT);
    }
    Ok((label, image))
}

pub(in super::super) fn linux_execveat(
    dirfd: i32, path_ptr: u64, argv: u64, envp: u64, flags: u64,
) -> u64 {
    if flags & !(LINUX_AT_EMPTY_PATH | LINUX_AT_SYMLINK_NOFOLLOW) != 0 {
        return linux_err(EINVAL);
    }
    let Some(path) = handlers::helpers::read_user_str_safe(path_ptr) else {
        return linux_err(EFAULT);
    };
    if path.is_empty() {
        if flags & LINUX_AT_EMPTY_PATH == 0 {
            return linux_err(ENOENT);
        }
        let (label, image) = match descriptor(dirfd as u32) {
            Ok(pair) => pair,
            Err(errno) => return linux_err(errno),
        };
        let name = alloc::format!("/dev/fd/{dirfd}");
        return exec_target(name.clone(), name, label, Some(image), argv, envp);
    }
    let relative = dirfd != LINUX_AT_FDCWD && !path.starts_with('/');
    let nofollow = flags & LINUX_AT_SYMLINK_NOFOLLOW != 0;
    if !relative && !nofollow {
        return linux_execve(path_ptr, argv, envp);
    }
    let name = if relative {
        alloc::format!("/dev/fd/{dirfd}/{path}")
    } else {
        String::from(path)
    };
    let translated = match linux_translate_at_path(dirfd, path_ptr) {
        Ok(path) => path,
        Err(errno) => return linux_err(errno),
    };
    let resolved = match linux_resolve_translated_path(&translated, !nofollow, false) {
        Ok(path) => path,
        Err(errno) => return linux_err(errno),
    };
    if nofollow && vfs::lstat(&resolved).is_ok_and(|st| st.is_symlink) {
        return linux_err(ELOOP);
    }
    drop(translated);
    exec_target(name, linux_strip_rootfs(&resolved), resolved, None, argv, envp)
}
