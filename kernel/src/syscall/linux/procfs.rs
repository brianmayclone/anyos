use super::*;
#[cfg(target_arch = "x86_64")]
use crate::syscall::macos;
use alloc::fmt::Write;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

/// 0:2 as in the list of mounts, so that `find -xdev` stays out of /proc.
const PROCFS_DEV: u64 = 2;
const LINUX_PROC_AUXV: u16 = 129;
mod fdinfo;

const LINUX_PROC_SELF_LINK: u16 = 130;
const LINUX_PROC_SYS_KERNEL_DIR: u16 = 131;
const LINUX_PROC_OVERFLOWUID: u16 = 132;
const CAP_LAST_CAP: u16 = 164;
const LINUX_PROC_OVERFLOWGID: u16 = 133;
const LINUX_PROC_NS_MNT: u16 = 134;
const LINUX_DEV_FD_LINK: u16 = 135;
pub(super) const LINUX_PROC_PID_ROOT_LINK: u16 = 136;
const LINUX_PROC_PID_CWD: u16 = 167;
const LINUX_PROC_PID_ROOT_TARGET: u16 = 137;
const LINUX_PROC_NET: u16 = 138;
const LINUX_PROC_NET_TCP: u16 = 139;
const LINUX_PROC_NET_TCP6: u16 = 140;
const LINUX_PROC_RANDOM_DIR: u16 = 141;
const LINUX_PROC_BOOT_ID: u16 = 142;
pub(super) const LINUX_PROC_NS_NET: u16 = 143;
const LINUX_PROC_PID_EXE_TARGET: u16 = 144;
const SYS_NET_DIR: u16 = 145;
const SYS_IPV4_DIR: u16 = 146;
pub(super) const IP_FORWARD: u16 = 147;
const FIFO_TARGET: u16 = 163;
pub(super) const OOM_ADJ: u16 = 165;

pub(super) fn write_oom(tid: u32, ptr: u64, len: u64) -> u64 {
    if !(1..=16).contains(&len) { return linux_err(EINVAL); }
    let Some(value) = handlers::helpers::copy_user_bytes(ptr, len as usize, 16) else {
        return linux_err(EFAULT);
    };
    // Some procfs clients include the C terminator in the write count.
    // Embedded NULs and trailing non-numeric data remain invalid.
    let value = value.strip_suffix(&[0]).unwrap_or(&value);
    let Some(score) = core::str::from_utf8(value.trim_ascii()).ok()
        .and_then(|text| text.parse::<i16>().ok())
        .filter(|score| (-1000..=1000).contains(score)) else { return linux_err(EINVAL); };
    if crate::task::scheduler::linux_oom_adjustment(tid, Some(score)).is_none() {
        return linux_err(EPERM);
    }
    len
}

/// Only a thread of the same process may be renamed, as pthread_setname_np does.
fn can_rename(tid: u32) -> bool {
    let leader = |tid| crate::task::scheduler::process_of(tid).map(|p| p.leader);
    tid == crate::task::scheduler::current_tid()
        || leader(tid).is_some_and(|l| leader(crate::task::scheduler::current_tid()) == Some(l))
}

pub(super) fn write_comm(tid: u32, ptr: u64, len: u64) -> u64 {
    if !can_rename(tid) { return linux_err(EINVAL); }
    if len == 0 { return 0; }
    let Some(name) = handlers::helpers::copy_user_bytes(ptr, len.min(15) as usize, 15) else {
        return linux_err(EFAULT);
    };
    let name = name.split(|&c| c == 0 || c == b'\n').next().unwrap_or_default();
    // A cut in the middle of a character leaves the part before it.
    let name = match core::str::from_utf8(name) {
        Ok(name) => name,
        Err(e) => core::str::from_utf8(&name[..e.valid_up_to()]).unwrap_or(""),
    };
    crate::task::scheduler::set_thread_name(tid, name);
    len
}

pub(super) const PING_RANGE: u16 = 166;

fn can_set_ping() -> bool {
    use crate::task::{linux_identity::CAP_NET_ADMIN, scheduler};
    let identity = scheduler::current_linux_identity();
    identity.network.is_some() && identity.scope.is_none() && !identity.sealed()
        && current_linux_id(true) == 0 && identity.root_effective & CAP_NET_ADMIN != 0
}

pub(super) fn write_ping(net: u32, ptr: u64, len: u64) -> u64 {
    if !can_set_ping() || net != netns::current_id() { return linux_err(EPERM); }
    if !(1..=64).contains(&len) { return linux_err(EINVAL); }
    let Some(bytes) = handlers::helpers::copy_user_bytes(ptr, len as usize, 64) else {
        return linux_err(EFAULT);
    };
    let Ok(value) = core::str::from_utf8(&bytes) else { return linux_err(EINVAL); };
    let mut ids = value.split_ascii_whitespace().map(|s| s.parse::<u32>());
    let (Some(Ok(first)), Some(Ok(last)), None) = (ids.next(), ids.next(), ids.next()) else {
        return linux_err(EINVAL);
    };
    if first == u32::MAX || last == u32::MAX { return linux_err(EINVAL); }
    crate::net::namespace::current().set_ping_groups(first, last);
    len
}

fn can_route() -> bool {
    netns::current_id() == 0 && netns::authorized()
        && crate::task::scheduler::current_linux_identity().devices.is_some_and(|m| m.devices.group.root())
}

pub(super) fn write_forwarding(ptr: u64, len: u64) -> u64 {
    // Recheck after setns, privilege changes or descriptor passing.
    if !can_route() { return linux_err(EPERM); }
    if !(1..=16).contains(&len) { return linux_err(EINVAL); }
    let Some(value) = handlers::helpers::copy_user_bytes(ptr, len as usize, 16) else {
        return linux_err(EFAULT);
    };
    let enabled = match value.trim_ascii() {
        b"0" => false,
        b"1" => true,
        _ => return linux_err(EINVAL),
    };
    if !crate::net::namespace::current().set_ipv4_forwarding(enabled) { return linux_err(EPERM); }
    len
}

/// Namespace descriptors refer to nsfs, even when opened through procfs.
pub(super) fn namespace_type(file: u16) -> Option<u64> {
    match file {
        LINUX_PROC_NS_MNT => Some(namespace::CLONE_NEWNS),
        LINUX_PROC_NS_PID => Some(namespace::CLONE_NEWPID),
        LINUX_PROC_NS_USER => Some(namespace::CLONE_NEWUSER),
        LINUX_PROC_NS_NET => Some(netns::CLONE_NEWNET),
        objects::UTS => Some(objects::NEWUTS),
        objects::IPC => Some(objects::NEWIPC),
        _ => None,
    }
}

/// When the computer was started, in seconds since 1970.
fn boot_time() -> u64 {
    let up = crate::syscall::handlers::sys_uptime_ms() as u64;
    crate::time::wall_clock_unix_ms().saturating_sub(up) / 1000
}

/// All Linux processes observe the same UUID for the lifetime of this kernel.
fn boot_id() -> [u8; 16] {
    use crate::sync::spinlock::Spinlock;
    static ID: Spinlock<Option<[u8; 16]>> = Spinlock::new(None);
    if let Some(value) = *ID.lock() {
        return value;
    }
    // Entropy collection can involve a device. Race only on publication.
    let mut value = [0; 16];
    crate::random::fill_random(&mut value);
    value[6] = (value[6] & 0x0f) | 0x40;
    value[8] = (value[8] & 0x3f) | 0x80;
    *ID.lock().get_or_insert(value)
}

// These conventional /dev links target synthetic procfs nodes. An on-disk
// symlink would instead be resolved in the backing filesystem by the VFS.
const DEV_FD_LINKS: [(&str, &str); 4] = [
    ("/dev/fd", "/proc/self/fd"),
    ("/dev/stdin", "/proc/self/fd/0"),
    ("/dev/stdout", "/proc/self/fd/1"),
    ("/dev/stderr", "/proc/self/fd/2"),
];

fn dev_fd_link(path: &str) -> Option<(u32, &'static str)> {
    if !path.starts_with("/dev/") {
        return None;
    }
    DEV_FD_LINKS.iter().enumerate().find_map(|(i, &(alias, target))| {
        (path == alias).then_some((i as u32, target))
    })
}
const PROCFS_INO_BASE: u64 = 0x7000;
const DT_REG: u8 = 8;
const DT_DIR: u8 = 4;
#[cfg(target_arch = "x86_64")]
const DT_CHR: u8 = 2;
const DT_LNK: u8 = 10;
const PROC_FD_PACK_SHIFT: u32 = 16;
const PROC_FD_PACK_MASK: u32 = 0xffff;

struct ProcDirEntry {
    name: String,
    ino: u64,
    dtype: u8,
}

pub(super) fn linux_open_proc_file(abs: &str, file: u16, pid: u32, linux_flags: u64) -> u64 {
    open_proc_file_on(abs, file, pid, linux_flags, mounts::proc_mount_id(abs))
}

fn open_proc_file_on(abs: &str, file: u16, pid: u32, linux_flags: u64, mount: u32) -> u64 {
    if matches!(file, mqueue::ENTRY | mqueue::DIR) { return mqueue::open_entry(abs, file, pid, linux_flags); }
    if devices::mounted(file) { return devices::open(abs, file, pid, linux_flags); }
    #[cfg(target_arch = "x86_64")]
    if file == kvm::FD { return kvm::open(linux_flags); }
    #[cfg(target_arch = "x86_64")]
    if module_dev::owns(file) { return module_dev::open(pid, linux_flags); }
    if loopdev::is_device(file) { return loopdev::open(file, pid, linux_flags); }
    let mut flags = map_open_flags(linux_flags);
    if file == LINUX_DEV_URANDOM {
        // As for every device, creating or truncating it has no effect.
        if linux_flags & 0o300 == 0o300 { return linux_err(EEXIST); }
        if linux_flags & 0o200000 != 0 { return linux_err(ENOTDIR); }
        flags &= !(4 | 8);
    }
    let mapping = matches!(file, LINUX_PROC_UID_MAP | LINUX_PROC_GID_MAP | LINUX_PROC_SETGROUPS | LINUX_DEV_URANDOM);
    if file == OOM_ADJ {
        if linux_flags & 3 == 3 { return linux_err(EINVAL); }
        if linux_flags & 0o300 == 0o300 { return linux_err(EEXIST); }
        if linux_flags & 0o200000 != 0 { return linux_err(ENOTDIR); }
        if linux_flags & opath::O_PATH != 0 { return linux_err(EOPNOTSUPP); }
        if crate::task::scheduler::linux_oom_adjustment(pid, None).is_none() {
            return linux_err(EACCES);
        }
    } else if file == LINUX_PROC_PID_COMM && linux_flags & 3 != 0 && can_rename(pid) {
        if linux_flags & 3 == 3 { return linux_err(EINVAL); }
        if linux_flags & 0o300 == 0o300 { return linux_err(EEXIST); }
        if linux_flags & 0o200000 != 0 { return linux_err(ENOTDIR); }
    } else if matches!(file, IP_FORWARD | PING_RANGE) {
        if linux_flags & 3 != 0 && mounts::readonly_sysctls(abs) { return linux_err(30); }
        // sysctl accepts O_CREAT | O_TRUNC on an existing entry.
        let allowed = if file == PING_RANGE { can_set_ping() } else { can_route() };
        if (linux_flags & 3 != 0 && !allowed) || linux_flags & 3 == 3 {
            return linux_err(EACCES);
        }
        if linux_flags & 0o300 == 0o300 { return linux_err(EEXIST); }
        if linux_flags & 0o200000 != 0 { return linux_err(ENOTDIR); }
        if linux_flags & opath::O_PATH != 0 { return linux_err(EOPNOTSUPP); }
    } else if flags & 4 != 0 || (!mapping && flags & (1 | 8) != 0) || linux_flags & 3 == 3 {
        return linux_err(EACCES);
    }
    // Writable descriptors are bound to the opening namespace, not to
    // whichever namespace the user of a duplicated descriptor is now in.
    let file = if flags & 1 != 0 {
        file | PROC_WRITABLE | if linux_flags & 3 == 1 { PROC_WRITEONLY } else { 0 }
    } else { file };
    if matches!(file, objects::UTS | objects::IPC) && !objects::pin(file, pid) {
        return linux_err(ENOENT);
    }
    if file == LINUX_PROC_NS_NET {
        if let Err(errno) = netns::acquire(pid) {
            return linux_err(errno);
        }
    }
    let fd =
        match crate::task::scheduler::current_fd_alloc(crate::fs::fd_table::FdKind::LinuxProc {
            file,
            pid,
            position: 0,
            mount,
        }) {
            Some(fd) => fd,
            None => {
                release_proc_fd(file, pid);
                return linux_err(EMFILE);
            }
        };
    if (linux_flags & 0o2000000) != 0 {
        crate::task::scheduler::current_fd_set_cloexec(fd, true);
    }
    if super::trace::enabled() {
        crate::serial_verbose_println!("lxe linux open-proc: ok linux='{}' fd={}", abs, fd);
    }
    fd as u64
}

#[cfg(target_arch = "x86_64")]
pub(super) fn anonymous_executable(tid: u32) -> Option<crate::fs::vfs::shm::Executable> {
    use crate::task::scheduler;
    if !scheduler::linux_owns_fds(tid) {
        return None;
    }
    let pd = scheduler::current_thread_page_directory()?;
    let mut image = None;
    crate::memory::vma::edit_maps(pd, |maps| image = maps.executable.clone());
    image
}

#[cfg(target_arch = "x86_64")]
fn open_anonymous_readonly(exe: crate::fs::vfs::shm::Executable, flags: u64) -> u64 {
    use crate::fs::{fd_table::{FdFlags, FdKind}, vfs};
    if flags & 0o200000 != 0 {
        return linux_err(ENOTDIR);
    }
    let global_id = match exe.reopen() {
        Ok(id) => id,
        Err(errno) => return linux_fs_err(errno),
    };
    let bits = FdFlags { cloexec: flags & 0o2000000 != 0, nonblock: flags & 0o4000 != 0 };
    match crate::task::scheduler::current_fd_alloc_flags(FdKind::File { global_id }, bits) {
        Some(fd) => fd as u64,
        None => {
            vfs::decref(global_id);
            linux_err(EMFILE)
        }
    }
}

/// Open the file behind a descriptor once more. None for what is not a file.
#[cfg(target_arch = "x86_64")]
fn reopen_file(global_id: u32, linux_flags: u64) -> Option<u64> {
    use crate::fs::{fd_table::{FdFlags, FdKind}, file::FileFlags, vfs};
    let access = linux_flags & 3;
    let flags = FileFlags {
        read: access != 1,
        write: access != 0,
        append: linux_flags & 0o2000 != 0,
        create: false,
        truncate: linux_flags & 0o1000 != 0 && access != 0,
        sync: linux_flags & 0o10000 != 0,
    };
    if linux_flags & 0o200000 != 0 {
        return None;
    }
    let new = match vfs::ofd::reopen(global_id, flags)? {
        Ok(new) => new,
        Err(crate::fs::vfs::FsError::PermissionDenied) => {
            // More than the descriptor allows: only by name, as for any
            // other program, and only inside of the own root.
            let path = vfs::get_fd_path(global_id).ok().filter(|p| linux_path_under_rootfs(&current_linux_rootfs(), p));
            let Some(path) = path else { return Some(linux_err(EACCES)) };
            return Some(linux_open_linux_path(&linux_strip_rootfs(&path), linux_flags & !0o100, 0));
        }
        Err(error) => return Some(linux_fs_err(error)),
    };
    let bits = FdFlags { cloexec: linux_flags & 0o2000000 != 0, nonblock: linux_flags & 0o4000 != 0 };
    Some(match crate::task::scheduler::current_fd_alloc_flags(FdKind::File { global_id: new }, bits) {
        Some(fd) => fd as u64,
        None => {
            vfs::decref(new);
            linux_err(EMFILE)
        }
    })
}

