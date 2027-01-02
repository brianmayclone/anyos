// SPDX-License-Identifier: MIT
//! Kernel functions with access to the system: files, timers, memory for
//! devices, work items, clocks and notifications.
//!
//! Drivers read files from their own package and write none. Counters and
//! crash reports are accepted, but nothing here produces or reads them.
pub(super) use pnp::Notifications;

pub(super) fn end_notifications(domain: &Domain) {
    domain.registrations.lock().end();
    pnp::end(domain);
}

unsafe extern "win64" fn close(handle: u64) -> u32 {
    if events::owns(handle) {
        return events::close(handle);
    }
    if super::executive::process::owns(handle) {
        return super::executive::process::close(handle);
    }
    if links::owns(handle) { links::close(handle) } else { files::close(handle) }
}

pub(super) mod bugcheck;
mod cancel;
mod clock;
pub(super) mod files;
mod interfaces;
mod links;
pub(super) mod notifications;
pub(super) mod mdl;
mod power;
mod pnp;
pub(super) mod sections;
pub(super) mod work;

pub(super) use interfaces::{aliases, create_link, delete_link, interface_id, owner, resolve_link, Interface};

use super::{
    wddm::{active_display, pci_name},
    executive::{events, work as layout},
    context::{self, Context, Domain},
    kernel,
    library,
    memory::{self, Run},
    ndis::{describe, pieces},
    package_file,
    storport::{field, set},
    wdf::call,
};
use core::sync::atomic::{AtomicU32, Ordering};
use crate::{arch::x86::pit, sync::spinlock::Spinlock, task::scheduler};
use alloc::vec::Vec;

const OK: u32 = 0;
const UNSUPPORTED: u32 = 0xc000_00bb;
const NO_MEMORY: u32 = 0xc000_009a;
const NOT_FOUND: u32 = 0xc000_0034;
const DENIED: u32 = 0xc000_0022;
const BAD_HANDLE: u32 = 0xc000_0008;
const INVALID: u32 = 0xc000_000d;
const TOO_SMALL: u32 = 0xc000_0004;

extern "win64" fn zero() -> u64 {
    0
}
extern "win64" fn one() -> u64 {
    1
}
extern "win64" fn unsupported() -> u32 {
    UNSUPPORTED
}
unsafe extern "win64" fn system_information(class: u32, out: *mut u8, bytes: u32, needed: *mut u32) -> u32 {
    if class != super::firmware::CLASS {
        crate::serial_println!("NT driver: system information {} is not there", class);
        return UNSUPPORTED;
    }
    if out.is_null() && bytes != 0 {
        return INVALID;
    }
    let room = if bytes == 0 { &mut [][..] } else { core::slice::from_raw_parts_mut(out, bytes as usize) };
    let asked = room.get(..12).map(|r| alloc::format!("{}", r.escape_ascii()));
    use crate::arch::x86::acpi_pm;
    let (status, whole) = super::firmware::answer(room, |name| acpi_pm::table(&name, 0));
    crate::serial_println!("NT driver: firmware table {:?}: {:#x}, {} bytes", asked, status, whole);
    if !needed.is_null() {
        needed.write(whole as u32);
    }
    status
}
extern "win64" fn not_found() -> u32 {
    NOT_FOUND
}
extern "win64" fn denied() -> u32 {
    DENIED
}
extern "win64" fn bad_handle() -> u32 {
    BAD_HANDLE
}
extern "win64" fn no_entries() -> u32 {
    0x8000_001a
}

