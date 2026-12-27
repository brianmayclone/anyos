//! Filesystem (VFS) syscall handlers.
//!
//! Covers path-based operations: readdir, stat, lstat, symlink, readlink,
//! getcwd, chdir, mkdir, unlink, truncate, rename, mount, umount.

use super::helpers::{copy_to_user_bytes, fs_err, read_user_str, read_user_str_safe, resolve_name, resolve_path, resolve_target};
use crate::fs::permissions::{needed_to_delete, PERM_CREATE};
use alloc::string::String;

pub fn sys_readdir(path_ptr: u64, buf_ptr: u64, buf_size: u32) -> u32 {
    let path = resolve_path(unsafe { read_user_str(path_ptr) });

    // Permission check: need PERM_READ on directory
    if let Ok((uid, gid, mode)) = crate::fs::vfs::get_permissions(&path) {
        if !crate::fs::permissions::check_permission(
            uid,
            gid,
            mode,
            crate::fs::permissions::PERM_READ,
        ) {
            return 0;
        }
    }

    match crate::fs::vfs::read_dir(&path) {
        Ok(entries) => {
            if path.ends_with("/bin") || path.ends_with("/sbin") {
                crate::serial_println!(
                    "[readdir] '{}': {} entries, buf_size={}",
                    path,
                    entries.len(),
                    buf_size
                );
            }
            let entry_size = 64usize;
            if buf_ptr != 0 && buf_size > 0 {
                let max_entries = (buf_size as usize) / entry_size;
                let written = entries.len().min(max_entries);
                if written == 0 {
                    return entries.len() as u32;
                }
                let mut out = alloc::vec![0u8; written * entry_size];
                for (i, entry) in entries.iter().enumerate().take(written) {
                    let off = i * entry_size;
                    out[off] = match entry.file_type {
                        crate::fs::file::FileType::Regular => 0,
                        crate::fs::file::FileType::Directory => 1,
                        crate::fs::file::FileType::Device => 2,
                    };
                    let name_bytes = entry.name.as_bytes();
                    let name_len = name_bytes.len().min(55);
                    out[off + 1] = name_len as u8;
                    out[off + 2] = if entry.is_symlink { 1 } else { 0 }; // flags: bit 0 = symlink
                    out[off + 3] = 0;
                    // Legacy 32-bit syscall ABI carries entry sizes as u32 —
                    // saturate values beyond 4 GiB.
                    let size = entry.size.min(u32::MAX as u64) as u32;
                    out[off + 4..off + 8].copy_from_slice(&size.to_le_bytes());
                    out[off + 8..off + 8 + name_len].copy_from_slice(&name_bytes[..name_len]);
                    out[off + 8 + name_len] = 0;
                }
                if !copy_to_user_bytes(buf_ptr, &out, buf_size as usize) {
                    return fs_err(crate::fs::vfs::FsError::InvalidPath);
                }
                // Return only the count actually written to the buffer
                written as u32
            } else {
                entries.len() as u32
            }
        }
        Err(e) => fs_err(e),
    }
}

