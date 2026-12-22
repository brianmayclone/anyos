//! Linux cgroup v1 interface to the native per-launch device controller.
//! Directory handles carry a non-reused kernel ID. No policy is stored in
//! the rootfs, and removing a group invalidates outstanding control files.
use super::*;
use crate::{
    fs::{
        fd_table::{FdFlags, FdKind},
        vfs::tmpfs,
    },
    task::{
        device_groups::{Controller, Error, Member, Selector},
        scheduler,
    },
};
use alloc::format;
use core::fmt::Write;

pub(super) const MOUNT: &str = "/sys/fs/cgroup";
pub(super) const SERVICE: &str = "/sys/fs/cgroup/systemd";
pub(super) const CPU: &str = "/sys/fs/cgroup/cpu";
pub(super) const CPUACCT: &str = "/sys/fs/cgroup/cpuacct";
pub(super) const PIDS: &str = "/sys/fs/cgroup/pids";
const ROOT: &str = "/sys/fs/cgroup/devices";
pub(super) const DIR: u16 = 0x400;
const PROCS: u16 = DIR + 1;
const TASKS: u16 = DIR + 2;
const ALLOW: u16 = DIR + 3;
const DENY: u16 = DIR + 4;
const LIST: u16 = DIR + 5;
pub(super) const MEMBERSHIP: u16 = DIR + 6;
pub(super) const CONTROLLERS: u16 = DIR + 7;
const MAX: u16 = DIR + 8;
const CURRENT: u16 = DIR + 9;
const EVENTS: u16 = DIR + 10;
const USAGE: u16 = DIR + 11;
const CPU_STAT: u16 = DIR + 12;
const QUOTA: u16 = DIR + 13;
const PERIOD: u16 = DIR + 14;
const THROTTLE: u16 = DIR + 15;
const FILES: [(&str, u16); 13] = [
    ("cpu.cfs_quota_us", QUOTA),
    ("cpu.cfs_period_us", PERIOD),
    ("cpu.stat", THROTTLE),
    ("cpuacct.usage", USAGE),
    ("cpuacct.stat", CPU_STAT),
    ("pids.max", MAX),
    ("pids.current", CURRENT),
    ("pids.events", EVENTS),
    ("cgroup.procs", PROCS),
    ("tasks", TASKS),
    ("devices.allow", ALLOW),
    ("devices.deny", DENY),
    ("devices.list", LIST),
];

fn current() -> Option<Member> {
    Some(scheduler::current_linux_identity().devices?.devices)
}

fn hierarchy(controller: Controller) -> Option<Member> {
    Some(
        scheduler::current_linux_identity()
            .devices?
            .member(controller)
            .clone(),
    )
}

fn controller_for(id: u32) -> Controller {
    let Some(m) = scheduler::current_linux_identity().devices else {
        return Controller::Devices;
    };
    if m.cpu.by_id(id).is_some() {
        Controller::Cpu
    } else if m.cpuacct.by_id(id).is_some() {
        Controller::Cpuacct
    } else if m.pids.by_id(id).is_some() {
        Controller::Pids
    } else if m.service.by_id(id).is_some() {
        Controller::Systemd
    } else {
        Controller::Devices
    }
}

pub(super) fn controller_info(controller: Controller) -> (&'static str, u32) {
    match controller {
        Controller::Systemd => ("name=systemd", 61),
        Controller::Pids => ("pids", 63),
        Controller::Cpuacct => ("cpuacct", 64),
        Controller::Cpu => ("cpu", 65),
        Controller::Devices => ("devices", 60),
    }
}

pub(super) fn controller_suffix(controller: Controller) -> &'static str {
    match controller {
        Controller::Systemd => "/systemd",
        Controller::Pids => "/pids",
        Controller::Cpuacct => "/cpuacct",
        Controller::Cpu => "/cpu",
        Controller::Devices => "/devices",
    }
}

fn exposes(controller: Controller, file: u16, root: bool) -> bool {
    match file {
        PROCS | TASKS => true,
        PERIOD | QUOTA | THROTTLE => controller == Controller::Cpu,
        USAGE | CPU_STAT => controller == Controller::Cpuacct,
        MAX | CURRENT | EVENTS => controller == Controller::Pids && !root,
        _ => controller == Controller::Devices,
    }
}