// ---- timers -------------------------------------------------------------------------------
/// EX_TIMER objects of a device with due time and period in 100 ns
pub(super) type Timers = Spinlock<Vec<Timer>>;
#[derive(Clone, Copy)]
pub(super) struct Timer {
    key: u64,
    run: u64,
    argument: u64,
    due: u64,
    period: u64,
    /// Its key is an object that threads wait for
    object: bool,
}
fn with_timer<T>(key: u64, f: impl FnOnce(&mut Timer) -> T) -> Option<T> {
    let domain = context::domain()?;
    let mut timers = domain.timers.lock();
    timers.iter_mut().find(|t| t.key == key).map(f)
}
/// `run` may be zero: then a thread of the driver waits for the timer itself.
extern "win64" fn timer_allocate(run: u64, argument: u64, attributes: u32) -> u64 {
    const NOTIFICATION: u32 = 1 << 31;
    const SIZE: usize = 0x40; // as of a KTIMER
    let Some(domain) = context::domain() else { return 0 };
    let key = memory::allocate(SIZE);
    if key.is_null() {
        return 0;
    }
    // One for notification stays signaled, the other kind lets one thread go on.
    unsafe { kernel::object(key, if attributes & NOTIFICATION != 0 { 8 } else { 9 }, SIZE, 0) };
    let key = key as u64;
    domain.timers.lock().push(Timer { key, run, argument, due: 0, period: 0, object: true });
    key
}
extern "win64" fn timer_set(key: u64, due: i64, period: i64, _: u64) -> u8 {
    let now = pit::elapsed_100ns();
    let due = if due <= 0 {
        now + due.unsigned_abs()
    } else {
        now + (due as u64).saturating_sub(memory::system_time())
    };
    let was = with_timer(key, |t| {
        t.period = period.max(0) as u64;
        unsafe { kernel::reset_event(key as *mut u8) };
        core::mem::replace(&mut t.due, due.max(1)) != 0
    });
    if let Some(domain) = context::domain() {
        domain.line.wake();
    }
    was.unwrap_or(false).into()
}
extern "win64" fn timer_cancel(key: u64, _: u64) -> u8 {
    with_timer(key, |t| core::mem::replace(&mut t.due, 0) != 0).unwrap_or(false).into()
}
unsafe extern "win64" fn timer_delete(key: u64, _cancel: u8, _wait: u8, _: u64) -> u8 {
    let was = timer_cancel(key, 0);
    if let Some(domain) = context::domain() {
        domain.timers.lock().retain(|t| t.key != key);
    }
    memory::free(key as *mut u8);
    was
}
/// The timer of a device object calls its routine once a second.
const SECOND: u64 = 10_000_000;
extern "win64" fn device_timer(device: u64, run: u64, argument: u64) -> u32 {
    let Some(domain) = context::domain() else { return INVALID };
    let mut timers = domain.timers.lock();
    timers.retain(|t| t.key != device);
    timers.push(Timer { key: device, run, argument, due: 0, period: SECOND, object: false });
    OK
}
extern "win64" fn device_timer_start(device: u64) {
    with_timer(device, |t| t.due = pit::elapsed_100ns() + SECOND);
}
extern "win64" fn device_timer_stop(device: u64) {
    with_timer(device, |t| t.due = 0);
}
/// Run what is due, on the service thread of the device.
pub(super) unsafe fn run_timers(domain: &Domain, context: &Context) -> bool {
    let now = pit::elapsed_100ns();
    let ready: Vec<Timer> = {
        let mut timers = domain.timers.lock();
        let due = timers.iter_mut().filter(|t| t.due != 0 && t.due <= now);
        due.map(|t| {
            // Under the lock: nobody deletes it meanwhile.
            if t.object {
                unsafe { kernel::set_event(t.key as *mut u8) };
            }
            t.due = if t.period != 0 { now + t.period } else { 0 };
            *t
        })
        .collect()
    };
    for t in ready.iter().filter(|t| t.run != 0) {
        domain.routine(|| context.at(2, || call!(t.run, t.key, t.argument)));
    }
    !ready.is_empty()
}

// ---- clocks -----------------------------------------------------------------------------------
pub(super) unsafe extern "win64" fn system_time(out: *mut u64) {
    out.write(memory::system_time());
}
unsafe extern "win64" fn interrupt_time(counter: *mut u64) -> u64 {
    let now = pit::elapsed_100ns();
    if !counter.is_null() {
        counter.write(now);
    }
    now
}
/// The system clock is kept in UTC and has no time zone for drivers.
unsafe extern "win64" fn copy_time(from: *const u64, out: *mut u64) {
    out.write(from.read());
}
extern "win64" fn thread_number() -> u64 {
    scheduler::current_tid().into()
}

// ---- work items ----------------------------------------------------------------------------------
/// Same opaque layout as IoInitializeWorkItem, with the device first.
unsafe extern "win64" fn work_allocate(device: u64) -> *mut u8 {
    let p = memory::allocate(layout::size() as usize);
    if !p.is_null() {
        layout::initialize(device, p);
    }
    p
}
fn submit(item: work::Item) {
    match context::domain() {
        Some(domain) => super::workers::push(domain, item),
        None => crate::serial_println!("NT driver: work item without a device"),
    }
}

