//! Listing the folders of /proc. The entries are made for each call.
use super::*;

struct ProcDirEntry {
    name: String,
    ino: u64,
    dtype: u8,
}

pub(in crate::syscall::linux) fn linux_getdents64_proc(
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

pub(in crate::syscall::linux) fn linux_getdents_proc(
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
            push_dirent(&mut entries, "dev", proc_inode(NET_DEV, 0), DT_REG);
        }
        LINUX_PROC_ROOT_DIR => {
            push_dirent(&mut entries, "cgroups", proc_inode(devices::CONTROLLERS, 0), DT_REG);
            push_dirent(&mut entries, "net", proc_inode(LINUX_PROC_NET, 0), DT_DIR);
            push_dirent(&mut entries, "vmstat", proc_inode(VMSTAT, 0), DT_REG);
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
        SYS_USER_DIR => push_dirent(&mut entries, "max_user_namespaces", proc_inode(USER_NAMESPACES, 0), DT_REG),
        LINUX_PROC_SYS_DIR => {
            push_dirent(&mut entries, "net", proc_inode(SYS_NET_DIR, 0), DT_DIR);
            push_dirent(&mut entries, "user", proc_inode(SYS_USER_DIR, 0), DT_DIR);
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