#[cfg(target_arch = "x86_64")]
fn stat_anonymous_exe(exe: crate::fs::vfs::shm::Executable, ptr: u64, extended: bool) -> u64 {
    let size = exe.file.data.lock().object.size;
    let write = if extended { write_linux_statx } else { write_linux_stat };
    write(ptr, crate::fs::vfs::shm::DEVICE as u64, exe.file.ino, 0, size,
          handlers::sys_getuid(), handlers::sys_getgid(), linux_visible_mode(0, exe.mode as u32), 0);
    0
}

/// Use the loader's executable name, never argv[0]. Resolve it through
/// the caller's LXE root and mount table, just like a self-exec.
pub(super) fn executable_path(tid: u32) -> Result<String, i32> {
    use crate::task::scheduler;
    if !scheduler::linux_owns_fds(tid) {
        return Err(EACCES);
    }
    let exe = scheduler::thread_linux_exe(tid).ok_or(ENOENT)?;
    if !exe.starts_with('/') {
        return Err(ENOENT);
    }
    let path = crate::fs::path::normalize(&exe);
    if linux_path_under_rootfs("/proc", &mounts::pseudo(&path)) {
        return Err(ENOENT);
    }
    Ok(path)
}

pub(super) fn linux_open_proc_fd_entry(
    abs: &str,
    file: u16,
    packed: u32,
    linux_flags: u64,
) -> Option<u64> {
    const O_NOFOLLOW: u64 = 0o400000;
    if matches!(file, LINUX_PROC_PID_ROOT_LINK | LINUX_PROC_PID_EXE) {
        if linux_flags & 0xc0 == 0xc0 {
            return Some(linux_err(EEXIST));
        }
        if linux_flags & O_NOFOLLOW == 0 {
            if file == LINUX_PROC_PID_EXE {
                // Never create, overwrite or truncate through an exe link.
                if linux_flags & opath::O_PATH == 0 && linux_flags & (3 | 0o100 | 0o1000) != 0 {
                    return Some(linux_err(EACCES));
                }
                #[cfg(target_arch = "x86_64")]
                if let Some(exe) = anonymous_executable(packed) {
                    return Some(open_anonymous_readonly(exe, linux_flags));
                }
                return Some(match executable_path(packed) {
                    Ok(path) => linux_open_linux_path(&path, linux_flags, 0),
                    Err(errno) => linux_err(errno),
                });
            }
            // Return a real directory description of this LXE root. All
            // later *at calls retain the normal mount and rootfs checks.
            return Some(linux_open_linux_path("/", linux_flags, 0));
        }
        if linux_flags & opath::O_PATH == 0 {
            return Some(linux_err(ELOOP));
        }
        if linux_flags & 0o200000 != 0 {
            return Some(linux_err(ENOTDIR));
        }
        return None; // O_PATH | O_NOFOLLOW holds the link itself.
    }
    if linux_flags & O_NOFOLLOW != 0 && (file == LINUX_PROC_PID_FD_ENTRY || dev_fd_link(abs).is_some()) {
        return Some(linux_err(ELOOP));
    }
    if file != LINUX_PROC_PID_FD_ENTRY {
        return None;
    }

    let flags = map_open_flags(linux_flags);
    if linux_flags & 0xc0 == 0xc0 { // O_CREAT | O_EXCL
        return Some(linux_err(EEXIST));
    }

    let (target_pid, target_fd) = unpack_proc_fd(packed);
    if !crate::task::scheduler::linux_owns_fds(target_pid) {
        return Some(linux_err(EACCES));
    }
    let entry = match crate::task::scheduler::thread_fd_get(target_pid, target_fd) {
        Some(entry) if !matches!(entry.kind, crate::fs::fd_table::FdKind::None) => entry,
        _ => return Some(linux_err(ENOENT)),
    };

    // A new description, also for Chromium, which opens shared memory for
    // reading before it passes it to a renderer. A dup would keep the write
    // access and share the position.
    #[cfg(target_arch = "x86_64")]
    if let crate::fs::fd_table::FdKind::File { global_id } = entry.kind {
        if linux_flags & opath::O_PATH == 0 {
            if let Some(result) = reopen_file(global_id, linux_flags) {
                return Some(result);
            }
        }
    }

    // Shell redirections use O_CREAT and O_TRUNC even for an existing
    // output pipe or terminal. Neither flag changes these endpoints.
    use crate::fs::fd_table::FdKind;
    let output = matches!(entry.kind, FdKind::PipeWrite { .. } | FdKind::PipeReadWrite { .. } | FdKind::PtySlave { .. } | FdKind::Tty);
    if flags & (4 | 8) != 0 && !(output && linux_flags & 3 == 1) {
        return Some(linux_err(EACCES));
    }
    // A data open through an O_PATH handle needs a real, independent
    // description. Duplicating the handle breaks both read and readdir.
    if let FdKind::LinuxPath { id } = entry.kind {
        if linux_flags & opath::O_PATH == 0 {
            if let Some(result) = opath::reopen_fifo(id, linux_flags) { return Some(result); }
        }
        if linux_flags & (opath::O_PATH | 3) == 0 {
            let native = match opath::attached_path(id, linux_flags & 0o200000 != 0) {
                Ok(native) => native,
                Err(errno) => return Some(linux_err(errno)),
            };
            if !linux_path_under_rootfs(&current_linux_rootfs(), &native) {
                return Some(linux_err(EACCES));
            }
            // A followed link was resolved when the handle was opened.
            // Never follow a final symlink held with O_PATH | O_NOFOLLOW.
            let path = linux_strip_rootfs(&native);
            return Some(linux_open_linux_path(&path, linux_flags | O_NOFOLLOW, 0));
        }
    }
    procfd_incref_kind(entry.kind);
    let fd = match crate::task::scheduler::current_fd_alloc(entry.kind) {
        Some(fd) => fd,
        None => {
            procfd_decref_kind(entry.kind);
            return Some(linux_err(EMFILE));
        }
    };
    if (flags & 0x10) != 0 {
        crate::task::scheduler::current_fd_set_cloexec(fd, true);
    }
    if entry.flags.nonblock {
        crate::task::scheduler::current_fd_set_nonblock(fd, true);
    }

    crate::serial_verbose_println!(
        "lxe linux open-proc-fd: ok linux='{}' target_pid={} target_fd={} fd={}",
        abs,
        target_pid,
        target_fd,
        fd
    );
    Some(fd as u64)
}

pub(super) fn linux_read_proc_file(
    fd: u32,
    file: u16,
    pid: u32,
    position: u32,
    buf_ptr: u64,
    len: u32,
) -> u64 {
    if file & PROC_WRITEONLY != 0 || matches!(file, LINUX_PROC_PID_ROOT_LINK | LINUX_PROC_PID_EXE) {
        return linux_err(EBADF);
    }
    let file = file & !PROC_WRITABLE;
    if namespace_type(file).is_some() {
        return linux_err(EINVAL);
    }
    if linux_proc_is_dir(file) {
        return linux_err(EISDIR);
    }
    if file == LINUX_DEV_URANDOM {
        return read_memory_device(pid, buf_ptr, len as u64);
    }
    let copied = linux_copy_proc_content(file, pid, position, buf_ptr, len);
    if (copied as i64) < 0 {
        return copied;
    }
    let next = position.saturating_add(copied as u32);
    if !crate::task::scheduler::current_fd_set_linux_proc_position(fd, next) {
        return linux_err(EBADF);
    }
    copied
}

pub(super) fn linux_copy_proc_content(
    file: u16,
    pid: u32,
    offset: u32,
    buf_ptr: u64,
    len: u32,
) -> u64 {
    if file == mqueue::FD && !mqueue::readable(pid) { return linux_err(EBADF); }
    #[cfg(target_arch = "x86_64")]
    if file == kvm::FD || module_dev::owns(file) { return linux_err(EINVAL); }
    if loopdev::is_device(file) { return loopdev::read(file, pid, offset, buf_ptr, len); }
    if file & PROC_WRITEONLY != 0 || matches!(file, LINUX_PROC_PID_ROOT_LINK | LINUX_PROC_PID_EXE) {
        return linux_err(EBADF);
    }
    let file = file & !PROC_WRITABLE;
    if namespace_type(file).is_some() {
        return linux_err(EINVAL);
    }
    if linux_proc_is_dir(file) {
        return linux_err(EISDIR);
    }
    if len == 0 {
        return 0;
    }
    if buf_ptr == 0 {
        return linux_err(EFAULT);
    }
    let content = linux_proc_content(file, pid);
    let start = offset as usize;
    if start >= content.len() {
        return 0;
    }
    let count = (content.len() - start).min(len as usize);
    if !super::handlers::helpers::copy_to_user_bytes(buf_ptr, &content[start..start + count], count)
    {
        return linux_err(EFAULT);
    }
    count as u64
}

pub(super) fn linux_proc_file_id(path: &str) -> Option<u16> {
    linux_proc_node(path).map(|(file, _)| file)
}

pub(super) fn linux_proc_node(path: &str) -> Option<(u16, u32)> {
    visible_proc_node(&mounts::pseudo(path))
}

/// A suffix of /proc/self/root is relative to the calling task's own
/// root, including after pivot_root. Never substitute a backing VFS path.
/// Strip before resolving '..' so it cannot climb back into procfs.
pub(super) fn follow_proc_root(mut path: &str) -> &str {
    const LINK: &str = "/root";
    while let Some((index, _)) = path.match_indices("/root/").find(|(i, _)| {
        linux_proc_file_id(&path[..i + LINK.len()]) == Some(LINUX_PROC_PID_ROOT_LINK)
    }) {
        path = &path[index + LINK.len()..];
    }
    path
}

/// Follow a procfd magic link using the owned description, never its
/// printable readlink text. O_PATH descriptors still reject direct fchmod.
pub(super) fn chmod_descriptor(path: &str, mode: u64) -> Option<u64> {
    use crate::{fs::{fd_table::FdKind, vfs}, task::scheduler};
    let (LINUX_PROC_PID_FD_ENTRY, packed) = linux_proc_node(path)? else { return None };
    let (pid, fd) = unpack_proc_fd(packed);
    if !scheduler::linux_owns_fds(pid) {
        return Some(linux_err(EACCES));
    }
    let Some(entry) = scheduler::thread_fd_get(pid, fd) else {
        return Some(linux_err(ENOENT));
    };
    Some(match entry.kind {
        FdKind::LinuxPath { id } => opath::chmod(id, mode),
        FdKind::File { global_id } if vfs::try_incref(global_id) => {
            let result = if scheduler::thread_fd_get(pid, fd).is_some_and(|e| e.kind == entry.kind) {
                fs::chmod_file(global_id, mode)
            } else {
                linux_err(ENOENT)
            };
            vfs::decref(global_id);
            result
        }
        FdKind::File { .. } | FdKind::None => linux_err(ENOENT),
        _ => linux_err(EOPNOTSUPP),
    })
}

/// Follow only the caller's own descriptor. A private tmpfs inode has
/// immutable ownership, so requests to change either field must fail.
pub(super) fn chown_descriptor(path: &str, uid: u32, gid: u32, follow: bool) -> Option<u64> {
    use crate::{fs::{fd_table::FdKind, vfs::tmpfs}, task::scheduler};
    let (LINUX_PROC_PID_FD_ENTRY, packed) = linux_proc_node(path)? else { return None };
    let (pid, fd) = unpack_proc_fd(packed);
    if !follow || !scheduler::linux_owns_fds(pid) { return Some(linux_err(EACCES)); }
    let Some(entry) = scheduler::thread_fd_get(pid, fd) else { return Some(linux_err(ENOENT)); };
    let Some((node, readonly)) = (match entry.kind {
        FdKind::LinuxPath { id } => opath::ram(id),
        FdKind::File { global_id } => tmpfs::get(global_id)
            .map(|file| (alloc::sync::Arc::clone(&file.node), file.node.readonly())),
        _ => None,
    }) else { return Some(linux_err(EOPNOTSUPP)); };
    if !scheduler::thread_fd_get(pid, fd).is_some_and(|e| e.kind == entry.kind) {
        return Some(linux_err(ENOENT));
    }
    if readonly || node.quota.sysfs || node.quota.squashfs { return Some(linux_err(30)); }
    let st = node.stat();
    let caller = scheduler::current_thread_uid();
    if (caller != 0 && caller != st.uid)
        || (uid != u32::MAX && uid != st.uid as u32)
        || (gid != u32::MAX && gid != st.gid as u32)
    {
        return Some(linux_err(EPERM));
    }
    Some(0)
}

/// Resolve an intermediate procfd as a directory, never by interpreting
/// the printable readlink target. Only our own Linux descriptor table can
/// supply a directory, and it must still be attached under this LXE root.
pub(super) fn proc_directory_suffix(path: &str) -> Result<Option<String>, i32> {
    use crate::task::scheduler;
    for (index, _) in path.match_indices("/cwd/") {
        if let Some(cwd) = cwd_target(&crate::fs::path::normalize(&path[..index + 4])) {
            return Ok(Some(crate::fs::path::normalize(&format!("{cwd}/{}", &path[index + 5..]))));
        }
    }
    for (index, _) in path.match_indices("/fd/") {
        let Some((number, suffix)) = path[index + 4..].split_once('/') else { continue };
        let parent = crate::fs::path::normalize(&path[..index + 3]);
        let Some((LINUX_PROC_PID_FD_DIR, pid)) = linux_proc_node(&parent) else { continue };
        if !scheduler::linux_owns_fds(pid) || !number.bytes().all(|b| b.is_ascii_digit()) {
            return Err(ENOENT);
        }
        let fd = number.parse::<u32>().map_err(|_| ENOENT)?;
        let base = proc_directory_path(pid, fd)?;
        return Ok(Some(crate::fs::path::normalize(&format!("{base}/{suffix}"))));
    }
    Ok(None)
}

/// Where /proc/PID/cwd itself leads, for calls that follow the last link.
pub(super) fn cwd_target(path: &str) -> Option<String> {
    if !path.ends_with("/cwd") { return None; }
    let (LINUX_PROC_PID_CWD, pid) = linux_proc_node(path)? else { return None };
    crate::task::scheduler::linux_visible_cwd(pid).filter(|cwd| cwd.starts_with('/'))
}

/// Make a directory of /proc the current one. Children take the directory
/// along, so /proc/self has to become the one of this process. None for
/// everything that is no such directory.
pub(super) fn enter_directory(path: &str) -> Option<u64> {
    let (file, _) = linux_proc_node(path)?;
    if !linux_proc_is_dir(file) { return None; }
    let refused = proc_access(path, file, 1);
    if refused != 0 { return Some(refused); }
    let path = trim_proc_path(path);
    Some(match path.strip_prefix("/proc/self") {
        Some(rest) if rest.is_empty() || rest.starts_with('/') =>
            mounts::set_cwd(&format!("/proc/{}{rest}", self_link_target())),
        _ => mounts::set_cwd(path),
    })
}