/// Long-name directory listing.
///
/// Entry format is 264 bytes:
/// [type:u8, flags:u8, name_len:u16, size:u32, name:256bytes]
pub fn sys_readdir_long(path_ptr: u64, buf_ptr: u64, buf_size: u32) -> u32 {
    let path = resolve_path(unsafe { read_user_str(path_ptr) });

    if let Ok((uid, gid, mode)) = crate::fs::vfs::get_permissions(&path) {
        if !crate::fs::permissions::check_permission(
            uid,
            gid,
            mode,
            crate::fs::permissions::PERM_READ,
        ) {
            return 0;
        }
    }

    match crate::fs::vfs::read_dir(&path) {
        Ok(entries) => {
            let entry_size = 264usize;
            if buf_ptr != 0 && buf_size > 0 {
                let max_entries = (buf_size as usize) / entry_size;
                let written = entries.len().min(max_entries);
                if written == 0 {
                    return entries.len() as u32;
                }
                let mut out = alloc::vec![0u8; written * entry_size];
                for (i, entry) in entries.iter().enumerate().take(written) {
                    let off = i * entry_size;
                    out[off] = match entry.file_type {
                        crate::fs::file::FileType::Regular => 0,
                        crate::fs::file::FileType::Directory => 1,
                        crate::fs::file::FileType::Device => 2,
                    };
                    out[off + 1] = if entry.is_symlink { 1 } else { 0 };
                    let name_bytes = entry.name.as_bytes();
                    let name_len = name_bytes.len().min(256);
                    out[off + 2..off + 4].copy_from_slice(&(name_len as u16).to_le_bytes());
                    // Legacy 32-bit syscall ABI carries entry sizes as u32 —
                    // saturate values beyond 4 GiB.
                    let size = entry.size.min(u32::MAX as u64) as u32;
                    out[off + 4..off + 8].copy_from_slice(&size.to_le_bytes());
                    out[off + 8..off + 8 + name_len].copy_from_slice(&name_bytes[..name_len]);
                    if name_len < 256 {
                        out[off + 8 + name_len] = 0;
                    }
                }
                if !copy_to_user_bytes(buf_ptr, &out, buf_size as usize) {
                    return fs_err(crate::fs::vfs::FsError::InvalidPath);
                }
                written as u32
            } else {
                entries.len() as u32
            }
        }
        Err(e) => fs_err(e),
    }
}

pub fn sys_stat(path_ptr: u64, buf_ptr: u64) -> u32 {
    let raw_path = unsafe { read_user_str(path_ptr) };
    let path = resolve_path(raw_path);

    match crate::fs::vfs::stat(&path) {
        Ok(st) => {
            if buf_ptr != 0 {
                let type_val: u32 = match st.file_type {
                    crate::fs::file::FileType::Directory => 1,
                    crate::fs::file::FileType::Device => 2,
                    _ => 0, // Regular
                };
                let flags: u32 = if st.is_symlink { 1 } else { 0 };
                // Filesystems without UID storage (FAT, NTFS, ISO) always return
                // uid=0.  Substitute the caller's real UID so that ownership
                // checks (e.g. libgit2) work correctly for non-root users.
                let caller_uid = crate::task::scheduler::current_thread_uid() as u32;
                let file_uid = if st.uid == 0 {
                    caller_uid
                } else {
                    st.uid as u32
                };
                let mut out = [0u8; 28];
                // Legacy 32-bit syscall ABI carries the size as u32 —
                // saturate values beyond 4 GiB.
                let size32 = st.size.min(u32::MAX as u64) as u32;
                out[0..4].copy_from_slice(&type_val.to_le_bytes());
                out[4..8].copy_from_slice(&size32.to_le_bytes());
                out[8..12].copy_from_slice(&flags.to_le_bytes());
                out[12..16].copy_from_slice(&file_uid.to_le_bytes());
                out[16..20].copy_from_slice(&(st.gid as u32).to_le_bytes());
                out[20..24].copy_from_slice(&(st.mode as u32).to_le_bytes());
                out[24..28].copy_from_slice(&st.times.mtime.to_le_bytes());
                if !copy_to_user_bytes(buf_ptr, &out, 28) {
                    return fs_err(crate::fs::vfs::FsError::InvalidPath);
                }
            }
            0
        }
        Err(e) => fs_err(e),
    }
}

