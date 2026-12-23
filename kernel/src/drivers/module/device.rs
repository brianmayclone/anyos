//! Device files of kernel modules: names, open descriptions and mappings.
//! The Linux system calls on top are in `syscall/linux/module_dev.rs`.
use super::{
    live::{Kind, Use},
    services::{self, Entry},
};
use crate::{
    fs::fd_table::{FdFlags, FdKind},
    memory::{
        address::PhysAddr,
        vma::devices::{self, Area},
    },
    sync::spinlock::Spinlock,
    syscall::linux::MODULE_FD,
    task::scheduler,
};
use alloc::{boxed::Box, string::String, sync::Arc, vec::Vec};
use core::{
    ffi::{c_char, c_void, CStr},
    ptr::null_mut,
    sync::atomic::{AtomicU32, AtomicUsize, Ordering},
};

type Transfer = extern "C" fn(*mut c_void, u64, usize, i32) -> i64;
/// `struct ak_file_ops`
#[repr(C)]
pub struct Ops {
    hold: Option<extern "C" fn(*mut c_void)>,
    close: extern "C" fn(*mut c_void),
    ioctl: Option<extern "C" fn(*mut c_void, u32, u64, i32) -> i64>,
    read: Option<Transfer>,
    seek: Option<extern "C" fn(*mut c_void, i64, i32) -> i64>,
    poll: Option<extern "C" fn(*mut c_void) -> u32>,
    mmap: Option<extern "C" fn(*mut c_void, *const Area, u64, u64, u32, *mut *mut c_void) -> i64>,
    fault: Option<extern "C" fn(*mut c_void, u64) -> i32>,
    unmap: Option<Close>,
    write: Option<Transfer>,
}
type Open = extern "C" fn(*mut c_void, i32, *mut *mut c_void) -> i64;

const EBADF: i64 = -9;
const ENODEV: i64 = -19;
const EINVAL: i64 = -22;
const ENOTTY: i64 = -25;
const ESPIPE: i64 = -29;
/// POLLIN and POLLOUT with their variants for normal data
const POLL_ALWAYS: u32 = 0x145;
const EMFILE: i64 = -24;

// ---- names ----

pub struct Device {
    pub path: String,
    pub major: u32,
    pub minor: u32,
    pub mode: u32,
    /// The card behind it, described in /sys.
    pub pci: Option<services::Pci>,
    id: u32,
    open: Open,
    context: usize,
    ops: &'static Ops,
    _code: Use,
}
static DEVICES: Spinlock<Vec<Arc<Device>>> = Spinlock::new(Vec::new());
static NEXT: AtomicU32 = AtomicU32::new(1);

pub fn devices() -> Vec<Arc<Device>> {
    DEVICES.lock().clone()
}
pub fn find(id: u32) -> Option<Arc<Device>> {
    DEVICES.lock().iter().find(|d| d.id == id).cloned()
}
impl Device {
    pub fn id(&self) -> u32 {
        self.id
    }
}

pub(super) unsafe extern "C" fn ak_device_new(
    path: *const c_char, major: u32, minor: u32, mode: u32, pci: *const services::Pci, open: Open, context: *mut c_void,
    ops: &'static Ops,
) -> u32 {
    let Ok(path) = CStr::from_ptr(path).to_str() else { return 0 };
    if !start_late() {
        return 0;
    }
    let code = Use::of(open as u64, Kind::Device);
    let mut list = DEVICES.lock();
    if list.iter().any(|d| d.path == path) || list.try_reserve(1).is_err() {
        return 0;
    }
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let path = String::from(path);
    let pci = pci.as_ref().cloned();
    let device = Arc::new(Device { path, major, minor, mode, pci, id, open, context: context as usize, ops, _code: code });
    list.push(device.clone());
    drop(list);
    crate::fs::vfs::tmpfs::sysfs::appeared(&device);
    id
}
pub(super) extern "C" fn ak_device_free(id: u32) {
    let mut list = DEVICES.lock();
    let removed = list.iter().position(|d| d.id == id).map(|i| list.swap_remove(i));
    drop(list);
    drop(removed);
}

// ---- open descriptions ----

struct File {
    id: u32,
    refs: usize,
    ops: &'static Ops,
    file: usize,
    access: i32,
    device: Option<Arc<Device>>,
    code: Use,
}
static FILES: Spinlock<Vec<File>> = Spinlock::new(Vec::new());