fn proc_directory_path(pid: u32, fd: u32) -> Result<String, i32> {
    use crate::{fs::fd_table::FdKind, fs::file::FileType, task::scheduler};
    let entry = scheduler::thread_fd_get(pid, fd).ok_or(ENOENT)?;
    let native = match entry.kind {
        FdKind::File { global_id } => {
            use crate::fs::vfs;
            // A concurrent close can recycle the global slot. Pin it
            // and recheck the caller's entry before resolving the name.
            if !vfs::try_incref(global_id) {
                return Err(ENOENT);
            }
            let result = (|| {
                if !scheduler::thread_fd_get(pid, fd).is_some_and(|e| e.kind == entry.kind) {
                    return Err(ENOENT);
                }
                if vfs::fstat(global_id).map_err(fs_errno)?.0 != FileType::Directory {
                    return Err(ENOTDIR);
                }
                vfs::get_fd_path(global_id).map_err(fs_errno)
            })();
            vfs::decref(global_id);
            result?
        }
        FdKind::LinuxPath { id } => opath::directory(id)?,
        FdKind::None => return Err(ENOENT),
        _ => return Err(ENOTDIR),
    };
    if !linux_path_under_rootfs(&current_linux_rootfs(), &native) {
        return Err(EACCES);
    }
    Ok(linux_strip_rootfs(&native))
}

pub(super) fn visible_proc_node(path: &str) -> Option<(u16, u32)> {
    if crate::task::confinement::hides(path) { return None; }
    #[cfg(target_arch = "x86_64")]
    if let Some(node) = module_dev::lookup(path) { return Some(node); }
    #[cfg(target_arch = "x86_64")]
    if path == "/dev/kvm" && kvm::available() { return Some((kvm::FD, 0)); }
    if let Some(file) = loopdev::number(path) { return Some((file, loopdev::namespace()?)); }
    let path = trim_proc_path(path);
    if path.starts_with(mqueue::PREFIX) { return mqueue::lookup(path); }
    if path.starts_with(devices::MOUNT) { return devices::lookup(path); }
    #[cfg(target_arch = "x86_64")]
    if macos::is_resolver(path) { return Some((macos::RESOLVER, 0)); }
    if path == "/proc/cgroups" { return Some((devices::CONTROLLERS, 0)); }
    if path.starts_with("/dev/fd/") {
        // Share numeric validation and the caller's own descriptor table.
        return linux_proc_self_node(&path["/dev/".len()..]);
    }
    let path = dev_fd_link(path).map_or(path, |(_, target)| target);
    if let Some(minor) = memory_device(path) {
        return Some((LINUX_DEV_URANDOM, minor));
    }
    if path == "/proc" {
        return Some((LINUX_PROC_ROOT_DIR, 0));
    }
    if !path.starts_with("/proc/") {
        return mounts::network_target(path).map(|id| (LINUX_PROC_NS_NET, id));
    }
    let rest = path.strip_prefix("/proc/")?;
    match rest {
        "net" | "self/net" => Some((LINUX_PROC_NET, 0)),
        "net/tcp" | "self/net/tcp" => Some((LINUX_PROC_NET_TCP, 0)),
        "net/tcp6" | "self/net/tcp6" => Some((LINUX_PROC_NET_TCP6, 0)),
        "filesystems" => Some((LINUX_PROC_FILESYSTEMS, 0)),
        "mounts" => Some((LINUX_PROC_MOUNTS, 0)),
        "partitions" => Some((LINUX_PROC_PARTITIONS, 0)),
        "stat" => Some((LINUX_PROC_STAT, 0)),
        "uptime" => Some((LINUX_PROC_UPTIME, 0)),
        "meminfo" => Some((LINUX_PROC_MEMINFO, 0)),
        "cpuinfo" => Some((LINUX_PROC_CPUINFO, 0)),
        "loadavg" => Some((LINUX_PROC_LOADAVG, 0)),
        "version" => Some((LINUX_PROC_VERSION, 0)),
        "sys" => Some((LINUX_PROC_SYS_DIR, 0)),
        "sys/net" => Some((SYS_NET_DIR, 0)),
        "sys/net/ipv4" => Some((SYS_IPV4_DIR, 0)),
        "sys/net/ipv4/ping_group_range" => Some((PING_RANGE, netns::current_id())),
        "sys/net/ipv4/ip_forward" => Some((IP_FORWARD, 0)),
        "sys/kernel" => Some((LINUX_PROC_SYS_KERNEL_DIR, 0)),
        "sys/kernel/random" => Some((LINUX_PROC_RANDOM_DIR, 0)),
        "sys/kernel/random/boot_id" => Some((LINUX_PROC_BOOT_ID, 0)),
        "sys/kernel/cap_last_cap" => Some((CAP_LAST_CAP, 0)),
        "sys/kernel/overflowuid" => Some((LINUX_PROC_OVERFLOWUID, 0)),
        "sys/kernel/overflowgid" => Some((LINUX_PROC_OVERFLOWGID, 0)),
        "sys/fs/inotify/max_user_watches" => Some((LINUX_PROC_WATCHES, 0)),
        "sys/crypto" => Some((LINUX_PROC_SYS_CRYPTO_DIR, 0)),
        "sys/crypto/fips_enabled" => Some((LINUX_PROC_FIPS_ENABLED, 0)),
        "self" => Some((LINUX_PROC_SELF_DIR, crate::task::scheduler::current_tid())),
        _ => {
            if let Some(tail) = rest.strip_prefix("self/") {
                return linux_proc_self_node(tail);
            }
            let (local, tail) = split_pid(rest)?;
            let pid = crate::task::scheduler::linux_pid_native(local)?;
            if !crate::task::scheduler::thread_exists(pid) {
                return None;
            }
            linux_proc_pid_node(pid, tail)
        }
    }
}

// Most operations follow /proc/self to the process directory. Keep the
// symlink itself visible to lstat and statx(AT_SYMLINK_NOFOLLOW).
pub(super) fn linux_proc_stat_node(path: &str, nofollow: bool) -> Option<(u16, u32)> {
    let visible = mounts::pseudo(path);
    let path = visible.as_ref();
    if nofollow {
        if let Some((index, _)) = dev_fd_link(path) {
            return Some((LINUX_DEV_FD_LINK, index));
        }
    }
    if nofollow && path == "/proc/self" {
        return Some((LINUX_PROC_SELF_LINK, 0));
    }
    match visible_proc_node(path) {
        Some((LINUX_PROC_PID_EXE, pid)) if !nofollow => Some((LINUX_PROC_PID_EXE_TARGET, pid)),
        Some((LINUX_PROC_PID_ROOT_LINK, pid)) if !nofollow => Some((LINUX_PROC_PID_ROOT_TARGET, pid)),
        Some((LINUX_PROC_PID_FD_ENTRY, packed)) if !nofollow && proc_fifo_info(packed).is_some() => {
            Some((FIFO_TARGET, packed))
        }
        Some((LINUX_PROC_PID_FD_ENTRY, packed)) if !nofollow && proc_socket_inode(packed).is_some() => {
            Some((LINUX_PROC_PID_SOCKET_TARGET, packed))
        }
        node => node,
    }
}

fn self_link_target() -> String {
    use crate::task::scheduler;
    format!("{}", scheduler::linux_pid_visible(scheduler::linux_process_id()))
}

pub(super) fn linux_proc_at_path(dirfd: i32, raw_path: &str) -> Option<Result<String, i32>> {
    if dirfd == LINUX_AT_FDCWD || raw_path.starts_with('/') {
        return None;
    }
    let entry = crate::task::scheduler::current_fd_get(dirfd as u32)?;
    let crate::fs::fd_table::FdKind::LinuxProc { file, pid, mount, .. } = entry.kind else {
        // A path rooted at an ordinary directory may cross into a proc
        // mount, for example openat(old_root_fd, "proc", O_PATH). Only
        // redirect paths visible in the caller's current mount namespace.
        if mounts::current().is_none() && !raw_path.split('/').any(|name| matches!(name, "proc" | "devices" | "cgroup")) {
            return None;
        }
        let tid = crate::task::scheduler::current_tid();
        let base = proc_directory_path(tid, dirfd as u32).ok()?;
        let path = crate::fs::path::normalize(&format!("{base}/{raw_path}"));
        // The cgroup root is a real tmpfs directory. Only its controller
        // children are synthetic, so preserve normal dirfd lookup at the root.
        let visible = mounts::pseudo(&path);
        if !linux_path_under_rootfs("/proc", &visible) && !visible.starts_with(mqueue::PREFIX)
            && (visible == devices::MOUNT || !linux_path_under_rootfs(devices::MOUNT, &visible)) {
            return None;
        }
        return Some(linux_lookup_path(&path));
    };
    if !linux_proc_is_dir(file) {
        return Some(Err(ENOTDIR));
    }
    if file == LINUX_PROC_PID_FD_DIR && !crate::task::scheduler::linux_proc_fd_visible(pid, None) {
        return Some(Err(EACCES));
    }
    let Some(base) = linux_proc_fd_path(file, pid) else {
        return Some(Err(EBADF));
    };
    let Some(base) = mounts::proc_alias(mount, base) else {
        return Some(Err(ENOENT));
    };
    let path = format!("{}/{}", base, raw_path);
    Some(linux_lookup_path(&path))
}

/// Open a file below a directory of a proc mount that is no longer part of
/// the tree. The descriptor keeps that mount alive. Only plain entries and
/// the directories of processes can be reached, so no link leads into the
/// current tree.
pub(super) fn open_detached(dirfd: i32, raw_path: &str, linux_flags: u64) -> Option<u64> {
    let crate::fs::fd_table::FdKind::LinuxProc { file, pid, mount, .. } =
        crate::task::scheduler::current_fd_get(dirfd as u32)?.kind
    else {
        return None;
    };
    const DIRECTORIES: [u16; 3] = [LINUX_PROC_SELF_DIR, LINUX_PROC_PID_DIR, LINUX_PROC_THREAD_DIR];
    if (file != LINUX_PROC_ROOT_DIR && !DIRECTORIES.contains(&file)) || !mounts::proc_detached(mount)
        || raw_path.split('/').any(|part| part == "..")
    {
        return None;
    }
    let path = crate::fs::path::normalize(&format!("{}/{raw_path}", linux_proc_fd_path(file, pid)?));
    let (file, pid) = visible_proc_node(&path)?;
    // Write protection of sysctls is a property of the visible mount.
    if (linux_proc_is_dir(file) && !DIRECTORIES.contains(&file)) || proc_is_link(file)
        || matches!(file, PING_RANGE | IP_FORWARD)
    {
        return None;
    }
    Some(open_proc_file_on(&path, file, pid, linux_flags, mount))
}

/// Keep access probes consistent with procfs open and stat. In particular
/// /proc/sys is a non-writable directory, including for namespace root.
pub(super) fn proc_access(path: &str, file: u16, mode: u64) -> u64 {
    if matches!(file, mqueue::ENTRY | mqueue::DIR) { return mqueue::access(path, mode); }
    if devices::mounted(file) && mode & 2 != 0 && mounts::proc_mount_id(path) != 0 {
        return linux_err(30); // EROFS
    }
    if mode & 2 != 0 && matches!(file, PING_RANGE | IP_FORWARD) && mounts::readonly_sysctls(path) {
        return linux_err(30);
    }
    let renames = file == LINUX_PROC_PID_COMM && visible_proc_node(path).is_some_and(|(_, tid)| can_rename(tid));
    if file == OOM_ADJ || renames {
        return if mode & 1 == 0 { 0 } else { linux_err(EACCES) };
    }
    if file == PING_RANGE {
        return if mode & 1 == 0 && (mode & 2 == 0 || can_set_ping()) { 0 } else { linux_err(EACCES) };
    }
    if file == IP_FORWARD {
        return if mode & 1 == 0 && (mode & 2 == 0 || can_route()) { 0 } else { linux_err(EACCES) };
    }
    if devices::mounted(file) { return devices::access(file, mode); }
    #[cfg(target_arch = "x86_64")]
    if file == kvm::FD { return kvm::access(mode); }
    #[cfg(target_arch = "x86_64")]
    if module_dev::owns(file) { return module_dev::access(path, mode); }
    if loopdev::is_device(file) { return if mode & 1 == 0 { 0 } else { linux_err(EACCES) }; }
    let mapping = matches!(file, LINUX_PROC_UID_MAP | LINUX_PROC_GID_MAP | LINUX_PROC_SETGROUPS | LINUX_DEV_URANDOM);
    if mode & 2 != 0 && !mapping && !proc_is_link(file) {
        return linux_err(EACCES);
    }
    if mode & 1 != 0 && !linux_proc_is_dir(file) && !proc_is_link(file) {
        return linux_err(EACCES);
    }
    0
}

const MEMORY_DEVICES: [(&str, u32); 3] = [("/dev/full", 7), ("/dev/random", 8), ("/dev/urandom", 9)];

fn memory_device(path: &str) -> Option<u32> {
    MEMORY_DEVICES.iter().find(|d| d.0 == path).map(|d| d.1)
}

pub(super) fn read_memory_device(minor: u32, ptr: u64, len: u64) -> u64 {
    if minor != 7 { return linux_getrandom(ptr, len); }
    let len = len.min(0x7fff_f000);
    let mut done = 0;
    while done < len {
        let part = (len - done).min(4096);
        if !handlers::helpers::copy_to_user_bytes(ptr + done, &[0; 4096][..part as usize], 4096) {
            return if done == 0 { linux_err(EFAULT) } else { done };
        }
        done += part;
    }
    len
}

/// Programs may stir the random devices. /dev/full has no space.
pub(super) fn write_memory_device(minor: u32, ptr: u64, len: u64) -> u64 {
    if len == 0 { return 0; }
    if minor == 7 { return linux_err(28); } // ENOSPC
    if !handlers::helpers::is_user_range_accessible(ptr, len) { return linux_err(EFAULT); }
    len
}

pub(super) fn linux_proc_fd_path(file: u16, pid: u32) -> Option<String> {
    if file & !(PROC_WRITABLE | PROC_WRITEONLY) == LINUX_DEV_URANDOM {
        return MEMORY_DEVICES.iter().find(|d| d.1 == pid).map(|d| String::from(d.0));
    }
    if matches!(file, mqueue::FD | mqueue::DIR) { return mqueue::path(file, pid); }
    if devices::mounted(file) { return devices::path(file & !(PROC_WRITABLE | PROC_WRITEONLY), pid); }
    #[cfg(target_arch = "x86_64")]
    if file == kvm::FD { return Some(String::from("/dev/kvm")); }
    #[cfg(target_arch = "x86_64")]
    if module_dev::owns(file) { return Some(module_dev::path(file, pid)); }
    if loopdev::is_device(file) { return Some(loopdev::path(file)); }
    match file {
        LINUX_PROC_ROOT_DIR => Some(String::from("/proc")),
        #[cfg(target_arch = "x86_64")]
        macos::RESOLVER => Some(String::from("/etc/resolv.conf")),
        LINUX_PROC_NET => Some(String::from("/proc/net")),
        LINUX_PROC_NET_TCP => Some(String::from("/proc/net/tcp")),
        LINUX_PROC_NET_TCP6 => Some(String::from("/proc/net/tcp6")),
        LINUX_PROC_SELF_DIR => Some(String::from("/proc/self")),
        LINUX_PROC_PID_DIR => Some(format!("/proc/{}", crate::task::scheduler::linux_pid_translate(pid, false)?)),
        LINUX_PROC_THREAD_DIR => {
            use crate::task::scheduler::{linux_pid_translate, process_of};
            let leader = process_of(pid)?.leader;
            Some(format!("/proc/{}/task/{}", linux_pid_translate(leader, false)?, linux_pid_translate(pid, false)?))
        }
        LINUX_PROC_TASK => Some(format!("/proc/{}/task", pid)),
        LINUX_PROC_MAPS => Some(format!("/proc/{}/maps", pid)),
        LINUX_PROC_AUXV => Some(format!("/proc/{}/auxv", pid)),
        LINUX_PROC_PID_NS => Some(format!("/proc/{}/ns", pid)),
        fdinfo::DIR if crate::task::scheduler::linux_owns_fds(pid) => Some(String::from("/proc/self/fdinfo")),
        LINUX_PROC_PID_FD_DIR => {
            if pid == crate::task::scheduler::current_tid() {
                Some(String::from("/proc/self/fd"))
            } else {
                Some(format!("/proc/{}/fd", crate::task::scheduler::linux_pid_translate(pid, false)?))
            }
        }
        LINUX_PROC_SYS_DIR => Some(String::from("/proc/sys")),
        SYS_NET_DIR => Some(String::from("/proc/sys/net")),
        SYS_IPV4_DIR => Some(String::from("/proc/sys/net/ipv4")),
        OOM_ADJ => Some(format!("/proc/{}/oom_score_adj", crate::task::scheduler::linux_pid_translate(pid, false)?)),
        PING_RANGE => Some(String::from("/proc/sys/net/ipv4/ping_group_range")),
        IP_FORWARD => Some(String::from("/proc/sys/net/ipv4/ip_forward")),
        LINUX_PROC_SYS_KERNEL_DIR => Some(String::from("/proc/sys/kernel")),
        LINUX_PROC_RANDOM_DIR => Some(String::from("/proc/sys/kernel/random")),
        LINUX_PROC_BOOT_ID => Some(String::from("/proc/sys/kernel/random/boot_id")),
        LINUX_PROC_SYS_CRYPTO_DIR => Some(String::from("/proc/sys/crypto")),
        LINUX_PROC_PID_FD_ENTRY => {
            let (target_pid, fd) = unpack_proc_fd(pid);
            if target_pid == crate::task::scheduler::current_tid() {
                Some(format!("/proc/self/fd/{}", fd))
            } else {
                let local = crate::task::scheduler::linux_pid_translate(target_pid, false)?;
                Some(format!("/proc/{}/fd/{}", local, fd))
            }
        }
        _ => None,
    }
}