pub(super) fn dev(id: u32) -> u32 {
    controller_info(controller_for(id)).1
}

fn current_pids_root() -> bool {
    hierarchy(Controller::Pids).is_some_and(|m| m.group.root())
}

fn may_control(file: u16) -> bool {
    match file {
        LIST | CURRENT | EVENTS | USAGE | CPU_STAT | THROTTLE => false,
        MAX => admin() && current_pids_root(),
        QUOTA | PERIOD => admin() && hierarchy(Controller::Cpu).is_some_and(|m| m.group.root()),
        _ => admin(),
    }
}

fn admin() -> bool {
    let identity = scheduler::current_linux_identity();
    identity.scope.is_none()
        && identity.may_admin_mounts(scheduler::current_thread_uid() as u32)
        && identity.devices.is_some_and(|m| m.devices.group.root())
}

pub(super) fn mounted(file: u16) -> bool {
    matches!(
        file & !(PROC_WRITEONLY | PROC_WRITABLE),
        DIR..=LIST | MAX..=THROTTLE
    )
}

pub(super) fn route(local: &str) -> Option<tmpfs::Route> {
    if !linux_path_under_rootfs("/sys", local) {
        return None;
    }
    if !linux_path_under_rootfs(MOUNT, local) {
        let Ok(volume) = tmpfs::sysfs::volume() else {
            return Some(tmpfs::Route::Hidden);
        };
        let suffix = &local["/sys".len()..];
        return Some(tmpfs::Route::Ram(
            volume,
            String::from(if suffix.is_empty() { "/" } else { suffix }),
        ));
    }
    let Some(volume) = current()?.mount() else {
        return Some(tmpfs::Route::Hidden);
    };
    let suffix = &local[MOUNT.len()..];
    Some(tmpfs::Route::Ram(
        volume,
        String::from(if suffix.is_empty() { "/" } else { suffix }),
    ))
}

pub(super) fn show(out: &mut String, info: bool) {
    if let Ok(sys) = tmpfs::sysfs::volume() {
        let dev = sys.quota.dev;
        if info {
            let _ = writeln!(
                out,
                "44999 1 {}:{} / /sys ro,nosuid,nodev,noexec - sysfs sysfs ro",
                dev >> 8,
                dev & 255
            );
        } else {
            out.push_str("sysfs /sys sysfs ro,nosuid,nodev,noexec 0 0\n");
        }
    }
    let Some(vol) = current().and_then(|m| m.mount()) else {
        return;
    };
    let dev = vol.quota.dev;
    if info {
        let _ = writeln!(
            out,
            "45000 44999 {}:{} / {MOUNT} ro,nosuid,nodev,noexec - tmpfs tmpfs ro",
            dev >> 8,
            dev & 255
        );
        let _ = writeln!(
            out,
            "45001 45000 0:60 / {ROOT} rw,nosuid,nodev,noexec - cgroup cgroup rw,devices"
        );
        let _ = writeln!(
            out,
            "45005 45000 0:65 / {CPU} rw,nosuid,nodev,noexec - cgroup cgroup rw,cpu\n45004 45000 0:64 / {CPUACCT} rw,nosuid,nodev,noexec - cgroup cgroup rw,cpuacct\n45003 45000 0:63 / {PIDS} rw,nosuid,nodev,noexec - cgroup cgroup rw,pids\n45002 45000 0:61 / {SERVICE} rw,nosuid,nodev,noexec - cgroup cgroup rw,name=systemd"
        );
    } else {
        let _ = writeln!(
            out,
            "cgroup {CPU} cgroup rw,nosuid,nodev,noexec,cpu 0 0\ncgroup {CPUACCT} cgroup rw,nosuid,nodev,noexec,cpuacct 0 0\ncgroup {PIDS} cgroup rw,nosuid,nodev,noexec,pids 0 0\ncgroup {SERVICE} cgroup rw,nosuid,nodev,noexec,name=systemd 0 0"
        );
        let _ = writeln!(out, "tmpfs {MOUNT} tmpfs ro,nosuid,nodev,noexec 0 0");
        let _ = writeln!(
            out,
            "cgroup {ROOT} cgroup rw,nosuid,nodev,noexec,devices 0 0"
        );
    }
}