/// On another thread of the driver, which holds no lock of the caller
pub(super) fn later(routine: unsafe extern "win64" fn(u64)) {
    submit(work::Item::own(routine));
}

// ---- memory for devices -------------------------------------------------------------------------------
struct Given {
    run: Run,
    /// How often we look at it ourselves
    held: u32,
    ended: bool,
}
static RUNS: Spinlock<Vec<Given>> = Spinlock::new(Vec::new());
/// How often drivers wanted memory without a cache, with one, write combining, or else
static WISHES: [AtomicU32; 4] = [const { AtomicU32::new(0) }; 4];
/// Addresses without memory behind them, for which drivers wanted the place
pub(super) static NOWHERE: AtomicU32 = AtomicU32::new(0);
/// What drivers have now, for the log
pub(super) fn runs_given() -> alloc::string::String {
    let all = RUNS.lock();
    let places = || all.iter().map(|g| (g.run.physical(), g.run.bytes as u64));
    let (count, bytes) = (all.len(), places().map(|(_, n)| n).sum::<u64>());
    let (low, high) = (places().map(|(at, _)| at).min(), places().map(|(at, n)| at + n).max());
    drop(all);
    alloc::format!(
        "{} pieces, {:#x} bytes, from {:#x} to {:#x}, wanted without cache, with, combining, else: {:?}, {} addresses without memory",
        count, bytes, low.unwrap_or(0), high.unwrap_or(0), WISHES, NOWHERE.load(Ordering::Relaxed)
    )
}
pub(super) unsafe extern "win64" fn contiguous(
    bytes: usize,
    lowest: u64,
    highest: u64,
    boundary: u64,
    cache: u32,
) -> u64 {
    WISHES[cache.min(3) as usize].fetch_add(1, Ordering::Relaxed);
    let Some(run) = Run::within(bytes, lowest, highest, boundary) else {
        crate::serial_println!(
            "NT driver: no {:#x} bytes of memory in one piece from {:#x} to {:#x}, boundary {:#x}", bytes, lowest, highest, boundary
        );
        return 0;
    };
    let address = run.ptr as u64;
    RUNS.lock().push(Given { run, held: 0, ended: false });
    address
}
/// Where memory that drivers got from `contiguous` is seen. None if any part of
/// it is something else. It stays until `given_back`, even if the driver frees it.
pub(super) fn given(physical: u64, bytes: u64) -> Option<u64> {
    let end = physical.checked_add(bytes).filter(|_| bytes != 0)?;
    let mut all = RUNS.lock();
    let inside = |g: &&mut Given| physical >= g.run.physical() && end <= g.run.physical() + g.run.bytes as u64;
    let given = all.iter_mut().filter(|g| !g.ended).find(inside)?;
    given.held += 1;
    Some(given.run.ptr as u64 + (physical - given.run.physical()))
}
/// `address`: as `given` returned it. False if it is something else.
pub(super) fn given_back(address: u64) -> bool {
    let_run_go(address, |run| run.ptr as u64)
}
/// The same by its place in memory
pub(super) fn given_back_at(physical: u64) -> bool {
    let_run_go(physical, Run::physical)
}
fn let_run_go(address: u64, start: impl Fn(&Run) -> u64) -> bool {
    let mut all = RUNS.lock();
    let inside = |g: &Given| (start(&g.run)..start(&g.run) + g.run.bytes as u64).contains(&address);
    let Some(i) = all.iter().position(|g| g.held != 0 && inside(g)) else { return false };
    all[i].held -= 1;
    if all[i].held == 0 && all[i].ended {
        let gone = all.swap_remove(i);
        drop(all);
        drop(gone);
    }
    true
}
pub(super) unsafe extern "win64" fn contiguous_free(address: u64, _bytes: usize, _cache: u32) {
    let mut all = RUNS.lock();
    let Some(i) = all.iter().position(|g| g.run.ptr as u64 == address && !g.ended) else { return };
    if all[i].held != 0 {
        all[i].ended = true;
        return;
    }
    let gone = all.swap_remove(i);
    drop(all);
    drop(gone);
}
pub(super) unsafe extern "win64" fn mdl_allocate(address: u64, bytes: u32, _: u8, _: u8, _irp: u64) -> *mut u8 {
    let pages = ((address & 4095) + u64::from(bytes)).div_ceil(4096) as usize;
    let p = memory::allocate(0x30 + pages.max(1) * 8);
    if !p.is_null() {
        set(p, 0x08, (0x30 + pages * 8) as u16);
        set(p, 0x20, address & !4095);
        set(p, 0x28, bytes);
        set(p, 0x2c, (address & 4095) as u32);
    }
    p
}
pub(super) unsafe extern "win64" fn mdl_build(p: *mut u8) {
    let next = field::<u64>(p, 0);
    describe(p, field::<u64>(p, 0x20) + u64::from(field::<u32>(p, 0x2c)), field(p, 0x28));
    set(p, 0, next);
}
/// Kernel memory stays where it is, so locking only names its pages.
unsafe extern "win64" fn mdl_lock(p: *mut u8, _mode: u8, _operation: u32) {
    mdl_build(p);
}
unsafe extern "win64" fn contiguous_simple(bytes: usize, highest: u64) -> u64 {
    contiguous(bytes, 0, highest, 0, 1)
}
unsafe extern "win64" fn contiguous_simple_free(address: u64) {
    contiguous_free(address, 0, 1);
}
/// No debugger listens.
static DEBUGGER: u8 = 0;
static NO_DEBUGGER: u8 = 1;