pub(super) fn linux_proc_is_dir(file: u16) -> bool {
    if file == mqueue::DIR { return true; }
    #[cfg(target_arch = "x86_64")]
    if file == module_dev::DIR { return true; }
    if devices::mounted(file) { return file & !(PROC_WRITABLE | PROC_WRITEONLY) == devices::DIR; }
    matches!(
        file,
        LINUX_PROC_ROOT_DIR
            | LINUX_PROC_NET
            | LINUX_PROC_SELF_DIR
            | LINUX_PROC_PID_DIR
            | LINUX_PROC_THREAD_DIR
            | LINUX_PROC_TASK
            | LINUX_PROC_PID_NS
            | fdinfo::DIR
            | LINUX_PROC_PID_FD_DIR
            | SYS_NET_DIR | SYS_IPV4_DIR
            | LINUX_PROC_SYS_DIR
            | LINUX_PROC_SYS_KERNEL_DIR
            | LINUX_PROC_RANDOM_DIR
            | LINUX_PROC_SYS_CRYPTO_DIR
    )
}

pub(super) fn linux_proc_content_len(file: u16, pid: u32) -> u64 {
    if devices::mounted(file) || matches!(file, devices::CONTROLLERS | devices::MEMBERSHIP) { return 0; }
    if loopdev::is_device(file) { return loopdev::len(file, pid); }
    if file == LINUX_PROC_PID_ROOT_LINK {
        return 1;
    }
    if file == LINUX_PROC_PID_CWD { return 0; }
    if file == LINUX_DEV_FD_LINK {
        return DEV_FD_LINKS.get(pid as usize).map_or(0, |(_, target)| target.len() as u64);
    }
    if file == LINUX_PROC_SELF_LINK {
        return self_link_target().len() as u64;
    }
    if matches!(file, LINUX_PROC_MAPS | LINUX_PROC_AUXV | LINUX_PROC_NET_TCP | LINUX_PROC_NET_TCP6) {
        return 0;
    }
    if file == LINUX_PROC_PID_EXE {
        return crate::task::scheduler::thread_linux_exe(pid).map_or(0, |p| p.len() as u64);
    }
    if file == LINUX_PROC_PID_FD_ENTRY {
        return linux_proc_fd_link_target(pid)
            .map(|target| target.len() as u64)
            .unwrap_or(0);
    }
    if linux_proc_is_dir(file) {
        0
    } else {
        linux_proc_content(file, pid).len() as u64
    }
}

pub(super) fn linux_proc_readlink(path: &str) -> Option<Result<String, i32>> {
    let visible = mounts::pseudo(path);
    let path = visible.as_ref();
    if let Some((_, target)) = dev_fd_link(path) {
        return Some(Ok(String::from(target)));
    }
    let (file, pid) = visible_proc_node(path)?;
    if file == LINUX_PROC_SELF_DIR {
        return Some(Ok(self_link_target()));
    }
    if file == LINUX_PROC_PID_ROOT_LINK {
        return Some(Ok(String::from("/")));
    }
    if file == LINUX_PROC_PID_CWD {
        return Some(crate::task::scheduler::linux_visible_cwd(pid).ok_or(EACCES));
    }
    if file == objects::UTS { return Some(Ok(format!("uts:[{}]", proc_inode(file, pid)))); }
    if file == objects::IPC { return Some(Ok(format!("ipc:[{}]", proc_inode(file, pid)))); }
    if file == LINUX_PROC_NS_NET {
        return Some(Ok(format!("net:[{}]", proc_inode(file, pid))));
    }
    if file == LINUX_PROC_NS_PID {
        return Some(Ok(format!("pid:[{}]", proc_inode(file, pid))));
    }
    if file == LINUX_PROC_NS_MNT {
        return Some(Ok(format!("mnt:[{}]", proc_inode(file, pid))));
    }
    if file == LINUX_PROC_NS_USER {
        return Some(Ok(format!("user:[{}]", proc_inode(file, pid))));
    }
    if file == LINUX_PROC_PID_EXE {
        return Some(crate::task::scheduler::thread_linux_exe(pid)
            .map(|p| String::from(&*p)).ok_or(ENOENT));
    }
    if file == LINUX_PROC_PID_FD_ENTRY {
        return Some(linux_proc_fd_link_target(pid).ok_or(ENOENT));
    }
    // realpath calls readlink for every path component. A known procfs
    // node that is not a link must return EINVAL, not fall through to a
    // usually nonexistent file in the underlying root filesystem.
    Some(Err(EINVAL))
}

pub(super) fn linux_proc_content(file: u16, pid: u32) -> Vec<u8> {
    if file == mqueue::FD { return mqueue::status(pid); }
    if devices::mounted(file) || matches!(file, devices::CONTROLLERS | devices::MEMBERSHIP) {
        return devices::content(file, pid);
    }
    match file {
        #[cfg(target_arch = "x86_64")]
        macos::RESOLVER => macos::resolver(),
        LINUX_PROC_NET_TCP => socket::proc_net::tcp_table(false),
        LINUX_PROC_NET_TCP6 => socket::proc_net::tcp_table(true),
        LINUX_PROC_FILESYSTEMS => b"nodev\tsysfs\n\
nodev\trootfs\n\
nodev\tbdev\n\
nodev\tproc\n\
nodev\tcgroup\n\
nodev\tdevtmpfs\n\
nodev\tdevpts\n\
nodev\tsquashfs\n\
nodev\ttmpfs\n\
nodev\tramfs\n\
nodev\tmqueue\n\
nodev\tfuse\n\
nodev\tfusectl\n\
nodev\toverlay\n\
ext2\n\
ext3\n\
ext4\n\
fat\n\
vfat\n\
msdos\n\
exfat\n\
iso9660\n\
udf\n\
fuseblk\n"
            .to_vec(),
        LINUX_PROC_UID_MAP | LINUX_PROC_GID_MAP | LINUX_PROC_SETGROUPS => namespace::map_content(file, pid),
        LINUX_PROC_WATCHES => format!("{}\n", inotify::MAX_WATCHES).into_bytes(),
        PING_RANGE if pid == netns::current_id() => {
            let (lo, hi) = crate::net::namespace::current().ping_groups();
            format!("{lo}\t{hi}\n").into_bytes()
        }
        IP_FORWARD => alloc::vec![b'0' + u8::from(crate::net::namespace::current().ipv4_forwarding()), b'\n'],
        LINUX_PROC_BOOT_ID => {
            let mut line = String::with_capacity(37);
            for (index, byte) in boot_id().iter().enumerate() {
                if matches!(index, 4 | 6 | 8 | 10) {
                    line.push('-');
                }
                let _ = write!(line, "{:02x}", byte);
            }
            line.push('\n');
            line.into_bytes()
        }
        fdinfo::ENTRY => fdinfo::content(pid).unwrap_or_default().into_bytes(),
        LINUX_PROC_MOUNTS => linux_proc_mounts().into_bytes(),
        LINUX_PROC_MOUNTINFO => linux_proc_mountinfo().into_bytes(),
        LINUX_PROC_PARTITIONS => linux_proc_partitions().into_bytes(),
        LINUX_PROC_LOGINUID => b"4294967295\n".to_vec(),
        OOM_ADJ => crate::task::scheduler::linux_oom_adjustment(pid, None)
            .map(|score| format!("{score}\n").into_bytes()).unwrap_or_default(),
        LINUX_PROC_PID_STAT => linux_proc_pid_stat(pid).into_bytes(),
        LINUX_PROC_PID_STATUS | LINUX_PROC_STATUS => linux_proc_pid_status(pid).into_bytes(),
        LINUX_PROC_PID_CMDLINE => linux_proc_pid_cmdline(pid),
        LINUX_PROC_PID_COMM => linux_proc_pid_comm(pid).into_bytes(),
        LINUX_PROC_STAT => linux_proc_system_stat().into_bytes(),
        LINUX_PROC_UPTIME => linux_proc_uptime().into_bytes(),
        LINUX_PROC_MEMINFO => linux_proc_meminfo().into_bytes(),
        LINUX_PROC_CPUINFO => linux_proc_cpuinfo().into_bytes(),
        LINUX_PROC_LOADAVG => linux_proc_loadavg().into_bytes(),
        LINUX_PROC_VERSION => alloc::format!("Linux version {} (anyOS)\n", super::process::RELEASE).into_bytes(),
        LINUX_PROC_MAPS => linux_proc_maps(pid),
        LINUX_PROC_AUXV => linux_proc_auxv(pid),
        LINUX_PROC_PID_STATM => linux_proc_pid_statm(pid).into_bytes(),
        LINUX_PROC_FIPS_ENABLED => b"0\n".to_vec(),
        CAP_LAST_CAP => format!("{}\n", crate::task::linux_identity::CAP_LAST).into_bytes(),
        LINUX_PROC_OVERFLOWUID | LINUX_PROC_OVERFLOWGID => {
            format!("{}\n", crate::task::linux_identity::OVERFLOW).into_bytes()
        }
        _ => Vec::new(),
    }
}

fn linux_proc_meminfo() -> String {
    let total_kb =
        (crate::memory::physical::total_frames() as u64 * crate::memory::FRAME_SIZE as u64) / 1024;
    let free_kb = (crate::memory::physical::free_frame_count() as u64
        * crate::memory::FRAME_SIZE as u64)
        / 1024;
    let buffers_kb = crate::fs::blockcache::buffer_frames() as u64
        * crate::memory::FRAME_SIZE as u64 / 1024;
    let available_kb = (free_kb + buffers_kb).min(total_kb);
    let swap = crate::memory::swap::stats();
    let swap_total_kb = swap.total_pages * crate::memory::FRAME_SIZE as u64 / 1024;
    let swap_free_kb = swap.free_pages * crate::memory::FRAME_SIZE as u64 / 1024;

    format!(
        "MemTotal:        {:>8} kB\n\
MemFree:         {:>8} kB\n\
MemAvailable:   {:>8} kB\n\
Buffers:        {:>8} kB\n\
Cached:                0 kB\n\
SwapCached:            0 kB\n\
Active:                0 kB\n\
Inactive:              0 kB\n\
SwapTotal:      {:>8} kB\n\
SwapFree:       {:>8} kB\n",
        total_kb, free_kb, available_kb, buffers_kb, swap_total_kb, swap_free_kb
    )
}

fn proc_is_link(file: u16) -> bool {
    matches!(file, LINUX_PROC_PID_FD_ENTRY | LINUX_PROC_PID_EXE |
        LINUX_PROC_SELF_LINK | LINUX_DEV_FD_LINK | LINUX_PROC_PID_ROOT_LINK | LINUX_PROC_PID_CWD)
}

pub(super) fn linux_write_proc_stat(stat_ptr: u64, file: u16, pid: u32) -> u64 {
    if matches!(file, mqueue::FD | mqueue::ENTRY | mqueue::DIR) { return mqueue::stat(file, pid, stat_ptr, false); }
    if devices::mounted(file) { return devices::stat(file, pid, stat_ptr, false); }
    #[cfg(target_arch = "x86_64")]
    if file == kvm::FD { return kvm::stat(stat_ptr, false); }
    #[cfg(target_arch = "x86_64")]
    if module_dev::owns(file) { return module_dev::stat(file, pid, stat_ptr, false); }
    if loopdev::is_device(file) { return loopdev::stat(file, stat_ptr, false); }
    let file = file & !(PROC_WRITABLE | PROC_WRITEONLY);
    if file == FIFO_TARGET {
        let Some(info) = proc_fifo_info(pid) else { return linux_err(ENOENT); };
        fifo::stat(info, stat_ptr, false);
        return 0;
    }
    if file == LINUX_PROC_PID_SOCKET_TARGET {
        return proc_socket_inode(pid).map_or_else(|| linux_err(ENOENT), |ino| fs::socket_stat(stat_ptr, ino, false));
    }
    if file == LINUX_PROC_PID_EXE_TARGET {
        #[cfg(target_arch = "x86_64")]
        if let Some(exe) = anonymous_executable(pid) {
            return stat_anonymous_exe(exe, stat_ptr, false);
        }
        return match executable_path(pid) {
            Ok(path) => linux_stat_translated(&linux_translate_absolute_path(&path), stat_ptr, false),
            Err(errno) => linux_err(errno),
        };
    }
    if file == LINUX_PROC_PID_ROOT_TARGET {
        return linux_stat_translated(&current_linux_rootfs(), stat_ptr, false);
    }
    if file == LINUX_DEV_URANDOM {
        write_linux_stat(stat_ptr, 1, pid as u64, 2, 0, 0, 0, 0o666, 0);
        unsafe { write_u64(stat_ptr, if compat32() { 32 } else { 40 }, 0x100 | pid as u64); }
        return 0;
    }
    let is_dir = linux_proc_is_dir(file);
    let is_link = proc_is_link(file);
    let (uid, gid) = proc_owner(file, pid);
    write_linux_stat(
        stat_ptr,
        PROCFS_DEV,
        proc_inode(file, pid),
        if is_dir {
            1
        } else if is_link {
            3
        } else {
            0
        },
        linux_proc_content_len(file, pid),
        uid,
        gid,
        if is_dir {
            0o555
        } else if is_link {
            0o777
        } else if matches!(file, OOM_ADJ | LINUX_PROC_PID_COMM) || (file == PING_RANGE && pid != 0) || (file == IP_FORWARD && netns::current_id() == 0) {
            0o644
        } else if file == LINUX_PROC_AUXV {
            0o400
        } else {
            0o444
        },
        0,
    );
    if file == LINUX_PROC_TASK {
        let nlink = 2 + crate::task::scheduler::linux_task_ids(pid).len();
        unsafe {
            if compat32() {
                write_u32(stat_ptr, 20, nlink as _);
            } else {
                write_u64(stat_ptr, 16, nlink as _);
            }
        }
    }
    0
}

