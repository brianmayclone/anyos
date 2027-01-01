// SPDX-License-Identifier: MIT
//! Process identity for display driver queries. The object of a program is
//! opaque and never a pointer into its address space or the scheduler.
use super::{context, wddm, wdm};
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};

const SYSTEM: u32 = 4;
const INVALID: u32 = 0xc000_000d;
const BAD_HANDLE: u32 = 0xc000_0008;
const BAD_ID: u32 = 0xc000_000b;
const DENIED: u32 = 0xc000_0022;
const MIX: u32 = 0xc000_0030;
const UNSUPPORTED: u32 = 0xc000_00bb;
const QUERY: u32 = 0x0400 | 0x1000;
const KERNEL_HANDLE: u32 = 0x200; // OBJ_KERNEL_HANDLE
const PROGRAM: u64 = 0x4f42_0000_0000;
const FIRST: u64 = 0x5052_0000_0000;
const LIMIT: u64 = FIRST + 0x1_0000_0000;
static NEXT: AtomicU64 = AtomicU64::new(FIRST);

/// Local to the driver thread, so another card or a worker running while
/// the gate is open does not inherit the program's identity.
pub(crate) struct Caller(AtomicU32, AtomicU64);

impl Caller {
    pub(crate) const fn new() -> Self {
        Self(AtomicU32::new(SYSTEM), AtomicU64::new(0))
    }

    pub(crate) fn id(&self) -> u32 {
        self.0.load(Relaxed)
    }
    /// For the next thread
    pub(crate) fn forget(&self) {
        self.0.store(SYSTEM, Relaxed);
        self.1.store(0, Relaxed);
    }

    /// Same address-space identity used for display handle cleanup on exit.
    /// This value stays in the kernel and never reaches the driver.
    pub(crate) fn owner(&self) -> u64 {
        self.1.load(Relaxed)
    }

    pub(crate) fn request<T>(&self, pid: u32, owner: u64, work: impl FnOnce() -> T) -> T {
        let before = self.1.swap(owner, Relaxed);
        let result = self.during(pid, work);
        self.1.store(before, Relaxed);
        result
    }

    pub(crate) fn during<T>(&self, pid: u32, work: impl FnOnce() -> T) -> T {
        let before = self.0.swap(pid, Relaxed);
        let result = work();
        self.0.store(before, Relaxed);
        result
    }
}

struct Slot {
    handle: u64,
    pid: u32,
    access: u32,
    /// Opened as a handle of the kernel: valid on every thread of the driver
    kernel: bool,
}

pub(crate) struct Handles {
    slots: Vec<Slot>,
    stopped: bool,
}

impl Handles {
    pub(crate) const fn new() -> Self {
        Self { slots: Vec::new(), stopped: false }
    }

    pub(crate) fn stop(&mut self) {
        self.stopped = true;
        self.slots = Vec::new();
    }

    fn index(&self, handle: u64) -> Option<usize> {
        let pid = wddm::current_process_id();
        self.slots.iter().position(|s| s.handle == handle && (s.kernel || s.pid == pid))
    }
}

pub(crate) fn owns(handle: u64) -> bool {
    (FIRST..LIMIT).contains(&handle)
}

pub(crate) fn close(handle: u64) -> u32 {
    let Some(domain) = context::domain() else { return BAD_HANDLE };
    let mut table = domain.processes.lock();
    let Some(i) = table.index(handle) else { return BAD_HANDLE };
    table.slots.swap_remove(i);
    0
}

fn object(pid: u32) -> u64 {
    match pid {
        SYSTEM => wdm::process(),
        0 => 0,
        _ => PROGRAM | u64::from(pid),
    }
}

extern "win64" fn current_id() -> u64 {
    u64::from(wddm::current_process_id())
}

/// Who called: 0 for the kernel, 1 for a program, as long as its request runs
extern "win64" fn mode() -> u8 {
    u8::from(wddm::current_process_id() != SYSTEM)
}

extern "win64" fn current() -> u64 {
    object(wddm::current_process_id())
}