pub fn sys_lstat(path_ptr: u64, buf_ptr: u64) -> u32 {
    let raw_path = unsafe { read_user_str(path_ptr) };
    let path = resolve_path(raw_path);

    match crate::fs::vfs::lstat(&path) {
        Ok(st) => {
            if buf_ptr != 0 {
                let type_val: u32 = match st.file_type {
                    crate::fs::file::FileType::Directory => 1,
                    crate::fs::file::FileType::Device => 2,
                    _ => 0, // Regular
                };
                let flags: u32 = if st.is_symlink { 1 } else { 0 };
                let caller_uid = crate::task::scheduler::current_thread_uid() as u32;
                let file_uid = if st.uid == 0 {
                    caller_uid
                } else {
                    st.uid as u32
                };
                let mut out = [0u8; 28];
                // Legacy 32-bit syscall ABI carries the size as u32 —
                // saturate values beyond 4 GiB.
                let size32 = st.size.min(u32::MAX as u64) as u32;
                out[0..4].copy_from_slice(&type_val.to_le_bytes());
                out[4..8].copy_from_slice(&size32.to_le_bytes());
                out[8..12].copy_from_slice(&flags.to_le_bytes());
                out[12..16].copy_from_slice(&file_uid.to_le_bytes());
                out[16..20].copy_from_slice(&(st.gid as u32).to_le_bytes());
                out[20..24].copy_from_slice(&(st.mode as u32).to_le_bytes());
                out[24..28].copy_from_slice(&st.times.mtime.to_le_bytes());
                if !copy_to_user_bytes(buf_ptr, &out, 28) {
                    return fs_err(crate::fs::vfs::FsError::InvalidPath);
                }
            }
            0
        }
        Err(e) => fs_err(e),
    }
}

/// SYS_FILE_SIZE: The size of a file as u64. The other calls have only 32 bits
/// for it and answer u32::MAX for everything larger.
/// arg1 = path_ptr or fd, arg2 = 0: path, 1: path without following a symbolic
/// link at its end, 2: fd. arg3 = pointer to the u64.
pub fn sys_file_size(target: u64, how: u32, out: u64) -> u32 {
    let size = match how {
        0 | 1 => {
            let Some(path) = read_user_str_safe(target) else { return u32::MAX };
            let path = resolve_path(path);
            let stat = if how == 0 { crate::fs::vfs::stat(&path) } else { crate::fs::vfs::lstat(&path) };
            stat.map(|stat| stat.size)
        }
        2 => match crate::task::scheduler::current_fd_get(target as u32).map(|entry| entry.kind) {
            Some(crate::fs::fd_table::FdKind::File { global_id }) => {
                crate::fs::vfs::fstat(global_id).map(|(_, size, _, _)| size)
            }
            _ => return u32::MAX,
        },
        _ => return u32::MAX,
    };
    match size {
        Ok(size) if copy_to_user_bytes(out, &size.to_le_bytes(), 8) => 0,
        Ok(_) => u32::MAX,
        Err(e) => fs_err(e),
    }
}

pub fn sys_symlink(target_ptr: u64, link_path_ptr: u64) -> u32 {
    let target = unsafe { read_user_str(target_ptr) };
    let raw_link = unsafe { read_user_str(link_path_ptr) };
    let link_path = match resolve_name(raw_link) {
        Ok(path) => path,
        Err(e) => return e,
    };

    if !folder_allows(&link_path, |_| PERM_CREATE) {
        return u32::MAX;
    }
    match crate::fs::vfs::create_symlink(&link_path, target) {
        Ok(()) => {
            crate::syscall::linux::invalidate_native_paths(&[&link_path]);
            0
        }
        Err(e) => fs_err(e),
    }
}

pub fn sys_readlink(path_ptr: u64, buf_ptr: u64, buf_size: u32) -> u32 {
    let raw_path = unsafe { read_user_str(path_ptr) };
    let path = resolve_path(raw_path);

    match crate::fs::vfs::readlink(&path) {
        Ok(target) => {
            let target_bytes = target.as_bytes();
            let to_copy = target_bytes.len().min(buf_size as usize);
            if buf_ptr != 0 && to_copy > 0 {
                // Include the NUL terminator in the single validated copy if there
                // is room left in the user buffer (matches the original behavior:
                // terminator written only when to_copy < buf_size).
                let total = if to_copy < buf_size as usize {
                    to_copy + 1
                } else {
                    to_copy
                };
                let mut out = alloc::vec![0u8; total];
                out[..to_copy].copy_from_slice(&target_bytes[..to_copy]);
                if total > to_copy {
                    out[to_copy] = 0;
                }
                if !copy_to_user_bytes(buf_ptr, &out, buf_size as usize) {
                    return fs_err(crate::fs::vfs::FsError::InvalidPath);
                }
            }
            to_copy as u32
        }
        Err(e) => fs_err(e),
    }
}