pub(super) fn linux_write_proc_statx(statx_ptr: u64, file: u16, pid: u32) -> u64 {
    if matches!(file, mqueue::FD | mqueue::ENTRY | mqueue::DIR) { return mqueue::stat(file, pid, statx_ptr, true); }
    if devices::mounted(file) { return devices::stat(file, pid, statx_ptr, true); }
    #[cfg(target_arch = "x86_64")]
    if file == kvm::FD { return kvm::stat(statx_ptr, true); }
    #[cfg(target_arch = "x86_64")]
    if module_dev::owns(file) { return module_dev::stat(file, pid, statx_ptr, true); }
    if loopdev::is_device(file) { return loopdev::stat(file, statx_ptr, true); }
    let file = file & !(PROC_WRITABLE | PROC_WRITEONLY);
    if file == FIFO_TARGET {
        let Some(info) = proc_fifo_info(pid) else { return linux_err(ENOENT); };
        fifo::stat(info, statx_ptr, true);
        return 0;
    }
    if file == LINUX_PROC_PID_SOCKET_TARGET {
        return proc_socket_inode(pid).map_or_else(|| linux_err(ENOENT), |ino| fs::socket_stat(statx_ptr, ino, true));
    }
    if file == LINUX_PROC_PID_EXE_TARGET {
        #[cfg(target_arch = "x86_64")]
        if let Some(exe) = anonymous_executable(pid) {
            return stat_anonymous_exe(exe, statx_ptr, true);
        }
        return match executable_path(pid) {
            Ok(path) => linux_statx_translated(&linux_translate_absolute_path(&path), statx_ptr, false),
            Err(errno) => linux_err(errno),
        };
    }
    if file == LINUX_PROC_PID_ROOT_TARGET {
        return linux_statx_translated(&current_linux_rootfs(), statx_ptr, false);
    }
    if file == LINUX_DEV_URANDOM {
        write_linux_statx(statx_ptr, 1, pid as u64, 2, 0, 0, 0, 0o666, 0);
        unsafe { write_u32(statx_ptr, 128, 1); write_u32(statx_ptr, 132, pid); }
        return 0;
    }
    let is_dir = linux_proc_is_dir(file);
    let is_link = proc_is_link(file);
    let (uid, gid) = proc_owner(file, pid);
    write_linux_statx(
        statx_ptr,
        PROCFS_DEV,
        proc_inode(file, pid),
        if is_dir {
            1
        } else if is_link {
            3
        } else {
            0
        },
        linux_proc_content_len(file, pid),
        uid,
        gid,
        if is_dir {
            0o555
        } else if is_link {
            0o777
        } else if matches!(file, OOM_ADJ | LINUX_PROC_PID_COMM) || (file == PING_RANGE && pid != 0) || (file == IP_FORWARD && netns::current_id() == 0) {
            0o644
        } else if file == LINUX_PROC_AUXV {
            0o400
        } else {
            0o444
        },
        0,
    );
    if file == LINUX_PROC_TASK {
        let nlink = 2 + crate::task::scheduler::linux_task_ids(pid).len();
        unsafe { write_u32(statx_ptr, 16, nlink as _); }
    }
    0
}

pub(super) fn linux_getdents64_proc(
    fd: u32,
    file: u16,
    pid: u32,
    position: u32,
    dirent_ptr: u64,
    count: u64,
) -> u64 {
    if !linux_proc_is_dir(file) {
        return linux_err(ENOTDIR);
    }
    if file == LINUX_PROC_PID_FD_DIR && !crate::task::scheduler::linux_proc_fd_visible(pid, None) {
        return linux_err(EACCES);
    }
    let entries = linux_proc_dir_entries(file, pid);
    let mut written = 0usize;
    let mut next_index = position as usize;
    for (idx, entry) in entries.iter().enumerate().skip(position as usize) {
        let name = entry.name.as_bytes();
        let reclen = align_up(19 + name.len() + 1, 8);
        if written + reclen > count as usize {
            break;
        }
        let base = dirent_ptr + written as u64;
        unsafe {
            write_u64(base, 0, entry.ino);
            write_u64(base, 8, (idx + 1) as u64);
            write_u16(base, 16, reclen as u16);
            *((base + 18) as *mut u8) = entry.dtype;
            core::ptr::copy_nonoverlapping(name.as_ptr(), (base + 19) as *mut u8, name.len());
            *((base + 19 + name.len() as u64) as *mut u8) = 0;
            if reclen > 20 + name.len() {
                core::ptr::write_bytes(
                    (base + 20 + name.len() as u64) as *mut u8,
                    0,
                    reclen - 20 - name.len(),
                );
            }
        }
        written += reclen;
        next_index = idx + 1;
    }
    let _ = crate::task::scheduler::current_fd_set_linux_proc_position(fd, next_index as u32);
    written as u64
}

pub(super) fn linux_getdents_proc(
    fd: u32,
    file: u16,
    pid: u32,
    position: u32,
    dirent_ptr: u64,
    count: u64,
) -> u64 {
    if !linux_proc_is_dir(file) {
        return linux_err(ENOTDIR);
    }
    if file == LINUX_PROC_PID_FD_DIR && !crate::task::scheduler::linux_proc_fd_visible(pid, None) {
        return linux_err(EACCES);
    }
    let entries = linux_proc_dir_entries(file, pid);
    let mut written = 0usize;
    let mut next_index = position as usize;
    for (idx, entry) in entries.iter().enumerate().skip(position as usize) {
        let name = entry.name.as_bytes();
        let reclen = align_up(18 + name.len() + 2, 8);
        if written + reclen > count as usize {
            break;
        }
        let base = dirent_ptr + written as u64;
        unsafe {
            write_u64(base, 0, entry.ino);
            write_u64(base, 8, (idx + 1) as u64);
            write_u16(base, 16, reclen as u16);
            core::ptr::copy_nonoverlapping(name.as_ptr(), (base + 18) as *mut u8, name.len());
            *((base + 18 + name.len() as u64) as *mut u8) = 0;
            *((base + reclen as u64 - 1) as *mut u8) = entry.dtype;
            if reclen > 19 + name.len() {
                core::ptr::write_bytes(
                    (base + 19 + name.len() as u64) as *mut u8,
                    0,
                    reclen - 20 - name.len(),
                );
            }
        }
        written += reclen;
        next_index = idx + 1;
    }
    let _ = crate::task::scheduler::current_fd_set_linux_proc_position(fd, next_index as u32);
    written as u64
}

fn trim_proc_path(path: &str) -> &str {
    if path.len() > 1 {
        path.trim_end_matches('/')
    } else {
        path
    }
}

fn linux_proc_self_node(tail: &str) -> Option<(u16, u32)> {
    let pid = crate::task::scheduler::current_tid();
    match tail {
        "mounts" => Some((LINUX_PROC_MOUNTS, 0)),
        "mountinfo" => Some((LINUX_PROC_MOUNTINFO, 0)),
        "loginuid" => Some((LINUX_PROC_LOGINUID, 0)),
        _ => linux_proc_pid_node(pid, tail),
    }
}

fn split_pid(path: &str) -> Option<(u32, &str)> {
    let (pid_str, tail) = match path.split_once('/') {
        Some((pid, tail)) => (pid, tail),
        None => (path, ""),
    };
    if pid_str.is_empty() || !pid_str.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some((pid_str.parse().ok()?, tail))
}

/// The link leads to the root directory of the caller, so only a process that
/// has the same one and that the caller may inspect has it.
fn shares_root(pid: u32) -> bool {
    same_address_space(pid) || crate::task::scheduler::linux_visible_cwd(pid).is_some()
}

fn linux_proc_pid_node(pid: u32, tail: &str) -> Option<(u16, u32)> {
    match tail {
        "" => Some((LINUX_PROC_PID_DIR, pid)),
        "stat" => Some((LINUX_PROC_PID_STAT, pid)),
        "status" => Some((LINUX_PROC_PID_STATUS, pid)),
        "oom_score_adj" if crate::task::scheduler::linux_oom_adjustment(pid, None).is_some()
            => Some((OOM_ADJ, pid)),
        "exe" => Some((LINUX_PROC_PID_EXE, pid)),
        "root" if shares_root(pid) => Some((LINUX_PROC_PID_ROOT_LINK, pid)),
        "cwd" if crate::task::scheduler::linux_visible_cwd(pid).is_some() => Some((LINUX_PROC_PID_CWD, pid)),
        "cgroup" if crate::task::scheduler::device_membership(pid).is_some() => Some((devices::MEMBERSHIP, pid)),
        "cmdline" => Some((LINUX_PROC_PID_CMDLINE, pid)),
        "comm" => Some((LINUX_PROC_PID_COMM, pid)),
        "statm" => Some((LINUX_PROC_PID_STATM, pid)),
        "maps" if crate::task::scheduler::linux_visible_space(pid).is_some() => Some((LINUX_PROC_MAPS, pid)),
        "auxv" if same_address_space(pid) => Some((LINUX_PROC_AUXV, pid)),
        "task" => Some((LINUX_PROC_TASK, pid)),
        "ns" => Some((LINUX_PROC_PID_NS, pid)),
        "ns/uts" | "ns/ipc" if pid == crate::task::scheduler::current_tid() => {
            let file = if tail == "ns/uts" { objects::UTS } else { objects::IPC };
            Some((file, objects::current(file)))
        }
        "ns/net" if pid == crate::task::scheduler::current_tid() => {
            Some((LINUX_PROC_NS_NET, netns::current_id()))
        }
        "ns/mnt" if pid == crate::task::scheduler::current_tid() => {
            Some((LINUX_PROC_NS_MNT, crate::task::scheduler::current_linux_identity().mounts.map_or(0, |ns| ns.id)))
        }
        "ns/pid" if pid == crate::task::scheduler::current_tid() => {
            let id = crate::task::scheduler::current_linux_identity();
            Some((LINUX_PROC_NS_PID, id.pids.as_deref().map_or(0, |p| p.init_tid())))
        }
        "uid_map" | "gid_map" | "setgroups" | "ns/user" if pid == crate::task::scheduler::current_tid() => {
            let identity = crate::task::scheduler::current_linux_identity();
            let id = identity.scope.as_ref().map_or(0, |s| s.id);
            let file = match tail {
                "uid_map" => LINUX_PROC_UID_MAP,
                "gid_map" => LINUX_PROC_GID_MAP,
                "setgroups" => LINUX_PROC_SETGROUPS,
                _ => LINUX_PROC_NS_USER,
            };
            Some((file, id))
        }
        "fdinfo" if crate::task::scheduler::linux_owns_fds(pid) => Some((fdinfo::DIR, pid)),
        _ if tail.starts_with("fdinfo/") => {
            let digits = &tail[7..];
            if !digits.bytes().all(|b| b.is_ascii_digit()) { return None; }
            let packed = pack_proc_fd(pid, digits.parse().ok()?)?;
            fdinfo::content(packed).map(|_| (fdinfo::ENTRY, packed))
        }
        "fd" if crate::task::scheduler::linux_proc_fd_visible(pid, None) => Some((LINUX_PROC_PID_FD_DIR, pid)),
        _ if tail.starts_with("task/") => {
            let (local, rest) = split_pid(&tail[5..])?;
            let tid = crate::task::scheduler::linux_pid_native(local)?;
            if !crate::task::scheduler::linux_task_ids(pid).contains(&tid) { return None; }
            match rest {
                "" => Some((LINUX_PROC_THREAD_DIR, tid)),
                _ if rest == "task" || rest.starts_with("task/") => None,
                _ => linux_proc_pid_node(tid, rest),
            }
        }
        _ => {
            let fd_tail = tail.strip_prefix("fd/")?;
            if fd_tail.is_empty()
                || fd_tail.contains('/')
                || !fd_tail.bytes().all(|b| b.is_ascii_digit())
            {
                return None;
            }
            let fd = fd_tail.parse::<u32>().ok()?;
            if crate::task::scheduler::linux_proc_fd_visible(pid, Some(fd))
                || child_stdio_link(pid, fd).is_some()
            {
                pack_proc_fd(pid, fd).map(|packed| (LINUX_PROC_PID_FD_ENTRY, packed))
            } else {
                None
            }
        }
    }
}

