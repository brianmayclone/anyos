//! /proc/PID/mounts and mountinfo. A program with mounts of its own gets those,
//! others the ones of the Linux folder.
use super::*;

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
    let show_proc = |out: &mut String, id: usize, parent: usize, target: &str, access: &str| {
        if info {
            let _ = writeln!(out, "{} {} 0:2 / {} {access},nosuid,nodev,noexec,relatime - proc proc rw",
                id, parent, target);
        } else {
            let _ = writeln!(out, "proc {} proc {access},nosuid,nodev,noexec,relatime 0 0", target);
        }
    };
    if !entries.iter().any(|b| b.target.as_ref() == "/") {
        if info {
            let _ = writeln!(out, "1 0 {}:{} / / rw,relatime - rootfs /dev/root rw", dev >> 8, dev & 0xff);
        } else {
            out.push_str("/dev/root / rootfs rw,relatime 0 0\n");
        }
        show_proc(&mut out, 2, 1, "/proc", "rw");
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
            show_proc(&mut out, id, parent, &target, if bind.flags & mounts::MS_RDONLY != 0 { "ro" } else { "rw" });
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
                let proc = format!("{}/proc", target.trim_end_matches('/'));
                if !entries.iter().any(|b| b.target.as_ref() == proc) {
                    show_proc(&mut out, i + 3 + mounts::MAX_BINDS, id, &proc, "rw");
                }
            }
        }
    }
    Some(out)
}

pub(super) fn linux_proc_mounts() -> String {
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

pub(super) fn linux_proc_mountinfo() -> String {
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
