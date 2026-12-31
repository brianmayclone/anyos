//! Namespace-private, read-only loop devices. Keep a VFS reference to the
//! original file description, never reopen a pathname from loop_info64.
//! Only whole, sector-aligned regular files are supported. All associations
//! autoclear on last device close after the last mount releases its lease.
use super::*;
use crate::{
    fs::{fd_table::FdKind, file::FileType, vfs},
    sync::spinlock::Spinlock,
    task::scheduler,
};
use alloc::{format, sync::Arc};

const CONTROL: u16 = 0x300;
const FIRST: u16 = CONTROL + 1;
const END: u16 = FIRST + 8;
const ENXIO: i32 = 6;
const LO_FLAGS_READ_ONLY: u32 = 1;
const LO_FLAGS_AUTOCLEAR: u32 = 4;
const LOOP_SET_FD: u64 = 0x4c00;
const LOOP_CLR_FD: u64 = 0x4c01;
const LOOP_SET_STATUS64: u64 = 0x4c04;
const LOOP_GET_STATUS64: u64 = 0x4c05;
const LOOP_CONFIGURE: u64 = 0x4c0a;
const LOOP_CTL_GET_FREE: u64 = 0x4c82;

struct File(u32);
impl Drop for File {
    fn drop(&mut self) {
        vfs::decref(self.0);
    }
}
struct Backing {
    file: File,
    identity: (u64, u64),
    size: u64,
    name: [u8; 64],
}
struct Device {
    ns: u32,
    number: u16,
    refs: u32,
    mounts: u32,
    backing: Option<Arc<Backing>>,
}
static DEVICES: Spinlock<Vec<Device>> = Spinlock::new(Vec::new());

pub(super) fn is_device(file: u16) -> bool {
    (CONTROL..END).contains(&file)
}

pub(super) fn number(path: &str) -> Option<u16> {
    match path.strip_prefix("/dev/loop")? {
        "-control" => Some(CONTROL),
        n if n.len() == 1 && (b'0'..=b'7').contains(&n.as_bytes()[0]) => {
            Some(FIRST + (n.as_bytes()[0] - b'0') as u16)
        }
        _ => None,
    }
}

pub(super) fn path(file: u16) -> String {
    if file == CONTROL {
        String::from("/dev/loop-control")
    } else {
        format!("/dev/loop{}", file - FIRST)
    }
}

pub(super) fn namespace() -> Option<u32> {
    let identity = scheduler::current_linux_identity();
    if identity.scope.is_some() || !identity.may_admin_mounts(current_linux_id(true)) {
        return None;
    }
    Some(identity.mounts?.id)
}

pub(super) fn stat(file: u16, ptr: u64, statx: bool) -> u64 {
    let (kind, major, minor) = if file == CONTROL {
        (2, 10, 237)
    } else {
        (6, 7, (file - FIRST) as u32)
    };
    if statx {
        write_linux_statx(ptr, 1, file as u64, kind, 0, 0, 0, 0o600, 0);
        unsafe {
            write_u32(ptr, 128, major);
            write_u32(ptr, 132, minor);
        }
    } else {
        write_linux_stat(ptr, 1, file as u64, kind, 0, 0, 0, 0o600, 0);
        unsafe {
            write_u64(
                ptr,
                if compat32() { 32 } else { 40 },
                ((major << 8) | minor) as u64,
            );
        }
    }
    0
}

pub(super) fn open(file: u16, ns: u32, flags: u64) -> u64 {
    if namespace() != Some(ns) {
        return linux_err(EPERM);
    }
    if flags & (0o200000 | 0o1000 | opath::O_PATH) != 0 || !matches!(flags & 3, 0 | 2) {
        return linux_err(EINVAL);
    }
    if file != CONTROL {
        let mut table = DEVICES.lock();
        if let Some(slot) = table.iter_mut().find(|s| s.ns == ns && s.number == file) {
            slot.refs += 1;
        } else {
            if table.len() >= 64 {
                return linux_err(EBUSY);
            }
            table.push(Device {
                ns,
                number: file,
                refs: 1,
                mounts: 0,
                backing: None,
            });
        }
    }
    let kind = FdKind::LinuxProc {
        file,
        pid: ns,
        position: 0,
        mount: 0,
    };
    match scheduler::current_fd_alloc_flags(
        kind,
        crate::fs::fd_table::FdFlags {
            cloexec: flags & 0o2000000 != 0,
            nonblock: flags & 0o4000 != 0,
        },
    ) {
        Some(fd) => fd as u64,
        None => {
            release(file, ns);
            linux_err(EMFILE)
        }
    }
}

