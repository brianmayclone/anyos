//! Device files of native drivers, above all /dev/dri of graphics cards, and
//! the descriptors these drivers hand out, such as shared buffers and fences.
use super::*;
use crate::{
    drivers::module::device::{self, Device},
    fs::fd_table::{FdFlags, FdKind},
    memory::vma::{self, devices as areas},
    task::scheduler,
};
use alloc::sync::Arc;

/// A path below /dev, with the device's number.
const NODE: u16 = 0x370;
/// An open description, with its handle.
pub(crate) const FD: u16 = 0x371;
/// The directory /dev/dri.
pub(super) const DIR: u16 = 0x372;
const FOLDER: &str = "/dev/dri";

pub(super) fn owns(file: u16) -> bool {
    matches!(file, NODE | FD)
}

fn at(path: &str) -> Option<Arc<Device>> {
    if !path.starts_with("/dev/") {
        return None;
    }
    device::devices().into_iter().find(|d| d.path == path)
}
pub(super) fn lookup(path: &str) -> Option<(u16, u32)> {
    if path == FOLDER {
        return (!entries().is_empty()).then_some((DIR, 0));
    }
    at(path).map(|d| (NODE, d.id()))
}
pub(super) fn numbers(path: &str) -> Option<(u32, u32)> {
    at(path).map(|d| (d.major, d.minor))
}
pub(super) fn entries() -> Vec<(String, u32)> {
    let inside = |d: &Arc<Device>| Some((String::from(d.path.strip_prefix(FOLDER)?.strip_prefix('/')?), d.id()));
    device::devices().iter().filter_map(inside).collect()
}

fn allowed(device: &Device, wanted: u64) -> bool {
    let mode = if current_linux_id(true) == 0 { 6 } else { device.mode as u64 };
    wanted & !mode & 7 == 0
        && !scheduler::current_linux_identity().sealed()
        && devices::may_open(&device.path, if wanted & 2 != 0 { 2 } else { 0 })
}
pub(super) fn access(path: &str, mode: u64) -> u64 {
    match at(path) {
        Some(d) if mode == 0 || allowed(&d, mode) => 0,
        Some(_) => linux_err(EACCES),
        None => linux_err(ENOENT),
    }
}

pub(super) fn open(id: u32, flags: u64) -> u64 {
    let Some(device) = device::find(id) else { return linux_err(ENODEV) };
    if flags & 0o200000 != 0 {
        return linux_err(ENOTDIR);
    }
    if flags & opath::O_PATH != 0 || flags & 3 == 3 {
        return linux_err(EINVAL);
    }
    if !allowed(&device, [4, 2, 6][flags as usize & 3]) {
        return linux_err(EACCES);
    }
    let bits = FdFlags { cloexec: flags & 0o2000000 != 0, nonblock: flags & 0o4000 != 0 };
    device::open(device, flags as i32, bits) as u64
}

/// For the native display server, which hands it to programs.
pub(super) fn open_render() -> u64 {
    let card = device::devices().into_iter().find(|d| d.path.starts_with("/dev/dri/renderD"));
    let flags = FdFlags { cloexec: true, nonblock: false };
    card.map_or(linux_err(ENODEV), |d| device::open(d, 2, flags) as u64) // O_RDWR
}

fn described(file: u16, id: u32) -> Option<Arc<Device>> {
    if file == NODE { device::find(id) } else { device::hold(id)?.device.clone() }
}
pub(super) fn stat(file: u16, id: u32, ptr: u64, statx: bool) -> u64 {
    let device = described(file, id);
    // Buffers and fences are anonymous files.
    let (kind, mode) = device.as_ref().map_or((0, 0o600), |d| (2, d.mode));
    let (major, minor) = device.map_or((0, 0), |d| (d.major, d.minor));
    let inode = (u64::from(file) << 32) | u64::from(id);
    if statx {
        write_linux_statx(ptr, 1, inode, kind, 0, 0, 0, mode, 0);
        unsafe {
            write_u32(ptr, 128, major);
            write_u32(ptr, 132, minor);
        }
    } else {
        write_linux_stat(ptr, 1, inode, kind, 0, 0, 0, mode, 0);
        let number = (u64::from(major) << 8) | u64::from(minor & 0xff) | (u64::from(minor >> 8) << 20);
        unsafe { write_u64(ptr, if short_stat() { 32 } else { 40 }, number) };
    }
    0
}
pub(super) fn path(file: u16, id: u32) -> String {
    described(file, id).map_or_else(|| String::from("anon_inode:[driver]"), |d| d.path.clone())
}