fn local(path: &str) -> Option<(Controller, &str)> {
    for (root, controller) in [
        (ROOT, Controller::Devices),
        (SERVICE, Controller::Systemd),
        (PIDS, Controller::Pids),
        (CPUACCT, Controller::Cpuacct),
        (CPU, Controller::Cpu),
    ] {
        if linux_path_under_rootfs(root, path) {
            return Some((
                controller,
                if path == root {
                    "/"
                } else {
                    &path[root.len()..]
                },
            ));
        }
    }
    None
}

/// Only the caller's own launch and membership can supply a private
/// controller root. The mount pin prevents removal and path reuse.
pub(super) fn pin(
    path: &str,
) -> Option<(
    alloc::sync::Arc<crate::task::device_groups::Group>,
    Controller,
)> {
    let (controller, relative) = local(path)?;
    let member = hierarchy(controller)?;
    (relative == member.group.path).then_some((member.group, controller))
}

pub(super) fn lookup(path: &str) -> Option<(u16, u32)> {
    let (controller, path) = local(path)?;
    let m = hierarchy(controller)?;
    if let Some((parent, name)) = path.rsplit_once('/') {
        if let Some((_, file)) = FILES.iter().find(|(n, _)| *n == name) {
            if !exposes(controller, *file, parent.is_empty()) {
                return None;
            }
            let group = m.find(if parent.is_empty() { "/" } else { parent })?;
            return Some((*file, group.id));
        }
    }
    Some((DIR, m.find(path)?.id))
}

pub(super) fn path(file: u16, id: u32) -> Option<String> {
    let controller = controller_for(id);
    let group = hierarchy(controller)?.by_id(id)?;
    let root = match controller {
        Controller::Systemd => SERVICE,
        Controller::Devices => ROOT,
        Controller::Pids => PIDS,
        Controller::Cpuacct => CPUACCT,
        Controller::Cpu => CPU,
    };
    let mut name = format!("{root}{}", group.path.trim_end_matches('/'));
    if file != DIR {
        name.push('/');
        name.push_str(FILES.iter().find(|(_, f)| *f == file)?.0);
    }
    Some(name)
}

pub(super) fn entries(id: u32) -> Vec<(String, u16, u32)> {
    let controller = controller_for(id);
    let Some(m) = hierarchy(controller) else {
        return Vec::new();
    };
    let Some(group) = m.by_id(id) else {
        return Vec::new();
    };
    let mut entries = Vec::new();
    for (name, file) in FILES {
        if !exposes(controller, file, group.root()) {
            continue;
        }
        entries.push((String::from(name), file, id));
    }
    for child in m.children(id) {
        if let Some((_, name)) = child.path.rsplit_once('/') {
            entries.push((String::from(name), DIR, child.id));
        }
    }
    entries
}

fn errno(e: Error) -> i32 {
    match e {
        Error::Missing => ENOENT,
        Error::Exists => EEXIST,
        Error::Busy => EBUSY,
        Error::Denied => EPERM,
        Error::Full => 28,
        Error::Unsupported => EOPNOTSUPP,
    }
}

pub(super) fn change_dir(native: &str, create: bool) -> Option<u64> {
    if !native.contains(MOUNT) {
        return None;
    }
    let name = linux_strip_rootfs(native);
    let visible = mounts::pseudo(&name);
    let (controller, rel) = local(&visible)?;
    if visible != name || mounts::readonly(native) {
        return Some(linux_err(30));
    }
    if !admin() || (controller == Controller::Pids && !current_pids_root())
        || (controller == Controller::Cpu && !may_control(QUOTA)) {
        return Some(linux_err(EPERM));
    }
    if rel
        .rsplit('/')
        .next()
        .is_some_and(|name| FILES.iter().any(|(n, _)| *n == name))
    {
        return Some(linux_err(if create { EEXIST } else { ENOTDIR }));
    }
    if rel
        .bytes()
        .any(|b| b.is_ascii_control() || matches!(b, b' ' | b'\\' | b':'))
    {
        return Some(linux_err(EINVAL));
    }
    let m = hierarchy(controller)?;
    let result = if create { m.create(rel) } else { m.remove(rel) };
    Some(result.map_or_else(|e| linux_err(errno(e)), |_| 0))
}