pub(super) fn retain(file: u16, ns: u32) -> bool {
    if file == CONTROL {
        return true;
    }
    let mut table = DEVICES.lock();
    let Some(slot) = table.iter_mut().find(|s| s.ns == ns && s.number == file) else {
        return false;
    };
    slot.refs += 1;
    true
}

pub(super) fn release(file: u16, ns: u32) {
    if file == CONTROL {
        return;
    }
    let mut table = DEVICES.lock();
    if let Some(i) = table.iter().position(|s| s.ns == ns && s.number == file) {
        table[i].refs -= 1;
        if table[i].refs == 0 {
            let removed = table.swap_remove(i);
            drop(table);
            drop(removed);
        }
    }
}

fn backing(file: u16, ns: u32) -> Result<Arc<Backing>, i32> {
    if namespace() != Some(ns) {
        return Err(EPERM);
    }
    DEVICES
        .lock()
        .iter()
        .find(|s| s.ns == ns && s.number == file)
        .and_then(|s| s.backing.clone())
        .ok_or(ENXIO)
}

pub(super) fn len(file: u16, ns: u32) -> u64 {
    backing(file, ns).map_or(0, |b| b.size)
}

pub(super) fn read(file: u16, ns: u32, offset: u32, ptr: u64, len: u32) -> u64 {
    let b = match backing(file, ns) {
        Ok(b) => b,
        Err(e) => return linux_err(e),
    };
    let count = (len as u64)
        .min(65536)
        .min(b.size.saturating_sub(offset as u64)) as usize;
    if count == 0 {
        return 0;
    }
    let mut data = alloc::vec![0;count];
    match vfs::read_at(b.file.0, offset as u64, &mut data) {
        Ok(0) => 0,
        Ok(n) if handlers::helpers::copy_to_user_bytes(ptr, &data[..n], n) => n as u64,
        Ok(_) => linux_err(EFAULT),
        Err(e) => linux_err(fs_errno(e)),
    }
}

pub(crate) struct Lease {
    file: u16,
    ns: u32,
}
impl Lease {
    pub(crate) fn source(&self) -> String {
        path(self.file)
    }
}
impl Drop for Lease {
    fn drop(&mut self) {
        if let Some(slot) = DEVICES
            .lock()
            .iter_mut()
            .find(|s| s.ns == self.ns && s.number == self.file)
        {
            slot.mounts -= 1;
        }
        release(self.file, self.ns);
    }
}

pub(super) fn mount(file: u16, ns: u32) -> Result<Arc<vfs::tmpfs::Volume>, i32> {
    if file == CONTROL || namespace() != Some(ns) {
        return Err(EPERM);
    }
    let b = {
        let mut table = DEVICES.lock();
        let slot = table
            .iter_mut()
            .find(|s| s.ns == ns && s.number == file)
            .ok_or(ENXIO)?;
        let b = slot.backing.clone().ok_or(ENXIO)?;
        slot.refs += 1;
        slot.mounts += 1;
        b
    };
    let lease = Arc::new(Lease { file, ns });
    let mut volume = vfs::tmpfs::squashfs::load_fd(b.file.0, b.clone()).map_err(fs_errno)?;
    Arc::make_mut(&mut volume).loop_lease = Some(lease);
    Ok(volume)
}

fn u32_at(buf: &[u8], offset: usize) -> u32 {
    u32::from_ne_bytes(buf[offset..offset + 4].try_into().unwrap())
}

fn options(info: &[u8]) -> Result<[u8; 64], i32> {
    // No offset, partial image, encryption, direct I/O or partition scans.
    if info[24..40].iter().any(|b| *b != 0)
        || info[44..52].iter().any(|b| *b != 0)
        || u32_at(info, 52) & !(LO_FLAGS_AUTOCLEAR | LO_FLAGS_READ_ONLY) != 0
    {
        return Err(EOPNOTSUPP);
    }
    let mut name = [0u8; 64];
    name[..63].copy_from_slice(&info[56..119]);
    Ok(name)
}