/// A work item is no list: what stands at the place of its marks is an address.
unsafe extern "win64" fn work_free(p: *mut u8) {
    memory::free(p);
}
pub(super) unsafe extern "win64" fn mdl_free(p: *mut u8) {
    if !p.is_null() && field::<u16>(p, 0x0a) & super::wddm::guards::REGISTERS != 0 {
        super::objects::unmap_io(field(p, 0x18), 0);
    }
    memory::free(p);
}
extern "win64" fn pool3(_flags: u64, bytes: usize, _tag: u32, _more: u64, _count: u32) -> *mut u8 {
    super::images::allocate(bytes)
}

/// DMA_ADAPTER with its functions. Devices reach all memory directly.
pub(super) unsafe extern "win64" fn dma_adapter(_device: u64, _description: u64, registers: *mut u32) -> *mut u8 {
    let p = memory::allocate(0x100);
    if p.is_null() {
        return p;
    }
    let table = p.add(0x20);
    set(p, 0x00, 2u16);
    set(p, 0x02, 0x10u16);
    set(p, 0x08, table as u64);
    set(table, 0, 0x80u32);
    for at in (0x08..0x80).step_by(8) {
        set(table, at, dma_absent as *const () as u64);
    }
    for (at, f) in [
        (0x08, dma_free as *const () as u64),
        (0x10, dma_allocate as *const () as u64),
        (0x18, dma_release as *const () as u64),
        (0x28, one as *const () as u64),
        (0x48, one as *const () as u64),
        (0x58, dma_list as *const () as u64),
        (0x60, dma_list_free as *const () as u64),
    ] {
        set(table, at, f);
    }
    if !registers.is_null() {
        registers.write(4096);
    }
    p
}
extern "win64" fn dma_absent() -> ! {
    context::abandon("driver uses an unknown DMA function")
}
unsafe extern "win64" fn dma_free(p: *mut u8) {
    memory::free(p);
}
unsafe extern "win64" fn dma_allocate(_: u64, bytes: u32, physical: *mut u64, _cached: u8) -> u64 {
    let address = contiguous(bytes as usize, 0, u64::MAX, 0, 1);
    physical.write(memory::physical(address).unwrap_or(0));
    address
}
unsafe extern "win64" fn dma_release(_: u64, _bytes: u32, _physical: u64, address: u64, _cached: u8) {
    contiguous_free(address, 0, 0);
}
#[allow(clippy::too_many_arguments)]
unsafe extern "win64" fn dma_list(
    _: u64,
    device: u64,
    mdl: *const u8,
    address: u64,
    bytes: u32,
    run: u64,
    argument: u64,
    _write: u8,
) -> u32 {
    let start = field::<u64>(mdl, 0x20) + u64::from(field::<u32>(mdl, 0x2c));
    let offset = address.wrapping_sub(start) as usize;
    let Some(parts) = pieces(mdl, offset, bytes as usize) else { return INVALID };
    let list = memory::allocate(16 + parts.len() * 24);
    if list.is_null() {
        return NO_MEMORY;
    }
    set(list, 0, parts.len() as u32);
    for (i, (at, n)) in parts.iter().enumerate() {
        set(list, 16 + i * 24, *at);
        set(list, 24 + i * 24, *n as u32);
    }
    let old = context::raise(2);
    call!(run, device, 0, list, argument);
    context::lower(old);
    OK
}
unsafe extern "win64" fn dma_list_free(_: u64, list: *mut u8, _write: u8) {
    memory::free(list);
}