fn linux_proc_dir_entries(file: u16, pid: u32) -> Vec<ProcDirEntry> {
    let mut entries = Vec::new();
    push_dirent(&mut entries, ".", proc_inode(file, pid), DT_DIR);
    push_dirent(
        &mut entries,
        "..",
        proc_inode(LINUX_PROC_ROOT_DIR, 0),
        DT_DIR,
    );
    match file {
        #[cfg(target_arch = "x86_64")]
        module_dev::DIR => {
            for (name, id) in module_dev::entries() {
                push_dirent(&mut entries, &name, id as u64, DT_CHR);
            }
        }
        mqueue::DIR => {
            for (name, id) in mqueue::entries(pid) {
                push_dirent(&mut entries,&name, 1 + id as u64, DT_REG);
            }
        }
        devices::DIR => {
            for (name, kind, id) in devices::entries(pid) {
                let ty = if kind == devices::DIR { DT_DIR } else { DT_REG };
                push_dirent(&mut entries, &name, proc_inode(kind, id), ty);
            }
        }
        LINUX_PROC_NET => {
            push_dirent(&mut entries, "tcp", proc_inode(LINUX_PROC_NET_TCP, 0), DT_REG);
            push_dirent(&mut entries, "tcp6", proc_inode(LINUX_PROC_NET_TCP6, 0), DT_REG);
        }
        LINUX_PROC_ROOT_DIR => {
            push_dirent(&mut entries, "cgroups", proc_inode(devices::CONTROLLERS, 0), DT_REG);
            push_dirent(&mut entries, "net", proc_inode(LINUX_PROC_NET, 0), DT_DIR);
            push_dirent(
                &mut entries,
                "self",
                proc_inode(LINUX_PROC_SELF_LINK, 0),
                DT_LNK,
            );
            push_dirent(
                &mut entries,
                "filesystems",
                proc_inode(LINUX_PROC_FILESYSTEMS, 0),
                DT_REG,
            );
            push_dirent(
                &mut entries,
                "mounts",
                proc_inode(LINUX_PROC_MOUNTS, 0),
                DT_REG,
            );
            push_dirent(
                &mut entries,
                "partitions",
                proc_inode(LINUX_PROC_PARTITIONS, 0),
                DT_REG,
            );
            push_dirent(&mut entries, "stat", proc_inode(LINUX_PROC_STAT, 0), DT_REG);
            push_dirent(
                &mut entries,
                "uptime",
                proc_inode(LINUX_PROC_UPTIME, 0),
                DT_REG,
            );
            push_dirent(
                &mut entries,
                "meminfo",
                proc_inode(LINUX_PROC_MEMINFO, 0),
                DT_REG,
            );
            push_dirent(
                &mut entries,
                "cpuinfo",
                proc_inode(LINUX_PROC_CPUINFO, 0),
                DT_REG,
            );
            push_dirent(
                &mut entries,
                "loadavg",
                proc_inode(LINUX_PROC_LOADAVG, 0),
                DT_REG,
            );
            push_dirent(
                &mut entries,
                "version",
                proc_inode(LINUX_PROC_VERSION, 0),
                DT_REG,
            );
            push_dirent(
                &mut entries,
                "sys",
                proc_inode(LINUX_PROC_SYS_DIR, 0),
                DT_DIR,
            );
            // Threads can be opened by their ID, but only processes are listed.
            for pid in crate::task::scheduler::process_ids() {
                let Some(local) = crate::task::scheduler::linux_pid_translate(pid, false) else { continue };
                push_dirent(
                    &mut entries,
                    &format!("{}", local),
                    proc_inode(LINUX_PROC_PID_DIR, pid),
                    DT_DIR,
                );
            }
        }
        SYS_NET_DIR => push_dirent(&mut entries, "ipv4", proc_inode(SYS_IPV4_DIR, 0), DT_DIR),
        SYS_IPV4_DIR => {
            push_dirent(&mut entries, "ip_forward", proc_inode(IP_FORWARD, 0), DT_REG);
            push_dirent(&mut entries, "ping_group_range", proc_inode(PING_RANGE, netns::current_id()), DT_REG);
        }
        LINUX_PROC_SYS_DIR => {
            push_dirent(&mut entries, "net", proc_inode(SYS_NET_DIR, 0), DT_DIR);
            push_dirent(
                &mut entries,
                "kernel",
                proc_inode(LINUX_PROC_SYS_KERNEL_DIR, 0),
                DT_DIR,
            );
            push_dirent(
                &mut entries,
                "crypto",
                proc_inode(LINUX_PROC_SYS_CRYPTO_DIR, 0),
                DT_DIR,
            );
        }
        LINUX_PROC_SYS_KERNEL_DIR => {
            push_dirent(&mut entries, "random", proc_inode(LINUX_PROC_RANDOM_DIR, 0), DT_DIR);
            push_dirent(&mut entries, "cap_last_cap", proc_inode(CAP_LAST_CAP, 0), DT_REG);
            push_dirent(&mut entries, "overflowuid", proc_inode(LINUX_PROC_OVERFLOWUID, 0), DT_REG);
            push_dirent(&mut entries, "overflowgid", proc_inode(LINUX_PROC_OVERFLOWGID, 0), DT_REG);
        }
        LINUX_PROC_RANDOM_DIR => {
            push_dirent(&mut entries, "boot_id", proc_inode(LINUX_PROC_BOOT_ID, 0), DT_REG);
        }
        LINUX_PROC_SYS_CRYPTO_DIR => {
            push_dirent(
                &mut entries,
                "fips_enabled",
                proc_inode(LINUX_PROC_FIPS_ENABLED, 0),
                DT_REG,
            );
        }
        LINUX_PROC_TASK => {
            for tid in crate::task::scheduler::linux_task_ids(pid) {
                push_dirent(&mut entries, &format!("{}", crate::task::scheduler::linux_pid_visible(tid)), proc_inode(LINUX_PROC_THREAD_DIR, tid), DT_DIR);
            }
        }
        LINUX_PROC_PID_NS if pid == crate::task::scheduler::current_tid() => {
            let mnt = crate::task::scheduler::current_linux_identity().mounts.map_or(0, |ns| ns.id);
            push_dirent(&mut entries, "uts", proc_inode(objects::UTS, objects::current(objects::UTS)), DT_LNK);
            push_dirent(&mut entries, "ipc", proc_inode(objects::IPC, objects::current(objects::IPC)), DT_LNK);
            push_dirent(&mut entries, "net", proc_inode(LINUX_PROC_NS_NET, netns::current_id()), DT_LNK);
            push_dirent(&mut entries, "mnt", proc_inode(LINUX_PROC_NS_MNT, mnt), DT_LNK);
            let id = crate::task::scheduler::current_linux_identity().scope.as_ref().map_or(0, |s| s.id);
            push_dirent(&mut entries, "user", proc_inode(LINUX_PROC_NS_USER, id), DT_LNK);
            let ns = crate::task::scheduler::current_linux_identity();
            let init = ns.pids.as_deref().map_or(0, |p| p.init_tid());
            push_dirent(&mut entries, "pid", proc_inode(LINUX_PROC_NS_PID, init), DT_LNK);
        }
        LINUX_PROC_SELF_DIR | LINUX_PROC_PID_DIR | LINUX_PROC_THREAD_DIR => {
            let target_pid = if file == LINUX_PROC_SELF_DIR {
                crate::task::scheduler::current_tid()
            } else {
                pid
            };
            if file != LINUX_PROC_THREAD_DIR {
                push_dirent(&mut entries, "task", proc_inode(LINUX_PROC_TASK, target_pid), DT_DIR);
            }
            push_dirent(&mut entries, "ns", proc_inode(LINUX_PROC_PID_NS, target_pid), DT_DIR);
            if target_pid == crate::task::scheduler::current_tid() {
                let id = crate::task::scheduler::current_linux_identity().scope.as_ref().map_or(0, |s| s.id);
                for (name, node) in [("uid_map", LINUX_PROC_UID_MAP), ("gid_map", LINUX_PROC_GID_MAP), ("setgroups", LINUX_PROC_SETGROUPS)] {
                    push_dirent(&mut entries, name, proc_inode(node, id), DT_REG);
                }
            }
            push_dirent(
                &mut entries,
                "stat",
                proc_inode(LINUX_PROC_PID_STAT, target_pid),
                DT_REG,
            );
            push_dirent(
                &mut entries,
                "status",
                proc_inode(LINUX_PROC_PID_STATUS, target_pid),
                DT_REG,
            );
            if crate::task::scheduler::linux_oom_adjustment(target_pid, None).is_some() {
                push_dirent(&mut entries, "oom_score_adj", proc_inode(OOM_ADJ, target_pid), DT_REG);
            }
            push_dirent(&mut entries, "exe", proc_inode(LINUX_PROC_PID_EXE, target_pid), DT_LNK);
            if crate::task::scheduler::linux_visible_cwd(target_pid).is_some() {
                push_dirent(&mut entries, "cwd", proc_inode(LINUX_PROC_PID_CWD, target_pid), DT_LNK);
            }
            if shares_root(target_pid) {
                push_dirent(&mut entries, "root", proc_inode(LINUX_PROC_PID_ROOT_LINK, target_pid), DT_LNK);
            }
            push_dirent(
                &mut entries,
                "cmdline",
                proc_inode(LINUX_PROC_PID_CMDLINE, target_pid),
                DT_REG,
            );
            push_dirent(
                &mut entries,
                "comm",
                proc_inode(LINUX_PROC_PID_COMM, target_pid),
                DT_REG,
            );
            push_dirent(
                &mut entries,
                "statm",
                proc_inode(LINUX_PROC_PID_STATM, target_pid),
                DT_REG,
            );
            if same_address_space(target_pid) {
                push_dirent(
                    &mut entries,
                    "auxv",
                    proc_inode(LINUX_PROC_AUXV, target_pid),
                    DT_REG,
                );
            }
            if crate::task::scheduler::linux_visible_space(target_pid).is_some() {
                push_dirent(
                    &mut entries,
                    "maps",
                    proc_inode(LINUX_PROC_MAPS, target_pid),
                    DT_REG,
                );
            }
            if crate::task::scheduler::linux_owns_fds(target_pid) {
                push_dirent(&mut entries, "fdinfo", proc_inode(fdinfo::DIR, target_pid), DT_DIR);
            }
            if crate::task::scheduler::linux_proc_fd_visible(target_pid, None) {
                push_dirent(
                    &mut entries,
                    "fd",
                    proc_inode(LINUX_PROC_PID_FD_DIR, target_pid),
                    DT_DIR,
                );
            }
            if file == LINUX_PROC_SELF_DIR {
                push_dirent(
                    &mut entries,
                    "mounts",
                    proc_inode(LINUX_PROC_MOUNTS, 0),
                    DT_REG,
                );
                push_dirent(
                    &mut entries,
                    "mountinfo",
                    proc_inode(LINUX_PROC_MOUNTINFO, 0),
                    DT_REG,
                );
                push_dirent(
                    &mut entries,
                    "loginuid",
                    proc_inode(LINUX_PROC_LOGINUID, 0),
                    DT_REG,
                );
            }
        }
        fdinfo::DIR if crate::task::scheduler::linux_owns_fds(pid) => {
            for fd in crate::task::scheduler::linux_proc_fd_numbers(pid) {
                let Some(packed) = pack_proc_fd(pid, fd) else { continue };
                if fdinfo::content(packed).is_some() {
                    push_dirent(&mut entries, &format!("{}", fd), proc_inode(fdinfo::ENTRY, packed), DT_REG);
                }
            }
        }
        LINUX_PROC_PID_FD_DIR => {
            for fd in crate::task::scheduler::linux_proc_fd_numbers(pid) {
                push_dirent(
                    &mut entries,
                    &format!("{}", fd),
                    proc_inode(
                        LINUX_PROC_PID_FD_ENTRY,
                        pack_proc_fd(pid, fd).unwrap_or(pid),
                    ),
                    DT_LNK,
                );
            }
        }
        _ => {}
    }
    entries
}

fn push_dirent(entries: &mut Vec<ProcDirEntry>, name: &str, ino: u64, dtype: u8) {
    entries.push(ProcDirEntry {
        name: String::from(name),
        ino,
        dtype,
    });
}

fn linux_proc_pid_stat(pid: u32) -> String {
    let Some(thread) = proc_thread(pid) else {
        return String::new();
    };
    let name = sanitize_comm(&thread.name);
    let state = proc_state_char(thread.state);
    // Linux reports both CPU time and field 22 (starttime) in USER_HZ.
    // Runtimes compare (pid, starttime) to detect recycled process IDs.
    let hz = crate::arch::hal::timer_frequency_hz().max(1);
    let utime = thread.cpu_ticks as u64 * 100 / hz;
    let starttime = thread.created_ticks.saturating_mul(100) / hz;
    let rss = thread.user_pages as u64;
    let vsize = rss.saturating_mul(4096);
    // Bionic reads field 28 to find the start of its own main stack.
    // Never return stack addresses for another process.
    let mut startstack = 0;
    if same_address_space(pid)
    {
        if let Some(pd) = crate::task::scheduler::current_thread_page_directory() {
            crate::memory::vma::edit_maps(pd, |maps| {
                startstack = maps.argv.map_or(0, |(addr, _)| addr);
            });
        }
    }
    let process = crate::task::scheduler::process_of(pid);
    let threads = process.as_ref().map_or(1, |p| p.threads);
    let (group, session) = process.and_then(|p| p.job).map_or((thread.tid, thread.tid), |job| {
        (crate::task::scheduler::linux_pid_visible(job.pgid), crate::task::scheduler::linux_pid_visible(job.sid))
    });
    format!(
        "{} ({}) {} {} {} {} 0 -1 0 0 0 0 0 {} 0 0 0 20 0 {} 0 {} {} {} 18446744073709551615 0 0 {} 0 0 0 0 0 0 0 0 0 17 0 0 0 0 0 0 0 0 0 0 0 0 0 0\n",
        thread.tid,
        name,
        state,
        thread.parent_tid,
        group,
        session,
        utime,
        threads,
        starttime,
        vsize,
        rss,
        startstack
    )
}

fn linux_proc_pid_status(pid: u32) -> String {
    let Some(thread) = proc_thread(pid) else {
        return String::new();
    };
    let state = proc_state_name(thread.state);
    let uid = namespace::shown_owner(thread.uid as u32, true);
    let gid = namespace::shown_owner(thread.gid as u32, false);
    let process = crate::task::scheduler::process_of(pid);
    let (tgid, threads) = process.map_or((thread.tid, 1), |p| (crate::task::scheduler::linux_pid_visible(p.leader), p.threads));
    let mut status = format!(
        "Name:\t{}\nState:\t{}\nTgid:\t{}\nPid:\t{}\nPPid:\t{}\nTracerPid:\t0\nUid:\t{}\t{}\t{}\t{}\nGid:\t{}\t{}\t{}\t{}\nThreads:\t{}\n",
        sanitize_comm(&thread.name),
        state,
        tgid,
        thread.tid,
        thread.parent_tid,
        uid, uid, uid, uid,
        gid, gid, gid, gid,
        threads,
    );
    // Java waits for a handler of SIGQUIT here before it asks for a thread dump.
    if let Some(s) = crate::task::scheduler::signal_sets(pid) {
        status.push_str(&format!(
            "SigPnd:\t{:016x}\nShdPnd:\t{:016x}\nSigBlk:\t{:016x}\nSigIgn:\t{:016x}\nSigCgt:\t{:016x}\n",
            s.private, s.shared, s.blocked, s.ignored, s.caught,
        ));
    }
    // Container tools and entry scripts read their own privileges here.
    if pid == crate::task::scheduler::current_tid() {
        let id = crate::task::scheduler::current_linux_identity();
        let (permitted, effective) = if id.scope.is_none() && thread.uid == 0 {
            (id.root_permitted, id.root_effective)
        } else {
            (id.permitted, id.effective)
        };
        status.push_str(&format!(
            "CapInh:\t{:016x}\nCapPrm:\t{:016x}\nCapEff:\t{:016x}\nCapBnd:\t{:016x}\nCapAmb:\t{:016x}\nNoNewPrivs:\t{}\n",
            0, permitted, effective, id.bounding, 0, id.no_new_privs as u8,
        ));
    }
    #[cfg(target_arch = "x86_64")]
    if same_address_space(pid) {
        if let Some(pd) = crate::task::scheduler::current_thread_page_directory() {
            // Snapshot mapping provenance before walking page tables. The
            // caller may be a worker thread with no private memory charge.
            let mut regions = Vec::new();
            crate::memory::vma::edit_maps(pd, |maps| regions = maps.regions.clone());
            if !regions.is_empty() {
                let (mut size, mut anon, mut file, mut shmem) = (0, 0, 0, 0);
                for m in regions {
                    size += (m.end - m.start) / 1024;
                    let kb = crate::memory::virtual_mem::current_resident_pages(m.start, m.end) * 4;
                    match m.name.as_deref() {
                        Some(path) if path.starts_with("/dev/shm/") || path.starts_with("/memfd:") => shmem += kb,
                        Some(path) if path.starts_with('/') => file += kb,
                        _ if m.shared => shmem += kb,
                        _ => anon += kb,
                    }
                }
                let rss = anon + file + shmem;
                let swap = crate::memory::pager::swapped_pages(pd) * 4;
                status.push_str(&format!(
                    "VmSize:\t{size} kB\nVmRSS:\t{rss} kB\nRssAnon:\t{anon} kB\nRssFile:\t{file} kB\nRssShmem:\t{shmem} kB\nVmSwap:\t{swap} kB\n"
                ));
                return status;
            }
        }
    }
    let kb = u64::from(thread.user_pages) * 4;
    status.push_str(&format!("VmSize:\t{kb} kB\nVmRSS:\t{kb} kB\n"));
    status
}

fn linux_proc_pid_cmdline(pid: u32) -> Vec<u8> {
    // The scheduler display string is truncated and cannot represent empty
    // arguments. Only dereference argv within the caller's address space.
    // Read after releasing the VMA lock so copy faults can be serviced.
    if same_address_space(pid) {
        if let Some(pd) = crate::task::scheduler::current_thread_page_directory() {
            let mut range = None;
            crate::memory::vma::edit_maps(pd, |maps| range = maps.argv);
            if let Some((start, len)) = range {
                return handlers::helpers::copy_user_bytes(start, len, MAX_EXEC_ARG_BYTES)
                    .unwrap_or_default();
            }
        }
    }
    if let Some(line) = crate::task::scheduler::thread_args(pid).filter(|line| line.contains('\0')) {
        return line.as_bytes().to_vec();
    }
    let Some(thread) = proc_thread(pid) else {
        return Vec::new();
    };
    let source = if thread.args.is_empty() {
        thread.name
    } else {
        thread.args
    };
    let mut out = Vec::new();
    for part in source.split_whitespace() {
        if !out.is_empty() {
            out.push(0);
        }
        out.extend_from_slice(part.as_bytes());
    }
    if !out.is_empty() {
        out.push(0);
    }
    out
}

fn linux_proc_pid_comm(pid: u32) -> String {
    let Some(thread) = proc_thread(pid) else {
        return String::new();
    };
    format!("{}\n", sanitize_comm(&thread.name))
}