fn held(kind: FdKind) -> Option<device::Held> {
    match kind {
        FdKind::LinuxProc { file: FD, pid: id, .. } => device::hold(id),
        _ => None,
    }
}
fn current(fd: u32) -> Option<(device::Held, bool)> {
    let entry = scheduler::current_fd_get(fd)?;
    Some((held(entry.kind)?, entry.flags.nonblock))
}

pub(super) fn is_open(fd: u32) -> bool {
    current(fd).is_some()
}
pub(super) fn ioctl(fd: u32, request: u64, arg: u64) -> Option<u64> {
    let (file, nonblock) = current(fd)?;
    // Generic requests change the descriptor and never reach a driver.
    match request {
        0x5421 | 0x5450 | 0x5451 => None, // FIONBIO, FIONCLEX, FIOCLEX
        _ => Some(file.ioctl(request as u32, arg, nonblock) as u64),
    }
}
pub(super) fn read(fd: u32, ptr: u64, len: u64) -> Option<u64> {
    let (file, nonblock) = current(fd)?;
    Some(file.read(ptr, len as usize, nonblock) as u64)
}
pub(super) fn write(fd: u32, ptr: u64, len: u64) -> Option<u64> {
    let (file, nonblock) = current(fd)?;
    Some(file.write(ptr, len as usize, nonblock) as u64)
}
pub(super) fn seek(fd: u32, offset: i64, whence: u64) -> Option<u64> {
    let (file, _) = current(fd)?;
    Some(file.seek(offset, whence as i32) as u64)
}
pub(super) fn poll(id: u32, events: i16) -> i16 {
    const ALWAYS: i16 = 0x18; // POLLERR, POLLHUP
    device::hold(id).map_or(0x20, |f| f.poll() as i16 & (events | ALWAYS))
}

/// A descriptor of the calling process, kept open independently of it.
pub(super) fn hold(fd: u32) -> Option<device::Held> {
    current(fd).map(|(file, _)| file)
}
/// Map a buffer that another process has handed over.
pub(super) fn show(file: device::Held, bytes: u64) -> u64 {
    map(file, 0, bytes, false, 3, 0, true).unwrap_or_else(|error| error)
}

pub(super) fn mmap(
    fd: u32, addr: u64, len: u64, fixed: bool, prot: u64, offset: u64, shared: bool,
) -> Option<u64> {
    let (file, _) = current(fd)?;
    Some(map(file, addr, len, fixed, prot, offset, shared).unwrap_or_else(|error| error))
}
fn map(
    file: device::Held, addr: u64, len: u64, fixed: bool, prot: u64, offset: u64, shared: bool,
) -> Result<u64, u64> {
    let size = len.checked_add(4095).map(|n| n & !4095).filter(|&n| n != 0);
    let size = size.ok_or(linux_err(EINVAL))?;
    if !shared || offset & 4095 != 0 || prot & 4 != 0 {
        return Err(linux_err(EINVAL));
    }
    if fixed && (addr == 0 || addr & 4095 != 0 || addr.checked_add(size).is_none()) {
        return Err(linux_err(EINVAL));
    }
    let pd = scheduler::current_thread_page_directory().ok_or(linux_err(EFAULT))?;
    let area = file.area(offset, size, prot as u32).map_err(|error| error as u64)?;
    let base = if fixed {
        let result = linux_munmap(addr, size);
        if linux_is_err(result) {
            return Err(result);
        }
        vma::alloc_fixed_region64(pd, addr, size).then_some(addr)
    } else if compat32() {
        u32::try_from(size).ok().and_then(|size| vma::alloc_region(pd, size)).map(u64::from)
    } else {
        vma::alloc_region64(pd, size)
    };
    let base = base.ok_or(linux_err(ENOMEM))?;
    if !areas::attach(pd, base, base + size, area) {
        vma::free_region64(pd, base, size);
        return Err(linux_err(ENOMEM));
    }
    Ok(base)
}