// ---- lookaside lists and mutexes --------------------------------------------------------------------------
/// The head keeps free blocks. Drivers use it with code of their own and call
/// the two functions in it when it is empty or full.
unsafe extern "win64" fn lookaside(
    p: *mut u8,
    allocate: u64,
    release: u64,
    _flags: u32,
    bytes: usize,
    tag: u32,
    _depth: u16,
) {
    p.write_bytes(0, 0x80);
    set(p, 0x10, 4u16);
    set(p, 0x12, 256u16);
    set(p, 0x24, 0x200u32); // nonpaged, not executable
    set(p, 0x28, tag);
    set(p, 0x2c, bytes as u32);
    let own = |name| kernel::find(name).unwrap_or(0);
    set(p, 0x30, if allocate != 0 { allocate } else { own("ExAllocatePoolWithTag") });
    set(p, 0x38, if release != 0 { release } else { own("ExFreePool") });
}
unsafe extern "win64" fn lookaside_delete(p: *mut u8) {
    let release = field::<u64>(p, 0x38);
    loop {
        let entry = library::list_pop(p.cast());
        if entry == 0 {
            return;
        }
        call!(release, entry);
    }
}
unsafe extern "win64" fn mutex_init(p: *mut u8) {
    p.write_bytes(0, 0x38);
    set(p, 0, 1i32);
}
unsafe extern "win64" fn mutex_enter(p: *mut u8) {
    context::wait(None, || field::<i32>(p, 0) > 0 && {
        set(p, 0, 0i32);
        true
    });
}
unsafe extern "win64" fn mutex_leave(p: *mut u8) {
    set(p, 0, 1i32);
}
unsafe extern "win64" fn named_event(_name: u64, handle: *mut u64) -> *mut u8 {
    let p = memory::allocate(0x20);
    if !p.is_null() {
        kernel::object(p, 1, 0x18, 1);
        handle.write(p as u64);
    }
    p
}