pub fn sys_getcwd(buf_ptr: u64, buf_size: u32) -> u32 {
    if buf_ptr == 0 || buf_size == 0 {
        return u32::MAX;
    }
    // Fill a kernel-local buffer first, then copy out via a mapping-validated
    // copy. Bound the temp allocation so a huge user-supplied buf_size cannot
    // trigger an unbounded kernel allocation.
    let cap = (buf_size as usize).min(4096);
    let mut tmp = alloc::vec![0u8; cap];
    let len = crate::task::scheduler::current_thread_cwd(&mut tmp);
    if len == 0 {
        // Fallback
        if buf_size >= 2 && cap >= 2 {
            tmp[0] = b'/';
            tmp[1] = 0;
            if !copy_to_user_bytes(buf_ptr, &tmp[..2], buf_size as usize) {
                return u32::MAX;
            }
        }
        return 1;
    }
    let nul = len.min(cap.saturating_sub(1));
    tmp[nul] = 0;
    if !copy_to_user_bytes(buf_ptr, &tmp[..=nul], buf_size as usize) {
        return u32::MAX;
    }
    nul as u32
}

pub fn sys_chdir(path_ptr: u64) -> u32 {
    if path_ptr == 0 {
        return u32::MAX;
    }
    let raw_path = unsafe { read_user_str(path_ptr) };
    let path = resolve_path(raw_path);
    // Verify the directory exists
    match crate::fs::vfs::enter_folder(&path) {
        Ok(()) => {
            let tid = crate::task::scheduler::current_tid();
            crate::task::scheduler::set_thread_cwd(tid, &path);
            0
        }
        Err(e) => fs_err(e),
    }
}

/// Whether the rights of the folder of `path` permit a change in it. `needed`
/// gets the mode of the folder.
fn folder_allows(path: &str, needed: impl Fn(u16) -> u16) -> bool {
    let folder = match path.rfind('/') {
        None => return true,
        Some(0) => "/",
        Some(end) => &path[..end],
    };
    match crate::fs::vfs::get_permissions(folder) {
        Ok((uid, gid, mode)) => {
            crate::fs::permissions::check_permission(uid, gid, mode, needed(mode)) || crate::fs::vfs::maintains(folder)
        }
        Err(_) => true, // The change itself reports what is wrong.
    }
}

pub fn sys_mkdir(path_ptr: u64) -> u32 {
    if path_ptr == 0 {
        return u32::MAX;
    }
    let path = match resolve_name(unsafe { read_user_str(path_ptr) }) {
        Ok(path) => path,
        Err(e) => return e,
    };

    if !folder_allows(&path, |_| PERM_CREATE) {
        return u32::MAX;
    }

    match crate::fs::vfs::mkdir(&path) {
        Ok(()) => {
            crate::syscall::linux::invalidate_native_paths(&[&path]);
            0
        }
        Err(e) => fs_err(e),
    }
}

pub fn sys_unlink(path_ptr: u64) -> u32 {
    if path_ptr == 0 {
        return u32::MAX;
    }
    let path = match resolve_name(unsafe { read_user_str(path_ptr) }) {
        Ok(path) => path,
        Err(e) => return e,
    };

    if !folder_allows(&path, needed_to_delete) {
        return u32::MAX;
    }

    // Programs that have the file open keep it, also mapped libraries.
    #[cfg(target_arch = "x86_64")]
    let done = crate::fs::vfs::shm::unlink(&path);
    #[cfg(not(target_arch = "x86_64"))]
    let done = crate::fs::vfs::delete(&path);
    match done {
        Ok(()) => {
            crate::syscall::linux::invalidate_native_paths(&[&path]);
            0
        }
        Err(e) => fs_err(e),
    }
}