pub fn retain(id: u32) -> bool {
    let mut list = FILES.lock();
    let file = list.iter_mut().find(|f| f.id == id);
    file.map(|f| f.refs += 1).is_some()
}
pub fn release(id: u32) {
    let mut list = FILES.lock();
    let Some(i) = list.iter().position(|f| f.id == id) else { return };
    list[i].refs -= 1;
    if list[i].refs != 0 {
        return;
    }
    let gone = list.swap_remove(i);
    drop(list);
    if crate::arch::hal::interrupts_enabled() {
        (gone.ops.close)(gone.file as *mut c_void);
    } else {
        late(gone.ops.close, gone.file, gone.code);
    }
}

/// Keeps the description open during one system call.
pub struct Held {
    id: u32,
    ops: &'static Ops,
    file: usize,
    /// O_RDONLY, O_WRONLY or O_RDWR
    access: i32,
    pub device: Option<Arc<Device>>,
}
pub fn hold(id: u32) -> Option<Held> {
    let mut list = FILES.lock();
    let f = list.iter_mut().find(|f| f.id == id)?;
    f.refs += 1;
    Some(Held { id, ops: f.ops, file: f.file, access: f.access, device: f.device.clone() })
}
impl Drop for Held {
    fn drop(&mut self) {
        release(self.id);
    }
}
impl Held {
    fn file(&self) -> *mut c_void {
        self.file as *mut c_void
    }
    pub fn ioctl(&self, request: u32, argument: u64, nonblock: bool) -> i64 {
        self.ops.ioctl.map_or(ENOTTY, |f| f(self.file(), request, argument, nonblock.into()))
    }
    pub fn read(&self, user: u64, bytes: usize, nonblock: bool) -> i64 {
        if self.access == 1 {
            return EBADF;
        }
        self.ops.read.map_or(EINVAL, |f| f(self.file(), user, bytes, nonblock.into()))
    }
    pub fn write(&self, user: u64, bytes: usize, nonblock: bool) -> i64 {
        if self.access == 0 {
            return EBADF;
        }
        self.ops.write.map_or(EINVAL, |f| f(self.file(), user, bytes, nonblock.into()))
    }
    pub fn seek(&self, offset: i64, whence: i32) -> i64 {
        self.ops.seek.map_or(ESPIPE, |f| f(self.file(), offset, whence))
    }
    pub fn poll(&self) -> u32 {
        self.ops.poll.map_or(POLL_ALWAYS, |f| f(self.file()))
    }
    /// The driver accepts a mapping, the caller finds the address for it.
    pub fn area(&self, offset: u64, bytes: u64, prot: u32) -> Result<Arc<Area>, i64> {
        let (Some(mmap), Some(_)) = (self.ops.mmap, self.ops.fault) else { return Err(ENODEV) };
        // Both callbacks need the operations again, so the area keeps them
        // next to the driver's own pointer.
        let area = Area::new(prot as u8, fault, unmap);
        let mut context = null_mut();
        match mmap(self.file(), Arc::as_ptr(&area), offset, bytes, prot, &mut context) {
            0 => {
                let pair = Box::new((self.ops, context as usize, Use::of(mmap as u64, Kind::Mapping)));
                area.set_context(Box::into_raw(pair) as usize);
                Ok(area)
            }
            error => Err(error),
        }
    }
}
type Mapped = (&'static Ops, usize, Use);
fn fault(context: usize, offset: u64) -> bool {
    // SAFETY: set in `area`, freed only after the last mapping is gone.
    let (ops, context, _) = unsafe { &*(context as *const Mapped) };
    ops.fault.is_some_and(|f| f(*context as *mut c_void, offset) == 0)
}
fn unmap(context: usize) {
    let (ops, context, code) = *unsafe { Box::from_raw(context as *mut Mapped) };
    match ops.unmap {
        Some(f) => late(f, context, code),
        None => drop(code),
    }
}

/// A new descriptor of the current process, takes over one reference.
fn install(ops: &'static Ops, file: usize, access: i32, device: Option<Arc<Device>>, flags: FdFlags, code: Use) -> i64 {
    let id = {
        let mut list = FILES.lock();
        if list.try_reserve(1).is_err() {
            drop(list);
            (ops.close)(file as *mut c_void);
            return EMFILE;
        }
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        list.push(File { id, refs: 1, ops, file, access, device, code });
        id
    };
    let kind = FdKind::LinuxProc { file: MODULE_FD, pid: id, position: 0, mount: 0 };
    match scheduler::current_fd_alloc_flags(kind, flags) {
        Some(fd) => fd.into(),
        None => {
            release(id);
            EMFILE
        }
    }
}
pub fn open(device: Arc<Device>, linux_flags: i32, flags: FdFlags) -> i64 {
    let code = Use::of(device.open as u64, Kind::File);
    if code.closing() {
        return ENODEV;
    }
    let mut file = null_mut();
    match (device.open)(device.context as *mut c_void, linux_flags, &mut file) {
        0 if !file.is_null() => install(device.ops, file as usize, linux_flags & 3, Some(device), flags, code),
        0 => ENODEV,
        error => error,
    }
}

pub(super) extern "C" fn ak_fd_new(ops: &'static Ops, file: *mut c_void, cloexec: i32) -> i32 {
    if !start_late() {
        (ops.close)(file);
        return EMFILE as i32;
    }
    let code = Use::of(ops.close as u64, Kind::File);
    install(ops, file as usize, 2, None, FdFlags { cloexec: cloexec != 0, nonblock: false }, code) as i32
}
pub(super) extern "C" fn ak_fd_file(ops: &'static Ops, fd: i32) -> *mut c_void {
    let Some(entry) = scheduler::current_fd_get(fd as u32) else { return null_mut() };
    let FdKind::LinuxProc { file: MODULE_FD, pid: id, .. } = entry.kind else { return null_mut() };
    let list = FILES.lock();
    let found = list.iter().find(|f| f.id == id && core::ptr::eq(f.ops, ops));
    let (Some(f), Some(hold)) = (found, ops.hold) else { return null_mut() };
    hold(f.file as *mut c_void);
    f.file as *mut c_void
}
pub(super) extern "C" fn ak_fd_close(fd: i32) {
    if let Some(kind) = scheduler::current_fd_close(fd as u32) {
        scheduler::release_fd_kind(&kind);
    }
}

// ---- mappings ----

pub(super) extern "C" fn ak_area_page(area: *const Area, offset: u64, frame: u64, caching: i32) -> i32 {
    let bits = match caching {
        0 => 0,
        1 => 1 << 3,
        _ => 1 << 3 | 1 << 4,
    };
    devices::insert(area, offset, PhysAddr::new(frame), bits).into()
}
pub(super) extern "C" fn ak_area_revoke(area: *const Area) {
    devices::revoke(area);
}

// ---- work for a thread that may sleep ----

type Close = extern "C" fn(*mut c_void);
static LATE: Spinlock<Vec<(Close, usize, Use)>> = Spinlock::new(Vec::new());
static WAKE: AtomicUsize = AtomicUsize::new(0);

fn late(f: Close, arg: usize, code: Use) {
    LATE.lock().push((f, arg, code));
    unsafe { services::ak_up(WAKE.load(Ordering::Acquire) as *const _) };
}
/// The first device or descriptor starts the thread, so `late` finds it.
fn start_late() -> bool {
    static START: Spinlock<()> = Spinlock::new(());
    let _guard = START.lock();
    if WAKE.load(Ordering::Acquire) == 0 {
        WAKE.store(services::semaphore(0) as usize, Ordering::Release);
        return services::ak_thread(run_late as Entry, null_mut()) != 0;
    }
    true
}
extern "C" fn run_late(_: *mut c_void) {
    loop {
        unsafe { services::ak_down(WAKE.load(Ordering::Acquire) as *const _, u64::MAX) };
        let work = core::mem::take(&mut *LATE.lock());
        for (f, arg, code) in work {
            f(arg as *mut c_void);
            drop(code);
        }
    }
}

// ---- the calling program ----

pub(super) extern "C" fn ak_interrupted() -> i32 {
    if scheduler::current_thread_page_directory().is_none() {
        0
    } else if scheduler::user_retirement_requested() {
        2
    } else {
        scheduler::current_has_pending_signal().into()
    }
}
pub(super) extern "C" fn ak_privileged() -> i32 {
    (scheduler::current_thread_uid() == 0 && !scheduler::current_linux_identity().sealed()).into()
}