pub(super) fn access(file: u16, mask: u64) -> u64 {
    if (mask & 1 != 0 && file != DIR)
        || (mask & 2 != 0 && !may_control(file))
        || (mask & 4 != 0 && matches!(file, ALLOW | DENY))
    {
        linux_err(EACCES)
    } else {
        0
    }
}

pub(super) fn open(abs: &str, file: u16, id: u32, flags: u64) -> u64 {
    let mount = mounts::proc_mount_id(abs);
    if path(file, id)
        .and_then(|path| mounts::proc_alias(mount, path))
        .as_deref()
        != Some(abs)
    {
        return linux_err(ENOENT);
    }
    if mount != 0 && flags & opath::O_PATH == 0 && flags & (3 | 0o1000) != 0 {
        return linux_err(30); // EROFS
    }
    if flags & 0o200000 != 0 && file != DIR {
        return linux_err(ENOTDIR);
    }
    let write = flags & 3 != 0 && flags & opath::O_PATH == 0;
    if write && file == DIR {
        return linux_err(EISDIR);
    }
    if flags & 3 == 3
        || (write && !may_control(file))
        || (!write && flags & opath::O_PATH == 0 && matches!(file, ALLOW | DENY))
    {
        return linux_err(EACCES);
    }
    let mut file = file;
    if write {
        file |= PROC_WRITABLE;
    }
    if flags & 3 == 1 || flags & opath::O_PATH != 0 {
        file |= PROC_WRITEONLY;
    }
    let kind = FdKind::LinuxProc {
        file,
        pid: id,
        mount,
        position: 0,
    };
    let bits = FdFlags {
        cloexec: flags & 0o2000000 != 0,
        nonblock: flags & 0o4000 != 0,
    };
    scheduler::current_fd_alloc_flags(kind, bits).map_or_else(|| linux_err(EMFILE), u64::from)
}

pub(super) fn stat(file: u16, id: u32, ptr: u64, extended: bool) -> u64 {
    let file = file & !(PROC_WRITABLE | PROC_WRITEONLY);
    let mode = match file {
        DIR => 0o755,
        ALLOW | DENY => 0o200,
        LIST | CURRENT | EVENTS | USAGE | CPU_STAT | THROTTLE => 0o444,
        _ => 0o644,
    };
    let writer = if extended {
        write_linux_statx
    } else {
        write_linux_stat
    };
    writer(
        ptr,
        dev(id) as u64,
        ((id as u64) << 16) | file as u64,
        (file == DIR) as u32,
        0,
        0,
        0,
        mode,
        0,
    );
    0
}