pub fn sys_truncate(path_ptr: u64) -> u32 {
    if path_ptr == 0 {
        return u32::MAX;
    }
    let path = match resolve_target(unsafe { read_user_str(path_ptr) }) {
        Ok(path) => path,
        Err(e) => return e,
    };

    // Permission check: need PERM_MODIFY on the file
    if let Ok((uid, gid, mode)) = crate::fs::vfs::get_permissions(&path) {
        if !crate::fs::permissions::check_permission(
            uid,
            gid,
            mode,
            crate::fs::permissions::PERM_MODIFY,
        ) {
            return u32::MAX;
        }
    }

    match crate::fs::vfs::truncate(&path) {
        Ok(()) => 0,
        Err(e) => fs_err(e),
    }
}

pub fn sys_rename(old_ptr: u64, new_ptr: u64) -> u32 {
    if old_ptr == 0 || new_ptr == 0 {
        return u32::MAX;
    }
    let (old_path, new_path) = match (
        resolve_name(unsafe { read_user_str(old_ptr) }),
        resolve_name(unsafe { read_user_str(new_ptr) }),
    ) {
        (Ok(old), Ok(new)) => (old, new),
        (Err(e), _) | (_, Err(e)) => return e,
    };
    // Replacing a file also deletes it.
    let replaces = crate::fs::vfs::lstat(&new_path).is_ok();
    if !folder_allows(&old_path, needed_to_delete)
        || !folder_allows(&new_path, |mode| PERM_CREATE | if replaces { needed_to_delete(mode) } else { 0 })
    {
        return u32::MAX;
    }
    // Programs that have the file open keep it, also mapped libraries.
    #[cfg(target_arch = "x86_64")]
    let done = crate::fs::vfs::shm::rename(&old_path, &new_path);
    #[cfg(not(target_arch = "x86_64"))]
    let done = crate::fs::vfs::rename(&old_path, &new_path);
    match done {
        Ok(()) => {
            crate::syscall::linux::invalidate_native_paths(&[&old_path, &new_path]);
            0
        }
        Err(e) => fs_err(e),
    }
}

pub fn sys_mount(mount_path_ptr: u64, device_path_ptr: u64, fs_type: u32) -> u32 {
    if matches!(fs_type,9|10) && crate::task::scheduler::current_thread_capabilities() & crate::task::capabilities::CAP_NETWORK == 0 {return fs_err(crate::fs::vfs::FsError::PermissionDenied);}
    if mount_path_ptr == 0 {
        return u32::MAX;
    }
    let mount_path = resolve_path(unsafe { read_user_str(mount_path_ptr) });
    let device_path = if device_path_ptr != 0 {
        String::from(unsafe { read_user_str(device_path_ptr) })
    } else {
        String::new()
    };
    match crate::fs::vfs::mount_fs(&mount_path, &device_path, fs_type) {
        Ok(()) => {
            // Emit volume mounted event
            crate::ipc::event_bus::system_emit(crate::ipc::event_bus::EventData::new(
                crate::ipc::event_bus::EVT_VOLUME_MOUNTED,
                fs_type,
                0,
                0,
                0,
            ));
            0
        }
        Err(e) => fs_err(e),
    }
}

/// sys_umount - Unmount a filesystem.
/// arg1=mount_path_ptr
/// Returns 0 on success, u32::MAX on failure.
pub fn sys_umount(mount_path_ptr: u64) -> u32 {
    if mount_path_ptr == 0 {
        return u32::MAX;
    }
    let mount_path = resolve_path(unsafe { read_user_str(mount_path_ptr) });
    match crate::fs::vfs::umount_fs(&mount_path) {
        Ok(()) => {
            // Emit volume unmounted event
            crate::ipc::event_bus::system_emit(crate::ipc::event_bus::EventData::new(
                crate::ipc::event_bus::EVT_VOLUME_UNMOUNTED,
                0,
                0,
                0,
                0,
            ));
            0
        }
        Err(e) => fs_err(e),
    }
}