fn linux_proc_pid_statm(pid: u32) -> String {
    let Some(thread) = proc_thread(pid) else {
        return String::new();
    };
    let pages = thread.user_pages.max(1);
    format!("{} {} 0 0 0 0 0\n", pages, pages)
}

fn linux_proc_system_stat() -> String {
    let threads = crate::task::scheduler::list_threads();
    let ticks: u64 = threads.iter().map(|thread| thread.cpu_ticks as u64).sum();
    let running = threads
        .iter()
        .filter(|thread| thread.state == "running" || thread.state == "ready")
        .count();
    let cpu_count = crate::arch::hal::cpu_count().max(1);
    let per_cpu_ticks = ticks / cpu_count as u64;
    let mut out = format!("cpu  {} 0 0 0 0 0 0 0 0 0\n", ticks,);
    for cpu in 0..cpu_count {
        let cpu_ticks = if cpu + 1 == cpu_count {
            ticks.saturating_sub(per_cpu_ticks * (cpu_count.saturating_sub(1) as u64))
        } else {
            per_cpu_ticks
        };
        let _ = writeln!(out, "cpu{} {} 0 0 0 0 0 0 0 0 0", cpu, cpu_ticks);
    }
    let _ = writeln!(out, "intr 0");
    let _ = writeln!(out, "ctxt {}", threads.len());
    let _ = writeln!(out, "btime {}", boot_time());
    let _ = writeln!(out, "processes {}", threads.len());
    let _ = writeln!(out, "procs_running {}", running);
    let _ = writeln!(out, "procs_blocked 0");
    out
}

fn linux_proc_uptime() -> String {
    let ms = crate::syscall::handlers::sys_uptime_ms() as u64;
    let seconds = ms / 1000;
    let centis = (ms % 1000) / 10;
    format!("{}.{:02} {}.{:02}\n", seconds, centis, seconds, centis)
}

/// Split the APIC IDs of the online processors at the SMT and package
/// boundaries reported by CPUID. The ID space can contain holes.
#[cfg(target_arch = "x86_64")]
fn cpu_topology() -> Option<(u32, u32)> {
    use crate::arch::x86::cpuid::cpuid;
    let max = cpuid(0, 0).0;
    for leaf in [0x1f, 0xb] {
        if max < leaf {
            continue;
        }
        let mut smt = 0;
        let mut package = None;
        for level in 0..8 {
            let (eax, ebx, ecx, _) = cpuid(leaf, level);
            let kind = (ecx >> 8) & 0xff;
            if kind == 0 || ebx & 0xffff == 0 {
                break;
            }
            if kind == 1 {
                smt = eax & 31;
            } else {
                package = Some(eax & 31);
            }
        }
        if let Some(width) = package.filter(|&bits| bits >= smt) {
            return Some((smt, width));
        }
    }
    None
}

fn linux_proc_cpuinfo() -> String {
    let mut out = String::new();
    let cpu_count = crate::arch::hal::cpu_count().max(1);
    #[cfg(target_arch = "x86_64")]
    let topology = cpu_topology();
    for cpu in 0..cpu_count {
        let (mut cores, mut siblings) = (cpu_count, cpu_count);
        let _ = writeln!(out, "processor\t: {}", cpu);
        #[cfg(target_arch = "x86_64")]
        {
            use crate::arch::x86::{cpuid, pit, smp};
            if let (Some((smt, width)), Some(id)) = (topology, smp::lapic_id_for_cpu(cpu as usize))
            {
                let package = (id as u32) >> width;
                let core = ((id as u32) & ((1 << width) - 1)) >> smt;
                let mut seen = [false; 256];
                siblings = 0;
                cores = 0;
                for other in (0..cpu_count as usize).filter_map(smp::lapic_id_for_cpu) {
                    if (other as u32) >> width == package {
                        siblings += 1;
                        let key = (other as usize) >> smt;
                        if !seen[key] {
                            seen[key] = true;
                            cores += 1;
                        }
                    }
                }
                let _ = writeln!(out, "physical id\t: {}", package);
                let _ = writeln!(out, "core id\t\t: {}", core);
                let _ = writeln!(out, "apicid\t\t: {}", id);
            }
            let vendor = core::str::from_utf8(cpuid::vendor())
                .unwrap_or("")
                .trim_matches('\0');
            let brand = core::str::from_utf8(cpuid::brand())
                .unwrap_or("")
                .trim_matches('\0')
                .trim();
            let _ = writeln!(out, "vendor_id\t: {}", vendor);
            let _ = writeln!(out, "model name\t: {}", brand);
            // Without a cpufreq driver use the calibrated reference clock.
            let khz = pit::tsc_hz() / 1000;
            if khz > 0 {
                let _ = writeln!(out, "cpu MHz\t\t: {}.{:03}", khz / 1000, khz % 1000);
            }
        }
        #[cfg(not(target_arch = "x86_64"))]
        {
            let _ = writeln!(out, "vendor_id\t: anyOS");
            let _ = writeln!(out, "model name\t: anyOS virtual CPU");
        }
        let _ = writeln!(out, "cpu cores\t: {}", cores);
        let _ = writeln!(out, "siblings\t: {}", siblings);
        #[cfg(target_arch = "x86_64")]
        {
            let _ = write!(out, "flags\t\t:");
            crate::arch::x86::cpuid::linux_flags(&mut out);
            let _ = writeln!(out);
        }
        let _ = writeln!(out);
    }
    out
}

fn linux_proc_loadavg() -> String {
    let threads = crate::task::scheduler::list_threads();
    let running = threads
        .iter()
        .filter(|thread| thread.state == "running" || thread.state == "ready")
        .count();
    let last_pid = threads.iter().map(|thread| thread.tid).max().unwrap_or(1);
    format!(
        "0.00 0.00 0.00 {}/{} {}\n",
        running.max(1),
        threads.len().max(1),
        last_pid
    )
}

fn show_initial_shm(out: &mut String, id: usize, parent: usize, info: bool) {
    let Some(ram) = mounts::initial_shm() else { return };
    let q = &ram.quota;
    if info {
        let _ = writeln!(out, "{} {parent} {}:{} / /dev/shm rw,nosuid,nodev,relatime - tmpfs tmpfs rw,size={}k,nr_inodes={}",
            id, q.dev >> 8, q.dev & 255, q.max_pages * 4, q.max_nodes);
    } else {
        let _ = writeln!(out, "tmpfs /dev/shm tmpfs rw,nosuid,nodev,relatime,size={}k,nr_inodes={} 0 0",
            q.max_pages * 4, q.max_nodes);
    }
}

fn private_mounts(info: bool) -> Option<String> {
    let ns = mounts::current()?;
    let entries = ns.bindings.lock().clone();
    let mut out = String::new();
    let root = current_linux_rootfs();
    let dev = if root.starts_with(LXE_ROOTFS) { 0x1cfu32 } else { 1 };
    let show_proc = |out: &mut String, id: usize, parent: usize, target: &str| {
        if info {
            let _ = writeln!(out, "{} {} 0:2 / {} rw,nosuid,nodev,noexec,relatime - proc proc rw",
                id, parent, target);
        } else {
            let _ = writeln!(out, "proc {} proc rw,nosuid,nodev,noexec,relatime 0 0", target);
        }
    };
    if !entries.iter().any(|b| b.target.as_ref() == "/") {
        if info {
            let _ = writeln!(out, "1 0 {}:{} / / rw,relatime - rootfs /dev/root rw", dev >> 8, dev & 0xff);
        } else {
            out.push_str("/dev/root / rootfs rw,relatime 0 0\n");
        }
        show_proc(&mut out, 2, 1, "/proc");
        devices::show(&mut out, info);
        let parent = entries.iter().position(|b| b.target.as_ref() == "/dev"
            && b.ram.as_ref().is_some_and(|v| v.quota.devtmpfs)).map_or(1, |i| i + 3);
        show_initial_shm(&mut out, 3 + 2 * mounts::MAX_BINDS, parent, info);
    }
    for (i, bind) in entries.iter().enumerate() {
        if bind.target.starts_with(mounts::STACK)
            || entries[i + 1..].iter().any(|b| b.target == bind.target) { continue; }
        let target = bind.target.replace(' ', "\\040");
        let source = bind.source.replace(' ', "\\040");
        let shared = if info && bind.shared != 0 {
            format!(" shared:{}", bind.shared)
        } else if info && bind.master != 0 {
            format!(" master:{}", bind.master)
        } else {
            String::new()
        };
        let id = if target == "/" { 1 } else { i + 3 };
        let parent = if id == 1 { 0 } else {
            entries.iter().enumerate()
                .filter(|(_, other)| other.target != bind.target && linux_path_under_rootfs(&other.target, &bind.target))
                .max_by_key(|(_, other)| other.target.len()).map_or(1, |(j, _)| j + 3)
        };
        if let Some(crate::task::linux_identity::BindEntry::Mqueue { .. }) = &bind.entry {
            if info {
                let _ = writeln!(out,"{} {} 0:62 / {} rw,nosuid,nodev,noexec - mqueue mqueue rw",id,parent,target);
            } else {
                let _ = writeln!(out,"mqueue {} mqueue rw,nosuid,nodev,noexec 0 0",target);
            }
        } else if let Some(crate::task::linux_identity::BindEntry::Cgroup { group, controller, .. }) = &bind.entry {
            let (name, device) = devices::controller_info(*controller);
            if info {
                let _ = writeln!(out, "{} {} 0:{} {} {} ro,nosuid,nodev,noexec - cgroup cgroup ro,{}",
                    id, parent, device, group.path, target, name);
            } else {
                let _ = writeln!(out, "cgroup {} cgroup ro,nosuid,nodev,noexec,{} 0 0", target, name);
            }
        } else if let Some(crate::task::linux_identity::BindEntry::Network { handle, .. }) = &bind.entry {
            if info {
                let _ = writeln!(out, "{} {} 0:4 net:[{}] {} rw,nosuid,nodev,noexec{} - nsfs nsfs rw",
                    id, parent, proc_inode(LINUX_PROC_NS_NET, handle.id), target, shared);
            } else {
                let _ = writeln!(out, "nsfs {} nsfs rw,nosuid,nodev,noexec 0 0", target);
            }
        } else if let Some(ram) = bind.ram.as_ref() {
            let q = &ram.quota;
            if let Some(pts) = q.devpts {
                let mut options = format!("rw,mode={:o},ptmxmode={:o}", pts.mode, pts.ptmxmode);
                if let Some(gid) = pts.gid { let _ = write!(options, ",gid={}", gid); }
                if info {
                    let _ = writeln!(out, "{} {} {}:{} / {} rw,nosuid,noexec{} - devpts devpts {}",
                        id, parent, q.dev >> 8, q.dev & 255, target, shared, options);
                } else {
                    let _ = writeln!(out, "devpts {} devpts {},nosuid,noexec 0 0", target, options);
                }
                continue;
            }
            if q.sysfs {
                if info {
                    let _ = writeln!(out, "{} {} {}:{} / {} ro,nosuid,nodev,noexec{} - sysfs sysfs ro",
                        id, parent, q.dev >> 8, q.dev & 255, target, shared);
                } else {
                    let _ = writeln!(out, "sysfs {} sysfs ro,nosuid,nodev,noexec 0 0", target);
                }
                continue;
            }
            if ram.quota.devtmpfs {
                if info {
                    let _ = writeln!(out, "{} {} {}:{} / {} rw,nosuid,noexec{} - devtmpfs devtmpfs rw,size={}k,nr_inodes={}",
                        id, parent, q.dev >> 8, q.dev & 255, target, shared, q.max_pages * 4, q.max_nodes);
                } else {
                    let _ = writeln!(out, "devtmpfs {} devtmpfs rw,nosuid,noexec,size={}k,nr_inodes={} 0 0", target, q.max_pages * 4, q.max_nodes);
                }
                continue;
            }
            if q.squashfs {
                let device = ram.loop_lease.as_ref().map_or_else(|| String::from("none"), |lease| lease.source());
                if info {
                    let _ = writeln!(out, "{} {} {}:{} {} {} ro,nosuid,nodev,noexec{} - squashfs {device} ro",
                        id, parent, q.dev >> 8, q.dev & 255, source, target, shared);
                } else {
                    let _ = writeln!(out, "{device} {} squashfs ro,nosuid,nodev,noexec 0 0", target);
                }
                continue;
            }
            let exec = if q.noexec { ",noexec" } else { "" };
            let access = if ram.readonly { "ro" } else { "rw" };
            let atime = if q.strict_atime { "strictatime" } else { "relatime" };
            let nodev = if q.char_devices { "" } else { ",nodev" };
            let options = format!("{},nosuid{}{},{}", access, nodev, exec, atime);
            if info {
                let _ = writeln!(out, "{} {} {}:{} {} {} {}{} - tmpfs tmpfs rw,size={}k,nr_inodes={}",
                    id, parent, q.dev >> 8, q.dev & 255, source, target, options, shared, q.max_pages * 4, q.max_nodes);
            } else {
                let _ = writeln!(out, "tmpfs {} tmpfs {},size={}k,nr_inodes={} 0 0", target, options, q.max_pages * 4, q.max_nodes);
            }
        } else if source == "/proc/sys" && matches!(bind.entry, Some(crate::task::linux_identity::BindEntry::Proc { .. })) {
            if info {
                let _ = writeln!(out,"{} {} 0:2 /sys {} ro,nosuid,nodev,noexec,relatime - proc proc rw",id,parent,target);
            } else {
                let _ = writeln!(out,"proc {} proc ro,nosuid,nodev,noexec,relatime 0 0",target);
            }
        } else if source == "/proc" {
            show_proc(&mut out, id, parent, &target);
        } else {
            let mut opts = String::from(if bind.flags & mounts::MS_RDONLY != 0 { "ro" } else { "rw" });
            if bind.flags & mounts::MS_NOSUID != 0 { opts.push_str(",nosuid"); }
            if bind.flags & mounts::MS_NODEV != 0 { opts.push_str(",nodev"); }
            opts.push_str(",relatime");
            if info {
                let _ = writeln!(out, "{} {} {}:{} {} {} {}{} - rootfs /dev/root rw",
                    id, parent, dev >> 8, dev & 0xff, source, target, opts, shared);
            } else {
                let _ = writeln!(out, "/dev/root {} rootfs {} 0 0", target, opts);
            }
            if source == "/" {
                // Synthetic proc children must not reuse a regular bind ID.
                show_proc(&mut out, i + 3 + mounts::MAX_BINDS, id,
                    &format!("{}/proc", target.trim_end_matches('/')));
            }
        }
    }
    Some(out)
}

fn linux_proc_mounts() -> String {
    if let Some(snapshot) = private_mounts(false) {
        return snapshot;
    }
    let mut out = String::new();
    let mounts = crate::fs::vfs::list_mounts();
    if mounts.is_empty() {
        out.push_str("/dev/root / rootfs rw,relatime 0 0\n");
    } else {
        for (path, fs_name, dev_id) in mounts {
            let linux_path = if path == LXE_ROOTFS {
                "/"
            } else {
                path.as_str()
            };
            let dev_name = linux_blockdev_name(dev_id as u8)
                .map(|name| format!("/dev/{}", name))
                .unwrap_or_else(|| String::from("/dev/root"));
            let linux_fs = linux_fs_name(fs_name);
            let opts = if linux_fs == "iso9660" {
                "ro,relatime"
            } else {
                "rw,relatime"
            };
            let _ = writeln!(out, "{} {} {} {} 0 0", dev_name, linux_path, linux_fs, opts);
        }
    }
    out.push_str("proc /proc proc rw,nosuid,nodev,noexec,relatime 0 0\n");
    devices::show(&mut out, false);
    show_initial_shm(&mut out, 0, 1, false);
    out
}