pub(super) fn content(file: u16, id: u32) -> Vec<u8> {
    let Some(m) = hierarchy(if mounted(file) {
        controller_for(id)
    } else {
        Controller::Devices
    }) else {
        return Vec::new();
    };
    let mut out = String::new();
    match file {
        CONTROLLERS => {
            let _ = writeln!(
                out,
                "#subsys_name\thierarchy\tnum_cgroups\tenabled\ndevices\t1\t{}\t1",
                m.count()
            );
            if let Some(cpu) = hierarchy(Controller::Cpu) {
                let _ = writeln!(out, "cpu\t5\t{}\t1", cpu.count());
            }
            if let Some(cpu) = hierarchy(Controller::Cpuacct) {
                let _ = writeln!(out, "cpuacct\t4\t{}\t1", cpu.count());
            }
            if let Some(pids) = hierarchy(Controller::Pids) {
                let _ = writeln!(out, "pids\t3\t{}\t1", pids.count());
            }
        }
        MEMBERSHIP => {
            if let Some(target) = scheduler::device_membership(id) {
                let _ = writeln!(out, "1:devices:{}", target.devices.group.path);
                let _ = writeln!(out, "2:name=systemd:{}", target.service.group.path);
                let _ = writeln!(out, "3:pids:{}", target.pids.group.path);
                let _ = writeln!(out, "4:cpuacct:{}", target.cpuacct.group.path);
                let _ = writeln!(out, "5:cpu:{}", target.cpu.group.path);
            }
        }
        PROCS | TASKS if m.by_id(id).is_some() => {
            for tid in scheduler::device_members(id, file == TASKS) {
                let pid = scheduler::linux_pid_visible(tid);
                if pid != 0 {
                    let _ = writeln!(out, "{pid}");
                }
            }
        }
        QUOTA | PERIOD | THROTTLE => {
            let Some(group) = m.by_id(id) else { return Vec::new(); };
            let (quota, period, count, throttles, ns) = group.cpu_limits();
            match file {
                QUOTA => { let _ = writeln!(out, "{quota}"); }
                PERIOD => { let _ = writeln!(out, "{period}"); }
                _ => { let _ = writeln!(out, "nr_periods {count}\nnr_throttled {throttles}\nthrottled_time {ns}"); }
            }
        }
        USAGE | CPU_STAT => {
            let Some(group) = m.by_id(id) else { return Vec::new(); };
            let (user, system) = group.cpu_ticks();
            let hz = crate::arch::hal::timer_frequency_hz().max(1) as u128;
            if file == USAGE {
                let ns = (user as u128 + system as u128) * 1_000_000_000 / hz;
                let _ = writeln!(out, "{ns}");
            } else {
                let _ = writeln!(out, "user {}\nsystem {}", user as u128 * 100 / hz, system as u128 * 100 / hz);
            }
        }
        MAX | CURRENT | EVENTS => {
            let Some(group) = m.by_id(id) else {
                return Vec::new();
            };
            let budget = &group.tasks;
            match file {
                CURRENT => {
                    let _ = writeln!(out, "{}", scheduler::resources::pids_current(budget));
                }
                EVENTS => {
                    let _ = writeln!(out, "max {}", budget.denied());
                }
                _ if budget.limit() == u32::MAX => out.push_str("max\n"),
                _ => {
                    let _ = writeln!(out, "{}", budget.limit());
                }
            }
        }
        LIST => {
            let Some(group) = m.by_id(id) else {
                return Vec::new();
            };
            let policy = group.policy();
            if policy.default_allow {
                out.push_str("a *:* rwm\n");
            } else {
                for (rule, bits) in policy.exceptions {
                    out.push_str(if rule.block { "b " } else { "c " });
                    for (n, sep) in [(rule.major, ':'), (rule.minor, ' ')] {
                        if let Some(n) = n {
                            let _ = write!(out, "{n}");
                        } else {
                            out.push('*');
                        }
                        out.push(sep);
                    }
                    for (mask, letter) in [(1, 'r'), (2, 'w'), (4, 'm')] {
                        if bits & mask != 0 {
                            out.push(letter);
                        }
                    }
                    out.push('\n');
                }
            }
        }
        _ => {}
    }
    out.into_bytes()
}

fn rule(text: &str) -> Result<(Option<Selector>, u8), i32> {
    if text == "a" || text == "a *:* rwm" {
        return Ok((None, 7));
    }
    let mut fields = text.split_ascii_whitespace();
    let block = match fields.next() {
        Some("c") => false,
        Some("b") => true,
        _ => return Err(EINVAL),
    };
    let (major, minor) = fields
        .next()
        .and_then(|s| s.split_once(':'))
        .ok_or(EINVAL)?;
    let number = |name: &str| {
        if name == "*" {
            Ok(None)
        } else {
            name.parse::<u32>().map(Some).map_err(|_| EINVAL)
        }
    };
    let selector = Selector {
        block,
        major: number(major)?,
        minor: number(minor)?,
    };
    let mut bits = 0;
    for c in fields.next().ok_or(EINVAL)?.bytes() {
        bits |= match c {
            b'r' => 1,
            b'w' => 2,
            b'm' => 4,
            _ => return Err(EINVAL),
        };
    }
    if fields.next().is_some() || bits == 0 {
        return Err(EINVAL);
    }
    Ok((Some(selector), bits))
}