/// Append a decimal u32 to `out`.
fn push_u32(out: &mut String, mut n: u32) {
    if n == 0 {
        out.push('0');
        return;
    }
    let mut digits = [0u8; 10];
    let mut i = 0;
    while n > 0 {
        digits[i] = b'0' + (n % 10) as u8;
        n /= 10;
        i += 1;
    }
    while i > 0 {
        i -= 1;
        out.push(digits[i] as char);
    }
}

/// sys_list_mounts - List all mount points.
/// arg1=buf_ptr: output buffer
/// arg2=buf_len: buffer capacity
/// Returns number of bytes written, or u32::MAX on error.
///
/// Output format: "mount_path\tfs_type\tdev_id\n" for each mount, null-terminated.
/// `dev_id` is the decimal block-device ID (same ID space as SYS_DISK_LIST). For
/// pseudo-mounts without a backing block device (smb, fuse, devfs), it is 0.
/// Optical ISO mounts report u32::MAX; raw installer ISO mounts report the
/// whole-disk block-device ID.
pub fn sys_list_mounts(buf_ptr: u64, buf_len: u32) -> u32 {
    if buf_ptr == 0 || buf_len == 0 {
        return u32::MAX;
    }

    let mounts = crate::fs::vfs::list_mounts();
    let mut output = String::new();
    for (path, fs_type, dev_id) in &mounts {
        output.push_str(path);
        output.push('\t');
        output.push_str(fs_type);
        output.push('\t');
        push_u32(&mut output, *dev_id);
        output.push('\n');
    }

    let bytes = output.as_bytes();
    let to_copy = bytes.len().min(buf_len as usize - 1);
    let mut out = alloc::vec::Vec::with_capacity(to_copy + 1);
    out.extend_from_slice(&bytes[..to_copy]);
    out.push(0); // null-terminate
    if !copy_to_user_bytes(buf_ptr, &out, buf_len as usize) {
        return u32::MAX;
    }
    to_copy as u32
}

/// sys_statfs - Get filesystem statistics for a mount point.
/// arg1=path_ptr (null-terminated string)
/// arg2=unused
/// arg3=buf_ptr (output: 3 x u64 LE: total_bytes, used_bytes, free_bytes = 24 bytes)
/// Returns 0 on success, u32::MAX on error.
pub fn sys_statfs(path_ptr: u64, _path_len: u32, buf_ptr: u64) -> u32 {
    if path_ptr == 0 || buf_ptr == 0 {
        return u32::MAX;
    }

    let path = unsafe { read_user_str(path_ptr) };
    if path.is_empty() {
        return u32::MAX;
    }
    let path = resolve_path(path);

    match crate::fs::vfs::statfs(&path) {
        Some(st) => {
            let mut out = [0u8; 24];
            out[0..8].copy_from_slice(&st.total_bytes.to_le_bytes());
            out[8..16].copy_from_slice(&st.used_bytes.to_le_bytes());
            out[16..24].copy_from_slice(&st.free_bytes.to_le_bytes());
            if !copy_to_user_bytes(buf_ptr, &out, 24) {
                return u32::MAX;
            }
            0
        }
        None => u32::MAX,
    }
}