fn linux_proc_mountinfo() -> String {
    if let Some(snapshot) = private_mounts(true) {
        return snapshot;
    }
    let mut out = String::new();
    let mounts = crate::fs::vfs::list_mounts();
    let mut id = 1u32;
    if mounts.is_empty() {
        out.push_str("1 0 0:1 / / rw,relatime - rootfs /dev/root rw\n");
        id = 2;
    } else {
        for (path, fs_name, dev_id) in mounts {
            let linux_path = if path == LXE_ROOTFS {
                "/"
            } else {
                path.as_str()
            };
            let dev_name = linux_blockdev_name(dev_id as u8)
                .map(|name| format!("/dev/{}", name))
                .unwrap_or_else(|| String::from("/dev/root"));
            let linux_fs = linux_fs_name(fs_name);
            let _ = writeln!(
                out,
                "{} 0 8:{} / {} rw,relatime - {} {} rw",
                id, dev_id, linux_path, linux_fs, dev_name
            );
            id = id.saturating_add(1);
        }
    }
    let _ = writeln!(
        out,
        "{} 1 0:2 / /proc rw,nosuid,nodev,noexec,relatime - proc proc rw",
        id
    );
    devices::show(&mut out, true);
    show_initial_shm(&mut out, id as usize + 1, 1, true);
    out
}

fn linux_proc_partitions() -> String {
    let mut out = String::from("major minor  #blocks  name\n\n");
    for dev in crate::drivers::storage::blockdev::list_devices() {
        let blocks_1k = dev.size_sectors / 2;
        let minor = dev.id as u32;
        let _ = writeln!(out, "   8 {:>5} {:>10} {}", minor, blocks_1k, dev.name());
    }
    out
}

fn linux_blockdev_name(dev_id: u8) -> Option<String> {
    crate::drivers::storage::blockdev::get_device(dev_id).map(|dev| dev.name())
}

fn linux_fs_name(fs_name: &str) -> &str {
    match fs_name {
        "exfat" | "ntfs" | "iso9660" => fs_name,
        "fat16" => "vfat",
        "devfs" => "devtmpfs",
        "fuse" => "fuse",
        "smb" => "cifs",
        "overlay" => "overlay",
        _ => "rootfs",
    }
}

fn proc_thread(pid: u32) -> Option<crate::task::scheduler::ThreadInfo> {
    let mut info = crate::task::scheduler::list_threads().into_iter().find(|thread| thread.tid == pid)?;
    info.tid = crate::task::scheduler::linux_pid_translate(pid, false)?;
    let parent = crate::task::scheduler::process_of(pid).map_or(info.parent_tid, |p| p.parent);
    info.parent_tid = crate::task::scheduler::linux_pid_visible(parent);
    Some(info)
}

fn proc_state_char(state: &str) -> &'static str {
    match state {
        "running" | "ready" => "R",
        "stopped" => "T",
        _ => "S",
    }
}

fn proc_state_name(state: &str) -> &'static str {
    match state {
        "running" | "ready" => "R (running)",
        "stopped" => "T (stopped)",
        _ => "S (sleeping)",
    }
}

fn sanitize_comm(name: &str) -> String {
    name.chars()
        .filter(|ch| *ch != '(' && *ch != ')' && *ch != '\n' && *ch != '\0')
        .collect()
}

/// The files of a process belong to its user, all others to the caller.
fn proc_owner(file: u16, pid: u32) -> (u32, u32) {
    let of_process = matches!(
        file,
        LINUX_PROC_PID_DIR | LINUX_PROC_THREAD_DIR | LINUX_PROC_PID_STAT | LINUX_PROC_PID_STATUS | LINUX_PROC_PID_CMDLINE
            | LINUX_PROC_PID_COMM | LINUX_PROC_PID_STATM | LINUX_PROC_PID_FD_DIR | LINUX_PROC_PID_EXE
            | LINUX_PROC_PID_CWD | LINUX_PROC_PID_ROOT_LINK | LINUX_PROC_TASK | LINUX_PROC_PID_NS
            | LINUX_PROC_MAPS | LINUX_PROC_AUXV | OOM_ADJ | fdinfo::DIR
    );
    match crate::task::scheduler::thread_owner(pid).filter(|_| of_process) {
        Some((uid, gid)) => (namespace::shown_owner(uid as u32, true), namespace::shown_owner(gid as u32, false)),
        None => (handlers::sys_getuid(), handlers::sys_getgid()),
    }
}

fn proc_inode(file: u16, pid: u32) -> u64 {
    PROCFS_INO_BASE + ((pid as u64) << 16) + file as u64
}

fn pack_proc_fd(pid: u32, fd: u32) -> Option<u32> {
    if pid > PROC_FD_PACK_MASK || fd > PROC_FD_PACK_MASK {
        return None;
    }
    Some((pid << PROC_FD_PACK_SHIFT) | fd)
}

fn unpack_proc_fd(packed: u32) -> (u32, u32) {
    (packed >> PROC_FD_PACK_SHIFT, packed & PROC_FD_PACK_MASK)
}

fn procfd_incref_kind(kind: crate::fs::fd_table::FdKind) {
    match kind {
        crate::fs::fd_table::FdKind::File { global_id } => crate::fs::vfs::incref(global_id),
        crate::fs::fd_table::FdKind::PipeRead { pipe_id } => {
            crate::ipc::anon_pipe::incref_read(pipe_id)
        }
        crate::fs::fd_table::FdKind::PipeWrite { pipe_id } => {
            crate::ipc::anon_pipe::incref_write(pipe_id)
        }
        crate::fs::fd_table::FdKind::PipeReadWrite { pipe_id } => {
            crate::ipc::anon_pipe::incref_duplex(pipe_id)
        }
        crate::fs::fd_table::FdKind::UnixPty { end } => { end.incref(); }
        crate::fs::fd_table::FdKind::LinuxProc { file, pid, .. } => {
            retain_proc_fd(file, pid);
        }
        crate::fs::fd_table::FdKind::LinuxPath { id } => {
            crate::syscall::linux::path_incref(id)
        }
        crate::fs::fd_table::FdKind::LinuxEvent { id } => {
            crate::syscall::linux::event_incref(id)
        }
        crate::fs::fd_table::FdKind::LinuxSocket { socket_id } => {
            crate::syscall::linux::socket_incref(socket_id)
        }
        _ => {}
    }
}

pub(super) fn procfd_decref_kind(kind: crate::fs::fd_table::FdKind) {
    match kind {
        crate::fs::fd_table::FdKind::File { global_id } => crate::fs::vfs::decref(global_id),
        crate::fs::fd_table::FdKind::PipeRead { pipe_id } => {
            crate::ipc::anon_pipe::decref_read(pipe_id)
        }
        crate::fs::fd_table::FdKind::PipeWrite { pipe_id } => {
            crate::ipc::anon_pipe::decref_write(pipe_id)
        }
        crate::fs::fd_table::FdKind::PipeReadWrite { pipe_id } => {
            crate::ipc::anon_pipe::decref_duplex(pipe_id)
        }
        crate::fs::fd_table::FdKind::UnixPty { end } => { end.decref(); }
        crate::fs::fd_table::FdKind::LinuxProc { file, pid, .. } => release_proc_fd(file, pid),
        crate::fs::fd_table::FdKind::LinuxPath { id } => {
            crate::syscall::linux::path_decref(id)
        }
        crate::fs::fd_table::FdKind::LinuxEvent { id } => {
            crate::syscall::linux::event_decref(id)
        }
        crate::fs::fd_table::FdKind::LinuxSocket { socket_id } => {
            crate::syscall::linux::socket_decref(socket_id)
        }
        _ => {}
    }
}

const LINUX_PROC_PID_SOCKET_TARGET: u16 = 141;

fn proc_fifo_info(packed: u32) -> Option<crate::ipc::anon_pipe::FifoInfo> {
    use crate::{fs::fd_table::FdKind, ipc::anon_pipe, task::scheduler};
    let (pid, fd) = unpack_proc_fd(packed);
    if !scheduler::linux_owns_fds(pid) { return None; }
    let kind = scheduler::thread_fd_get(pid, fd)?.kind;
    let info = match kind {
        FdKind::LinuxPath { id } => opath::fifo_info(id)?,
        FdKind::PipeRead { pipe_id } | FdKind::PipeWrite { pipe_id }
        | FdKind::PipeReadWrite { pipe_id } => anon_pipe::fifo_info(pipe_id)?,
        _ => return None,
    };
    (scheduler::thread_fd_get(pid, fd)?.kind == kind).then_some(info)
}

/// Never hold the socket lock across a scheduler lookup. A concurrent
/// close can recycle both the FD and the socket slot. Check the unique
/// inode on either side of the final access check to reject slot reuse.
fn proc_socket_inode(packed: u32) -> Option<u64> {
    use crate::task::scheduler;
    let (pid, fd) = unpack_proc_fd(packed);
    let id = scheduler::linux_proc_socket_id(pid, fd)?;
    let ino = socket::inode(id)?;
    (scheduler::linux_proc_socket_id(pid, fd) == Some(id)
        && socket::inode(id) == Some(ino)).then_some(ino)
}

/// Keep foreign filenames private. A closed stdin in an OCI runtime is
/// normally the native null device. Revalidate after dropping the VFS lock.
fn child_stdio_link(pid: u32, fd: u32) -> Option<String> {
    use crate::fs::fd_table::FdKind;
    use crate::task::scheduler::linux_child_stdio;
    let kind = linux_child_stdio(pid, fd)?;
    match kind {
        FdKind::PipeRead { pipe_id } | FdKind::PipeWrite { pipe_id }
        | FdKind::PipeReadWrite { pipe_id } => Some(format!("pipe:[{}]", pipe_id)),
        FdKind::File { global_id } if crate::fs::vfs::get_fd_path(global_id).ok()?.as_str() == "/dev/null"
            && linux_child_stdio(pid, fd)? == kind => Some(String::from("/dev/null")),
        _ => None,
    }
}

fn linux_proc_fd_link_target(packed: u32) -> Option<String> {
    let (pid, fd) = unpack_proc_fd(packed);
    if !crate::task::scheduler::linux_owns_fds(pid) {
        if let Some(link) = child_stdio_link(pid, fd) {
            return Some(link);
        }
        return proc_socket_inode(packed).map(|ino| format!("socket:[{}]", ino));
    }
    let entry = crate::task::scheduler::thread_fd_get(pid, fd)?;
    match entry.kind {
        crate::fs::fd_table::FdKind::File { global_id } => {
            #[cfg(target_arch = "x86_64")]
            if let Some((object, _)) = crate::fs::vfs::shm::get(global_id) {
                use crate::fs::vfs::shm::Label;
                match &object.name {
                    Label::Memfd(name) => return Some(format!("/memfd:{} (deleted)", name)),
                    Label::Unlinked(path) if linux_path_under_rootfs(&current_linux_rootfs(), path) => {
                        return Some(format!("{} (deleted)", linux_strip_rootfs(path)));
                    }
                    Label::Unlinked(_) => {}
                }
            }
            crate::fs::vfs::get_fd_path(global_id).ok()
                .map(|path| linux_strip_rootfs(&path))
                .or_else(|| Some(format!("anon_inode:[file{}]", global_id)))
        }
        crate::fs::fd_table::FdKind::PipeRead { pipe_id }
        | crate::fs::fd_table::FdKind::PipeReadWrite { pipe_id }
        | crate::fs::fd_table::FdKind::PipeWrite { pipe_id } => Some(format!("pipe:[{}]", pipe_id)),
        crate::fs::fd_table::FdKind::UnixPty { end } => {
            Some(if end.master { String::from("/dev/pts/ptmx") } else { format!("/dev/pts/{}", crate::ipc::pty::Endpoint::owner(end.id, false)?.3) })
        }
        crate::fs::fd_table::FdKind::Tty | crate::fs::fd_table::FdKind::PtySlave { .. } => {
            Some(String::from("/dev/tty"))
        }
        crate::fs::fd_table::FdKind::LinuxProc { file, pid, mount, .. } => {
            if file == objects::UTS { return Some(format!("uts:[{}]", proc_inode(file, pid))); }
            if file == objects::IPC { return Some(format!("ipc:[{}]", proc_inode(file, pid))); }
            if file == LINUX_PROC_NS_NET {
                return Some(format!("net:[{}]", proc_inode(file, pid)));
            }
            if file == mqueue::FD && mount == 0 {
                return mqueue::path(file, pid).map(|p| String::from(&p[mqueue::PREFIX.len()..]));
            }
            let path = linux_proc_fd_path(file, pid).unwrap_or_else(|| String::from("/proc"));
            mounts::proc_alias(mount, path)
        }
        crate::fs::fd_table::FdKind::LinuxSocket { .. } => {
            proc_socket_inode(packed).map(|ino| format!("socket:[{}]", ino))
        }
        crate::fs::fd_table::FdKind::LinuxPath { id } => opath::shown(id),
        crate::fs::fd_table::FdKind::LinuxEvent { id } => Some(String::from(event::name(id))),
        crate::fs::fd_table::FdKind::LinuxFramebuffer { .. } => Some(String::from("/dev/fb0")),
        crate::fs::fd_table::FdKind::None => None,
    }.filter(|path| !path.contains('\0'))
}

fn same_address_space(pid: u32) -> bool {
    use crate::task::scheduler;
    scheduler::current_thread_page_directory()
        .is_some_and(|pd| scheduler::thread_page_directory(pid) == Some(pd))
}

fn linux_proc_auxv(pid: u32) -> Vec<u8> {
    // Recheck on every read. A descriptor can be passed or inherited, and
    // the vector contains addresses that must not cross address spaces.
    let Some(pd) = crate::task::scheduler::current_thread_page_directory() else {
        return Vec::new();
    };
    if crate::task::scheduler::thread_page_directory(pid) != Some(pd) {
        return Vec::new();
    }
    let mut snapshot = None;
    crate::memory::vma::edit_maps(pd, |maps| snapshot = maps.auxv.clone());
    snapshot.map_or_else(Vec::new, |bytes| bytes.to_vec())
}

fn linux_proc_maps(pid: u32) -> Vec<u8> {
    use crate::task::scheduler::linux_visible_space;
    // Checked on every read: a descriptor may be passed on.
    let Some(pd) = linux_visible_space(pid) else { return Vec::new() };
    let mut snapshot = crate::memory::vma::linux_maps::Maps::default();
    crate::memory::vma::edit_maps(pd, |maps| snapshot = maps.clone());
    // It may have ended meanwhile, and another one got its page directory.
    if linux_visible_space(pid) != Some(pd) {
        return Vec::new();
    }
    let mut out = String::new();
    let root = current_linux_rootfs();
    for m in snapshot.regions {
        let path = m.name.as_deref().unwrap_or("");
        let (dev, ino) = if path.starts_with('/') {
            linux_stat_identity(&format!("{root}{path}"))
        } else {
            (0, 0)
        };
        let perm = |mask, c| if m.prot & mask != 0 { c } else { '-' };
        let _ = write!(
            out,
            "{:08x}-{:08x} {}{}{}{} {:08x} {:02x}:{:02x} {}",
            m.start,
            m.end,
            perm(1, 'r'),
            perm(2, 'w'),
            perm(4, 'x'),
            if m.shared { 's' } else { 'p' },
            m.offset,
            dev >> 8,
            dev & 255,
            ino
        );
        if !path.is_empty() {
            out.push(' ');
            for c in path.chars() {
                if c == '\n' {
                    out.push_str("\\012");
                } else {
                    out.push(c);
                }
            }
        }
        out.push('\n');
    }
    out.into_bytes()
}
