//! /proc and /sys for Linux programs, made from the state of the kernel. This
//! file finds what a path names, checks who may see it and collects contents.
//! No file exists on the disk.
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
mod directory;
mod mount_table;
mod open;
mod process_files;
mod system;
pub(super) use directory::{linux_getdents64_proc, linux_getdents_proc};
use mount_table::{linux_proc_mountinfo, linux_proc_mounts};
pub(super) use open::{anonymous_executable, executable_path, linux_open_proc_fd_entry, linux_open_proc_file};
use open::{open_proc_file_on, stat_anonymous_exe};
use process_files::{linux_proc_auxv, linux_proc_maps, linux_proc_pid_cmdline, linux_proc_pid_comm, linux_proc_pid_stat, linux_proc_pid_statm, linux_proc_pid_status, same_address_space};
use system::{linux_blockdev_name, linux_proc_cpuinfo, linux_proc_loadavg, linux_proc_meminfo, linux_proc_partitions, linux_proc_system_stat, linux_proc_uptime, network_devices, vmstat};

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
const NET_DEV: u16 = 170;
const VMSTAT: u16 = 171;
// 172 is the target of a descriptor.
const SYS_USER_DIR: u16 = 173;
const USER_NAMESPACES: u16 = 174;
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
/// Bits of the descriptor in a packed number. The highest bit chooses: programs
/// that raise their limit have more, and the process number gets the rest.
const PROC_FD_BITS: [u32; 2] = [10, 13];
const PROC_FD_MANY: u32 = 1 << 31;
const _: () = assert!(crate::fs::fd_table::HARD_MAX_FDS == 1 << PROC_FD_BITS[1]);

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
        "net/dev" | "self/net/dev" => Some((NET_DEV, 0)),
        "vmstat" => Some((VMSTAT, 0)),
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
        "sys/user" => Some((SYS_USER_DIR, 0)),
        "sys/user/max_user_namespaces" => Some((USER_NAMESPACES, 0)),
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
        Some((LINUX_PROC_PID_FD_ENTRY, packed)) if !nofollow && own_descriptor(packed).is_some() => Some((FD_TARGET, packed)),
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
        NET_DEV => Some(String::from("/proc/net/dev")),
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
        SYS_USER_DIR => Some(String::from("/proc/sys/user")),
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
            | SYS_NET_DIR | SYS_IPV4_DIR | SYS_USER_DIR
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
        VMSTAT => vmstat().into_bytes(),
        NET_DEV => network_devices().into_bytes(),
        LINUX_PROC_CPUINFO => linux_proc_cpuinfo().into_bytes(),
        LINUX_PROC_LOADAVG => linux_proc_loadavg().into_bytes(),
        LINUX_PROC_VERSION => alloc::format!("Linux version {} (anyOS)\n", super::process::RELEASE).into_bytes(),
        LINUX_PROC_MAPS => linux_proc_maps(pid),
        LINUX_PROC_AUXV => linux_proc_auxv(pid),
        LINUX_PROC_PID_STATM => linux_proc_pid_statm(pid).into_bytes(),
        LINUX_PROC_FIPS_ENABLED => b"0\n".to_vec(),
        CAP_LAST_CAP => format!("{}\n", crate::task::linux_identity::CAP_LAST).into_bytes(),
        USER_NAMESPACES => format!("{}\n", namespace::most_users()).into_bytes(),
        LINUX_PROC_OVERFLOWUID | LINUX_PROC_OVERFLOWGID => {
            format!("{}\n", crate::task::linux_identity::OVERFLOW).into_bytes()
        }
        _ => Vec::new(),
    }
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
    if file == FD_TARGET { return own_descriptor(pid).map_or(linux_err(ENOENT), |fd| linux_fstat(fd, stat_ptr)); }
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
    if file == FD_TARGET { return own_descriptor(pid).map_or(linux_err(ENOENT), |fd| fs::linux_fstatx(fd, statx_ptr)); }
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
    let many = fd >> PROC_FD_BITS[0] != 0;
    let bits = PROC_FD_BITS[many as usize];
    if pid >= PROC_FD_MANY >> bits || fd >> bits != 0 {
        return None;
    }
    Some((many as u32) << 31 | pid << bits | fd)
}

fn unpack_proc_fd(packed: u32) -> (u32, u32) {
    let bits = PROC_FD_BITS[(packed >> 31) as usize];
    let rest = packed & !PROC_FD_MANY;
    (rest >> bits, rest & ((1 << bits) - 1))
}

#[cfg(feature = "kunit")]
pub(crate) fn descriptor_names(ctx: &mut crate::kunit::TestContext) {
    let last = crate::fs::fd_table::HARD_MAX_FDS as u32 - 1;
    let kept = |pid, fd| pack_proc_fd(pid, fd).map(unpack_proc_fd) == Some((pid, fd));
    for pid in [1, 65535, 65536, 86591, 262_143] {
        ctx.expect_true([0, 3, 1023, 1024, last].iter().all(|&fd| kept(pid, fd)), "process and descriptor");
    }
    ctx.expect_true(kept(2_097_151, 0) && kept(2_097_151, 1023), "the last process");
    ctx.expect_true(pack_proc_fd(2_097_152, 0).is_none() && pack_proc_fd(262_144, 1024).is_none(), "no such process");
    ctx.expect_true(pack_proc_fd(1, last + 1).is_none(), "no such descriptor");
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

const LINUX_PROC_PID_SOCKET_TARGET: u16 = 169;
/// What is behind a name in /proc/self/fd, unless one of the above
const FD_TARGET: u16 = 172;

/// The number of a descriptor that the caller has open itself. Those of other
/// processes are hidden, and a child of vfork may have others than its parent.
fn own_descriptor(packed: u32) -> Option<u32> {
    use crate::task::scheduler;
    let (pid, fd) = unpack_proc_fd(packed);
    let own = scheduler::linux_owns_fds(pid)
        && scheduler::thread_fd_get(pid, fd)?.kind == scheduler::current_fd_get(fd)?.kind;
    own.then_some(fd)
}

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
        crate::fs::fd_table::FdKind::PtySlave { pty_id } if crate::ipc::pty::has_window(pty_id) => {
            Some(format!("/dev/pts/{pty_id}"))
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