/// Private signed SMB mount. Request = nonce, IPv4, then four NUL-separated
/// UTF-8 fields and an optional folder suffix. The password is never part
/// of a path or process arguments.
pub fn sys_smb_mount_private(ptr: u64, len: usize, output: u64, capacity: usize) -> u32 {
    use crate::fs::{smbfs::Account, vfs};
    let Some(bytes) = super::helpers::copy_user_bytes(ptr, len, 4096) else {
        return u32::MAX;
    };
    let data = zeroize::Zeroizing::new(bytes);
    if data.len() < 13 {
        return u32::MAX;
    }
    let nonce = u64::from_le_bytes(data[..8].try_into().unwrap());
    let Ok(values) = core::str::from_utf8(&data[12..]) else {
        return u32::MAX;
    };
    let mut fields = values.split('\0');
    let (Some(host), Some(share), Some(login), Some(password), suffix) = (
        fields.next(),
        fields.next(),
        fields.next(),
        fields.next(),
        fields.next(),
    ) else {
        return u32::MAX;
    };
    if suffix == Some("@shares") {
        if output==0 || !(32..=65536).contains(&capacity) || fields.next().is_some()
            || host.is_empty() || host.len()>253 || !host.bytes().all(|c|c.is_ascii_alphanumeric()||matches!(c,b'.'|b'-'))
            || login.len()>512 || password.len()>1024 { return u32::MAX; }
        let (domain,user)=login.split_once('\\').unwrap_or(("",login));
        let ip=[data[8],data[9],data[10],data[11]];
        let device=alloc::format!("//{}.{}.{}.{}/IPC$",ip[0],ip[1],ip[2],ip[3]);
        let account=if login.is_empty(){None}else{Some(Account{host,domain,user,password})};
        let mut smb=match crate::fs::smbfs::SmbFs::connect_as(&device,account){Ok(v)=>v,Err(e)=>return fs_err(e)};
        let result=smb.enumerate_shares();smb.disconnect();
        let names=match result{Ok(v)=>v,Err(e)=>return fs_err(e)};
        let result=names.join("\n");
        if result.len()+1>capacity as usize{return u32::MAX;}
        let mut bytes=result.into_bytes();bytes.push(0);
        return if copy_to_user_bytes(output,&bytes,capacity as usize){bytes.len()as u32}else{u32::MAX};
    }
    // Legacy callers supply only four fields and leave the last two
    // syscall registers unspecified. Never access output for that ABI.
    if let Some(path) = suffix {
        if output == 0 || !(8..=65536).contains(&capacity)
            || fields.next().is_some() || path.len() > 255 || !path.starts_with('/')
            || path.contains(['\\', ':']) || path.chars().any(|c| c.is_control())
            || path[1..].split('/').any(|p| p.is_empty() || p.ends_with(['.', ' ']))
            || host.len() + share.len() + path.len() + 2 > 512
        {
            return u32::MAX;
        }
    }
    let (domain, user) = login.split_once('\\').unwrap_or(("", login));
    if host.is_empty()
        || host.len() > 253
        || !host
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-'))
        || share.is_empty()
        || share.len() > 255
        || share.contains(['/', '\\', ':'])
        || share.ends_with(['.', ' '])
        || share.chars().any(|c| c.is_control())
        || share.eq_ignore_ascii_case("IPC$")
        || user.is_empty()
        || user.contains('\\')
        || login.len() > 512
        || password.is_empty()
        || password.len() > 1024
    {
        return u32::MAX;
    }
    let uid = crate::task::scheduler::current_thread_uid();
    let root = alloc::format!("/Volumes/SMB-private-{uid}-{nonce:016x}");
    let device = alloc::format!(
        "//{}.{}.{}.{}/{}",
        data[8],
        data[9],
        data[10],
        data[11],
        share
    );
    let account = Account {
        host,
        domain,
        user,
        password,
    };
    let mut smb = match crate::fs::smbfs::SmbFs::connect_as(&device, Some(account)) {
        Ok(smb) => smb,
        Err(e) => return fs_err(e),
    };
    if let Some(path) = suffix {
        // Use the namespace server's existing signed transport. A referral
        // is returned as data only, never connected or mounted implicitly.
        match smb.signed_referral(host, share, path) {
            Ok(None) => (),
            Ok(Some(reply)) => {
                smb.disconnect();
                if !copy_to_user_bytes(output, &reply, capacity) {
                    return u32::MAX;
                }
                return reply.len() as u32;
            }
            Err(e) => {
                smb.disconnect();
                return fs_err(e);
            }
        }
    }
    match vfs::mount_private_smb(&root, smb) {
        Ok(()) => {
            crate::ipc::event_bus::system_emit(crate::ipc::event_bus::EventData::new(
                crate::ipc::event_bus::EVT_VOLUME_MOUNTED,
                5,
                0,
                0,
                0,
            ));
            0
        }
        Err(e) => fs_err(e),
    }
}