/// A driver may ask later, on a thread of its own, about a process that it remembered.
extern "win64" fn number(process: u64) -> u64 {
    match process {
        _ if process == object(SYSTEM) => SYSTEM.into(),
        _ if process & !0xffff_ffff == PROGRAM => process & 0xffff_ffff,
        _ => 0,
    }
}

unsafe extern "win64" fn lookup(pid: u64, out: *mut u64) -> u32 {
    if out.is_null() { return INVALID; }
    let own = wddm::current_process_id();
    if own == 0 || pid != u64::from(own) {
        out.write_unaligned(0);
        return BAD_ID;
    }
    out.write_unaligned(object(own));
    0
}

unsafe extern "win64" fn open(out: *mut u64, access: u32, attrs: *const u8, cid: *const u8) -> u32 {
    if out.is_null() || attrs.is_null() { return INVALID; }
    if cid.is_null() || attrs.add(16).cast::<u64>().read_unaligned() != 0 { return MIX; }
    if attrs.cast::<u32>().read_unaligned() != 48 { return INVALID; }
    let [id, thread] = cid.cast::<[u64; 2]>().read_unaligned();
    let pid = wddm::current_process_id();
    if pid == 0 || id != u64::from(pid) || thread != 0 { return BAD_ID; }
    if access == 0 || access & !QUERY != 0 { return DENIED; }
    let Some(domain) = context::domain() else { return BAD_HANDLE };
    let mut table = domain.processes.lock();
    if table.stopped { return BAD_HANDLE; }
    if table.slots.len() >= 256 { return 0xc000_009a; }
    let Ok(key) = NEXT.try_update(Relaxed, Relaxed, |n| (n < LIMIT).then_some(n + 4)) else {
        return 0xc000_009a;
    };
    let kernel = attrs.add(24).cast::<u32>().read_unaligned() & KERNEL_HANDLE != 0;
    table.slots.push(Slot { handle: key, pid, access, kernel });
    drop(table);
    out.write_unaligned(key);
    0
}

/// Object references are limited to the rights of the original query handle.
pub(crate) fn reference(handle: u64, access: u32) -> Result<u64, u32> {
    let (pid, granted) = if handle == u64::MAX {
        (wddm::current_process_id(), QUERY)
    } else {
        let domain = context::domain().ok_or(BAD_HANDLE)?;
        let table = domain.processes.lock();
        let slot = &table.slots[table.index(handle).ok_or(BAD_HANDLE)?];
        (slot.pid, slot.access)
    };
    if pid == 0 { return Err(BAD_HANDLE); }
    if access & !granted != 0 { return Err(DENIED); }
    Ok(object(pid))
}

unsafe extern "win64" fn query(handle: u64, class: u32, out: *mut u8, bytes: u32, used: *mut u32) -> u32 {
    let process = match reference(handle, 0) { Ok(process) => process, Err(status) => return status };
    if class != 0 { return UNSUPPORTED; }
    // Win64 PROCESS_BASIC_INFORMATION for the virtual process. It is
    // running, has one processor, and exposes neither PEB nor parent.
    let info: [u64; 6] = [259, 0, 1, 8, number(process), 0];
    if !used.is_null() { used.write_unaligned(48); }
    if bytes < 48 { return 0xc000_0004; }
    if out.is_null() { return INVALID; }
    out.cast::<[u64; 6]>().write_unaligned(info);
    0
}

pub(super) fn find(name: &str) -> Option<u64> {
    Some(match name {
        "IoGetCurrentProcess" | "PsGetCurrentProcess" => current as *const () as u64,
        "ExGetPreviousMode" => mode as *const () as u64,
        "PsGetCurrentProcessId" => current_id as *const () as u64,
        "PsGetProcessId" => number as *const () as u64,
        "PsLookupProcessByProcessId" => lookup as *const () as u64,
        "ZwOpenProcess" => open as *const () as u64,
        "ZwQueryInformationProcess" => query as *const () as u64,
        _ => return None,
    })
}