// ---- system facts ------------------------------------------------------------------------------------------------
static BUILD: u32 = 0xf000_0000 | memory::BUILD;
static PROCESSORS: u32 = 1;
static WIDE: u32 = 1;
static KIND: u64 = super::executive::handles::THREAD;
static EVENT_KIND: u64 = super::executive::handles::EVENT;
/// Only the part of the stack that is surely there
extern "win64" fn stack_limits(low: *mut u64, high: *mut u64) {
    let here = &raw const low as u64;
    unsafe {
        low.write((here & !4095) - 0x8000);
        high.write((here & !4095) + 0x1000);
    }
}
/// One core in one group
unsafe extern "win64" fn processor_relations(
    _number: u64,
    kind: u32,
    out: *mut u8,
    size: *mut u32,
) -> u32 {
    let need = match kind {
        0 | 3 => 0x30,
        4 => 0x50,
        _ => return UNSUPPORTED,
    };
    let room = size.read();
    size.write(need);
    if out.is_null() || room < need {
        return TOO_SMALL;
    }
    out.write_bytes(0, need as usize);
    set(out, 0, kind);
    set(out, 4, need);
    if kind == 4 {
        set(out, 0x08, 1u16);
        set(out, 0x0a, 1u16);
        set(out, 0x20, 0x0101u16);
        set(out, 0x48, 1u64);
    } else {
        set(out, 0x1e, 1u16);
        set(out, 0x20, 1u64);
    }
    OK
}
unsafe extern "win64" fn node(_device: u64, out: *mut u16) -> u32 {
    out.write(0);
    OK
}
unsafe extern "win64" fn capture(out: *mut u8) {
    out.write_bytes(0, 0x4d0);
}
unsafe extern "win64" fn registration(out: *mut u64) -> u32 {
    out.write(1);
    OK
}
pub(super) fn find(name: &str) -> Option<u64> {
    let f = match name {
        // Data that drivers read directly
        "NtBuildNumber" => &raw const BUILD as usize,
        "KeNumberProcessors" => &raw const PROCESSORS as usize,
        "Mm64BitPhysicalAddress" => &raw const WIDE as usize,
        "KdDebuggerEnabled" => &raw const DEBUGGER as usize,
        "KdDebuggerNotPresent" => &raw const NO_DEBUGGER as usize,
        "MmAllocateContiguousMemory" => contiguous_simple as *const () as usize,
        "MmFreeContiguousMemory" => contiguous_simple_free as *const () as usize,
        "MmProbeAndLockPages" => mdl_lock as *const () as usize,
        "PsThreadType" => &raw const KIND as usize,
        "ExEventObjectType" => &raw const EVENT_KIND as usize,
        "ZwCreateFile" => files::create_file as *const () as usize,
        "ZwOpenFile" => files::open_file as *const () as usize,
        "ZwReadFile" => files::read_file as *const () as usize,
        "ZwFlushBuffersFile" => files::flush_file as *const () as usize,
        "ZwWriteFile" | "ZwCreateKey" => denied as *const () as usize,
        "ZwQueryInformationFile" => files::query_file as *const () as usize,
        "ZwSetInformationFile" => files::change_file as *const () as usize,
        "ZwOpenSymbolicLinkObject" => links::open as *const () as usize,
        "ZwQuerySymbolicLinkObject" => links::query as *const () as usize,
        "ZwClose" => close as *const () as usize,
        "IoGetDriverDirectory" => files::driver_folder as *const () as usize,
        "IoQueryFullDriverPath" => files::driver_path as *const () as usize,
        "ZwQueryFullAttributesFile" => files::file_facts as *const () as usize,
        "IoGetDeviceObjectPointer"
        | "RtlQueryRegistryValues" => not_found as *const () as usize,
        // No key and no device can be opened, so no handle fits.
        "ZwSetValueKey" | "ZwDeleteValueKey" | "ZwDeviceIoControlFile" => bad_handle as *const () as usize,
        "ZwEnumerateKey" | "ZwEnumerateValueKey" => no_entries as *const () as usize,
        "ZwQuerySystemInformation" => system_information as *const () as usize,
        "PoRequestPowerIrp" => power::request as *const () as usize,
        "IoWMIExecuteMethod"
        | "IoWMISetNotificationCallback"
        | "IoVolumeDeviceToDosName"
        | "IoConnectInterrupt"
        | "IoConnectInterruptEx"
        | "WerLiveKernelCreateReport"
        | "WerLiveKernelOpenDumpFile"
        | "WerLiveKernelSubmitReport"
        | "WerLiveKernelCancelReport" => unsupported as *const () as usize,
        "ExGetFirmwareEnvironmentVariable" => no_variable as *const () as usize,
        "IoInitializeTimer" => device_timer as *const () as usize,
        "IoStartTimer" => device_timer_start as *const () as usize,
        "IoStopTimer" => device_timer_stop as *const () as usize,
        "ExAllocateTimer" => timer_allocate as *const () as usize,
        "ExSetTimer" => timer_set as *const () as usize,
        "ExCancelTimer" => timer_cancel as *const () as usize,
        "ExDeleteTimer" => timer_delete as *const () as usize,
        "ExQueryTimerResolution" => clock::query as *const () as usize,
        "ExSetTimerResolution" => clock::request as *const () as usize,
        "KeQuerySystemTimePrecise" => system_time as *const () as usize,
        "KeQueryInterruptTimePrecise" => interrupt_time as *const () as usize,
        "ExSystemTimeToLocalTime" => copy_time as *const () as usize,
        "KeQueryTimeIncrement" => clock::increment as *const () as usize,
        "PsGetCurrentThreadId" => thread_number as *const () as usize,
        "IoAllocateWorkItem" => work_allocate as *const () as usize,
        "ExQueueWorkItem" => work::executive as *const () as usize,
        "IoQueueWorkItem" => work::io as *const () as usize,
        "IoQueueWorkItemEx" => work::io_ex as *const () as usize,
        "IoFreeWorkItem" => work_free as *const () as usize,
        "IoFreeMdl" => mdl_free as *const () as usize,
        "MmAllocateContiguousMemorySpecifyCache" => contiguous as *const () as usize,
        "MmFreeContiguousMemorySpecifyCache" => contiguous_free as *const () as usize,
        "IoAllocateMdl" => mdl_allocate as *const () as usize,
        "MmBuildMdlForNonPagedPool" => mdl_build as *const () as usize,
        "ExAllocatePool3" => pool3 as *const () as usize,
        "IoGetDmaAdapter" => dma_adapter as *const () as usize,
        "ExInitializeNPagedLookasideList" => lookaside as *const () as usize,
        "ExDeleteNPagedLookasideList" => lookaside_delete as *const () as usize,
        "KeInitializeGuardedMutex" => mutex_init as *const () as usize,
        "KeAcquireGuardedMutex" => mutex_enter as *const () as usize,
        "KeReleaseGuardedMutex" => mutex_leave as *const () as usize,
        "IoCreateSynchronizationEvent" => named_event as *const () as usize,
        "IoCancelIrp" => cancel::cancel as *const () as usize,
        "IoAcquireCancelSpinLock" => cancel::acquire as *const () as usize,
        "IoReleaseCancelSpinLock" => cancel::release as *const () as usize,
        "ProbeForRead" => super::wddm::visit::probe_read as *const () as usize,
        "ProbeForWrite" => super::wddm::visit::probe_write as *const () as usize,
        "ExRaiseStatus" => super::seh::raise_status as *const () as usize,
        "ExRaiseAccessViolation" => super::seh::raise_violation as *const () as usize,
        "IoGetStackLimits" => stack_limits as *const () as usize,
        "KeQueryLogicalProcessorRelationship" => processor_relations as *const () as usize,
        "IoGetDeviceNumaNode" => node as *const () as usize,
        "RtlCaptureContext" => capture as *const () as usize,
        "PcwRegister" | "PcwCreateInstance" => registration as *const () as usize,
        "IoRegisterPlugPlayNotification" => pnp::register as *const () as usize,
        "IoUnregisterPlugPlayNotification" => pnp::unregister as *const () as usize,
        "IoUnregisterPlugPlayNotificationEx" => pnp::unregister_ex as *const () as usize,
        "IoSetDeviceInterfaceState" => interfaces::enable as *const () as usize,
        "IoGetDeviceInterfaces" => interfaces::list as *const () as usize,
        "IoRegisterDeviceInterface" => interfaces::register as *const () as usize,
        "KeRegisterBugCheckReasonCallback" => bugcheck::register as *const () as usize,
        "KeDeregisterBugCheckReasonCallback" => bugcheck::deregister as *const () as usize,
        "MmLockPagableDataSection" => sections::lock as *const () as usize,
        "MmUnlockPagableImageSection" => sections::unlock as *const () as usize,
        "MmUnlockPages" => mdl::unlock as *const () as usize,
        "MmUnmapLockedPages" => mdl::unmap as *const () as usize,
        "PcwUnregister"
        | "PcwCloseInstance"
        | "WerLiveKernelCloseHandle"
        // Bytes of a crash dump or a request: none
        | "KeCapturePersistentThreadState"
        | "IoBuildDeviceIoControlRequest"
        // Memory stays in place, caches are coherent, one processor
        | "KeFlushIoBuffers"
        | "KeSetSystemAffinityThreadEx"
        | "KeSetTargetProcessorDpcEx"
        | "IoReportInterruptActive"
        | "IoReportInterruptInactive"
        | "IoDisconnectInterrupt"
        | "IoDisconnectInterruptEx"
        | "PoStartNextPowerIrp" => zero as *const () as usize,
        _ => return notifications::find(name)
            .or_else(|| super::library::find(name))
            .or_else(|| super::support::find(name))
            .or_else(|| super::rtl::find(name)),
    };
    Some(f as u64)
}
extern "win64" fn no_variable() -> u32 {
    0xc000_0100 // STATUS_VARIABLE_NOT_FOUND
}
/// Address tables of the network stack. Drivers only look for their own
/// adapter in them and do without.
pub(super) fn find_network(name: &str) -> Option<u64> {
    let f = match name {
        "GetIfEntry2" | "GetUnicastIpAddressEntry" | "GetUnicastIpAddressTable"
        | "NotifyUnicastIpAddressChange" => unsupported as *const () as usize,
        // No other module of the network can find a driver here.
        "NmrRegisterProvider" | "NmrDeregisterProvider" | "NmrWaitForProviderDeregisterComplete" => {
            unsupported as *const () as usize
        }
        // Sockets inside the kernel: a driver gets none.
        "WskRegister" | "WskCaptureProviderNPI" => unsupported as *const () as usize,
        "WskDeregister" | "WskReleaseProviderNPI"
        | "NmrProviderDetachClientComplete" | "CancelMibChangeNotify2" | "FreeMibTable" => zero as *const () as usize,
        _ => return None,
    };
    Some(f as u64)
}