pub(super) fn write(file: u16, id: u32, ptr: u64, len: u64) -> u64 {
    fn apply(file: u16, id: u32, ptr: u64, len: u64) -> Result<(), i32> {
        if !admin() {
            return Err(EPERM);
        }
        if !(1..=4096).contains(&len) {
            return Err(EINVAL);
        }
        let bytes = handlers::helpers::copy_user_bytes(ptr, len as usize, 4096).ok_or(EFAULT)?;
        let text = core::str::from_utf8(&bytes).map_err(|_| EINVAL)?.trim();
        let mut m = hierarchy(controller_for(id)).ok_or(EPERM)?;
        match file {
            QUOTA | PERIOD => {
                let value = text.parse::<i64>().map_err(|_| EINVAL)?;
                let valid = if file == PERIOD {
                    (1000..=1_000_000).contains(&value)
                } else {
                    value == -1 || (1000..=u32::MAX as i64).contains(&value)
                };
                if !valid { return Err(EINVAL); }
                m.group = m.by_id(id).ok_or(ENOENT)?;
                if !scheduler::resources::set_cpu_limit(&m, file == QUOTA, value) {
                    return Err(EPERM);
                }
                Ok(())
            }
            MAX => {
                if !current_pids_root() {
                    return Err(EPERM);
                }
                let group = m.by_id(id).ok_or(ENOENT)?;
                if group.root() {
                    return Err(EPERM);
                }
                let value = match text {
                    "max" => u32::MAX,
                    _ => text
                        .parse::<u32>()
                        .ok()
                        .filter(|v| *v != u32::MAX)
                        .ok_or(EINVAL)?,
                };
                if !scheduler::resources::set_pids_max(&group.tasks, value) { return Err(EPERM); }
                Ok(())
            }
            ALLOW | DENY => {
                let (rule, bits) = rule(text)?;
                m.configure(id, file == ALLOW, rule, bits).map_err(errno)
            }
            PROCS | TASKS => {
                let pid = text.parse::<u32>().map_err(|_| EINVAL)?;
                let tid = if pid == 0 {
                    scheduler::current_tid()
                } else {
                    scheduler::linux_pid_native(pid).ok_or(ESRCH)?
                };
                m.group = m.by_id(id).ok_or(ENOENT)?;
                if !scheduler::move_device_group(tid, m, file == TASKS) {
                    return Err(ESRCH);
                }
                Ok(())
            }
            _ => Err(EBADF),
        }
    }
    apply(file, id, ptr, len).map_or_else(linux_err, |_| len)
}

/// Device numbers use the Linux ABI presented by LXE. Check before
/// allocating a PTY, opening a virtual device or creating a special node.
pub(crate) fn allowed(block: bool, major: u32, minor: u32, mask: u8) -> bool {
    current().is_some_and(|m| {
        m.group.permits(
            Selector {
                block,
                major: Some(major),
                minor: Some(minor),
            },
            mask,
        )
    })
}

pub(super) fn may_open(path: &str, flags: u64) -> bool {
    if flags & opath::O_PATH != 0 || !path.starts_with("/dev/") {
        return true;
    }
    let mask = match flags & 3 {
        0 => 1,
        1 => 2,
        _ => 3,
    };
    let (block, major, minor) = match path {
        "/dev/null" => (false, 1, 3),
        "/dev/zero" => (false, 1, 5),
        "/dev/full" => (false, 1, 7),
        "/dev/random" => (false, 1, 8),
        "/dev/urandom" => (false, 1, 9),
        "/dev/tty" => (false, 5, 0),
        "/dev/console" => (false, 5, 1),
        "/dev/ptmx" | "/dev/pts/ptmx" => (false, 5, 2),
        "/dev/fb0" | "/dev/fb/0" => (false, 29, 0),
        "/dev/kvm" => (false, 10, 232),
        "/dev/loop-control" => (false, 10, 237),
        #[cfg(target_arch = "x86_64")]
        _ if path.starts_with("/dev/dri/") => match module_dev::numbers(path) {
            Some((major, minor)) => (false, major, minor),
            None => return true,
        },
        _ if path.starts_with("/dev/pts/") => match path[9..].parse() {
            Ok(id) => (false, 136, id),
            Err(_) => return true,
        },
        _ if path.starts_with("/dev/loop") => match path[9..].parse() {
            Ok(id) => (true, 7, id),
            Err(_) => return true,
        },
        _ => return true,
    };
    allowed(block, major, minor, mask)
}