fn attach(file: u16, ns: u32, fd: u32, name: [u8; 64]) -> Result<u64, i32> {
    let kind = scheduler::current_fd_get(fd).ok_or(EBADF)?.kind;
    let FdKind::File { global_id } = kind else {
        return Err(EINVAL);
    };
    if !vfs::try_incref(global_id) {
        return Err(EBADF);
    }
    let pin = File(global_id);
    if scheduler::current_fd_get(fd).map(|e| e.kind) != Some(kind)
        || !vfs::get_fd_flags(global_id).map_err(fs_errno)?.read
    {
        return Err(EBADF);
    }
    let (ty, size, _, _) = vfs::fstat(global_id).map_err(fs_errno)?;
    if ty != FileType::Regular
        || size == 0
        || size > vfs::tmpfs::squashfs::MAX_VOLUME as u64
        || size % 512 != 0
    {
        return Err(EINVAL);
    }
    let backing = Arc::new(Backing {
        file: pin,
        identity: linux_fd_identity(global_id),
        size,
        name,
    });
    let mut table = DEVICES.lock();
    let slot = table
        .iter_mut()
        .find(|s| s.ns == ns && s.number == file)
        .ok_or(EBADF)?;
    if slot.backing.is_some() {
        return Err(EBUSY);
    }
    slot.backing = Some(backing);
    Ok(0)
}

fn output(ptr: u64, bytes: &[u8]) -> Result<u64, i32> {
    if handlers::helpers::copy_to_user_bytes(ptr, bytes, bytes.len()) {
        Ok(0)
    } else {
        Err(EFAULT)
    }
}

fn control(file: u16, ns: u32, req: u64, arg: u64) -> Result<u64, i32> {
    if namespace() != Some(ns) {
        return Err(EPERM);
    }
    if file == CONTROL {
        if req != LOOP_CTL_GET_FREE {
            return Err(ENOTTY);
        }
        let table = DEVICES.lock();
        return (FIRST..END)
            .find(|n| {
                !table
                    .iter()
                    .any(|s| s.ns == ns && s.number == *n && s.backing.is_some())
            })
            .map(|n| (n - FIRST) as u64)
            .ok_or(EBUSY);
    }
    match req {
        LOOP_SET_FD => attach(file, ns, u32::try_from(arg).map_err(|_| EBADF)?, [0; 64]),
        LOOP_CONFIGURE => {
            let config = handlers::helpers::copy_user_bytes(arg, 304, 304).ok_or(EFAULT)?;
            if !matches!(u32_at(&config, 4), 0 | 512) || config[240..].iter().any(|v| *v != 0) {
                return Err(EOPNOTSUPP);
            }
            attach(file, ns, u32_at(&config, 0), options(&config[8..240])?)
        }
        LOOP_CLR_FD => {
            let mut table = DEVICES.lock();
            let slot = table
                .iter_mut()
                .find(|s| s.ns == ns && s.number == file)
                .ok_or(ENXIO)?;
            if slot.mounts != 0 || slot.refs > 1 {
                return Err(EBUSY);
            }
            let retired = slot.backing.take().ok_or(ENXIO)?;
            drop(table);
            drop(retired);
            Ok(0)
        }
        LOOP_SET_STATUS64 => {
            let info = handlers::helpers::copy_user_bytes(arg, 232, 232).ok_or(EFAULT)?;
            let name = options(&info)?;
            let mut table = DEVICES.lock();
            let b = table
                .iter_mut()
                .find(|s| s.ns == ns && s.number == file)
                .and_then(|s| s.backing.as_mut())
                .ok_or(ENXIO)?;
            Arc::get_mut(b).ok_or(EBUSY)?.name = name;
            Ok(0)
        }
        LOOP_GET_STATUS64 => {
            let b = backing(file, ns)?;
            let mut info = [0u8; 232];
            info[..8].copy_from_slice(&b.identity.0.to_ne_bytes());
            info[8..16].copy_from_slice(&b.identity.1.to_ne_bytes());
            info[40..44].copy_from_slice(&u32::from(file - FIRST).to_ne_bytes());
            info[52..56].copy_from_slice(&(LO_FLAGS_READ_ONLY | LO_FLAGS_AUTOCLEAR).to_ne_bytes());
            info[56..120].copy_from_slice(&b.name);
            output(arg, &info)
        }
        0x80081272 | 0x80041272 => output(arg, &backing(file, ns)?.size.to_ne_bytes()),
        0x1268 => output(arg, &512u32.to_ne_bytes()),
        0x125e => output(arg, &1u32.to_ne_bytes()),
        _ => Err(ENOTTY),
    }
}

pub(super) fn ioctl(fd: u32, req: u64, arg: u64) -> Option<u64> {
    let FdKind::LinuxProc { file, pid, .. } = scheduler::current_fd_get(fd)?.kind else {
        return None;
    };
    if !is_device(file) {
        return None;
    }
    Some(control(file, pid, req, arg).unwrap_or_else(linux_err))
}
